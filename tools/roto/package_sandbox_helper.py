#!/usr/bin/env python3
"""Build a disposable signed App Sandbox Roto helper bundle for acceptance."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import sys
import tempfile
ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))
from helper_provenance import (BUILD_RECEIPT_NAME, make_bundle_attestation, sidecar_path,
                               tree_fingerprint, verify_build_receipt,
                               verify_bundle_attestation, write_json_atomic)
DEFAULT_RUNTIME = ROOT / "out/roto-runtime/afs-roto"
MODEL = ROOT / ".tooling/roto/sam2.1_hiera_small.pt"
LIBOMP = Path("/opt/homebrew/Cellar/libomp/22.1.8/lib/libomp.dylib")
LIBOMP_SHA256 = "b6d9b621ca10f9e097de32b77b1bd50ca0b6e606168a0d7368e82fd279dbfb4f"
ENTITLEMENT = "com.apple.security.app-sandbox"
INHERIT = "com.apple.security.inherit"


def run(args: list[str], timeout: int = 120) -> subprocess.CompletedProcess[bytes]:
    return subprocess.run(args, check=True, capture_output=True, timeout=timeout)


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def sign(path: Path, entitlements: Path | None = None) -> None:
    args = ["/usr/bin/codesign", "--force", "--sign", "-"]
    if entitlements is not None:
        args += ["--entitlements", str(entitlements)]
    run(args + [str(path)])


def verify_entitlements(path: Path, expected: dict[str, bool]) -> None:
    result = run(["/usr/bin/codesign", "--display", "--entitlements", ":-", str(path)])
    actual = plistlib.loads(result.stdout) if result.stdout else {}
    if actual != expected:
        raise RuntimeError(f"unexpected entitlements on {path}: {actual!r}")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--runtime", type=Path, default=DEFAULT_RUNTIME)
    parser.add_argument("--runtime-provenance", type=Path)
    parser.add_argument("--without-model", action="store_true", help="package runtime and model manifest only; download checkpoint in Runtime Manager")
    args = parser.parse_args()
    output = args.output.expanduser().resolve()
    runtime_source = args.runtime.expanduser().resolve()
    provenance_path = args.runtime_provenance or runtime_source.parent / (runtime_source.name + ".build-provenance.json")
    if sys.platform != "darwin" or os.uname().machine != "arm64":
        raise SystemExit("Roto sandbox helper packaging requires macOS arm64")
    if output.exists() or sidecar_path(output).exists():
        raise SystemExit(f"Preserving existing output: {output}")
    report_path = output.with_name(output.name + ".manifest.json")
    if report_path.exists():
        raise SystemExit(f"Preserving existing report: {report_path}")
    if not runtime_source.is_dir() or (not args.without_model and not MODEL.is_file()) or not LIBOMP.is_file():
        raise SystemExit("Missing the pinned runtime, model checkpoint, or LLVM libomp 22.1.8")
    if sha256(LIBOMP) != LIBOMP_SHA256:
        raise SystemExit("LLVM libomp 22.1.8 hash differs from the reviewed source dylib")
    manifest = json.loads((ROOT / "native/roto/model-manifest.json").read_text())
    if not args.without_model and sha256(MODEL) != manifest["sha256"]:
        raise SystemExit("SAM checkpoint does not match the enrolled model manifest")
    worker_source = runtime_source / "afs-roto"
    try:
        build_receipt = json.loads(provenance_path.read_text(encoding="utf-8"))
        verify_build_receipt(build_receipt, ROOT, "roto", worker_source, runtime_source)
    except (OSError, ValueError, json.JSONDecodeError) as error:
        raise SystemExit(f"Roto runtime has no current build provenance; rebuild it first: {error}") from error

    app = output
    contents = app / "Contents"
    macos = contents / "MacOS"
    resources = contents / "Resources"
    runtime = resources / "afs-roto"
    model_resources = resources / "roto-model"
    macos.mkdir(parents=True)
    runtime.parent.mkdir(parents=True, exist_ok=True)
    model_resources.mkdir(parents=True)
    with tempfile.TemporaryDirectory(prefix="afs-roto-entitlements-") as scratch:
        temporary = Path(scratch)
        app_entitlements = temporary / "app-sandbox.plist"
        app_entitlements.write_bytes(plistlib.dumps({ENTITLEMENT: True}))
        inherited = temporary / "inherit.plist"
        inherited.write_bytes(plistlib.dumps({ENTITLEMENT: True, INHERIT: True}))

        run(["/bin/cp", "-cR", str(runtime_source), str(runtime)], timeout=240)
        worker = runtime / "afs-roto"
        copied_pre_sign_tree = tree_fingerprint(runtime)
        if copied_pre_sign_tree != build_receipt.get("runtime_tree_sha256_pre_sign"):
            raise ValueError("Copied Roto runtime differs from its pre-sign build receipt")
        runtime_transformations = []
        # The reviewed local OpenMP build uses the same ABI but falls back to
        # private in-process/runtime allocations denied to older bundled libomp.
        for relative in ("_internal/libomp.dylib", "_internal/torch/lib/libomp.dylib"):
            destination = runtime / relative
            if destination.exists():
                run(["/bin/cp", "-c", str(LIBOMP), str(destination)])
                copied_libomp_sha256 = sha256(destination)
                run(["/usr/bin/install_name_tool", "-id", "@rpath/libomp.dylib", str(destination)])
                runtime_transformations.append({
                    "kind": "replace-and-set-install-name",
                    "path": relative,
                    "source_sha256": LIBOMP_SHA256,
                    "copied_sha256": copied_libomp_sha256,
                    "install_name": "@rpath/libomp.dylib",
                })
        library = run([
            "/usr/bin/otool", "-L",
            str(runtime / "_internal/torch/lib/libtorch_cpu.dylib"),
        ]).stdout.decode("utf-8", errors="replace")
        if "@rpath/libomp.dylib" not in library:
            raise RuntimeError("Torch CPU runtime does not resolve the fixed OpenMP dylib")
        post_transform_pre_sign_tree = tree_fingerprint(runtime)
        if not args.without_model:
            run(["/bin/cp", "-c", str(MODEL), str(model_resources / MODEL.name)])
        for name in (
            "model-manifest.json", "SAM2-LICENSE.txt", "SAM2-CC-LICENSE.txt",
            "RUNTIME.md", "requirements.lock", "dependencies.json",
        ):
            shutil.copy2(ROOT / "native/roto" / name, model_resources / name)
        shutil.copytree(ROOT / "native/roto/notices", resources / "notices")

        info = {
            "CFBundleExecutable": "afs-roto-sandbox",
            "CFBundleIdentifier": "org.aetherflow.RotoSandbox",
            "CFBundleName": "AetherFlowRotoSandbox",
            "CFBundlePackageType": "APPL",
            "CFBundleShortVersionString": "1",
            "CFBundleVersion": "1",
        }
        (contents / "Info.plist").write_bytes(plistlib.dumps(info))
        (contents / "PkgInfo").write_bytes(b"APPL????")
        helper = macos / "afs-roto-sandbox"
        run([
            "/usr/bin/clang", "-O2", "-Wall", "-Wextra", "-Werror",
            str(ROOT / "native/roto/afs-roto-sandbox.c"), "-o", str(helper),
        ])

        # Reuse the exact inspected closure signer from the persisted CPU
        # sandbox proof; it signs nested code inside-out and checks every leaf.
        import importlib.util

        specification = importlib.util.spec_from_file_location(
            "roto_sandbox_probe", ROOT / "tools/roto/test_sandbox_cpu_probe_macos.py"
        )
        assert specification and specification.loader
        probe = importlib.util.module_from_spec(specification)
        specification.loader.exec_module(probe)
        signed_count = probe.sign_runtime_closure(runtime, worker, inherited)
        runtime_transformations.append({
            "kind": "codesign-runtime-closure",
            "signed_objects": signed_count,
            "identity": "ad-hoc",
        })
        post_sign_runtime_tree = tree_fingerprint(runtime)
        write_json_atomic(resources / BUILD_RECEIPT_NAME, build_receipt)
        sign(helper, app_entitlements)
        result = {
            "bundle_identifier": info["CFBundleIdentifier"],
            "worker_sha256": sha256(worker),
            "model_sha256": manifest["sha256"],
            "model_included": not args.without_model,
            "external_model_transport": "stdio-checkpoint-v1",
            "libomp_source_sha256": sha256(LIBOMP),
            "torch_libomp_sha256": sha256(runtime / "_internal/torch/lib/libomp.dylib"),
            "runtime_signed_objects": signed_count,
            "helper_entitlements": {ENTITLEMENT: True},
            "worker_entitlements": {ENTITLEMENT: True, INHERIT: True},
            "strict_mode": "mps-only-stdio-broker-v3",
        }
        (resources / "roto-sandbox-bundle.json").write_text(
            json.dumps(result, indent=2, sort_keys=True) + "\n", encoding="utf-8"
        )
        sign(app, app_entitlements)
        run(["/usr/bin/codesign", "--verify", "--strict", "--deep", str(app)], timeout=180)
        verify_entitlements(helper, {ENTITLEMENT: True})
        verify_entitlements(app, {ENTITLEMENT: True})
        verify_entitlements(worker, {ENTITLEMENT: True, INHERIT: True})
        run(["/usr/bin/codesign", "--verify", "--strict", str(worker)])
        attestation = make_bundle_attestation(
            ROOT, "roto", app, "Contents/MacOS/afs-roto-sandbox",
            ({"Contents/Resources/roto-model/" + MODEL.name: sha256(model_resources / MODEL.name)}
             if not args.without_model else {}),
            {"Contents/Resources/afs-roto": post_sign_runtime_tree},
            {"Contents/Resources/afs-roto": {
                "copied_pre_sign_tree_sha256": copied_pre_sign_tree,
                "post_sign_tree_sha256": post_sign_runtime_tree,
                "post_transform_pre_sign_tree_sha256": post_transform_pre_sign_tree,
                "transformations": runtime_transformations,
            }},
        )
        write_json_atomic(sidecar_path(app), attestation)
        verify_bundle_attestation(app, ROOT, "roto", "Contents/MacOS/afs-roto-sandbox")
        result["strict_deep_signature"] = "pass"
        result["helper_sha256"] = sha256(helper)
        report_path.write_text(json.dumps(result, indent=2, sort_keys=True) + "\n", encoding="utf-8")
        print(json.dumps(result, indent=2, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
