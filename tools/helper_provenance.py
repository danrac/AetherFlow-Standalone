"""Local build lineage receipts for bundled Camera and Roto helpers.

The embedded receipt binds only pre-sign build inputs. The final signed helper
hash lives in a sibling sidecar written after signing, avoiding a signature
self-reference.
"""
from __future__ import annotations

import hashlib
import json
from pathlib import Path
import platform
import sys
import os
import tempfile

SCHEMA = "aetherflow.local-helper-provenance.v3"
BUILD_RECEIPT_NAME = "aetherflow-helper-build-provenance.json"
# Kept as a source-level alias for older callers; this is the embedded
# pre-sign receipt, never the final signed-artifact sidecar.
RESOURCE_NAME = BUILD_RECEIPT_NAME
SIDECAR_SUFFIX = ".provenance.json"
BUILD_SCOPES = {
    # Rust binaries can depend on any Rust module. Exclude docs and packager-only inputs.
    "camera": ("Cargo.toml", "Cargo.lock", "build.rs", "src", "tools/cargo.sh",
               "tools/helper_provenance.py", "tools/generation/flux_node_worker.py",
               "tools/generation/storyboard_flux.py", "tools/generation/lineart_pilot.py",
               "tools/generation/flux_image_output.py"),
    "roto": ("native/roto/worker.py", "native/roto/requirements.lock",
             "tools/roto/build_runtime.py", "tools/helper_provenance.py"),
}
PACKAGE_SCOPES = {
    "camera": ("native/camera", "tools/camera/package_sandbox_helper.py"),
    "roto": ("native/roto/afs-roto-sandbox.c", "native/roto/gpu_refine.wgsl",
             "native/roto/model-manifest.json", "tools/roto/package_sandbox_helper.py",
             "tools/roto/test_sandbox_cpu_probe_macos.py"),
}


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def _files(root: Path, relative: str) -> list[Path]:
    path = root / relative
    if not path.exists():
        return []
    if path.is_symlink():
        raise ValueError(f"Provenance input is a symlink: {relative}")
    if path.is_file():
        return [path]
    result = []
    for item in sorted(path.rglob("*")):
        if item.is_symlink():
            raise ValueError(f"Provenance input contains a symlink: {item.relative_to(root)}")
        if item.is_file() and "__pycache__" not in item.parts:
            result.append(item)
    return result


def source_fingerprint(root: Path, helper: str) -> str:
    if helper not in BUILD_SCOPES:
        raise ValueError(f"Unknown helper provenance scope: {helper}")
    digest = hashlib.sha256()
    for relative in BUILD_SCOPES[helper]:
        for path in _files(root, relative):
            name = path.relative_to(root).as_posix().encode("utf-8")
            digest.update(len(name).to_bytes(8, "little"))
            digest.update(name)
            digest.update(bytes.fromhex(sha256(path)))
    return digest.hexdigest()


def packager_fingerprint(root: Path, helper: str) -> str:
    if helper not in PACKAGE_SCOPES:
        raise ValueError(f"Unknown helper packaging scope: {helper}")
    digest = hashlib.sha256()
    for relative in PACKAGE_SCOPES[helper]:
        for path in _files(root, relative):
            name = path.relative_to(root).as_posix().encode("utf-8")
            digest.update(len(name).to_bytes(8, "little"))
            digest.update(name)
            digest.update(bytes.fromhex(sha256(path)))
    return digest.hexdigest()


def tree_fingerprint(root: Path) -> str:
    """Hash a generated runtime tree by relative names and file bytes."""
    digest = hashlib.sha256()
    for path in sorted(root.rglob("*")):
        if path.is_symlink():
            name = path.relative_to(root).as_posix().encode("utf-8")
            target = path.readlink().as_posix().encode("utf-8")
            digest.update(b"L" + len(name).to_bytes(8, "little") + name)
            digest.update(len(target).to_bytes(8, "little") + target)
        elif path.is_file():
            name = path.relative_to(root).as_posix().encode("utf-8")
            digest.update(b"F" + len(name).to_bytes(8, "little") + name)
            digest.update(bytes.fromhex(sha256(path)))
    return digest.hexdigest()


def _bundle_path(app: Path, relative: str, *, directory: bool = False) -> Path:
    rel = Path(relative)
    if rel.is_absolute() or ".." in rel.parts or not rel.parts:
        raise ValueError(f"Unsafe helper bundle path: {relative}")
    candidate = app
    for part in rel.parts:
        candidate = candidate / part
        if candidate.is_symlink():
            raise ValueError(f"Helper bundle path contains a symlink: {relative}")
    if directory and not candidate.is_dir():
        raise ValueError(f"Helper bundle directory is missing: {relative}")
    if not directory and not candidate.is_file():
        raise ValueError(f"Helper bundle file is missing: {relative}")
    if not candidate.resolve().is_relative_to(app.resolve()):
        raise ValueError(f"Helper bundle path escapes its app: {relative}")
    return candidate


