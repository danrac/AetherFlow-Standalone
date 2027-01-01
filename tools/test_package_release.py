"""Release gates: weights, bundle containment, identities, and byte provenance."""
import os
from pathlib import Path
import plistlib
import stat
import subprocess
import tempfile
import unittest
import zipfile

from package_release import app_inventory, inventory_digest, reject_model_path, validate_info


class ReleaseTests(unittest.TestCase):
    def make_symlink(self, link, destination, *, directory=False):
        try:
            link.symlink_to(destination, target_is_directory=directory)
        except OSError as error:
            if os.name == 'nt' and error.winerror == 1314:
                self.skipTest('Windows account lacks symlink creation privilege (WinError 1314)')
            raise

    def test_model_formats_are_refused_including_shards_and_compiled_packages(self):
        for path in ('model.safetensors', 'part-0001.GGUF', 'sam.pt', 'x.pth', 'x.ckpt',
                     'weights/model.bin', 'vae.bin', 'encoder.onnx', 'encoder.mlmodelc/weights/1',
                     'x.mlpackage/Data/weights', 'x.npz'):
            with self.subTest(path=path), self.assertRaises(ValueError):
                reject_model_path(path)
        reject_model_path('models/model-manifest.json')

    def test_model_hidden_in_worker_archive_is_refused(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            with zipfile.ZipFile(root / 'worker.zip', 'w') as archive:
                archive.writestr('worker/models/checkpoint.pt', b'weights')
            with self.assertRaises(ValueError):
                app_inventory(root)

    def test_external_and_broken_links_are_refused(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder) / 'app'
            root.mkdir()
            for destination in ('../missing', '..'):
                link = root / 'link'
                self.make_symlink(link, destination, directory=destination == '..')
                with self.assertRaisesRegex(ValueError, 'Broken or external app symlink'):
                    app_inventory(root)
                link.unlink()

    def test_inventory_preserves_internal_links(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / 'binary').write_bytes(b'first')
            self.make_symlink(root / 'link', 'binary')
            self.assertEqual(app_inventory(root)['link'], {'link': 'binary'})

    @unittest.skipUnless(os.name == 'nt', 'Windows NTFS junctions')
    def test_windows_junctions_preserve_containment_without_traversal(self):
        # Junctions exercise genuine directory redirects without Developer Mode.
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder) / 'app'
            inner = root / 'inner'
            inner.mkdir(parents=True)
            (inner / 'binary').write_bytes(b'data')
            link = root / 'link'
            subprocess.run(['cmd.exe', '/d', '/c', 'mklink', '/J', r'app\link', r'app\inner'],
                           cwd=folder, check=True, capture_output=True)
            inventory = app_inventory(root)
            self.assertEqual(inventory['link'], {'link': os.readlink(link)})
            self.assertEqual(set(inventory), {'inner/binary', 'link'})
            link.rmdir()
            outside = Path(folder) / 'outside'
            outside.mkdir()
            subprocess.run(['cmd.exe', '/d', '/c', 'mklink', '/J', r'app\link', 'outside'],
                           cwd=folder, check=True, capture_output=True)
            with self.assertRaisesRegex(ValueError, 'Broken or external app symlink'):
                app_inventory(root)
            outside.rmdir()
            with self.assertRaisesRegex(ValueError, 'Broken or external app symlink'):
                app_inventory(root)

    def test_inventory_preserves_modes_and_bytes(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            binary = root / 'binary'
            binary.write_bytes(b'first')
            first = app_inventory(root)
            binary.write_bytes(b'other')
            self.assertNotEqual(inventory_digest(first), inventory_digest(app_inventory(root)))
            before = inventory_digest(app_inventory(root))
            try:
                # Windows chmod only supports changing the read-only attribute.
                binary.chmod(stat.S_IREAD if os.name == 'nt' else 0o755)
                self.assertNotEqual(before, inventory_digest(app_inventory(root)))
            finally:
                if os.name == 'nt':
                    binary.chmod(stat.S_IWRITE)

    def test_local_test_identity_and_version_are_refused(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            contents = root / 'Contents'
            contents.mkdir()
            info = {'CFBundleShortVersionString': '1.02.33', 'CFBundleIdentifier': 'org.aetherflow.studio.localtest'}
            (contents / 'Info.plist').write_bytes(plistlib.dumps(info))
            with self.assertRaisesRegex(ValueError, 'stable identity'):
                validate_info(root, '1.02.33')
            with self.assertRaisesRegex(ValueError, 'APP_VERSION'):
                validate_info(root, '1.02.34')


if __name__ == '__main__':
    unittest.main()
