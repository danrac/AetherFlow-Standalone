"""Regression tests for the curated GPU migration acceptance runner."""

import contextlib
import hashlib
import io
import json
import os
from pathlib import Path
import re
import subprocess
import shutil
import tempfile
import unittest
from unittest import mock

import validate_gpu_migration as runner


class MigrationRunnerTests(unittest.TestCase):
    def test_source_inventory_matches_legacy_and_prunes_excluded_trees(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / "src" / "nested").mkdir(parents=True)
            (root / "src" / "nested" / "unit.rs").write_bytes(b"source")
            external = root.parent / (root.name + "-external")
            external.mkdir()
            (external / "linked.txt").write_bytes(b"follow file symlink")
            try:
                (root / "src" / "linked.txt").symlink_to(external / "linked.txt")
                (root / "dir-link").symlink_to(external, target_is_directory=True)
            except (OSError, NotImplementedError):
                (external / "linked.txt").unlink()
                external.rmdir()
                external = None

            for excluded in runner.EXCLUDED:
                excluded_dir = root / "src" / excluded
                excluded_dir.mkdir(parents=True)
                (excluded_dir / "generated.bin").write_bytes(b"excluded")
            (root / "src" / "plain").mkdir()
            (root / "src" / "plain" / "out").write_bytes(b"excluded file component")

            def legacy_inventory():
                files = {}
                for path in sorted(root.rglob("*")):
                    if not path.is_file() or runner.EXCLUDED.intersection(path.relative_to(root).parts):
                        continue
                    try:
                        files[str(path.relative_to(root))] = hashlib.sha256(path.read_bytes()).hexdigest()
                    except OSError:
                        continue
                return files

            expected = legacy_inventory()
            original_walk = os.walk
            visited = []

            def recording_walk(*args, **kwargs):
                for directory, child_directories, filenames in original_walk(*args, **kwargs):
                    visited.append(Path(directory).relative_to(root).parts)
                    yield directory, child_directories, filenames

            with mock.patch.object(runner, "ROOT", root), mock.patch.object(
                runner.os, "walk", side_effect=recording_walk
            ):
                actual = runner.source_inventory()
            self.assertEqual(actual, dict(sorted(expected.items())))
            self.assertTrue(any(parts == ("src", "nested") for parts in visited))
            self.assertFalse(
                any(runner.EXCLUDED.intersection(parts) for parts in visited),
                f"walk descended into an excluded directory: {visited}",
            )
            self.assertFalse(any(parts == ("dir-link",) for parts in visited))
            if external is not None:
                shutil.rmtree(external)

    @staticmethod
    def fake_copy(src, dst):
        dst = Path(dst)
        dst.parent.mkdir(parents=True, exist_ok=True)
        payload = b"native helper" if dst.name == "afs-movie" else b"selected executable"
        dst.write_bytes(payload)
        dst.chmod(0o700)

    @staticmethod
    def helper_identity():
        return {"path": "/fake/afs-movie", "sha256": hashlib.sha256(b"native helper").hexdigest(), "source_sha256": {}}

    def test_configure_rust_toolchain_environment_pins_rustc_and_target(self):
        with tempfile.TemporaryDirectory() as temporary, mock.patch.object(
            runner, "ROOT", Path(temporary)
        ), mock.patch.dict(os.environ, {}, clear=True):
            toolchain = Path(temporary) / ".tooling/rustup/toolchains/1.95.0-aarch64-apple-darwin/bin"
            toolchain.mkdir(parents=True)
            (toolchain / "rustc").write_text("test compiler")
            runner.configure_rust_toolchain_environment()
            self.assertEqual(os.environ["RUSTC"], str(toolchain / "rustc"))
            self.assertEqual(os.environ["CARGO_HOME"], str(Path(temporary) / ".tooling/cargo"))
            self.assertEqual(os.environ["RUSTUP_HOME"], str(Path(temporary) / ".tooling/rustup"))
            self.assertEqual(os.environ["CARGO_TARGET_DIR"], str(Path(temporary) / "target"))
            self.assertEqual(os.environ["CARGO_INCREMENTAL"], "0")
            self.assertTrue(os.environ["PATH"].startswith(str(toolchain) + os.pathsep))

    def test_inventory_covers_pdf_scene_matte_and_cancellation_routes(self):
        gates = {entry[0]: entry for entry in runner.GATES}
        self.assertIn("media::flat_pdf_gpu_tests::native_pdf_", gates["pdf-production"])
        self.assertIn("render::", gates["resident-render-native"])
        self.assertIn("scene3d::tests::native_", gates["resident-scene-native"])
        self.assertIn("node_graph::reduced_gpu_target_tests::native_scene_object_input_", gates["resident-node-graph-scene-source"])
        self.assertEqual(gates["render-cancellation-inheritance"][2], "inherits_cancellation")
        self.assertEqual(gates["render-cancellation-inheritance"][3], False)
        self.assertEqual(gates["render-cancellation-parity"][3], False)
        self.assertIn("native_pair64_", gates["camera-pair64-division"][2])
        self.assertIn("native_vlfeat_residual_division_", gates["camera-residual-division"][2])

    def test_ordinary_gate_discovery_excludes_ignored_tests(self):
        listed = """ordinary::inherits_cancellation_a: test
ordinary::native_gpu_case: test
ordinary::inherits_cancellation_b: test
3 tests, 0 benchmarks
"""
        ignored = """ordinary::native_gpu_case: test
1 test, 0 benchmarks
"""
        all_names = runner.listed_test_names(listed)
        ignored_names = runner.listed_test_names(ignored)
        self.assertEqual(
            [name for name in all_names if name not in set(ignored_names)],
            ["ordinary::inherits_cancellation_a", "ordinary::inherits_cancellation_b"],
        )

    def test_binary_identity_uses_cargo_manifest_target_and_test_profile(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            manifest = root / "Cargo.toml"
            manifest.write_text("[package]\nname='snapshot'\nversion='0.1.0'\n")
            older = root / "selected-test"
            newer = root / "unrelated-newer-test"
            older.write_bytes(b"selected executable")
            newer.write_bytes(b"mtime decoy")
            older.chmod(0o700)
            newer.chmod(0o700)
            os.utime(older, ns=(1_000_000_000, 1_000_000_000))
            os.utime(newer, ns=(2_000_000_000, 2_000_000_000))

            def event(name, executable, *, manifest_path=manifest, test=True):
                return json.dumps({
                    "reason": "compiler-artifact",
                    "manifest_path": str(manifest_path.resolve()),
                    "target": {"name": name, "kind": ["lib"]},
                    "profile": {"test": test},
                    "executable": str(executable.resolve()),
                })

            output = "\n".join([
                event("aetherflow_headless", newer, manifest_path=root / "Other.toml"),
                event("aetherflow_headless", newer, test=False),
                event("other_target", newer),
                event("aetherflow_headless", older),
            ])
            with mock.patch.object(runner, "ROOT", root):
                identity = runner.test_binary_identity("lib", output, manifest)
            self.assertEqual(identity["path"], str(older.resolve()))
            self.assertEqual(identity["sha256"], hashlib.sha256(b"selected executable").hexdigest())

    def test_binary_identity_rejects_ambiguous_matching_artifacts(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            manifest = root / "Cargo.toml"
            manifest.write_text("[package]\nname='snapshot'\nversion='0.1.0'\n")
            executables = [root / "first", root / "second"]
            for executable in executables:
                executable.write_bytes(executable.name.encode())
                executable.chmod(0o700)
            output = "\n".join(json.dumps({
                "reason": "compiler-artifact",
                "manifest_path": str(manifest.resolve()),
                "target": {"name": "aetherflow_headless", "kind": ["lib"]},
                "profile": {"test": True},
                "executable": str(executable.resolve()),
            }) for executable in executables)
            with mock.patch.object(runner, "ROOT", root):
                self.assertIsNone(runner.test_binary_identity("lib", output, manifest))

    def test_gate_rejects_zero_test_selection(self):
        report = {"gates": {}}
        completed = subprocess.CompletedProcess(
            ["cargo"], 0, "0 tests, 0 benchmarks\n", ""
        )
        with tempfile.TemporaryDirectory() as temporary, mock.patch.object(
            runner, "OUT", Path(temporary)
        ), mock.patch.object(runner, "run_process", return_value=completed):
            with self.assertRaisesRegex(RuntimeError, "selected zero"):
                runner.run_gate("empty", "lib", "missing::filter", report)

    def test_gate_requires_the_selected_test_names_to_execute(self):
        selected = "module::first_native_test"
        listing = subprocess.CompletedProcess(["cargo"], 0, f"{selected}: test\n", "")
        execution = subprocess.CompletedProcess(
            ["cargo"],
            0,
            "test unrelated::test ... ok\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n",
            "",
        )
        report = {"gates": {}}
        with tempfile.TemporaryDirectory() as temporary, mock.patch.object(
            runner, "OUT", Path(temporary)
        ), mock.patch.object(
            runner, "run_process", side_effect=[listing, execution]
        ), mock.patch.object(
            runner, "test_binary_identity", return_value={"path": "/fake/test-bin", "sha256": hashlib.sha256(b"selected executable").hexdigest()}
        ), mock.patch.object(runner, "shutil") as shutil_mock, mock.patch.object(
            runner, "NATIVE_HELPER", self.helper_identity()
        ):
            shutil_mock.copy2.side_effect = self.fake_copy
            with self.assertRaisesRegex(RuntimeError, "completed names match=False"):
                runner.run_gate("mismatch", "lib", "module::", report)

    def test_gate_records_exact_discovery_execution_and_binary_identity(self):
        selected = ["module::first_native_test", "module::second_native_test"]
        listing = subprocess.CompletedProcess(
            ["cargo"], 0, "".join(f"{name}: test\n" for name in selected), ""
        )
        execution = subprocess.CompletedProcess(
            ["cargo"],
            0,
            "".join(f"test {name} ... ok\n" for name in selected)
            + "test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n",
            "",
        )
        report = {"gates": {}}
        binary = {"path": "/fake/test-bin", "sha256": hashlib.sha256(b"selected executable").hexdigest()}
        with tempfile.TemporaryDirectory() as temporary, mock.patch.object(
            runner, "OUT", Path(temporary)
        ), mock.patch.object(
            runner, "run_process", side_effect=[listing, execution]
        ), mock.patch.object(runner, "test_binary_identity", return_value=binary), mock.patch.object(
            runner, "shutil"
        ) as shutil_mock, mock.patch.object(runner, "NATIVE_HELPER", self.helper_identity()):
            shutil_mock.copy2.side_effect = self.fake_copy
            runner.run_gate("valid", "lib", "module::", report, release=True)
        gate = report["gates"]["valid"]
        self.assertEqual(gate["selected_tests"], selected)
        self.assertEqual(gate["completed_test_names"], selected)
        self.assertEqual(gate["selected_count"], 2)
        self.assertEqual(gate["executed_count"], 2)
        self.assertEqual(gate["binary_identity"], binary)
        self.assertIn("--release", gate["discovery_argv"])
        self.assertLess(gate["discovery_argv"].index("--release"), gate["discovery_argv"].index("--lib"))
        self.assertIn("--ignored", gate["execution_argv"])
        self.assertTrue(gate["execution_argv"][0].endswith("aetherflow_headless-test"))
        self.assertEqual(gate["native_helper"]["sha256"], self.helper_identity()["sha256"])

    def test_completion_parser_handles_show_output_blocks(self):
        output = (
            "test module::first ... ok\n"
            "\n---- module::first stdout ----\nextra diagnostic\n"
            "test module::second ... FAILED\n"
            "\n---- module::second stdout ----\nmore diagnostic\n"
            "test result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out\n"
        )
        completed = re.findall(r"^test (.+) \.\.\. (?:ok|FAILED)$", output, re.MULTILINE)
        self.assertEqual(completed, ["module::first", "module::second"])

    def test_nonignored_gate_executes_unit_tests_without_ignored_flag(self):
        selected = "render::cancellation_tests::graph_source_recursion_inherits_cancellation"
        listing = subprocess.CompletedProcess(["cargo"], 0, f"{selected}: test\n", "")
        ignored_listing = subprocess.CompletedProcess(["cargo"], 0, "", "")
        execution = subprocess.CompletedProcess(
            ["cargo"],
            0,
            f"test {selected} ... ok\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n",
            "",
        )
        report = {"gates": {}}
        binary = {"path": "/fake/test-bin", "sha256": hashlib.sha256(b"selected executable").hexdigest()}
        with tempfile.TemporaryDirectory() as temporary, mock.patch.object(
            runner, "OUT", Path(temporary)
        ), mock.patch.object(
            runner, "run_process", side_effect=[listing, ignored_listing, execution]
        ), mock.patch.object(runner, "test_binary_identity", return_value=binary), mock.patch.object(
            runner, "shutil"
        ) as shutil_mock, mock.patch.object(runner, "NATIVE_HELPER", self.helper_identity()):
            shutil_mock.copy2.side_effect = self.fake_copy
            runner.run_gate(
                "ordinary-cancel", "lib", "inherits_cancellation", report, ignored_only=False
            )
        gate = report["gates"]["ordinary-cancel"]
        self.assertFalse(gate["ignored_only"])
        self.assertNotIn("--ignored", gate["discovery_argv"])
        self.assertNotIn("--ignored", gate["execution_argv"])
        self.assertEqual(gate["executed_count"], 1)

    def test_main_fails_when_source_snapshot_changes(self):
        inventories = [{"source.rs": "before"}, {"source.rs": "after"}]
        with tempfile.TemporaryDirectory() as temporary, mock.patch.object(
            runner, "OUT", Path(temporary)
        ), mock.patch.object(runner, "GATES", []), mock.patch.object(
            runner, "source_inventory", side_effect=inventories
        ), mock.patch.object(runner, "machine_metadata", return_value={"gpu": "test"}), mock.patch.object(
            runner, "build_native_helper", return_value=self.helper_identity()
        ):
            output = io.StringIO()
            with contextlib.redirect_stdout(output):
                status = runner.main([])
            self.assertEqual(status, 1)
            report = json.loads((Path(temporary) / "migration-validation-report.json").read_text())
            self.assertEqual(report["status"], "fail")
            self.assertIn("source tree changed", report["error"])


    def _patch_main_dependencies(self, temporary, gates, inventory):
        stack = contextlib.ExitStack()
        stack.enter_context(mock.patch.object(runner, "ROOT", Path(temporary)))
        stack.enter_context(mock.patch.object(runner, "OUT", Path(temporary) / "out"))
        stack.enter_context(mock.patch.object(runner, "GATES", gates))
        stack.enter_context(mock.patch.object(runner, "source_inventory", side_effect=inventory))
        stack.enter_context(mock.patch.object(runner, "machine_metadata", return_value={"gpu": "test"}))
        stack.enter_context(mock.patch.object(runner, "build_native_helper", return_value=self.helper_identity()))
        stack.enter_context(mock.patch.object(runner.os, "chdir"))
        return stack

    def test_keep_going_records_failure_and_runs_later_gates(self):
        gates = [("first", "lib", "first"), ("second", "lib", "second")]
        calls = []
        release_flags = []
        stable = {"source.rs": "same"}

        def run_gate(name, target, filter_text, report, *, ignored_only=True, release=False):
            calls.append(name)
            release_flags.append(release)
            if name == "first":
                report["gates"][name] = {"selected_count": 1, "executed_count": 0}
                raise RuntimeError("first gate failed")
            report["gates"][name] = {"binary_identity": {"sha256": "ok"}}

        with tempfile.TemporaryDirectory() as temporary, self._patch_main_dependencies(
            temporary, gates, [stable] * 8
        ), mock.patch.object(runner, "run_gate", side_effect=run_gate):
            output = io.StringIO()
            with contextlib.redirect_stdout(output):
                status = runner.main(["--keep-going", "--release"])
            self.assertEqual(status, 1)
            report = json.loads((Path(temporary) / "out" / "migration-validation-report.json").read_text())
        self.assertEqual(calls, ["first", "second"])
        self.assertEqual(release_flags, [True, True])
        self.assertEqual(report["cargo_profile"], "release")
        self.assertEqual(report["status"], "fail")
        self.assertEqual(report["failed_gates"], ["first"])
        self.assertEqual(report["error"], "gate failures: first")
        self.assertEqual(report["gates"]["first"]["error"], "first gate failed")
        self.assertEqual(report["gates"]["second"]["status"], "pass")

    def test_default_mode_stops_after_first_gate_failure(self):
        gates = [("first", "lib", "first"), ("second", "lib", "second")]
        calls = []
        stable = {"source.rs": "same"}

        def run_gate(name, target, filter_text, report, *, ignored_only=True, release=False):
            calls.append(name)
            report["gates"][name] = {"selected_count": 1, "executed_count": 0}
            raise RuntimeError("first gate failed")

        with tempfile.TemporaryDirectory() as temporary, self._patch_main_dependencies(
            temporary, gates, [stable] * 8
        ), mock.patch.object(runner, "run_gate", side_effect=run_gate):
            output = io.StringIO()
            with contextlib.redirect_stdout(output):
                status = runner.main([])
            report = json.loads((Path(temporary) / "out" / "migration-validation-report.json").read_text())
        self.assertEqual(status, 1)
        self.assertEqual(calls, ["first"])
        self.assertFalse(report["keep_going"])
        self.assertEqual(report["gates"]["first"]["status"], "fail")

    def test_keep_going_all_gates_pass_returns_zero(self):
        gates = [("first", "lib", "first"), ("second", "lib", "second")]
        stable = {"source.rs": "same"}

        def run_gate(name, target, filter_text, report, *, ignored_only=True, release=False):
            report["gates"][name] = {"binary_identity": {"sha256": name}}

        with tempfile.TemporaryDirectory() as temporary, self._patch_main_dependencies(
            temporary, gates, [stable] * 8
        ), mock.patch.object(runner, "run_gate", side_effect=run_gate):
            output = io.StringIO()
            with contextlib.redirect_stdout(output):
                status = runner.main(["--keep-going"])
            report = json.loads((Path(temporary) / "out" / "migration-validation-report.json").read_text())
        self.assertEqual(status, 0)
        self.assertEqual(report["status"], "pass")
        self.assertEqual(report["failed_gates"], [])

    def test_keep_going_aborts_immediately_if_source_inventory_changes(self):
        gates = [("first", "lib", "first"), ("second", "lib", "second")]
        inventories = [
            {"source.rs": "same"}, # startup snapshot
            {"source.rs": "same"}, # first gate preflight
            {"source.rs": "changed"}, # first gate postflight
            {"source.rs": "changed"}, # final inventory
        ]
        calls = []

        def run_gate(name, target, filter_text, report, *, ignored_only=True, release=False):
            calls.append(name)
            report["gates"][name] = {"binary_identity": {"sha256": name}}

        with tempfile.TemporaryDirectory() as temporary, self._patch_main_dependencies(
            temporary, gates, inventories
        ), mock.patch.object(runner, "run_gate", side_effect=run_gate):
            output = io.StringIO()
            with contextlib.redirect_stdout(output):
                status = runner.main(["--keep-going"])
            report = json.loads((Path(temporary) / "out" / "migration-validation-report.json").read_text())
        self.assertEqual(status, 1)
        self.assertEqual(calls, ["first"])
        self.assertIn("source tree changed during first", report["error"])

    def test_keep_going_does_not_treat_empty_selection_as_pass(self):
        gates = [("empty", "lib", "missing"), ("later", "lib", "later")]
        calls = []
        stable = {"source.rs": "same"}

        def run_gate(name, target, filter_text, report, *, ignored_only=True, release=False):
            calls.append(name)
            if name == "empty":
                report["gates"][name] = {"selected_count": 0, "selected_tests": []}
                raise RuntimeError("empty: filter selected zero tests")
            report["gates"][name] = {"binary_identity": {"sha256": name}}

        with tempfile.TemporaryDirectory() as temporary, self._patch_main_dependencies(
            temporary, gates, [stable] * 8
        ), mock.patch.object(runner, "run_gate", side_effect=run_gate):
            output = io.StringIO()
            with contextlib.redirect_stdout(output):
                status = runner.main(["--keep-going"])
            report = json.loads((Path(temporary) / "out" / "migration-validation-report.json").read_text())
        self.assertEqual(status, 1)
        self.assertEqual(calls, ["empty", "later"])
        self.assertEqual(report["gates"]["empty"]["status"], "fail")
        self.assertEqual(report["gates"]["empty"]["selected_count"], 0)

    def test_timeout_terminates_group_and_preserves_output(self):
        fake = mock.Mock()
        fake.pid = 321
        fake.returncode = -15
        fake.communicate.side_effect = [
            subprocess.TimeoutExpired(["fake"], 1, output="partial stdout", stderr="partial stderr"),
            ("terminated stdout", "terminated stderr"),
        ]
        with mock.patch.object(runner.subprocess, "Popen", return_value=fake), mock.patch.object(
            runner.os, "killpg"
        ) as killpg:
            with self.assertRaises(runner.ProcessTimeout) as caught:
                runner.run_process(["fake"], timeout_seconds=1)
        killpg.assert_called_once_with(321, runner.signal.SIGTERM)
        self.assertEqual(caught.exception.stdout, "terminated stdout")
        self.assertEqual(caught.exception.stderr, "terminated stderr")


if __name__ == "__main__":
    unittest.main()