def write_json_atomic(path: Path, value: dict) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    data = (json.dumps(value, sort_keys=True, indent=2) + "\n").encode("utf-8")
    descriptor, name = tempfile.mkstemp(prefix=f".{path.name}.", dir=path.parent)
    temporary = Path(name)
    try:
        with os.fdopen(descriptor, "wb") as stream:
            stream.write(data)
            stream.flush()
            os.fsync(stream.fileno())
        os.replace(temporary, path)
    finally:
        temporary.unlink(missing_ok=True)


def build_receipt(root: Path, helper: str, artifact: Path, *, build_command: list[str],
                  toolchain: str, runtime_tree: Path | None = None) -> dict:
    """Create a receipt immediately after the producer build, before packaging/signing."""
    return {
        "schema": SCHEMA,
        "helper": helper,
        "source_fingerprint": source_fingerprint(root, helper),
        "artifact_sha256_pre_sign": sha256(artifact),
        "runtime_tree_sha256_pre_sign": tree_fingerprint(runtime_tree) if runtime_tree else None,
        "build_command": build_command,
        "toolchain": toolchain,
        "platform": platform.platform(),
        "python": sys.version.split()[0],
    }


def verify_build_receipt(receipt: dict, root: Path, helper: str, artifact: Path,
                         runtime_tree: Path | None = None) -> None:
    if not isinstance(receipt, dict) or receipt.get("schema") != SCHEMA or receipt.get("helper") != helper:
        raise ValueError(f"Missing or invalid {helper} helper build provenance")
    if receipt.get("source_fingerprint") != source_fingerprint(root, helper):
        raise ValueError(f"Stale {helper} helper source provenance")
    if receipt.get("artifact_sha256_pre_sign") != sha256(artifact):
        raise ValueError(f"{helper} helper artifact differs from its build receipt")
    expected_tree = receipt.get("runtime_tree_sha256_pre_sign")
    if runtime_tree is not None and expected_tree != tree_fingerprint(runtime_tree):
        raise ValueError(f"{helper} generated runtime differs from its build receipt")


def _json_digest(value: dict) -> str:
    return hashlib.sha256(
        (json.dumps(value, sort_keys=True, separators=(",", ":")) + "\n").encode()
    ).hexdigest()


def _is_sha256(value: object) -> bool:
    return (isinstance(value, str) and len(value) == 64
            and all(character in "0123456789abcdef" for character in value))


def sidecar_path(app: Path) -> Path:
    return app.with_name(app.name + SIDECAR_SUFFIX)


def make_bundle_attestation(root: Path, helper: str, app: Path, executable_relative: str,
                            payload: dict[str, str],
                            payload_trees: dict[str, str] | None = None,
                            runtime_lineage: dict[str, dict] | None = None) -> dict:
    """Create an external final attestation after the helper app is signed."""
    build_path = _bundle_path(app, f"Contents/Resources/{BUILD_RECEIPT_NAME}")
    build_receipt = json.loads(build_path.read_text(encoding="utf-8"))
    executable = _bundle_path(app, executable_relative)
    payload_trees = payload_trees or {}
    runtime_lineage = runtime_lineage or {}
    expected_runtime = build_receipt.get("runtime_tree_sha256_pre_sign")
    if expected_runtime is not None:
        if not runtime_lineage:
            if expected_runtime not in payload_trees.values():
                raise ValueError(f"Packaged {helper} runtime does not match its pre-sign build receipt")
        for relative, lineage in runtime_lineage.items():
            _bundle_path(app, relative, directory=True)
            if (lineage.get("copied_pre_sign_tree_sha256") != expected_runtime
                    or lineage.get("post_sign_tree_sha256") != payload_trees.get(relative)
                    or not _is_sha256(lineage.get("post_transform_pre_sign_tree_sha256"))
                    or not isinstance(lineage.get("transformations"), list)
                    or not lineage["transformations"]
                    or lineage.get("post_sign_tree_sha256") != tree_fingerprint(
                        _bundle_path(app, relative, directory=True))):
                raise ValueError(f"Packaged {helper} runtime lineage does not match its build receipt")
    return {
        "schema": SCHEMA,
        "helper": helper,
        "source_fingerprint": source_fingerprint(root, helper),
        "packager_fingerprint": packager_fingerprint(root, helper),
        "build_receipt_sha256": _json_digest(build_receipt),
        "artifact_sha256_pre_sign": build_receipt["artifact_sha256_pre_sign"],
        "signed_executable_sha256": sha256(executable),
        "signed_bundle_tree_sha256": tree_fingerprint(app),
        "payload_sha256": payload,
        "payload_tree_sha256": payload_trees,
        "runtime_lineage": runtime_lineage,
    }


