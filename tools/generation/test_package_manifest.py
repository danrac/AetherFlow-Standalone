import importlib.util
import json
from types import SimpleNamespace
import tempfile
import unittest
from pathlib import Path


SCRIPT = Path(__file__).resolve().with_name("build_gpu_runtime.py")
SPEC = importlib.util.spec_from_file_location("generation_builder", SCRIPT)
BUILDER = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(BUILDER)


class PackageManifestTests(unittest.TestCase):
    def test_exact_validated_sources_accept_only_macos_hdri(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            worker = root / "worker.py"
            panorama = root / "panorama.py"
            executable = root / "afs-generation"
            worker.write_bytes((SCRIPT.parents[2] / "native/generation/worker.py").read_bytes())
            panorama.write_bytes((SCRIPT.parents[2] / "native/generation/panorama.py").read_bytes())
            executable.write_bytes(b"compiled runtime")
            manifest = BUILDER.package_manifest(worker, executable, "darwin")
            self.assertTrue(manifest["operations"]["hdri_generate"]["accepted"])
            self.assertEqual(manifest["operations"]["hdri_generate"]["backends"], ["mps"])
            self.assertFalse(manifest["operations"]["image_generate"]["accepted"])
            self.assertEqual(manifest["worker_sha256"], BUILDER.sha256(executable))
            self.assertEqual(manifest["adapter_source_sha256"], BUILDER.sha256(worker))
            self.assertNotEqual(manifest["worker_sha256"], manifest["adapter_source_sha256"])

    def test_modified_worker_is_not_admitted_even_on_macos(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            worker = root / "worker.py"
            panorama = root / "panorama.py"
            executable = root / "worker"
            worker.write_bytes(b"edited source")
            panorama.write_bytes((SCRIPT.parents[2] / "native/generation/panorama.py").read_bytes())
            executable.write_bytes(b"worker executable")
            manifest = BUILDER.package_manifest(worker, executable, "darwin")
            self.assertFalse(manifest["operations"]["hdri_generate"]["accepted"])
            self.assertEqual(manifest["operations"]["hdri_generate"]["backends"], [])
            self.assertFalse(manifest["operations"]["image_generate"]["accepted"])

    def test_non_macos_build_does_not_claim_accepted_backend(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            worker = root / "worker.py"
            (root / "panorama.py").write_bytes(b"adapter")
            executable = root / "worker"
            worker.write_bytes(b"worker source")
            executable.write_bytes(b"worker executable")
            manifest = BUILDER.package_manifest(worker, executable, "linux")
            self.assertFalse(manifest["operations"]["hdri_generate"]["accepted"])
            self.assertEqual(manifest["operations"]["hdri_generate"]["backends"], [])
            self.assertFalse(manifest["operations"]["image_generate"]["accepted"])

    def test_notices_are_written_only_under_selected_output(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root / "site-packages" / "sample" / "LICENSE.txt"
            source.parent.mkdir(parents=True)
            source.write_text("sample license\n", encoding="utf-8")
            output = root / "private-output"
            output.mkdir()
            distribution = SimpleNamespace(
                metadata={"Name": "sample-package"},
                version="1.2.3",
                files=[Path("sample/LICENSE.txt"), Path("sample/module.py")],
                locate_file=lambda entry: root / "site-packages" / entry,
            )
            inventory = BUILDER.write_notices(output, [distribution])
            notice = output / "notices/sample-package/sample/LICENSE.txt"
            self.assertEqual(notice.read_text(encoding="utf-8"), "sample license\n")
            self.assertEqual(inventory["sample-package"]["files"], ["notices/sample-package/sample/LICENSE.txt"])
            self.assertEqual(json.loads((output / "notice-inventory.json").read_text()), inventory)
            self.assertFalse((root / "out/generation-package/notices").exists())


if __name__ == "__main__":
    unittest.main()
