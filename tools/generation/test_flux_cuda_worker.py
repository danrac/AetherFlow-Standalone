"""Contract/refusal tests. No CPU/mock execution qualifies CUDA inference."""
import importlib.util
import json
from pathlib import Path
import tempfile
import types
import unittest
from unittest.mock import patch

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("flux_cuda_worker", HERE / "flux_cuda_worker.py")
worker = importlib.util.module_from_spec(spec)
spec.loader.exec_module(worker)


class Contract(unittest.TestCase):
    def request(self, **values):
        base = dict(version=1, kind="image_generate", prompt="independent fixture", seed=1, width=128, height=128)
        base.update(values)
        return json.dumps(base).encode()

    def test_bounds_duplicate_types_and_unknown_fields(self):
        self.assertEqual(worker.parse_request(self.request())["width"], 128)
        bad = [self.request(seed=True), self.request(seed=-1), self.request(width=256),
               self.request(width=True), self.request(prompt=""), self.request(prompt="x"*4097),
               self.request(extra="cpu"), b'{"version":1,"version":1}', b'x'*65537]
        for value in bad:
            with self.subTest(value=value[:80]), self.assertRaises((ValueError, TypeError)):
                worker.parse_request(value)

    def test_cuda_refuses_before_any_tensor_or_model_work(self):
        fake = types.SimpleNamespace(cuda=types.SimpleNamespace(is_available=lambda: False),
                                     version=types.SimpleNamespace(cuda="12.8"))
        with patch.object(worker.sys, "platform", "win32"), patch.object(worker.platform, "machine", return_value="AMD64"):
            with self.assertRaisesRegex(RuntimeError, "no CPU fallback"):
                worker.require_cuda(fake)

    def test_every_model_buffer_and_execution_device_must_be_cuda(self):
        class Module:
            def __init__(self, parameter="cuda:0", buffer="cuda:0"):
                self.parameter, self.buffer = parameter, buffer
            def parameters(self): return [types.SimpleNamespace(device=self.parameter)]
            def buffers(self): return [types.SimpleNamespace(device=self.buffer)]
        pipe = types.SimpleNamespace(transformer=Module(), text_encoder=Module(), vae=Module(), _execution_device="cuda:0")
        self.assertEqual(worker.require_cuda_modules(pipe), ["cuda:0"])
        pipe.vae = Module(buffer="cpu")
        with self.assertRaises(RuntimeError): worker.require_cuda_modules(pipe)
        pipe.vae = Module(); pipe._execution_device = "cpu"
        with self.assertRaises(RuntimeError): worker.require_cuda_modules(pipe)

    def test_cpu_image_refused_before_pixel_conversion(self):
        image = types.SimpleNamespace(device="cpu", ndim=4, shape=(1,3,128,128))
        with self.assertRaises(RuntimeError): worker.quantize_gpu(None, image)

    def test_weight_offload_does_not_authorize_low_memory_or_cpu_compute(self):
        gib=2**30
        self.assertEqual(worker.choose_placement(24*gib,18*gib,1*gib),"cuda-resident")
        self.assertEqual(worker.choose_placement(14*gib,18*gib,24*gib),"cuda-model-weight-offload")
        with self.assertRaises(RuntimeError): worker.choose_placement(8*gib,18*gib,64*gib)
        with self.assertRaises(RuntimeError): worker.choose_placement(14*gib,18*gib,8*gib)

    @unittest.skipUnless(
        all(importlib.util.find_spec(package) for package in ("accelerate", "diffusers", "torch")),
        "Pinned FLUX build environment required",
    )
    def test_audit_hooks_preserve_offloaded_execution_device(self):
        import torch
        from accelerate.hooks import CpuOffload, add_hook_to_module
        from diffusers.pipelines.pipeline_utils import DiffusionPipeline
        from diffusers.utils.torch_utils import get_module_execution_device

        class OffloadedPipeline:
            _execution_device = DiffusionPipeline._execution_device
            _exclude_from_cpu_offload = []
            device = torch.device("cpu")

            def __init__(self):
                self.text_encoder = torch.nn.Linear(1, 1)
                self.transformer = torch.nn.Linear(1, 1)
                self.vae = torch.nn.Linear(1, 1)
                self.components = {"text_encoder": self.text_encoder,
                                   "transformer": self.transformer, "vae": self.vae}

            def enable_model_cpu_offload(self, gpu_id, device):
                for module in self.components.values():
                    add_hook_to_module(module, CpuOffload(torch.device(device, gpu_id)))

        pipe = OffloadedPipeline()
        worker.install_compute_audit(pipe, torch, "cuda-model-weight-offload")
        self.assertEqual(pipe._execution_device, torch.device("cuda:0"))
        for module in pipe.components.values():
            self.assertEqual(get_module_execution_device(module), torch.device("cuda:0"))


    def test_paths_and_links_not_allowed_as_model_inventory(self):
        for name in ["../model", "/model", "C:/model", "a\\b", "model:stream", "a//b"]:
            with self.assertRaises(ValueError): worker.relative_path(name)
        with tempfile.TemporaryDirectory() as d:
            path = Path(d)/"regular"; path.write_bytes(b"known")
            link = Path(d)/"link"; link.symlink_to(path)
            with self.assertRaises(ValueError): worker.regular(link)

    def test_official_weights_have_pins_and_are_not_mac_quantization(self):
        rows = worker.catalog()
        self.assertEqual(len(rows),20)
        self.assertEqual(len({r["name"] for r in rows}),20)
        self.assertTrue(all("/"+worker.REVISION+"/" in r["url"] and len(r["sha256"])==64 for r in rows))
        self.assertFalse(any("mlx-community" in r["url"] for r in rows))
        self.assertEqual(sum(r["bytes"] for r in rows),15980151320)

    def test_system_python_cannot_be_inference_runtime(self):
        with self.assertRaisesRegex(RuntimeError,"private frozen"):
            worker.runtime_identity()

    def test_native_builder_refuses_cross_freeze_before_creating_output(self):
        spec = importlib.util.spec_from_file_location("build_flux_cuda_runtime", HERE / "build_flux_cuda_runtime.py")
        builder = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(builder)
        with tempfile.TemporaryDirectory() as d, patch.object(builder.sys, "platform", "darwin"):
            output = Path(d)/"must-not-exist"
            with self.assertRaisesRegex(ValueError,"Windows x64"):
                builder.build(Path(d)/"not-system-python",output)
            self.assertFalse(output.exists())


if __name__ == "__main__":
    unittest.main()