def verify_bundle_attestation(app: Path, root: Path, helper: str,
                              executable_relative: str,
                              attestation_path: Path | None = None) -> dict:
    receipt_path = attestation_path or sidecar_path(app)
    if receipt_path.is_symlink() or not receipt_path.is_file():
        raise ValueError(f"Missing or unsafe {helper} helper provenance sidecar")
    try:
        receipt = json.loads(receipt_path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as error:
        raise ValueError(f"Missing or invalid {helper} helper provenance sidecar") from error
    executable = _bundle_path(app, executable_relative)
    if receipt.get("schema") != SCHEMA or receipt.get("helper") != helper:
        raise ValueError(f"Invalid {helper} helper sidecar identity")
    if receipt.get("source_fingerprint") != source_fingerprint(root, helper):
        raise ValueError(f"Stale {helper} helper sources; rebuild and repackage it")
    if receipt.get("packager_fingerprint") != packager_fingerprint(root, helper):
        raise ValueError(f"Stale {helper} helper packager; repackage it")
    embedded_path = _bundle_path(app, f"Contents/Resources/{BUILD_RECEIPT_NAME}")
    try:
        embedded = json.loads(embedded_path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as error:
        raise ValueError(f"Missing or invalid {helper} embedded build receipt") from error
    if (not isinstance(embedded, dict) or embedded.get("schema") != SCHEMA
            or embedded.get("helper") != helper
            or embedded.get("source_fingerprint") != source_fingerprint(root, helper)):
        raise ValueError(f"Stale or invalid {helper} embedded build receipt")
    if receipt.get("build_receipt_sha256") != _json_digest(embedded):
        raise ValueError(f"{helper} helper sidecar does not match its embedded build receipt")
    if receipt.get("artifact_sha256_pre_sign") != embedded.get("artifact_sha256_pre_sign"):
        raise ValueError(f"{helper} helper sidecar does not match its pre-sign build artifact")
    if executable.is_symlink() or not executable.is_file():
        raise ValueError(f"{helper} helper executable is missing or unsafe")
    if receipt.get("signed_executable_sha256") != sha256(executable):
        raise ValueError(f"{helper} signed helper executable no longer matches its sidecar")
    payload = receipt.get("payload_sha256")
    if not isinstance(payload, dict):
        raise ValueError(f"{helper} helper payload hashes are missing")
    for relative, expected in payload.items():
        candidate = _bundle_path(app, relative)
        if sha256(candidate) != expected:
            raise ValueError(f"{helper} helper payload changed after packaging: {relative}")
    for relative, expected in receipt.get("payload_tree_sha256", {}).items():
        candidate = _bundle_path(app, relative, directory=True)
        if tree_fingerprint(candidate) != expected:
            raise ValueError(f"{helper} helper runtime tree changed after packaging: {relative}")
    lineage_by_path = receipt.get("runtime_lineage", {})
    if not isinstance(lineage_by_path, dict):
        raise ValueError(f"Invalid {helper} runtime lineage")
    expected_runtime = embedded.get("runtime_tree_sha256_pre_sign")
    if expected_runtime is not None:
        if not lineage_by_path and expected_runtime not in receipt.get("payload_tree_sha256", {}).values():
            raise ValueError(f"{helper} runtime has no verified pre-sign lineage")
        for relative, lineage in lineage_by_path.items():
            _bundle_path(app, relative, directory=True)
            if (not isinstance(lineage, dict)
                    or lineage.get("copied_pre_sign_tree_sha256") != expected_runtime
                    or lineage.get("post_sign_tree_sha256") != receipt.get("payload_tree_sha256", {}).get(relative)
                    or not _is_sha256(lineage.get("post_transform_pre_sign_tree_sha256"))
                    or not isinstance(lineage.get("transformations"), list)
                    or not lineage["transformations"]
                    or any(not isinstance(step, dict) or not isinstance(step.get("kind"), str)
                           for step in lineage["transformations"])):
                raise ValueError(f"Invalid {helper} runtime transformation lineage: {relative}")
    if receipt.get("signed_bundle_tree_sha256") != tree_fingerprint(app):
        raise ValueError(f"{helper} signed helper bundle no longer matches its sidecar")
    return receipt
