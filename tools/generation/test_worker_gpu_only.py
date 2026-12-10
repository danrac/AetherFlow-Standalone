import importlib.util
import tempfile
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("generation_worker", ROOT / "native/generation/worker.py")
WORKER = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(WORKER)


class GpuOnlyWorkerTests(unittest.TestCase):
    def test_image_generation_is_refused_before_output_or_model_access(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            models = root / "models-does-not-exist"
            output = root / "output"
            request = {"version": 1, "kind": "image_generate", "prompt": "test", "width": 128, "height": 128, "seed": 4}
            with self.assertRaisesRegex(ValueError, "only hdri_generate"):
                WORKER.run(models, output, request)
            self.assertFalse(output.exists())

    def test_unknown_kind_is_refused_before_model_access(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            request = {"version": 1, "kind": "other", "prompt": "test", "width": 128, "height": 128, "seed": 4}
            with self.assertRaisesRegex(ValueError, "only hdri_generate"):
                WORKER.run(root / "missing", root / "output", request)


if __name__ == "__main__":
    unittest.main()
