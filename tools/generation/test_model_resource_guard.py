"""Safety envelope tests without model loading; actual inference is separate."""
from unittest.mock import patch
from pathlib import Path
import os
import importlib.util,json,threading,time,unittest,tempfile,hashlib
spec=importlib.util.spec_from_file_location("storyboard_prompt",Path(__file__).with_name("storyboard_prompt.py"));provider=importlib.util.module_from_spec(spec);spec.loader.exec_module(provider)
class ModelResourceGuardTests(unittest.TestCase):
    def test_supervised_http_errors_are_bounded_and_opaque(self):
        from unittest.mock import MagicMock
        for status,category in [(400,"bad_request"),(429,"busy"),(503,"unavailable"),(418,"other")]:
            with self.subTest(status=status):
                conn=MagicMock(); response=conn.getresponse.return_value.__enter__.return_value
                response.status=status
                response.read.side_effect=AssertionError("Must not inspect error response body")
                with patch.object(provider.http.client,"HTTPConnection",return_value=conn),patch.object(provider,"_wait_for_owned_connection",return_value=True):
                    with self.assertRaisesRegex(RuntimeError,f"^AF_SUPERVISED_HTTP: {category}$"):
                        provider._managed_json((123,54321),"/api/chat",data=b"proposal")
                response.read.assert_not_called()
                conn.close.assert_called_once()
    @unittest.skipUnless(os.name == 'nt' and not hasattr(os, 'O_NOFOLLOW'),
                         'Windows without POSIX O_NOFOLLOW')
    def test_unsupported_warm_lease_stops_before_open_or_binding(self):
        with tempfile.TemporaryDirectory() as directory:
            store = Path(directory)
            lease = provider._warm_lease_path(store)
            lease.write_bytes(b'{}')
            with patch.object(provider.os, 'open', wraps=os.open) as opened, \
                    patch.object(provider, '_managed_gemma_binding') as bind:
                with self.assertRaisesRegex(AttributeError, 'O_NOFOLLOW'):
                    provider._warm_test_binding(store, store / 'ollama')
                opened.assert_not_called()
                bind.assert_not_called()
            self.assertEqual(lease.read_bytes(), b'{}')

    @unittest.skipIf(os.name == 'nt' and not hasattr(os, 'O_NOFOLLOW'),
                     'Warm Gemma leases require POSIX O_NOFOLLOW, ownership and private mode bits')
    def test_warm_gemma_lease_requires_private_current_verified_runtime(self):
        profile = provider.MANAGED_QAT_PROFILE
        with tempfile.TemporaryDirectory() as root:
            store = Path(root)
            executable = store / "ollama"
            executable.write_bytes(b"approved runtime")
            unrelated = store / "other"
            unrelated.write_bytes(b"other")
            lease = provider._warm_lease_path(store)
            info = {"version":1,"pid":123,"port":54321,"runner":str(executable),
                    "expires":int(time.time())+30,"manifest":provider.MANAGED_COLD_GEMMA[profile]}
            lease.write_text(json.dumps(info))
            with patch.object(provider,"_managed_gemma_binding",return_value=(123,54321)), patch.object(provider,"_pid_executable",return_value=executable):
                lease.chmod(0o644)
                with self.assertRaisesRegex(RuntimeError,"private warm Gemma lease"):
                    provider._warm_test_binding(store,executable)
                lease.chmod(0o600)
                self.assertEqual(provider._warm_test_binding(store,executable),(123,54321))
                with self.assertRaisesRegex(RuntimeError,"not the enrolled"):
                    provider._warm_test_binding(store,unrelated)
                lease.write_text(json.dumps(dict(info,expires=int(time.time())-1)))
                with self.assertRaisesRegex(RuntimeError,"invalid or expired"):
                    provider._warm_test_binding(store,executable)

    def test_warm_gemma_requires_exact_context_before_resident_admission(self):
        model=provider.CANDIDATE_PROFILES[provider.MANAGED_QAT_PROFILE][0]
        with patch.object(provider,"_managed_json",return_value={"models":[{"name":model,"context_length":2048}]}):
            self.assertIsNone(provider._warm_gemma_admission((123,54321)))
        with patch.object(provider,"_managed_json",return_value={"models":[{"name":model,"context_length":4096}]}), patch.object(provider,"qat_admission",return_value=3*2**30) as guard:
            self.assertEqual(provider._warm_gemma_admission((123,54321)),3*2**30)
            guard.assert_called_once_with(2*2**30)

    def test_enrolled_memory_floor_tracks_actual_pinned_package(self):
        root=Path(__file__).resolve().parents[2]
        manifest=json.loads((root/"native/models/mistral-small32-24b.json").read_text())
        total=sum(item["size"] for item in [manifest["config"],*manifest["layers"]])
        self.assertEqual(provider.MISTRAL_PACKAGE_BYTES,total)
        self.assertEqual(provider.MISTRAL_MIN_AVAILABLE_MEMORY,total+2*2**30)
    def test_candidate_packages_have_exact_admission_and_bounded_context(self):
        root=Path(__file__).resolve().parents[2]
        for profile, filename in [("gemma4-26b-creative","gemma4-26b.json"),("gemma4-12b-creative","gemma4-12b.json"),("qwen38-creative","qwen3.8-27b.json")]:
            manifest=json.loads((root/"native/models"/filename).read_text())
            self.assertEqual(provider.CANDIDATE_PROFILES[profile][2],sum(item["size"] for item in [manifest["config"],*manifest["layers"]]))
            context,prediction=provider.CANDIDATE_LIMITS.get(profile,(8192,2048))
            for invalid in [context+1,True,0]:
                with patch.object(provider,"wait_for_memory") as admission:
                    with self.assertRaises(ValueError):
                        provider.request_plan("","",{},Path("unused"),Path("unused"),Path("unused"),context=invalid,prediction=prediction,timeout=1,model_profile=profile)
                    admission.assert_not_called()

    def test_upstream_config_size_correction_requires_exact_profile_size_and_sha(self):
        authentic=b'{"model_format":"gguf","model_family":"qwen3moe","model_families":["qwen3moe"],"model_type":"30.5B","file_type":"Q4_K_M","architecture":"amd64","os":"linux","renderer":"qwen3-coder","parser":"qwen3-coder","rootfs":{"type":"layers","diff_ids":["sha256:1194192cf2a187eb02722edcc3f77b11d21f537048ce04b67ccf8ba78863006a","sha256:c6a614465b370a1b4eb95e964f907a24396a5bb842eab6cc730f2cc4c309dc48","sha256:d18a5cc71b84bc4af394a31116bd3932b42241de70c77d2b76d69a314ec8aa12","sha256:69aa441ea44ff5e1e7b56cac4f471e71e8a5e2e3963c29684a9234d5d5e5f7aa"]}}\n'
        digest="24a94682582c6045f4950846fc7711479dcecb478b86759f0306a2ef8484d318"
        self.assertEqual(hashlib.sha256(authentic).hexdigest(),digest)
        for profile,advertised,content,accepted in [
            ("qwen3-candidate",539,authentic,True),
            ("qwen3-candidate",539,b"!"+authentic[1:],False),
            ("qwen3-candidate",539,authentic[:-1],False),
            ("qwen3-candidate",538,authentic,False),
            ("qwen3-creative",539,authentic,False),
        ]:
            with self.subTest(profile=profile,advertised=advertised,size=len(content)),tempfile.TemporaryDirectory() as name:
                store=Path(name).resolve();models=store/"models/ollama-library"
                manifest=models/"manifests/registry.ollama.ai/library/qwen3-coder/30b";manifest.parent.mkdir(parents=True)
                manifest.write_text(json.dumps({"config":{"digest":"sha256:"+digest,"size":advertised},"layers":[]}))
                blob=models/"blobs"/("sha256-"+digest);blob.parent.mkdir();blob.write_bytes(content)
                with patch.object(provider,"wait_for_memory"),patch.object(provider.subprocess,"Popen",side_effect=RuntimeError("reached provider launch")) as spawn:
                    if accepted:
                        with self.assertRaisesRegex(RuntimeError,"reached provider launch"):
                            provider.request_plan("","",{},store,store/"log",store/"runtime",context=512,prediction=128,timeout=1,model_profile=profile)
                        spawn.assert_called_once()
                    else:
                        with self.assertRaises(ValueError):
                            provider.request_plan("","",{},store,store/"log",store/"runtime",context=512,prediction=128,timeout=1,model_profile=profile)
                        spawn.assert_not_called()

    def test_incomplete_response_reports_native_budgets_without_partial_model_content(self):
        result={"model":"candidate","done_reason":"length","prompt_eval_count":11900,"eval_count":388,"message":{"content":"UNTRUSTED PARTIAL ACTION"}}
        error=provider.incomplete_response_error(result,profile="gemma4-26b-creative",context=12288,prediction=4096)
        self.assertIn("INFERENCE_TRUNCATED",error)
        self.assertIn('"prompt_eval_count":11900',error)
        self.assertIn('"contextTokens":12288',error)
        self.assertNotIn("UNTRUSTED",error)

    def test_file_cache_is_not_added_twice_and_live_model_rss_is_excluded(self):
        g=2**30
        self.assertEqual(provider.reclaimable_budget(10*g,g,12*g,0),13*g)
        self.assertEqual(provider.reclaimable_budget(10*g,g,12*g,3*g),10*g)
        self.assertEqual(provider.reclaimable_budget(2*g,g,18*g,15*g),4*g)
        self.assertEqual(provider.reclaimable_budget(2*g,g,2*g,15*g),2*g)

    def test_refuses_unsafe_start_without_calling_model(self):
        called=[]
        with self.assertRaisesRegex(RuntimeError,"no model request started"):
            provider.guarded_model_response(lambda:called.append(True),1,sample_memory=lambda:(2**29,0))
        self.assertEqual(called,[])
    def test_pressure_and_swap_abort_a_blocked_request_within_bound(self):
        for later in [(2**29,0),(8*2**30,257*2**20)]:
            release=threading.Event();samples=iter([(8*2**30,0),later])
            def read():release.wait(2);return {"done":True}
            start=time.monotonic()
            try:
                with self.assertRaisesRegex(RuntimeError,"stopped inference"):
                    provider.guarded_model_response(read,1,sample_memory=lambda:next(samples))
            finally:release.set()
            self.assertLess(time.monotonic()-start,.8)
    def test_os_pressure_or_missing_accounting_refuses_before_request(self):
        for pressure in (2,4):
            called=[]
            with patch.object(provider,"model_memory_snapshot",return_value={"availableBytes":8*2**30,"swapBytes":0,"pressureLevel":pressure}):
                with self.assertRaisesRegex(RuntimeError,"memory pressure"):
                    provider.guarded_model_response(lambda:called.append(True),1,model_pid=123)
            self.assertEqual(called,[])
        with patch.object(provider,"model_memory_snapshot",side_effect=RuntimeError("accounting unavailable")):
            with self.assertRaisesRegex(RuntimeError,"accounting unavailable"):
                provider.guarded_model_response(lambda:None,1,model_pid=123)

    def test_success_and_provider_exception_preserve_result(self):
        result,stats=provider.guarded_model_response(lambda:{"done":True},1,sample_memory=lambda:(8*2**30,0))
        self.assertEqual(result,{"done":True});self.assertEqual(stats["reserveAvailableBytes"],2**30)
        def failed():raise ValueError("native provider rejected request")
        with self.assertRaisesRegex(ValueError,"native provider rejected"):
            provider.guarded_model_response(failed,1,sample_memory=lambda:(8*2**30,0))
    def test_deadline_and_invalid_limits_cannot_start_unbounded_work(self):
        for timeout in [0,-1,True,181,None]:
            with self.assertRaises(ValueError):provider.guarded_model_response(lambda:None,timeout)
        release=threading.Event()
        try:
            with self.assertRaises(TimeoutError):
                provider.guarded_model_response(lambda:release.wait(2),.05,sample_memory=lambda:(8*2**30,0))
        finally:release.set()
if __name__=="__main__":unittest.main()
