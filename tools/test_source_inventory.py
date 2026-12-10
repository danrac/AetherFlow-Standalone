import unittest,tempfile
from pathlib import Path
from source_inventory import source_paths
class InventoryTests(unittest.TestCase):
    def test_only_existing_exclusions_are_pruned(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp)
            for name in ['README.md','src/main.rs','docs/out/retained.txt','.git/config','.tooling/python/lib.py','target/debug/app','out/build.log','src/__pycache__/cache.pyc']:
                path=root/name;path.parent.mkdir(parents=True,exist_ok=True);path.write_text('fixture')
            (root/'linked.rs').symlink_to(root/'src/main.rs')
            (root/'external-dir').symlink_to(root/'src',target_is_directory=True)
            expected=['README.md','docs/out/retained.txt','linked.rs','src/main.rs']
            self.assertEqual([str(p.relative_to(root)) for p in source_paths(root)],expected)
if __name__=='__main__':unittest.main()
