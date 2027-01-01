import os
import subprocess
import tempfile
import unittest
from pathlib import Path
from source_inventory import source_paths
class InventoryTests(unittest.TestCase):
    @unittest.skipUnless(os.name == 'nt', 'Windows NTFS junctions')
    def test_windows_junctions_are_not_traversed(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / 'checkout'
            (root / 'src').mkdir(parents=True)
            (root / 'src/main.rs').write_text('fixture')
            (Path(tmp) / 'outside').mkdir()
            (Path(tmp) / 'outside/private.txt').write_text('excluded')
            subprocess.run(['cmd.exe', '/d', '/c', 'mklink', '/J', r'checkout\src\linked', 'outside'],
                           cwd=tmp, check=True, capture_output=True)
            self.assertEqual(source_paths(root), [root / 'src/main.rs'])

    def test_only_existing_exclusions_are_pruned(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp)
            for name in ['README.md','src/main.rs','docs/out/retained.txt','.git/config','.tooling/python/lib.py','target/debug/app','out/build.log','src/__pycache__/cache.pyc']:
                path=root/name;path.parent.mkdir(parents=True,exist_ok=True);path.write_text('fixture')
            self.assertEqual([p.relative_to(root).as_posix() for p in source_paths(root)],
                             ['README.md','docs/out/retained.txt','src/main.rs'])

    def test_links_are_not_traversed(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp)
            (root/'src').mkdir()
            (root/'src/main.rs').write_text('fixture')
            try:
                (root/'linked.rs').symlink_to(root/'src/main.rs')
                (root/'external-dir').symlink_to(root/'src',target_is_directory=True)
            except OSError as exc:
                if getattr(exc, 'winerror', None) == 1314:
                    self.skipTest("Windows account lacks symlink creation privilege")
                raise
            expected=['linked.rs','src/main.rs']
            self.assertEqual([p.relative_to(root).as_posix() for p in source_paths(root)],expected)
if __name__=='__main__':unittest.main()
