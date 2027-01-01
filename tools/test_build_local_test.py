#!/usr/bin/env python3
"""Focused checks for explicit local-test sandbox helper staging."""
from __future__ import annotations

import hashlib
import json
from pathlib import Path
import contextlib
import io
import sys
import shutil
import tempfile
import unittest
from unittest import mock

import build_local_test
from build_local_test import _caption_component_owner, stage_sandbox_helper, tree_sha256
from package_effect_plugin_update import FRAME_PACKAGES, GPU_EFFECTS, GPU_PACKAGES, PACKAGES
from helper_provenance import (BUILD_RECEIPT_NAME, SCHEMA, build_receipt,
                               make_bundle_attestation, sidecar_path,
                               source_fingerprint, verify_bundle_attestation)


class SandboxHelperStagingTests(unittest.TestCase):
    def _write_camera_attestation(self, app: Path, executable: Path) -> None:
        resources = app / "Contents/Resources"
        resources.mkdir(parents=True, exist_ok=True)
        build = build_receipt(build_local_test.ROOT, "camera", executable,
                              build_command=["test fixture"], toolchain="test")
        (resources / BUILD_RECEIPT_NAME).write_text(json.dumps(build))
        attestation = make_bundle_attestation(
            build_local_test.ROOT, "camera", app, "Contents/MacOS/afs-camera-sandbox", {}
        )
        sidecar_path(app).write_text(json.dumps(attestation))

    def test_flux_node_worker_bundle_is_hashed_and_mutation_fails_closed(self) -> None:
        original_root = build_local_test.ROOT
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary).resolve()
            source = root / "tools/generation"
            source.mkdir(parents=True)
            for name in build_local_test.FLUX_NODE_WORKER_FILES:
                (source / name).write_text(f"# {name}\n", encoding="utf-8")
            staging = root / "App.app"
            (staging / "Contents/Resources").mkdir(parents=True)
            build_local_test.ROOT = root
            try:
                inventory = build_local_test.stage_flux_node_worker(staging)
                build_local_test.verify_staged_flux_node_worker(staging, inventory)
                worker = staging / "Contents/Resources/generation/flux_node_worker.py"
                worker.write_text("# changed\n", encoding="utf-8")
                with self.assertRaisesRegex(ValueError, "changed after staging"):
                    build_local_test.verify_staged_flux_node_worker(staging, inventory)
                worker.unlink()
                with self.assertRaisesRegex(ValueError, "missing or unavailable"):
                    build_local_test.verify_staged_flux_node_worker(staging, inventory)
            finally:
                build_local_test.ROOT = original_root

    def test_flux_adapter_sources_invalidate_local_app_source_digest(self) -> None:
        original_root = build_local_test.ROOT
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary).resolve()
            source = root / "tools/generation"
            source.mkdir(parents=True)
            paths = []
            for name in build_local_test.FLUX_NODE_WORKER_FILES:
                path = source / name
                path.write_text(f"# {name} v1\n", encoding="utf-8")
                paths.append(path)
            build_local_test.ROOT = root
            try:
                baseline = build_local_test.source_sha256()
                for path in paths:
                    before = path.read_text(encoding="utf-8")
                    path.write_text(before + "# changed\n", encoding="utf-8")
                    self.assertNotEqual(build_local_test.source_sha256(), baseline, path.name)
                    path.write_text(before, encoding="utf-8")
            finally:
                build_local_test.ROOT = original_root

    def test_per_run_manifest_is_atomic_fresh_and_refuses_overwrite(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            output = Path(temporary) / "per-run.json"
            build_local_test.write_manifest_output(output, {"result": "new"}, fresh=True)
            self.assertEqual(json.loads(output.read_text()), {"result": "new"})
            before = output.read_bytes()
            with self.assertRaises(FileExistsError):
                build_local_test.write_manifest_output(output, {"result": "replacement"}, fresh=True)
            self.assertEqual(output.read_bytes(), before)

    def test_legacy_manifest_output_keeps_replace_behavior(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            output = Path(temporary) / "build-manifest.json"
            output.write_text("old receipt")
            build_local_test.write_manifest_output(output, {"result": "new"}, fresh=False)
            self.assertEqual(json.loads(output.read_text()), {"result": "new"})

    def test_explicit_manifest_output_rejects_outside_missing_and_existing_paths(self) -> None:
        original_out = build_local_test.OUT
        original_root = build_local_test.ROOT
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary).resolve()
            out = root / "out" / "local-test"
            out.mkdir(parents=True)
            outside = root / "outside.json"
            missing_parent = out / "not-created" / "receipt.json"
            target = out / "target.json"
            target.write_text("keep")
            build_local_test.OUT = out
            build_local_test.ROOT = root
            try:
                with self.assertRaisesRegex(ValueError, "direct child"):
                    build_local_test.resolve_manifest_output(outside)
                with self.assertRaisesRegex(ValueError, "direct child"):
                    build_local_test.resolve_manifest_output(missing_parent)
                with self.assertRaises(FileExistsError):
                    build_local_test.resolve_manifest_output(target)
                self.assertFalse(missing_parent.parent.exists())
                self.assertEqual(target.read_text(), "keep")
            finally:
                build_local_test.OUT = original_out
                build_local_test.ROOT = original_root

    def test_explicit_manifest_output_rejects_symlink(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            out = Path(temporary).resolve()
            linked = out / "linked.json"
            try:
                linked.symlink_to("target.json")
            except OSError as error:
                if sys.platform == "win32" and error.winerror == 1314:
                    self.skipTest("Windows account lacks symlink creation privilege (WinError 1314)")
                raise
            with mock.patch.object(build_local_test, "OUT", out):
                # A dangling link must also be refused even when exists() is false.
                with self.assertRaises(FileExistsError):
                    build_local_test.resolve_manifest_output(linked)
                target = out / "target.json"
                target.write_text("keep")
                with self.assertRaises(FileExistsError):
                    build_local_test.resolve_manifest_output(linked)
                self.assertEqual(target.read_text(), "keep")

    def test_unique_cli_app_writes_only_explicit_manifest(self) -> None:
        original_out = build_local_test.OUT
        original_root = build_local_test.ROOT
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary).resolve()
            out = root / "out" / "local-test"
            out.mkdir(parents=True)
            shared = out / "build-manifest.json"
            shared.write_bytes(b"preserve shared receipt\n")
            receipt = out / "gpu-resources.build-manifest.json"
            app = out / "AetherFlow Studio GPU Resources Test.app"
            profile = out / "profile-gpu-resources"
            captured: list[Path | None] = []
            build_local_test.OUT = out
            build_local_test.ROOT = root

            def fake_stage(*args, **kwargs):
                selected = args[-1]
                captured.append(selected)
                build_local_test.write_manifest_output(selected, {"app": str(app)}, fresh=True)
                return {"app": str(app)}

            try:
                with mock.patch.object(build_local_test, "build_binaries") as build, \
                     mock.patch.object(build_local_test, "stage_app", side_effect=fake_stage), \
                     mock.patch.object(sys, "argv", ["build_local_test.py", "--skip-build", "--gpu-test-id", "resources", "--manifest-output", str(receipt)]), \
                     contextlib.redirect_stdout(io.StringIO()):
                    build_local_test.main()
                build.assert_not_called()
                self.assertEqual(captured, [receipt])
                self.assertEqual(json.loads(receipt.read_text()), {"app": str(app)})
                self.assertEqual(shared.read_bytes(), b"preserve shared receipt\n")
                self.assertFalse(app.exists())
                self.assertFalse(profile.exists())
            finally:
                build_local_test.OUT = original_out
                build_local_test.ROOT = original_root

    def test_existing_explicit_manifest_refuses_before_build_or_app_mutation(self) -> None:
        original_out = build_local_test.OUT
        original_root = build_local_test.ROOT
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary).resolve()
            out = root / "out" / "local-test"
            out.mkdir(parents=True)
            shared = out / "build-manifest.json"
            shared.write_bytes(b"preserve shared receipt\n")
            receipt = out / "existing.build-manifest.json"
            receipt.write_bytes(b"owned receipt\n")
            app = out / "AetherFlow Studio GPU Resources Test.app"
            profile = out / "profile-gpu-resources"
            build_local_test.OUT = out
            build_local_test.ROOT = root
            try:
                with mock.patch.object(build_local_test, "build_binaries") as build, \
                     mock.patch.object(build_local_test, "stage_app") as stage, \
                     mock.patch.object(sys, "argv", ["build_local_test.py", "--gpu-test-id", "resources", "--manifest-output", str(receipt)]), \
                     contextlib.redirect_stderr(io.StringIO()):
                    with self.assertRaises(SystemExit):
                        build_local_test.main()
                build.assert_not_called()
                stage.assert_not_called()
                self.assertFalse(app.exists())
                self.assertFalse(profile.exists())
                self.assertEqual(receipt.read_bytes(), b"owned receipt\n")
                self.assertEqual(shared.read_bytes(), b"preserve shared receipt\n")
            finally:
                build_local_test.OUT = original_out
                build_local_test.ROOT = original_root

    def test_default_cli_preserves_shared_manifest_output_contract(self) -> None:
        original_out = build_local_test.OUT
        original_root = build_local_test.ROOT
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary).resolve()
            out = root / "out" / "local-test"
            out.mkdir(parents=True)
            build_local_test.OUT = out
            build_local_test.ROOT = root
            captured: list[Path | None] = []

            def fake_stage(*args, **kwargs):
                captured.append(args[-1])
                return {"app": str(args[4])}

            try:
                with mock.patch.object(build_local_test, "stage_app", side_effect=fake_stage), \
                     mock.patch.object(sys, "argv", ["build_local_test.py", "--skip-build", "--gpu-test-id", "resources"]), \
                     contextlib.redirect_stdout(io.StringIO()):
                    build_local_test.main()
                self.assertEqual(captured, [None])
            finally:
                build_local_test.OUT = original_out
                build_local_test.ROOT = original_root

    def test_explicit_movie_helper_is_embedded_and_receipt_hashes_embedded_bytes(self) -> None:
        original_out = build_local_test.OUT
        original_root = build_local_test.ROOT
        original_packages = build_local_test.PACKAGES
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary).resolve()
            out = root / "out" / "local-test"
            out.mkdir(parents=True)
            shutil.copytree(original_root / "vendor/egui-wgpu", root / "vendor/egui-wgpu")
            generation_sources = root / "tools/generation"
            generation_sources.mkdir(parents=True)
            for name in build_local_test.FLUX_NODE_WORKER_FILES:
                shutil.copy2(original_root / "tools/generation" / name, generation_sources / name)
            template = out.parent / "prototype" / f"AetherFlow External Effects {build_local_test.VERSION} Sandboxed Test.app"
            (template / "Contents/Resources").mkdir(parents=True)
            (template / "Contents/MacOS").mkdir(parents=True)
            (template / "Contents/Info.plist").write_bytes(
                build_local_test.plistlib.dumps({"CFBundleIdentifier": "template"})
            )
            release = root / "target/release"
            release.mkdir(parents=True)
            for name, content in (("aetherflow-studio", b"studio"), ("afs-bridge", b"bridge"), ("afs-movie", b"default movie")):
                (release / name).write_bytes(content)
            explicit_movie = root / "artifacts/custom-afs-movie"
            explicit_movie.parent.mkdir(parents=True)
            explicit_movie.write_bytes(b"selected custom movie helper")
            app = out / "Custom Test.app"
            profile = out / "custom-profile"
            receipt = out / "custom-receipt.json"
            build_local_test.OUT = out
            build_local_test.ROOT = root
            build_local_test.PACKAGES = ()

            def copy_template(args, check):
                self.assertEqual(args[0], "/bin/cp")
                shutil.copytree(Path(args[-2]), Path(args[-1]))

            def caption_payload(staging):
                (staging / "Contents/Resources/language-install-payload").mkdir()
                (staging / "Contents/Resources/language-install-manifest.json").write_text(
                    json.dumps({"entries": []})
                )
                return {"included": True, "bytes": 0}

            try:
                with mock.patch.object(build_local_test.sys, "platform", "darwin"), \
                     mock.patch.object(build_local_test, "validate_source_packages"), \
                     mock.patch.object(build_local_test.subprocess, "run", side_effect=copy_template), \
                     mock.patch.object(build_local_test, "validate_bundle", return_value=[]), \
                     mock.patch.object(build_local_test, "run"), \
                     mock.patch.object(build_local_test, "stage_caption_install_payload", side_effect=caption_payload), \
                     mock.patch.object(build_local_test, "_payload_inventory", return_value=([], 0)), \
                     mock.patch.object(build_local_test, "verify_frame_sandbox_helper"), \
                     mock.patch.object(build_local_test, "verify_roto_sandbox_helper_if_present", return_value=False), \
                     mock.patch.object(build_local_test, "verify_camera_sandbox_helper_if_present", return_value=False), \
                     mock.patch.object(build_local_test, "write_local_test_launcher", return_value=out / "launcher"), \
                     mock.patch.object(build_local_test, "source_sha256", return_value="source-hash"):
                    result = build_local_test.stage_app(
                        include_caption_install_payload=True,
                        profile_root=profile,
                        app_destination=app,
                        app_name=app.name,
                        bundle_id="org.aetherflow.test.custom",
                        manifest_output=receipt,
                        movie_helper_app=explicit_movie,
                    )
                info = build_local_test.plistlib.loads((app / "Contents/Info.plist").read_bytes())
                self.assertEqual(info["CFBundleIdentifier"], "org.aetherflow.test.custom")
                self.assertEqual(info["NSRemovableVolumesUsageDescription"], build_local_test.REMOVABLE_VOLUME_USAGE_DESCRIPTION)
                self.assertIn("external drives", info["NSRemovableVolumesUsageDescription"])
                embedded = app / "Contents/MacOS/afs-movie"
                expected_hash = hashlib.sha256(explicit_movie.read_bytes()).hexdigest()
                self.assertEqual(embedded.read_bytes(), explicit_movie.read_bytes())
                self.assertNotEqual(embedded.read_bytes(), (release / "afs-movie").read_bytes())
                self.assertEqual(result["executables_sha256"]["afs-movie"], expected_hash)
                self.assertEqual(json.loads(receipt.read_text())["executables_sha256"]["afs-movie"], expected_hash)
                self.assertTrue(receipt.is_file())
                for filename in ("LICENSE-MIT", "LICENSE-APACHE", "AETHERFLOW-PATCH.md"):
                    self.assertEqual(
                        (app / "Contents/Resources/Notices/egui-wgpu" / filename).read_bytes(),
                        (root / "vendor/egui-wgpu" / filename).read_bytes(),
                    )
                self.assertEqual(profile.parent, out)
            finally:
                build_local_test.OUT = original_out
                build_local_test.ROOT = original_root
                build_local_test.PACKAGES = original_packages

    def test_missing_explicit_movie_helper_fails_before_build_profile_app_or_receipt(self) -> None:
        original_out = build_local_test.OUT
        original_root = build_local_test.ROOT
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary).resolve()
            out = root / "out" / "local-test"
            out.mkdir(parents=True)
            app = out / "AetherFlow Studio GPU Resources Test.app"
            profile = out / "profile-gpu-resources"
            receipt = out / "gpu-resources.build-manifest.json"
            missing = root / "missing-afs-movie"
            build_local_test.OUT = out
            build_local_test.ROOT = root
            try:
                with mock.patch.object(build_local_test, "build_binaries") as build, \
                     mock.patch.object(build_local_test, "stage_app") as stage, \
                     mock.patch.object(sys, "argv", [
                         "build_local_test.py", "--gpu-test-id", "resources", "--movie-helper", str(missing),
                         "--manifest-output", str(receipt),
                     ]), \
                     contextlib.redirect_stderr(io.StringIO()):
                    with self.assertRaises(SystemExit):
                        build_local_test.main()
                build.assert_not_called()
                stage.assert_not_called()
                self.assertFalse(app.exists())
                self.assertFalse(profile.exists())
                self.assertFalse(receipt.exists())
            finally:
                build_local_test.OUT = original_out
                build_local_test.ROOT = original_root

    def test_validation_report_is_hashed_and_bound_to_exact_source(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            report_path = Path(temporary) / "gate.json"
            source_hash = "a" * 64
            report_path.write_text(json.dumps({
                "source_tree_sha256": source_hash,
                "scope": "focused native gate",
                "results": {"oracle": "passed"},
            }))
            attached = build_local_test.validation_report_metadata(report_path, source_hash)
            self.assertEqual(attached["status"], "attached")
            self.assertEqual(attached["source_tree_sha256"], source_hash)
            self.assertEqual(attached["source_scope"], "focused native gate")
            self.assertEqual(attached["report_sha256"], hashlib.sha256(report_path.read_bytes()).hexdigest())
            with self.assertRaisesRegex(ValueError, "does not match staged sources"):
                build_local_test.validation_report_metadata(report_path, "b" * 64)
            self.assertEqual(
                build_local_test.validation_report_metadata(None, source_hash),
                {"status": "not_attached"},
            )

    def test_tree_hash_tracks_names_and_contents_deterministically(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / "a").write_bytes(b"first")
            (root / "nested").mkdir()
            (root / "nested/b").write_bytes(b"second")
            original = tree_sha256(root)
            self.assertEqual(tree_sha256(root), original)
            (root / "nested/b").write_bytes(b"changed")
            self.assertNotEqual(tree_sha256(root), original)

    def test_local_test_profile_requires_owned_empty_or_marked_directory(self) -> None:
        original_out = build_local_test.OUT
        original = build_local_test.PROFILE
        with tempfile.TemporaryDirectory() as temporary:
            out = Path(temporary).resolve()
            root = out / "profile"
            build_local_test.OUT = out
            build_local_test.PROFILE = root
            try:
                self.assertEqual(build_local_test.prepare_local_test_profile(), root)
                marker = root / build_local_test.PROFILE_MARKER
                self.assertEqual(marker.read_text(), build_local_test.PROFILE_MARKER_CONTENTS)
                self.assertEqual(build_local_test.prepare_local_test_profile(), root)
            finally:
                build_local_test.OUT = original_out
                build_local_test.PROFILE = original

    def test_local_test_profile_refuses_unmarked_existing_data(self) -> None:
        original_out = build_local_test.OUT
        original = build_local_test.PROFILE
        with tempfile.TemporaryDirectory() as temporary:
            out = Path(temporary).resolve()
            root = out / "profile"
            root.mkdir()
            (root / "preferences.json").write_text("{}")
            build_local_test.OUT = out
            build_local_test.PROFILE = root
            try:
                with self.assertRaisesRegex(SystemExit, "Refusing to adopt unmarked profile data"):
                    build_local_test.prepare_local_test_profile()
            finally:
                build_local_test.OUT = original_out
                build_local_test.PROFILE = original

    def test_fresh_gpu_profile_preserves_existing_initialized_profile(self) -> None:
        original_out = build_local_test.OUT
        original_profile = build_local_test.PROFILE
        with tempfile.TemporaryDirectory() as temporary:
            out = Path(temporary).resolve()
            old_profile = out / "profile"
            new_profile = out / "profile-gpu-defaults"
            build_local_test.OUT = out
            build_local_test.PROFILE = old_profile
            try:
                build_local_test.prepare_local_test_profile()
                old_preferences = old_profile / "preferences.json"
                old_preferences.write_text(
                    '{"bundled_effect_defaults_initialized":true,"enabled_effect_plugins":[]}'
                )
                self.assertEqual(
                    build_local_test.prepare_local_test_profile(new_profile), new_profile
                )
                self.assertTrue(
                    (new_profile / build_local_test.PROFILE_MARKER).is_file()
                )
                self.assertEqual(
                    old_preferences.read_text(),
                    '{"bundled_effect_defaults_initialized":true,"enabled_effect_plugins":[]}',
                )
            finally:
                build_local_test.OUT = original_out
                build_local_test.PROFILE = original_profile

    def test_gpu_resource_stage_uses_unique_app_and_profile_identity(self) -> None:
        profile, app, app_name, bundle_id = build_local_test.unique_gpu_test_paths("resources")
        self.assertEqual(profile, build_local_test.OUT / "profile-gpu-resources")
        self.assertEqual(app, build_local_test.OUT / "AetherFlow Studio GPU Resources Test.app")
        self.assertEqual(app_name, "AetherFlow Studio GPU Resources Test.app")
        self.assertEqual(bundle_id, "org.aetherflow.studio.gpuresources.localtest")
        self.assertNotEqual(profile, build_local_test.GPU_DEFAULT_PROFILE)
        self.assertNotEqual(app, build_local_test.OUT / "AetherFlow Studio GPU Defaults Test.app")
        with self.assertRaisesRegex(ValueError, "GPU test ID"):
            build_local_test.unique_gpu_test_paths("../profile")

    def test_shipped_gpu_effects_are_separate_from_process_worker_enrollment(self) -> None:
        workers = [
            tuple(line.split("|"))
            for line in (Path(__file__).parents[1] / "native/sandbox/workers.tsv").read_text().splitlines()
            if line.strip() and not line.lstrip().startswith("#")
        ]
        self.assertEqual(len(PACKAGES), 226)
        self.assertEqual(len(set(PACKAGES)), 226)
        self.assertEqual(len(FRAME_PACKAGES), len(workers))
        self.assertEqual(len(workers), 0)
        self.assertEqual(len(GPU_EFFECTS), 224)
        self.assertEqual(set(FRAME_PACKAGES) & set(GPU_PACKAGES), set())
        worker_ids = {worker[0] for worker in workers}
        gpu_ids = {effect[0] for effect in GPU_EFFECTS}
        self.assertEqual(len(gpu_ids), len(GPU_EFFECTS))
        self.assertEqual(worker_ids & gpu_ids, set())
        for effect_id, folder, shader in GPU_EFFECTS:
            package = Path(__file__).parents[1] / "examples/plugins" / folder
            manifest = json.loads((package / "aetherflow-effect.json").read_text())
            self.assertEqual(manifest["id"], effect_id)
            self.assertIn(
                manifest["implementation"]["kind"],
                {"gpu.compute.wgsl.v1", "gpu.render.particles.v1"},
            )
            self.assertEqual(manifest["gpu"]["shaderPath"], shader)
            self.assertTrue((package / shader).is_file())

    def test_caption_payload_ownership_is_explicit_and_unknown_paths_fail(self) -> None:
        self.assertEqual(_caption_component_owner("models/whisper-tiny/model.bin"), "transcribe")
        self.assertEqual(_caption_component_owner("afs-movie"), "transcribe")
        self.assertEqual(_caption_component_owner("models/opus-en-es/model.bin"), "translate")
        self.assertEqual(_caption_component_owner("afs-language/_internal/worker.so"), "shared")
        with self.assertRaisesRegex(ValueError, "has no component owner"):
            _caption_component_owner("models/new-model/model.bin")

    def test_copies_helper_and_seals_executable_digest(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root / "source" / "AetherFlowCameraSandbox.app"
            executable = source / "Contents/MacOS/afs-camera-sandbox"
            executable.parent.mkdir(parents=True)
            executable.write_bytes(b"camera helper fixture")
            self._write_camera_attestation(source, executable)
            staging = root / "staging"
            (staging / "Contents/Resources").mkdir(parents=True)

            included = stage_sandbox_helper(
                staging, source, "AetherFlowCameraSandbox.app", "camera-sandbox-helper.sha256"
            )

            self.assertTrue(included)
            copied = staging / "Contents/Helpers/AetherFlowCameraSandbox.app/Contents/MacOS/afs-camera-sandbox"
            self.assertEqual(copied.read_bytes(), executable.read_bytes())
            digest = hashlib.sha256(executable.read_bytes()).hexdigest()
            self.assertEqual(
                (staging / "Contents/Resources/camera-sandbox-helper.sha256").read_text(), digest + "\n"
            )
            self.assertTrue((staging / "Contents/Resources/camera-sandbox-provenance.json").is_file())
            self.assertEqual(
                (staging / "Contents/Resources/camera-sandbox-provenance.json").read_bytes(),
                sidecar_path(source).read_bytes(),
            )

    def test_helper_stage_rejects_missing_stale_or_replaced_provenance(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root / "source.app"
            executable = source / "Contents/MacOS/afs-camera-sandbox"
            executable.parent.mkdir(parents=True)
            executable.write_bytes(b"camera helper fixture")
            staging = root / "staging"
            (staging / "Contents/Resources").mkdir(parents=True)
            with self.assertRaisesRegex(SystemExit, "lacks current build provenance"):
                stage_sandbox_helper(staging, source, "AetherFlowCameraSandbox.app", "camera.sha256")
            self._write_camera_attestation(source, executable)
            receipt = sidecar_path(source)
            original = json.loads(receipt.read_text())
            original["source_fingerprint"] = "0" * 64
            receipt.write_text(json.dumps(original))
            with self.assertRaisesRegex(SystemExit, "Stale camera helper sources"):
                stage_sandbox_helper(staging, source, "AetherFlowCameraSandbox.app", "camera.sha256")
            original["source_fingerprint"] = source_fingerprint(build_local_test.ROOT, "camera")
            receipt.write_text(json.dumps(original))
            executable.write_bytes(b"replaced helper")
            with self.assertRaisesRegex(ValueError, "signed helper executable"):
                verify_bundle_attestation(source, build_local_test.ROOT, "camera", "Contents/MacOS/afs-camera-sandbox")

    def test_stale_helper_refuses_before_local_profile_is_created(self) -> None:
        original_out = build_local_test.OUT
        original_root = build_local_test.ROOT
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary).resolve()
            out = root / "out/local-test"
            out.mkdir(parents=True)
            helper = root / "stale-camera.app"
            executable = helper / "Contents/MacOS/afs-camera-sandbox"
            executable.parent.mkdir(parents=True)
            executable.write_bytes(b"stale camera helper")
            self._write_camera_attestation(helper, executable)
            receipt = sidecar_path(helper)
            data = json.loads(receipt.read_text())
            data["source_fingerprint"] = "0" * 64
            receipt.write_text(json.dumps(data))
            profile = out / "profile-must-not-exist"
            build_local_test.ROOT = root
            build_local_test.OUT = out
            try:
                with mock.patch.object(build_local_test.sys, "platform", "darwin"):
                    with self.assertRaisesRegex(SystemExit, "Stale camera helper sources"):
                        build_local_test.stage_app(camera_helper_app=helper, profile_root=profile)
                self.assertFalse(profile.exists())
            finally:
                build_local_test.ROOT = original_root
                build_local_test.OUT = original_out

    def test_requested_but_incomplete_helper_fails_clearly(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            staging = root / "staging"
            (staging / "Contents/Resources").mkdir(parents=True)
            with self.assertRaisesRegex(SystemExit, "Requested sandbox helper artifact is incomplete"):
                stage_sandbox_helper(
                    staging,
                    root / "missing.app",
                    "AetherFlowRotoSandbox.app",
                    "roto-sandbox-helper.sha256",
                )


if __name__ == "__main__":
    unittest.main()
