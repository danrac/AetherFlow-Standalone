from __future__ import annotations

import sys
import json
from pathlib import Path
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
from helper_provenance import (
    BUILD_RECEIPT_NAME,
    build_receipt,
    make_bundle_attestation,
    sha256,
    source_fingerprint,
    sidecar_path,
    tree_fingerprint,
    verify_build_receipt,
    verify_bundle_attestation,
)


class HelperProvenanceTests(unittest.TestCase):
    def test_build_receipt_binds_current_code_and_exact_artifact(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / "src").mkdir()
            source = root / "src/camera.rs"
            source.write_text("worker protocol v1")
            adapter = root / "tools/generation/flux_node_worker.py"
            adapter.parent.mkdir(parents=True)
            adapter.write_text("qualified worker v1")
            artifact = root / "afs-camera-sandbox"
            artifact.write_bytes(b"built binary")
            receipt = build_receipt(
                root,
                "camera",
                artifact,
                build_command=["cargo", "build", "--release"],
                toolchain="rustc pinned",
            )
            verify_build_receipt(receipt, root, "camera", artifact)
            (root / "README.md").write_text("docs do not invalidate this source scope")
            verify_build_receipt(receipt, root, "camera", artifact)
            adapter.write_text("qualified worker v2")
            with self.assertRaisesRegex(ValueError, "Stale camera helper source"):
                verify_build_receipt(receipt, root, "camera", artifact)
            adapter.write_text("qualified worker v1")
            source.write_text("worker protocol v2")
            with self.assertRaisesRegex(ValueError, "Stale camera helper source"):
                verify_build_receipt(receipt, root, "camera", artifact)

    def test_build_receipt_rejects_replaced_binary_and_runtime(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root / "native/roto/worker.py"
            source.parent.mkdir(parents=True)
            source.write_text("worker")
            runtime = root / "dist/afs-roto"
            runtime.mkdir(parents=True)
            worker = runtime / "afs-roto"
            worker.write_bytes(b"worker executable")
            receipt = build_receipt(
                root, "roto", worker, build_command=["PyInstaller"], toolchain="PyInstaller 6",
                runtime_tree=runtime,
            )
            verify_build_receipt(receipt, root, "roto", worker, runtime)
            worker.write_bytes(b"different executable")
            with self.assertRaisesRegex(ValueError, "artifact differs"):
                verify_build_receipt(receipt, root, "roto", worker, runtime)

    def test_signed_bundle_attestation_checks_embedded_worker_and_runtime(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root / "native/roto/worker.py"
            source.parent.mkdir(parents=True)
            source.write_text("worker source")
            c_source = root / "native/roto/afs-roto-sandbox.c"
            c_source.write_text("broker source")
            app = root / "AetherFlowRotoSandbox.app"
            runtime = app / "Contents/Resources/afs-roto"
            runtime.mkdir(parents=True)
            worker = runtime / "afs-roto"
            worker.write_bytes(b"built worker")
            helper = app / "Contents/MacOS/afs-roto-sandbox"
            helper.parent.mkdir(parents=True)
            helper.write_bytes(b"signed broker helper")
            model = app / "Contents/Resources/roto-model/model.pt"
            model.parent.mkdir(parents=True)
            model.write_bytes(b"verified model payload")
            build = build_receipt(root, "roto", worker, build_command=["PyInstaller"], toolchain="pinned", runtime_tree=runtime)
            (app / "Contents/Resources" / BUILD_RECEIPT_NAME).write_text(json.dumps(build))
            attestation = make_bundle_attestation(
                root,
                "roto",
                app,
                "Contents/MacOS/afs-roto-sandbox",
                {"Contents/Resources/roto-model/model.pt": sha256(model)},
                {"Contents/Resources/afs-roto": tree_fingerprint(runtime)},
            )
            sidecar_path(app).write_text(json.dumps(attestation))
            verify_bundle_attestation(app, root, "roto", "Contents/MacOS/afs-roto-sandbox")
            (root / "native/roto/RUNTIME.md").write_text("documentation change")
            verify_bundle_attestation(app, root, "roto", "Contents/MacOS/afs-roto-sandbox")
            c_source.write_text("changed broker source")
            with self.assertRaisesRegex(ValueError, "Stale roto helper packager"):
                verify_bundle_attestation(app, root, "roto", "Contents/MacOS/afs-roto-sandbox")
            c_source.write_text("broker source")
            worker.write_bytes(b"stale embedded worker")
            with self.assertRaisesRegex(ValueError, "runtime tree changed"):
                verify_bundle_attestation(app, root, "roto", "Contents/MacOS/afs-roto-sandbox")

    def test_signed_hash_sidecar_is_outside_the_bundle_it_hashes(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / "native/roto").mkdir(parents=True)
            (root / "native/roto/worker.py").write_text("worker")
            (root / "native/roto/afs-roto-sandbox.c").write_text("broker")
            app = root / "Roto.app"
            resources = app / "Contents/Resources"
            resources.mkdir(parents=True)
            executable = app / "Contents/MacOS/afs-roto-sandbox"
            executable.parent.mkdir()
            executable.write_bytes(b"pretend signed bytes")
            artifact = root / "worker-build"
            artifact.write_bytes(b"pre-sign worker")
            build = build_receipt(root, "roto", artifact, build_command=["build"], toolchain="pinned")
            (resources / BUILD_RECEIPT_NAME).write_text(json.dumps(build))
            self.assertNotIn("signed_executable_sha256", json.loads(
                (resources / BUILD_RECEIPT_NAME).read_text()
            ))
            sidecar = make_bundle_attestation(root, "roto", app,
                "Contents/MacOS/afs-roto-sandbox", {})
            self.assertEqual(sidecar_path(app).parent, app.parent)
            sidecar_path(app).write_text(json.dumps(sidecar))
            verify_bundle_attestation(app, root, "roto", "Contents/MacOS/afs-roto-sandbox")
            executable.write_bytes(b"changed by a post-attestation signing pass")
            with self.assertRaisesRegex(ValueError, "signed helper executable"):
                verify_bundle_attestation(app, root, "roto", "Contents/MacOS/afs-roto-sandbox")

    def test_runtime_lineage_allows_attested_post_build_signing_transform(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / "native/roto").mkdir(parents=True)
            (root / "native/roto/worker.py").write_text("worker")
            (root / "native/roto/afs-roto-sandbox.c").write_text("broker")
            app = root / "Roto.app"
            runtime = app / "Contents/Resources/afs-roto"
            runtime.mkdir(parents=True)
            source_runtime = root / "runtime-source"
            source_runtime.mkdir()
            source_worker = source_runtime / "afs-roto"
            source_worker.write_bytes(b"unsigned worker")
            (source_runtime / "libfixture.dylib").write_bytes(b"unsigned dylib")
            helper = app / "Contents/MacOS/afs-roto-sandbox"
            helper.parent.mkdir(parents=True)
            helper.write_bytes(b"signed broker")
            import shutil
            shutil.copytree(source_runtime, runtime, dirs_exist_ok=True)
            build = build_receipt(root, "roto", source_worker, build_command=["PyInstaller"],
                                  toolchain="pinned", runtime_tree=source_runtime)
            (app / "Contents/Resources" / BUILD_RECEIPT_NAME).write_text(json.dumps(build))
            copied_tree = tree_fingerprint(runtime)
            self.assertEqual(copied_tree, build["runtime_tree_sha256_pre_sign"])
            # Stand in for the packager's recorded install-name replacement and
            # nested ad-hoc signature mutation. Native codesign coverage lives
            # in tests/codesign_roundtrip.py.
            (runtime / "libfixture.dylib").write_bytes(b"transformed and signed dylib")
            (runtime / "afs-roto").write_bytes(b"signed worker")
            final_tree = tree_fingerprint(runtime)
            lineage = {
                "Contents/Resources/afs-roto": {
                    "copied_pre_sign_tree_sha256": copied_tree,
                    "post_transform_pre_sign_tree_sha256": "a" * 64,
                    "post_sign_tree_sha256": final_tree,
                    "transformations": [{"kind": "codesign-runtime-closure", "signed_objects": 2}],
                }
            }
            attestation = make_bundle_attestation(
                root, "roto", app, "Contents/MacOS/afs-roto-sandbox", {},
                {"Contents/Resources/afs-roto": final_tree}, lineage,
            )
            sidecar_path(app).write_text(json.dumps(attestation))
            verify_bundle_attestation(app, root, "roto", "Contents/MacOS/afs-roto-sandbox")
            (runtime / "afs-roto").write_bytes(b"post-attestation mutation")
            with self.assertRaisesRegex(ValueError, "runtime tree changed"):
                verify_bundle_attestation(app, root, "roto", "Contents/MacOS/afs-roto-sandbox")


if __name__ == "__main__":
    unittest.main()
