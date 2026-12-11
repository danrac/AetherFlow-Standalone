"""Release catalogs require both source and extracted-archive acceptance."""
import importlib.util
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import sys

DIRECTORY = Path(__file__).resolve().parent
sys.path.insert(0, str(DIRECTORY))
spec = importlib.util.spec_from_file_location("package_flux_distribution", DIRECTORY / "package_flux_distribution.py")
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)


class ReleaseAcceptance(unittest.TestCase):
    def fixture(self, root):
        package = root / "package"
        app = package / module.APP_NAME
        (app / "Contents/Resources").mkdir(parents=True)
        (app / "Contents/Resources/runtime.txt").write_bytes(b"runtime fixture")
        return package, app

    def test_default_policy_requires_ticket_and_assessment(self):
        with patch.object(module.subprocess, "run") as run:
            module.verify_app(Path("Runtime.app"), allow_ad_hoc=False)
            self.assertEqual(len(run.call_args_list), 3)
            self.assertIn("stapler", run.call_args_list[1].args[0])
            self.assertEqual(run.call_args_list[2].args[0][0], "/usr/sbin/spctl")
        with patch.object(module.subprocess, "run") as run:
            module.verify_app(Path("Runtime.app"), allow_ad_hoc=True)
            self.assertEqual(len(run.call_args_list), 1)
            self.assertEqual(run.call_args.args[0][0], "/usr/bin/codesign")

    def test_extracted_failure_prevents_catalog_and_preserves_archive(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            package, app = self.fixture(root)
            calls = []
            def verify(path, *, allow_ad_hoc):
                calls.append((path, allow_ad_hoc))
                if path.resolve() != app.resolve():
                    raise RuntimeError("extracted ticket invalid")
            with patch.object(module, "verify_app", side_effect=verify):
                with self.assertRaisesRegex(RuntimeError, "extracted ticket"):
                    module.finalize(package, root / "output")
            self.assertEqual(len(calls), 2)
            self.assertTrue(all(not allow for _, allow in calls))
            self.assertTrue((root / "output" / module.ARCHIVE_NAME).exists())
            self.assertFalse((root / "output/distribution.json").exists())

    def test_success_checks_extracted_app_before_catalog_and_refuses_overwrite(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            package, app = self.fixture(root)
            calls = []
            def verify(path, *, allow_ad_hoc):
                self.assertTrue((path / "Contents/Resources/runtime.txt").is_file())
                self.assertFalse((root / "output/distribution.json").exists())
                calls.append((path, allow_ad_hoc))
            with patch.object(module, "verify_app", side_effect=verify):
                manifest = module.finalize(package, root / "output", allow_ad_hoc=True)
            self.assertEqual(len(calls), 2)
            self.assertNotEqual(calls[0][0], calls[1][0])
            self.assertTrue(all(allow for _, allow in calls))
            self.assertGreater(manifest["asset"]["bytes"], 0)
            with patch.object(module, "verify_app") as verify:
                with self.assertRaisesRegex(RuntimeError, "Preserving"):
                    module.finalize(package, root / "output", allow_ad_hoc=True)
                verify.assert_not_called()


if __name__ == "__main__":
    unittest.main()
