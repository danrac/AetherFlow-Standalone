from __future__ import annotations

import importlib.util
import json
import os
from pathlib import Path
import sys
import tempfile
import types
import unittest
from unittest import mock


ROOT = Path(__file__).resolve().parents[2]
SOURCE = ROOT / "native/generation"
sys.path.insert(0, str(SOURCE))
SPEC = importlib.util.spec_from_file_location("candidate_image_worker", SOURCE / "image_worker.py")
WORKER = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(WORKER)
BUILDER_SPEC = importlib.util.spec_from_file_location(
    "candidate_image_builder", ROOT / "tools/generation/build_image_runtime.py"
)
BUILDER = importlib.util.module_from_spec(BUILDER_SPEC)
BUILDER_SPEC.loader.exec_module(BUILDER)
import zimage_guard
import generation_dispatcher
from staged_zimage import snapshot_verified_metadata
from verified_inventory import VerifiedModelInventory


def request(**updates):
    value = {"version": 1, "kind": "image_generate", "prompt": "a test image",
             "seed": 17, "width": 512, "height": 512}
    value.update(updates)
    return value


class ImageWorkerContractTests(unittest.TestCase):
    def test_only_the_two_weighted_completion_shapes_are_admitted(self):
        for width, height in ((128, 128), (512, 512)):
            with self.subTest(width=width, height=height):
                self.assertEqual(WORKER.validate_request(request(width=width, height=height))["width"], width)
        for width, height in ((1024, 1024), (128, 1024), (1024, 128), (512, 768), (256, 256)):
            with self.subTest(width=width, height=height):
                with self.assertRaisesRegex(ValueError, "validated"):
                    WORKER.validate_request(request(width=width, height=height))

    def test_bad_dimension_types_and_bounds_are_refused(self):
        for width, height in ((127, 128), (1040, 128), (129, 128), (True, 128), (512.0, 512)):
            with self.subTest(width=width, height=height):
                with self.assertRaises(ValueError):
                    WORKER.validate_request(request(width=width, height=height))

    def test_prompt_and_seed_limits_are_exact(self):
        self.assertEqual(WORKER.validate_request(request(prompt="x" * 4096))["seed"], 17)
        self.assertEqual(WORKER.validate_request(request(seed=2**32 - 1))["seed"], 2**32 - 1)
        for fields in ({"prompt": "x" * 4097}, {"prompt": ""}, {"seed": -1}, {"seed": 2**32}, {"seed": True}):
            with self.subTest(fields=fields):
                with self.assertRaises(ValueError):
                    WORKER.validate_request(request(**fields))

    def test_parse_request_rejects_duplicate_fields_oversize_and_non_object(self):
        good = json.dumps(request()).encode()
        self.assertEqual(WORKER.parse_request(good)["kind"], "image_generate")
        with self.assertRaisesRegex(ValueError, "duplicate"):
            WORKER.parse_request(b'{"version":1,"version":1}')
        with self.assertRaisesRegex(ValueError, "size limit"):
            WORKER.parse_request(b" " * (WORKER.MAX_REQUEST_BYTES + 1))
        with self.assertRaises((ValueError, json.JSONDecodeError)):
            WORKER.parse_request(b"[]")

    def test_invalid_request_and_unsupported_shape_are_rejected_before_model_or_output_access(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            output = root / "output"
            with mock.patch.object(WORKER, "_model_root", side_effect=AssertionError("model accessed")):
                for invalid in (request(kind="unsupported"), request(width=256, height=256)):
                    with self.subTest(invalid=invalid["kind"], width=invalid["width"]):
                        with self.assertRaises(ValueError):
                            WORKER.run(root / "missing", output, invalid)
            self.assertFalse(output.exists())

    def test_existing_output_is_refused_before_model_or_memory_probe(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            output = root / "output"
            output.mkdir()
            with mock.patch.object(WORKER, "_model_root", side_effect=AssertionError("model accessed")), \
                 mock.patch.object(WORKER, "memory_preflight", side_effect=AssertionError("memory probe")):
                with self.assertRaisesRegex(ValueError, "already exists"):
                    WORKER.run(root / "missing", output, request())

    def test_model_inventory_hash_and_model_root_symlinks_are_refused(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            model = root / "models" / "z-image-turbo"
            model.mkdir(parents=True)
            manifest = model / "files.json"
            manifest.write_text("{}", encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "unsupported Z-Image"):
                WORKER._model_root(root / "models")
            manifest.unlink()
            (root / "outside").mkdir()
            (root / "models" / "z-image-turbo").rmdir()
            (root / "models" / "z-image-turbo").symlink_to(root / "outside")
            with self.assertRaisesRegex(ValueError, "missing or unsafe"):
                WORKER._model_root(root / "models")

    def test_memory_header_preflight_refuses_symlinked_shard(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            for component in ("text_encoder", "transformer", "vae"):
                (root / component).mkdir()
            outside = root / "outside.safetensors"
            outside.write_bytes(b"not read")
            (root / "text_encoder" / "shard.safetensors").symlink_to(outside)
            with self.assertRaises(OSError):
                zimage_guard.model_loading_estimate(root)

    def test_memory_refusal_does_not_create_output_or_load_model(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            models = root / "models"
            model = models / "z-image-turbo"
            model.mkdir(parents=True)
            (model / "files.json").write_text("{}", encoding="utf-8")
            with mock.patch.object(WORKER, "MODEL_FILES_SHA256", WORKER.hashlib.sha256(b"{}").hexdigest()), \
                 mock.patch.object(WORKER, "memory_preflight", return_value={
                     "accepted": False, "refusals": ["test memory guard"],
                 }):
                output = root / "output"
                with self.assertRaisesRegex(RuntimeError, "test memory guard"):
                    WORKER.run(models, output, request())
                self.assertFalse(output.exists())

    def test_controller_plan_is_forwarded_with_exact_runtime_abi(self):
        plan = {
            "diagnostic_only": True, "product_admission_enabled": False,
            "stream_text_encoder": True, "cache_prefix_ceiling": 28,
            "release_unused_mps_cache_after_text": True,
            "prestart_mps_cap_bytes": 500, "activation_reserve_bytes": 4 << 30,
            "os_reserve_bytes": 3 << 30, "recommended_mps_bytes": 1_000,
            "minimum_memory_pressure_free_percent": 20,
            "selected_raw_estimate": {"mode": "checked"}, "load_estimate": {"total_bytes": 900},
            "text_projection": {"sentinel": 17},
        }
        with mock.patch.object(WORKER, "prepare_controller_plan", return_value=plan) as prepare:
            kwargs = WORKER.runtime_options_from_controller_plan(plan, lambda: False, lambda event: None)
        prepare.assert_not_called()
        self.assertEqual(kwargs, {
            "cancelled": kwargs["cancelled"], "event_sink": kwargs["event_sink"],
            "stream_text_encoder": True, "runtime_mps_limit_bytes": 500,
            "runtime_activation_reserve_bytes": 4 << 30, "runtime_os_reserve_bytes": 3 << 30,
            "runtime_text_projection": {"sentinel": 17}, "cache_prefix_ceiling": 28,
            "cache_text_estimate": {"mode": "checked"}, "cache_load_estimate": {"total_bytes": 900},
            "cache_prestart_mps_cap_bytes": 500, "cache_recommended_mps_bytes": 1_000,
            "cache_min_pressure_free_percent": 20,
            "release_unused_mps_cache_after_text": True,
        })

    def test_runtime_mapping_requires_true_exact_cache_release_decision(self):
        plan = {
            "diagnostic_only": True, "product_admission_enabled": False,
            "stream_text_encoder": False, "cache_prefix_ceiling": 28,
            "prestart_mps_cap_bytes": 500, "activation_reserve_bytes": 4 << 30,
            "os_reserve_bytes": 3 << 30, "recommended_mps_bytes": 1_000,
            "minimum_memory_pressure_free_percent": 20,
            "selected_raw_estimate": {"mode": "checked"},
            "load_estimate": {"total_bytes": 900},
            "allocator_high_watermark_ratio": .5,
            "release_unused_mps_cache_after_text": True,
        }
        kwargs = WORKER.runtime_options_from_controller_plan(
            plan, lambda: False, lambda event: None)
        self.assertIs(kwargs["release_unused_mps_cache_after_text"], True)
        for invalid in (None, 1, False):
            with self.subTest(invalid=invalid):
                malformed = dict(plan)
                if invalid is None:
                    malformed.pop("release_unused_mps_cache_after_text")
                else:
                    malformed["release_unused_mps_cache_after_text"] = invalid
                with self.assertRaisesRegex(ValueError, "allocator-cache release"):
                    WORKER.runtime_options_from_controller_plan(
                        malformed, lambda: False, lambda event: None)

    def test_admitted_adapter_calls_fresh_controller_and_cleans_post_return_failure(self):
        for stream_text in (False, True):
            with self.subTest(stream_text=stream_text), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                output = root / "output"
                (root / "models").mkdir()
                plan = {
                    "diagnostic_only": True, "product_admission_enabled": False,
                    "stream_text_encoder": stream_text, "cache_prefix_ceiling": 28,
                    "release_unused_mps_cache_after_text": True,
                    "prestart_mps_cap_bytes": 500, "activation_reserve_bytes": 4 << 30,
                    "os_reserve_bytes": 3 << 30, "recommended_mps_bytes": 1_000,
                    "minimum_memory_pressure_free_percent": 20,
                    "selected_raw_estimate": {"mode": "checked"}, "load_estimate": {"total_bytes": 900},
                    "text_projection": {"sentinel": 17} if stream_text else None,
                    "allocator_high_watermark_ratio": .5,
                }
                report = {"accepted": True, "mps": {"recommended": 1_000}}
                worker_module = sys.modules["staged_zimage"]
                WORKER._cancelled.clear()
                def stage(model, destination, prompt, seed, width, height, **kwargs):
                    destination.mkdir(mode=0o700)
                    (destination / "wrong.png").write_bytes(b"bad")
                    return {"path": str(destination / "wrong.png"), "shape": [height, width, 3], "device": "mps"}
                with mock.patch.object(WORKER, "_model_root", return_value=root / "model"), \
                     mock.patch.object(WORKER, "memory_preflight", return_value=report), \
                     mock.patch.object(WORKER, "system_snapshot", return_value={"available_bytes": 8 << 30, "memory_pressure_free_percent": 70}) as fresh, \
                     mock.patch.object(WORKER, "prepare_controller_plan", return_value=plan) as prepare, \
                     mock.patch.object(WORKER, "mps_allocator_environment", return_value={}), \
                     mock.patch.object(worker_module, "run_staged_image", side_effect=stage) as run_staged, \
                     mock.patch.dict(os.environ, {}, clear=False):
                    with self.assertRaisesRegex(RuntimeError, "did not match"):
                        WORKER.run(root / "models", output, request(width=128, height=128))
                fresh.assert_called_once()
                prepare.assert_called_once_with(
                    requested_mode="auto", cache_prefix_ceiling=28, preflight=report,
                    fresh_system={"available_bytes": 8 << 30, "memory_pressure_free_percent": 70},
                    os_reserve_bytes=WORKER.OS_RESERVE_BYTES,
                    min_pressure_free_percent=WORKER.MIN_MEMORY_PRESSURE_FREE_PERCENT,
                    max_mps_fraction=WORKER.MAX_MPS_FRACTION,
                    release_unused_mps_cache_after_text=True,
                )
                run_staged.assert_called_once()
                self.assertEqual(run_staged.call_args.kwargs["runtime_mps_limit_bytes"], 500)
                self.assertEqual(run_staged.call_args.kwargs["stream_text_encoder"], stream_text)
                self.assertEqual(run_staged.call_args.kwargs["cache_prefix_ceiling"], 28)
                self.assertIs(run_staged.call_args.kwargs[
                    "release_unused_mps_cache_after_text"], True)
                self.assertFalse(output.exists())

    def test_cancellation_after_staged_return_removes_owned_output(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            output = root / "output"
            (root / "models").mkdir()
            plan = {
                "diagnostic_only": True, "product_admission_enabled": False,
                "stream_text_encoder": False, "cache_prefix_ceiling": 28,
                "release_unused_mps_cache_after_text": True,
                "prestart_mps_cap_bytes": 500, "activation_reserve_bytes": 4 << 30,
                "os_reserve_bytes": 3 << 30, "recommended_mps_bytes": 1_000,
                "minimum_memory_pressure_free_percent": 20,
                "selected_raw_estimate": {"mode": "checked"}, "load_estimate": {"total_bytes": 900},
                "allocator_high_watermark_ratio": .5,
            }
            report = {"accepted": True, "mps": {"recommended": 1_000}}
            worker_module = sys.modules["staged_zimage"]
            WORKER._cancelled.clear()

            def cancelled_stage(model, destination, prompt, seed, width, height, **kwargs):
                destination.mkdir(mode=0o700)
                result = destination / "result.png"
                result.write_bytes(b"candidate output")
                WORKER._cancelled.set()
                return {"path": str(result), "shape": [height, width, 3], "device": "mps"}

            with mock.patch.object(WORKER, "_model_root", return_value=root / "model"), \
                 mock.patch.object(WORKER, "memory_preflight", return_value=report), \
                 mock.patch.object(WORKER, "system_snapshot", return_value={"available_bytes": 8 << 30, "memory_pressure_free_percent": 70}), \
                 mock.patch.object(WORKER, "prepare_controller_plan", return_value=plan), \
                 mock.patch.object(WORKER, "mps_allocator_environment", return_value={}), \
                 mock.patch.object(worker_module, "run_staged_image", side_effect=cancelled_stage), \
                 mock.patch.dict(os.environ, {}, clear=False):
                with self.assertRaisesRegex(InterruptedError, "cancelled after"):
                    WORKER.run(root / "models", output, request(width=128, height=128))
            self.assertFalse(output.exists())
            WORKER._cancelled.clear()

    def test_activation_reserve_scales_with_image_shape(self):
        base = {"approx_attention_score_bytes_per_layer": 1,
                "transformer_hidden_bytes_per_layer_output": 1,
                "latent_f32_bytes": 1}
        larger = {"approx_attention_score_bytes_per_layer": 1 << 30,
                  "transformer_hidden_bytes_per_layer_output": 1 << 30,
                  "latent_f32_bytes": 1 << 30}
        self.assertEqual(WORKER.activation_reserve_bytes(base), WORKER.ACTIVATION_RESERVE_BASE_BYTES)
        self.assertGreater(WORKER.activation_reserve_bytes(larger), WORKER.ACTIVATION_RESERVE_BASE_BYTES)

    def test_candidate_image_operation_stays_unaccepted(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            dispatcher = root / "generation_dispatcher.py"
            hdri_worker = root / "hdri_worker.py"
            panorama = root / "panorama.py"
            executable = root / "afs-generation"
            dispatcher.write_text("pass\n", encoding="utf-8")
            hdri_worker.write_text("changed HDRI worker\n", encoding="utf-8")
            panorama.write_text("changed panorama\n", encoding="utf-8")
            executable.write_bytes(b"candidate binary")
            manifest = BUILDER.package_manifest(
                dispatcher, hdri_worker, panorama, executable, platform_name="darwin",
                adapter_sources={"generation_dispatcher.py": BUILDER.sha256(dispatcher)}
            )
            self.assertFalse(manifest["operations"]["image_generate"]["accepted"])
            self.assertTrue(manifest["operations"]["image_generate"]["gpu_required"])
            self.assertEqual(manifest["operations"]["image_generate"]["backends"], ["mps"])
            self.assertEqual(manifest["operations"]["image_generate"]["validated_shapes"], [
                {"width": 128, "height": 128}, {"width": 512, "height": 512}
            ])
            self.assertFalse(manifest["operations"]["hdri_generate"]["accepted"])
            self.assertEqual(manifest["worker_sha256"], BUILDER.sha256(executable))

    def test_source_compatible_runtime_preserves_hdrI_manifest_capability(self):
        repo = Path(os.environ.get("AFS_ZIMAGE_TEST_REPO_ROOT", str(ROOT))).resolve(strict=True)
        worker_source = repo / "native/generation/worker.py"
        panorama_source = repo / "native/generation/panorama.py"
        self.assertTrue(worker_source.is_file(),
                        "set AFS_ZIMAGE_TEST_REPO_ROOT to the verified source repository")
        self.assertTrue(panorama_source.is_file(),
                        "set AFS_ZIMAGE_TEST_REPO_ROOT to the verified source repository")
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            dispatcher = root / "generation_dispatcher.py"
            hdri = root / "hdri_worker.py"
            panorama = root / "panorama.py"
            executable = root / "afs-generation"
            dispatcher.write_text("dispatcher\n", encoding="utf-8")
            hdri.write_bytes(worker_source.read_bytes())
            panorama.write_bytes(panorama_source.read_bytes())
            executable.write_bytes(b"candidate binary")
            manifest = BUILDER.package_manifest(
                dispatcher, hdri, panorama, executable, platform_name="darwin", adapter_sources={}
            )
            self.assertTrue(manifest["operations"]["hdri_generate"]["accepted"])
            self.assertEqual(manifest["operations"]["hdri_generate"]["backends"], ["mps"])
            self.assertFalse(manifest["operations"]["image_generate"]["accepted"])

    def test_dispatch_keeps_hdri_implementation_and_emits_image_result(self):
        models, output = Path("models"), Path("output")
        hdri_request = {"version": 1, "kind": "hdri_generate"}
        hdri_module = types.ModuleType("hdri_worker")
        hdri_run = mock.Mock()
        hdri_module.run = hdri_run
        with mock.patch.dict(sys.modules, {"hdri_worker": hdri_module}), \
             mock.patch.object(generation_dispatcher.image_worker, "install_cancel_handlers") as install_handlers:
            result = generation_dispatcher.dispatch(models, output, hdri_request)
            self.assertEqual(result, {"already_emitted": True})
            hdri_run.assert_called_once_with(models, output, hdri_request)
            install_handlers.assert_not_called()
        image_request = request()
        with mock.patch.object(generation_dispatcher.image_worker, "run", return_value={"file": "result.png"}) as image_run, \
             mock.patch.object(generation_dispatcher.image_worker, "install_cancel_handlers") as install_handlers:
            result = generation_dispatcher.dispatch(models, output, image_request, json.dumps(image_request).encode())
            self.assertEqual(result, {"result": {"file": "result.png"}})
            image_run.assert_called_once()
            install_handlers.assert_called_once_with()

    def test_frozen_memory_probe_uses_only_fixed_self_subcommand(self):
        completed = mock.Mock(returncode=0, stdout='{"available":true,"built":true,"current":0,"driver":0,"recommended":99}')
        with mock.patch.object(WORKER.sys, "frozen", True, create=True), \
             mock.patch.object(WORKER.sys, "executable", "/private/runtime/afs-generation"), \
             mock.patch.dict(WORKER.os.environ, {
                 "_PYI_PARENT_PROCESS_LEVEL": "1",
                 "_PYI_APPLICATION_HOME_DIR": "/private/runtime/_internal",
             }), \
             mock.patch.object(WORKER.subprocess, "run", return_value=completed) as run:
            result = WORKER.query_worker_mps()
        self.assertEqual(result["recommended"], 99)
        self.assertEqual(run.call_args.args[0], ["/private/runtime/afs-generation", "--internal-mps-probe"])
        self.assertEqual(run.call_args.kwargs["timeout"], 30)
        self.assertEqual(run.call_args.kwargs["env"]["PYTORCH_ENABLE_MPS_FALLBACK"], "0")
        self.assertEqual(run.call_args.kwargs["env"]["_PYI_PARENT_PROCESS_LEVEL"], "1")
        self.assertEqual(run.call_args.kwargs["env"]["_PYI_APPLICATION_HOME_DIR"], "/private/runtime/_internal")

    def test_frozen_memory_probe_rejects_invalid_json_or_schema(self):
        for stdout in ("noise", '{"available":true,"built":true,"recommended":"large"}'):
            completed = mock.Mock(returncode=0, stdout=stdout)
            with mock.patch.object(WORKER.sys, "frozen", True, create=True), \
                 mock.patch.object(WORKER.sys, "executable", "/private/runtime/afs-generation"), \
                 mock.patch.object(WORKER.subprocess, "run", return_value=completed):
                with self.assertRaises(RuntimeError):
                    WORKER.query_worker_mps()

    def test_metadata_snapshot_uses_verified_bytes_and_cleans_owned_scratch(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary) / "model"
            root.mkdir()
            (root / "config.json").write_bytes(b'{"hidden_size": 16}')
            import hashlib
            (root / "files.json").write_text(json.dumps({
                "config.json": hashlib.sha256((root / "config.json").read_bytes()).hexdigest()
            }), encoding="utf-8")
            with VerifiedModelInventory(root) as inventory:
                scratch, scratch_root, opened = snapshot_verified_metadata(inventory, ["config.json"])
                try:
                    self.assertEqual((scratch_root / "config.json").read_bytes(), b'{"hidden_size": 16}')
                    self.assertEqual(len(opened), 1)
                    self.assertEqual((scratch_root / "config.json").stat().st_mode & 0o777, 0o400)
                finally:
                    for verified in opened:
                        verified.close()
                    scratch.cleanup()
                self.assertFalse(scratch_root.exists())

    def test_metadata_snapshot_cancellation_removes_private_scratch(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / "config.json").write_text("{}", encoding="utf-8")
            import hashlib
            (root / "files.json").write_text(json.dumps({
                "config.json": hashlib.sha256((root / "config.json").read_bytes()).hexdigest()
            }), encoding="utf-8")
            scratch_root = root / "scratch"
            scratch_root.mkdir()
            with mock.patch("staged_zimage.tempfile.tempdir", str(scratch_root)):
                with VerifiedModelInventory(root) as inventory:
                    with self.assertRaises(InterruptedError):
                        snapshot_verified_metadata(inventory, ["config.json"], cancelled=lambda: True)
            self.assertEqual(list(scratch_root.iterdir()), [])

    def test_builder_refuses_existing_or_symlink_output(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            existing = root / "existing"
            existing.mkdir()
            with self.assertRaises(SystemExit):
                BUILDER._fresh_output(existing)
            target = root / "target"
            target.mkdir()
            link = root / "link"
            link.symlink_to(target, target_is_directory=True)
            with self.assertRaises(SystemExit):
                BUILDER._fresh_output(link / "new")


if __name__ == "__main__":
    unittest.main()
