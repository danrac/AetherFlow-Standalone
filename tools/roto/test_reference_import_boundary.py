"""Production startup must not import the source-only Numba matting oracle."""
from __future__ import annotations

import importlib.abc
import importlib.util
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
OPTIONAL = {"scipy", "pymatting", "numba", "llvmlite"}


class BlockReferenceImports(importlib.abc.MetaPathFinder):
    def find_spec(self, fullname, path=None, target=None):
        if fullname.split(".", 1)[0] in OPTIONAL:
            raise ModuleNotFoundError("Source-only oracle import blocked: " + fullname, name=fullname)


class ProductionBoundary(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.blocker = BlockReferenceImports()
        sys.meta_path.insert(0, cls.blocker)
        spec = importlib.util.spec_from_file_location("roto_import_boundary", ROOT / "native/roto/worker.py")
        cls.worker = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(cls.worker)

    @classmethod
    def tearDownClass(cls):
        sys.meta_path.remove(cls.blocker)

    def test_startup_has_no_optional_oracle_dependencies(self):
        self.assertFalse(OPTIONAL.intersection(sys.modules))

    def test_frozen_cpu_oracle_is_explicitly_refused_without_importing_jit(self):
        with patch.object(sys, "frozen", True, create=True):
            with self.assertRaisesRegex(ValueError, "CPU matting oracle is source-only"):
                self.worker.refine_cpu_reference(None, None, [], 1, ROOT, 2)
        self.assertFalse(OPTIONAL.intersection(sys.modules))

    def test_frozen_legacy_cpu_request_is_refused_before_loading_models(self):
        with patch.object(sys, "frozen", True, create=True):
            with self.assertRaisesRegex(ValueError, "requires MPS"):
                self.worker.analyze({"device": "cpu"})
            with self.assertRaisesRegex(ValueError, "requires MPS"):
                self.worker.analyze({"device": "cuda"})
        self.assertFalse(OPTIONAL.intersection(sys.modules))


if __name__ == "__main__":
    unittest.main()
