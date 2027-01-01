import pathlib, sys, unittest
sys.path.insert(0,str(pathlib.Path(__file__).resolve().parents[1]/"tools"))
from local_model_admission import admission, probe_payload, verify_tool_probe, vision_payload, verify_vision_probe
from creative_local_harness import CreativeHarness
from automatic_local_assistant import validated_attachments
from external_assistant_client import ClientError

class Admission(unittest.TestCase):
    def mock(self,tag="gemma4:12b-it-q4_K_M",remote=False,running=False):
        def request(path,payload=None):
            if path=="/api/tags": return {"models":[{"name":tag,"digest":"a"*64,"size":8000000000,**({"remote_host":"bad"} if remote else {})}]}
            if path=="/api/show": return {"details":{"format":"gguf"},"capabilities":["completion","tools","vision"]}
            if path=="/api/ps": return {"models":[{"name":tag}] if running else []}
            self.fail(path)
        return request
    def test_model_neutral_admission(self):
        for tag in ("gemma4:12b-it-q4_K_M","qwen3.5:9b","another/model:local"):
            m=admission(tag,self.mock(tag))
            self.assertEqual(m["tag"],tag);self.assertTrue(m["visionAdvertised"]);self.assertEqual(m["keepAlive"],"30s")
        self.assertIsNone(admission("gemma4:12b-it-q4_K_M",self.mock(running=True))["keepAlive"])
    def test_remote_and_unadvertised(self):
        for tag in ("https://example.invalid/model","gemma:cloud","gemma4:missing","foo;rm"):
            with self.assertRaises(ClientError): admission(tag,self.mock())
        with self.assertRaises(ClientError): admission("gemma4:12b-it-q4_K_M",self.mock(remote=True))
    def test_independent_tool_and_vision_verification(self):
        model={"tag":"gemma4:12b-it-q4_K_M"}
        nonce,_=probe_payload(model)
        value={"done":True,"model":model["tag"],"message":{"role":"assistant","tool_calls":[{"function":{"name":"check_value","arguments":{"value":nonce}}}]}}
        self.assertTrue(verify_tool_probe(value,nonce,model["tag"]))
        self.assertFalse(verify_tool_probe(value,"wrong",model["tag"]))
        red=vision_payload(model,True)["messages"][0]["images"][0]
        blue=vision_payload(model,False)["messages"][0]["images"][0]
        self.assertNotEqual(red,blue)
        self.assertEqual(validated_attachments([{"mimeType":"image/png","dataBase64":red}]),[red])
        self.assertTrue(verify_vision_probe({"done":True,"model":model["tag"],"message":{"role":"assistant","content":"red"}},True,model["tag"]))
        self.assertFalse(verify_vision_probe({"done":True,"model":model["tag"],"message":{"role":"assistant","content":"red"}},False,model["tag"]))

class Session:
    owner=2
    job=None
    last_content=[]
    def __init__(self):
        self.pending=None;self.rev=4;self.events=[];self.active=True; self.doc="synthetic";self.save_allowed=False;self.job=None;self.fail_render=False
        self.catalog=[{"name":n,"description":n,"inputSchema":{"type":"object"}} for n in ("aetherflow.session","aetherflow.transaction","creative.edit","creative.operations","effects.inspect","aetherflow.render")]
    def mailbox(self,*args,**kwargs):
        assert self.job is None,"MCP mailbox not allowed while render job is active"
        return {"status":"accepted" if self.active else "waiting","promptId":"p"}
    def tool(self,name,args,timeout=0):
        self.events.append((name,args))
        if name=="aetherflow.session":return {"liveEditor":True,"sessionId":2,"documentId":self.doc,"revision":self.rev,"pendingPreviewId":self.pending,"boundedCommitAuthorized":True,"saveAuthorized":self.save_allowed,"activeCompositionId":"c"}
        if name=="creative.operations":return {"selectedKinds":args["arguments"]["kinds"]}
        if name=="creative.edit":
            assert args["sessionId"]==2 and args["expectedRevision"]==self.rev
            self.pending=(self.pending or 81)+1
            return {"previewId":self.pending}
        if name=="aetherflow.transaction":
            if args["action"]=="save":
                assert self.save_allowed and self.pending is None and set(args)=={"action","sessionId","expectedRevision"}
                return {"saved":True,"revision":self.rev}
            assert args["previewId"]==self.pending
            if args["action"]=="discard": self.pending=None;return {"discarded":True}
            if args["action"]=="commit":self.pending=None;self.rev+=1;return {"committed":True}
        if name=="aetherflow.render":
            self.job=91;return {"status":"running","jobId":91}
        if name=="aetherflow.renderJob":
            assert args["jobId"]==self.job
            self.job=None
            if self.fail_render:self.active=False
            return {"status":"complete"}
        if name=="aetherflow.capabilities":return {"capabilities":[{"id":args["name"]}]}
        raise AssertionError(name)
