from __future__ import annotations

import ast
import builtins
import hashlib
import importlib.util
import json
import multiprocessing
import multiprocessing.process
import multiprocessing.spawn
import os
import runpy
from pathlib import Path
import sys
import subprocess
import tempfile
import types
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]
SOURCE = ROOT / "native/generation"
sys.path.insert(0, str(SOURCE))

BUILDER_SPEC = importlib.util.spec_from_file_location(
    "candidate_image_builder_v4", ROOT / "tools/generation/build_image_runtime.py")
BUILDER = importlib.util.module_from_spec(BUILDER_SPEC)
BUILDER_SPEC.loader.exec_module(BUILDER)

import generation_dispatcher
import image_worker


class FrozenPackageImportGateTests(unittest.TestCase):
    def test_transformers_models_hook_uses_physical_source_collection(self):
        hook = ROOT / "tools/generation/pyinstaller_hooks/hook-transformers.models.py"
        tree = ast.parse(hook.read_text(encoding="utf-8"))
        values = {node.targets[0].id: ast.literal_eval(node.value)
                  for node in tree.body if isinstance(node, ast.Assign)
                  and len(node.targets) == 1 and isinstance(node.targets[0], ast.Name)}
        self.assertEqual(values.get("module_collection_mode"), "py")

    def test_dispatcher_disables_bytecode_before_worker_import(self):
        dispatcher = ROOT / "native/generation/generation_dispatcher.py"
        source = dispatcher.read_text(encoding="utf-8")
        policy = "sys.dont_write_bytecode = True"
        self.assertEqual(source.count(policy), 1)
        self.assertLess(source.index(policy), source.index("import image_worker"))
        tree = ast.parse(source)
        statements = tree.body
        assignment_index = next(index for index, node in enumerate(statements)
                                if isinstance(node, ast.Assign)
                                and any(isinstance(target, ast.Attribute)
                                        and isinstance(target.value, ast.Name)
                                        and target.value.id == "sys"
                                        and target.attr == "dont_write_bytecode"
                                        for target in node.targets))
        worker_import_index = next(index for index, node in enumerate(statements)
                                   if isinstance(node, ast.Import)
                                   and any(alias.name == "image_worker" for alias in node.names))
        self.assertLess(assignment_index, worker_import_index)

    def test_frozen_child_argv_is_diverted_before_worker_import(self):
        repo = Path(os.environ["AFS_ZIMAGE_TEST_REPO_ROOT"])
        hook = repo / ".tooling/generation/venv/lib/python3.12/site-packages/PyInstaller/hooks/rthooks/pyi_rth_multiprocessing.py"
        expected_hook_sha256 = "e9ad99a13215346287741f9a0007c6edd54de7a47db28339009574f83f53f988"
        hook_bytes = hook.read_bytes()
        self.assertEqual(hashlib.sha256(hook_bytes).hexdigest(), expected_hook_sha256)

        old_freeze_support = multiprocessing.freeze_support
        old_spawn_freeze_support = multiprocessing.spawn.freeze_support
        old_original_dir = multiprocessing.process.ORIGINAL_DIR
        old_dont_write_bytecode = sys.dont_write_bytecode
        old_argv = sys.argv[:]
        try:
            # Loading the pinned runtime hook patches multiprocessing with its
            # actual PyInstaller diversion. Its child command is synthetic;
            # exec is mocked so no child statement is executed by this test.
            runpy.run_path(str(hook))
            real_freeze_support = multiprocessing.freeze_support
            hook_globals = real_freeze_support.__globals__
            had_exec_global = "exec" in hook_globals
            original_exec = hook_globals.get("exec")
            hook_exec_mock = mock.Mock()
            hook_globals["exec"] = hook_exec_mock

            tracker_code = "from multiprocessing.resource_tracker import main;main(17)"
            interpreter_flags = subprocess._args_from_interpreter_flags()
            for argv, expected_exec, expected_spawn in (
                (["afs-generation", *interpreter_flags, "-c", tracker_code], tracker_code, None),
                (["afs-generation", "--multiprocessing-fork", "pipe_handle=17", "parent_pid=23"], None, {"pipe_handle": 17, "parent_pid": 23}),
            ):
                events = []
                real_import = builtins.__import__

                def recording_import(name, *args, **kwargs):
                    if name == "image_worker":
                        events.append("worker_import")
                    return real_import(name, *args, **kwargs)

                def observed_freeze_support():
                    events.append(("freeze_support", sys.dont_write_bytecode))
                    return real_freeze_support()

                sys.argv = argv
                with mock.patch.object(multiprocessing, "freeze_support", side_effect=observed_freeze_support), \
                     mock.patch("builtins.__import__", side_effect=recording_import), \
                     mock.patch("sys.exit", side_effect=SystemExit) as exit_mock, \
                     mock.patch.object(multiprocessing.spawn, "spawn_main") as spawn_main:
                    try:
                        runpy.run_path(str(SOURCE / "generation_dispatcher.py"), run_name="__main__")
                    except SystemExit:
                        pass
                    else:
                        self.fail(f"frozen dispatch did not exit; events={events!r}, argv={sys.argv!r}, exec={hook_exec_mock.call_args_list!r}, spawn={spawn_main.call_args_list!r}")
                    exit_mock.assert_called_once()
                    self.assertNotIn("worker_import", events)
                    self.assertTrue(events[0][1], "bytecode policy precedes frozen-child dispatch")
                    if expected_exec is not None:
                        hook_exec_mock.assert_called_once_with(expected_exec)
                        spawn_main.assert_not_called()
                    else:
                        hook_exec_mock.assert_not_called()
                        spawn_main.assert_called_once_with(**expected_spawn)
                hook_exec_mock.reset_mock()
        finally:
            if "hook_globals" in locals():
                if had_exec_global:
                    hook_globals["exec"] = original_exec
                else:
                    hook_globals.pop("exec", None)
            multiprocessing.freeze_support = old_freeze_support
            multiprocessing.spawn.freeze_support = old_spawn_freeze_support
            multiprocessing.process.ORIGINAL_DIR = old_original_dir
            sys.dont_write_bytecode = old_dont_write_bytecode
            sys.argv = old_argv

    def test_import_gate_requires_interpreter_bytecode_policy_before_model_access(self):
        with mock.patch.object(image_worker.sys, "dont_write_bytecode", False), \
             mock.patch.object(image_worker, "_model_root", side_effect=AssertionError("model root accessed")):
            with self.assertRaisesRegex(RuntimeError, "bytecode writes to be disabled"):
                image_worker.internal_image_import_gate(Path("/unused-models"))

    def test_builder_registers_hook_and_records_its_hash(self):
        with tempfile.TemporaryDirectory(dir="/private/tmp") as temporary:
            output = Path(temporary) / "runtime-output"
            def fake_pyinstaller(command, **kwargs):
                self.assertIn("--additional-hooks-dir", command)
                hook_index = command.index("--additional-hooks-dir") + 1
                hook_dir = Path(command[hook_index])
                self.assertEqual(hook_dir, ROOT / "tools/generation/pyinstaller_hooks")
                self.assertTrue((hook_dir / "hook-transformers.models.py").is_file())
                dist_index = command.index("--distpath") + 1
                runtime = Path(command[dist_index]) / "afs-generation"
                runtime.mkdir()
                executable = runtime / "afs-generation"
                executable.write_bytes(b"mock frozen worker")
                executable.chmod(0o755)
            with mock.patch.object(BUILDER.subprocess, "run", side_effect=fake_pyinstaller), \
                 mock.patch.object(BUILDER, "_distribution_inventory", return_value={}), \
                 mock.patch.object(BUILDER, "write_notices", return_value={}):
                BUILDER.main(["--output", str(output)])
            manifest = json.loads((output / "package.json").read_text())
            hook_key = "tools/generation/pyinstaller_hooks/hook-transformers.models.py"
            hook_bytes = (ROOT / "tools/generation/pyinstaller_hooks/hook-transformers.models.py").read_bytes()
            self.assertEqual(manifest["build_sources"][hook_key], hashlib.sha256(hook_bytes).hexdigest())
            self.assertNotIn(hook_key, manifest["adapter_sources"])
            self.assertFalse(manifest["operations"]["image_generate"]["accepted"])

    def test_internal_import_gate_is_a_fixed_cli_route(self):
        with mock.patch.object(image_worker, "internal_image_import_gate", return_value=0) as gate:
            self.assertEqual(generation_dispatcher.main(["--internal-image-import-gate", "/models"]), 0)
            gate.assert_called_once_with(Path("/models"))
            gate.reset_mock()
            self.assertEqual(generation_dispatcher.main(["--internal-image-import-gate"]), 2)
            self.assertEqual(generation_dispatcher.main(["--internal-image-import-gate", "/models", "extra"]), 2)
            gate.assert_not_called()

    def test_unavailable_mps_refuses_before_reading_model_root(self):
        fake_torch = types.SimpleNamespace(
            backends=types.SimpleNamespace(mps=types.SimpleNamespace(is_built=lambda: True,
                                                                     is_available=lambda: False)))
        with mock.patch.object(image_worker.sys, "dont_write_bytecode", True), \
             mock.patch.dict(os.environ, {"PYTORCH_ENABLE_MPS_FALLBACK": "0"}), \
             mock.patch.dict(sys.modules, {"torch": fake_torch}), \
             mock.patch.object(image_worker, "_model_root", side_effect=AssertionError("model root accessed")):
            with self.assertRaisesRegex(RuntimeError, "requires an available MPS"):
                image_worker.internal_image_import_gate(Path("/unused-models"))


if __name__ == "__main__":
    unittest.main()