class Harness(unittest.TestCase):
    def test_context_ownership_schema_and_commit(self):
        s=Session();h=CreativeHarness(s,"p")
        op={"name":"creative.edit","arguments":{"operation":{"kind":"property"}}}
        self.assertIn("error",h.call("native_call",op))
        self.assertEqual(h.call("creative_contract",{"kind":"property"})["selectedKinds"],["property"])
        self.assertIn("error",h.call("native_call",{"name":"creative.edit","arguments":{"previewId":0,"operation":{"kind":"property"}}}))
        self.assertEqual(h.call("native_call",op)["previewId"],82)
        self.assertEqual(h.call("native_call",op)["previewId"],83)
        self.assertEqual([a for n,a in s.events if n=="creative.edit"][-1]["previewId"],82)
        h.call("discover_native",{"name":"aetherflow.transaction"})
        self.assertTrue(h.call("native_call",{"name":"aetherflow.transaction","arguments":{"action":"commit"}})["committed"])
        self.assertEqual(s.rev,5);self.assertIsNone(s.pending);self.assertTrue(h.committed)
    def test_cancel_only_own_scratch(self):
        s=Session();h=CreativeHarness(s,"p")
        h.call("creative_contract",{"kind":"property"})
        h.call("native_call",{"name":"creative.edit","arguments":{"operation":{"kind":"property"}}})
        s.active=False
        self.assertTrue(h.cleanup());self.assertIsNone(s.pending)
        s=Session();h=CreativeHarness(s,"p");h.call("creative_contract",{"kind":"property"});h.call("native_call",{"name":"creative.edit","arguments":{"operation":{"kind":"property"}}})
        s.pending=99;s.rev+=1
        self.assertFalse(h.cleanup());self.assertEqual(s.pending,99)
    def test_save_only_exact_owner_target_and_no_pending(self):
        s=Session();h=CreativeHarness(s,"p");h.call("discover_native",{"name":"aetherflow.transaction"})
        req={"name":"aetherflow.transaction","arguments":{"action":"save"}}
        self.assertIn("error",h.call("native_call",req))
        s.save_allowed=True
        self.assertIn("error",h.call("native_call",{"name":"aetherflow.transaction","arguments":{"action":"save","path":"unapproved"}}))
        self.assertTrue(h.call("native_call",req)["saved"])
        self.assertTrue(h.saved)
        h.call("creative_contract",{"kind":"property"})
        h.call("native_call",{"name":"creative.edit","arguments":{"operation":{"kind":"property"}}})
        self.assertIn("error",h.call("native_call",req))
    def test_native_job_poll_before_mailbox_recheck(self):
        s=Session();h=CreativeHarness(s,"p");h.call("discover_native",{"name":"aetherflow.render"})
        req={"name":"aetherflow.render","arguments":{"frames":[0]}}
        self.assertEqual(h.call("native_call",req)["status"],"complete")
        s.fail_render=True
        self.assertIn("cancelled",h.call("native_call",req)["error"])
    def test_no_existing_scratch_or_broad_discovery(self):
        s=Session();s.pending=1
        with self.assertRaises(ClientError): CreativeHarness(s,"p")
        s=Session();h=CreativeHarness(s,"p");h.call("discover_native",{"name":"effects.inspect"})
        self.assertIn("narrow",h.call("native_call",{"name":"effects.inspect","arguments":{}})["error"])
if __name__=="__main__":unittest.main()
