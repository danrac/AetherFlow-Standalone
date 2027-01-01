#!/usr/bin/env python3
"""Build a fast local AetherFlow test app, optionally as a direct PKG (no DMG)."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import plistlib
import platform
import shlex
import shutil
import stat
import subprocess
import sys
import tempfile

from package_effect_plugin_update import PACKAGES
from package_installer_pipeline_test import (
    build_component_package,
    expand_component_package,
    sha256,
    validate_bundle,
    verify_frame_sandbox_helper,
    verify_package_info,
    verify_roto_sandbox_helper_if_present,
    verify_camera_sandbox_helper_if_present,
)
from helper_provenance import (build_receipt, sidecar_path, tree_fingerprint,
                               verify_bundle_attestation, write_json_atomic)

ROOT = Path(__file__).resolve().parents[1]
VERSION = (ROOT / "APP_VERSION").read_text().strip()
OUT = ROOT / "out/local-test"
PROFILE = OUT / "profile"
GPU_DEFAULT_PROFILE = OUT / "profile-gpu-defaults"
PROFILE_MARKER = ".aetherflow-local-test-profile"
PROFILE_MARKER_CONTENTS = "AetherFlow local test profile v1\n"
APP_NAME = "AetherFlow Studio Local Test.app"
APP = OUT / APP_NAME
PKG = OUT / "AetherFlow Studio Local Test.pkg"
PACKAGE_ID = "org.aetherflow.studio.localtest.installer"
BUNDLE_ID = "org.aetherflow.studio.localtest"
REMOVABLE_VOLUME_USAGE_DESCRIPTION = (
    "AetherFlow needs access to external drives to open and save your projects and media, "
    "load configured local AI models and plug-ins, and use your chosen workspace."
)
MARKER = "LOCAL-TEST-BUILD.json"
CAPTION_PAYLOAD_LIMIT = 350 * 1024 * 1024
CAPTION_ENTRY_LIMIT = 512
FLUX_NODE_WORKER_FILES = (
    "one_to_all_worker.py",
    "one_to_all_media.py",
    "one_to_all_stage.py",
    "one_to_all_core.zip",
    "wan_fastmetal_encode.py",
    "wan_fastmetal_worker.py",
    "wan_fastmetal_sample.py",
    "wan_fastmetal_decode.py",
    "wan_fastmetal_core.zip",

    "wan_node_worker.py",
    "wan_quality_worker.py",
    "flux_node_worker.py",
    "storyboard_flux.py",
    "lineart_pilot.py",
    "flux_image_output.py",
)


def run(*args: str) -> None:
    subprocess.run(args, check=True)


def tree_sha256(root: Path, *, exclude: frozenset[str] = frozenset()) -> str:
    """Hash a source/package tree by relative path and file contents."""
    digest = hashlib.sha256()
    for path in sorted(item for item in root.rglob("*") if item.is_file() and not item.is_symlink()):
        relative_name = path.relative_to(root).as_posix()
        if relative_name in exclude:
            continue
        relative = relative_name.encode("utf-8")
        digest.update(len(relative).to_bytes(8, "little"))
        digest.update(relative)
        with path.open("rb") as source:
            for block in iter(lambda: source.read(1024 * 1024), b""):
                digest.update(block)
    return digest.hexdigest()


def source_sha256() -> str:
    digest = hashlib.sha256()
    for relative in (
        "tools/generation/one_to_all_worker.py",
        "tools/generation/one_to_all_media.py",
        "tools/generation/one_to_all_stage.py",
        "tools/generation/one_to_all_core.zip",
        "tools/generation/wan_fastmetal_encode.py",
        "tools/generation/wan_fastmetal_worker.py",
        "tools/generation/wan_fastmetal_sample.py",
        "tools/generation/wan_fastmetal_decode.py",
        "tools/generation/wan_fastmetal_core.zip",
        "tools/generation/wan_fastmetal_core",
        "APP_VERSION", "Cargo.toml", "Cargo.lock", "build.rs",
        "src", "shaders", "native", "examples/plugins", "vendor/egui-wgpu", "tools/build_local_test.py",
        "tools/generation/wan_quality_worker.py", "tools/generation/wan_node_worker.py", "tools/generation/flux_node_worker.py", "tools/generation/storyboard_flux.py",
        "tools/generation/lineart_pilot.py", "tools/generation/flux_image_output.py",
    ):
        path = ROOT / relative
        if path.is_dir():
            value = tree_sha256(
                path,
                exclude=frozenset({"gpu_sift_features.rs"}) if relative == "src" else frozenset(),
            )
        elif path.is_file():
            value = sha256(path)
        else:
            continue
        encoded = relative.encode("utf-8")
        digest.update(len(encoded).to_bytes(8, "little"))
        digest.update(encoded)
        digest.update(bytes.fromhex(value))
    return digest.hexdigest()


def validation_report_metadata(report_path: Path | None, staged_source_sha256: str) -> dict:
    """Attach only an explicit gate report that names this exact source snapshot."""
    if report_path is None:
        return {"status": "not_attached"}
    report_path = report_path.resolve()
    try:
        report = json.loads(report_path.read_text())
    except (OSError, json.JSONDecodeError) as error:
        raise ValueError(f"Invalid native validation report: {report_path}") from error
    if not isinstance(report, dict):
        raise ValueError("Native validation report must be a JSON object")
    report_source = report.get("source_tree_sha256")
    if report_source != staged_source_sha256:
        raise ValueError("Native validation report source_tree_sha256 does not match staged sources")
    return {
        "status": "attached",
        "report_path": str(report_path),
        "report_sha256": sha256(report_path),
        "source_tree_sha256": report_source,
        "source_scope": report.get("source_scope", report.get("scope")),
    }


def build_binaries() -> None:
    from helper_provenance import source_fingerprint

    camera_source_before = source_fingerprint(ROOT, "camera")
    run("sh", "tools/cargo.sh", "build", "--offline", "--locked", "--release")
    camera_binary = ROOT / "target/release/afs-camera-sandbox"
    if not camera_binary.is_file():
        raise SystemExit(f"Cargo build did not produce the Camera helper: {camera_binary}")
    camera_source_after = source_fingerprint(ROOT, "camera")
    if camera_source_after != camera_source_before:
        raise SystemExit("Camera helper sources changed during the Cargo build")
    receipt = build_receipt(
        ROOT,
        "camera",
        camera_binary,
        build_command=["sh", "tools/cargo.sh", "build", "--offline", "--locked", "--release"],
        toolchain="Cargo release build; rustc version is enrolled by tools/cargo.sh",
    )
    if receipt["source_fingerprint"] != camera_source_after:
        raise SystemExit("Camera helper source fingerprint changed while recording build provenance")
    receipt_path = camera_binary.with_name(camera_binary.name + ".build-provenance.json")
    write_json_atomic(receipt_path, receipt)
    run("sh", "tools/build_movie.sh")


def validate_source_packages() -> None:
    for package in PACKAGES:
        root = ROOT / "examples/plugins" / package
        manifest_path = root / "aetherflow-effect.json"
        if not root.is_dir() or not manifest_path.is_file():
            raise ValueError(f"Missing bundled effect package: {package}")
        manifest = json.loads(manifest_path.read_text())
        if manifest.get("apiVersion") != 1 or not isinstance(manifest.get("id"), str):
            raise ValueError(f"Invalid bundled effect package manifest: {package}")


def prepare_local_test_profile(profile_root: Path | None = None) -> Path:
    """Create only an owned profile directory; never adopt arbitrary user data."""
    profile = profile_root or PROFILE
    OUT.mkdir(parents=True, exist_ok=True)
    if profile.parent.resolve() != OUT.resolve() or profile.is_symlink():
        raise SystemExit(f"Local test profile must be a direct non-symlink child of {OUT}")
    profile.mkdir(parents=True, exist_ok=True)
    marker = profile / PROFILE_MARKER
    if marker.exists():
        if marker.read_text(encoding="ascii") != PROFILE_MARKER_CONTENTS:
            raise SystemExit(f"Refusing to use an unrecognized local test profile: {profile}")
    elif any(profile.iterdir()):
        raise SystemExit(f"Refusing to adopt unmarked profile data: {profile}")
    else:
        marker.write_text(PROFILE_MARKER_CONTENTS, encoding="ascii")
    if profile.resolve() != profile:
        raise SystemExit(f"Local test profile path contains a symlink: {profile}")
    return profile


def local_test_launcher_text(profile: Path, executable: Path, bundle_id: str) -> str:
    """Return a sidecar launcher that applies only this app's marked profile."""
    if not profile.is_absolute() or not executable.is_absolute():
        raise ValueError("local test launcher paths must be absolute")
    if profile.resolve(strict=True) != profile or executable.resolve(strict=True) != executable:
        raise ValueError("local test launcher paths must not contain symlinks")
    marker = profile / PROFILE_MARKER
    q_profile = shlex.quote(str(profile))
    q_marker = shlex.quote(str(marker))
    expected = PROFILE_MARKER_CONTENTS.rstrip("\n")
    q_expected = shlex.quote(expected)
    expected_bytes = len(PROFILE_MARKER_CONTENTS.encode("ascii"))
    q_executable = shlex.quote(str(executable))
    return "\n".join((
        "#!/bin/sh",
        f"# AetherFlow local test launcher v1; bundle={bundle_id}",
        "set -eu",
        f"profile={q_profile}",
        f"marker={q_marker}",
        f"expected={q_expected}",
        f"expected_bytes={expected_bytes}",
        "actual_bytes=$(wc -c < \"$marker\" | tr -d '[:space:]') 2>/dev/null || actual_bytes=0",
        "if [ ! -f \"$marker\" ] || [ \"$actual_bytes\" != \"$expected_bytes\" ] || [ \"$(cat \"$marker\")\" != \"$expected\" ]; then",
        '    echo "AetherFlow local test profile marker is missing or invalid: $profile" >&2',
        "    exit 78",
        "fi",
        f"AETHERFLOW_LOCAL_TEST_PROFILE=\"$profile\" exec {q_executable} \"$@\"",
        "",
    ))


def _launcher_is_exactly_owned(launcher: Path, expected_text: str) -> bool:
    if launcher.is_symlink() or not launcher.is_file() or not os.access(launcher, os.X_OK):
        return False
    try:
        return launcher.read_text(encoding="utf-8") == expected_text
    except (OSError, UnicodeError):
        return False


def write_local_test_launcher(profile: Path, app: Path, bundle_id: str) -> Path:
    """Atomically create a sibling launcher, preserving unowned files."""
    if not app.is_absolute() or app.resolve(strict=True) != app or app.is_symlink():
        raise ValueError("local test app path must be absolute and symlink-free")
    executable = app / "Contents/MacOS/aetherflow-studio"
    text = local_test_launcher_text(profile, executable, bundle_id)
    launcher = app.with_suffix(".command")
    if launcher.exists() or launcher.is_symlink():
        if _launcher_is_exactly_owned(launcher, text):
            return launcher
        raise FileExistsError(f"Refusing to replace an unrecognized local test launcher: {launcher}")
    descriptor, temporary_name = tempfile.mkstemp(
        prefix=f".{launcher.name}.", suffix=".tmp", dir=launcher.parent
    )
    temporary = Path(temporary_name)
    try:
        with os.fdopen(descriptor, "w", encoding="utf-8", newline="\n") as stream:
            stream.write(text)
            stream.flush()
            os.fsync(stream.fileno())
        temporary.chmod(0o755)
        try:
            os.link(temporary, launcher)
        except FileExistsError:
            if _launcher_is_exactly_owned(launcher, text):
                return launcher
            raise FileExistsError(f"Refusing to replace an unrecognized local test launcher: {launcher}")
        return launcher
    finally:
        try:
            temporary.unlink()
        except FileNotFoundError:
            pass


def unique_gpu_test_paths(test_id: str) -> tuple[Path, Path, str, str]:
    """Resolve an explicit, side-by-side GPU test app/profile identity."""
    if (
        not test_id
        or len(test_id) > 32
        or not test_id[0].isascii()
        or not test_id[0].isalnum()
        or any(char not in "abcdefghijklmnopqrstuvwxyz0123456789-" for char in test_id)
        or test_id.endswith("-")
    ):
        raise ValueError("GPU test ID must be lowercase ASCII letters, digits, and internal hyphens")
    suffix = test_id.replace("-", "")
    label = " ".join(part.capitalize() for part in test_id.split("-"))
    return (
        OUT / f"profile-gpu-{test_id}",
        OUT / f"AetherFlow Studio GPU {label} Test.app",
        f"AetherFlow Studio GPU {label} Test.app",
        f"org.aetherflow.studio.gpu{suffix}.localtest",
    )


def resolve_manifest_output(manifest_output: Path | None) -> tuple[Path, bool]:
    """Resolve a per-run receipt path without adopting or escaping the local-test output root."""
    if manifest_output is None:
        return OUT / "build-manifest.json", False
    candidate = manifest_output.expanduser()
    if not candidate.is_absolute():
        candidate = ROOT / candidate
    parent = candidate.parent
    parent_absolute = Path(os.path.abspath(parent))
    if (
        not parent.is_dir()
        or parent_absolute != parent.resolve()
        or parent.resolve() != OUT.resolve()
    ):
        raise ValueError(f"Explicit manifest output must be a direct child of {OUT}")
    if candidate.is_symlink() or candidate.exists():
        raise FileExistsError(f"Refusing to overwrite explicit manifest output: {candidate}")
    return candidate, True


def write_manifest_output(path: Path, manifest: dict, *, fresh: bool) -> None:
    """Write the legacy shared manifest as before, or atomically create a new per-run receipt."""
    data = (json.dumps(manifest, indent=2) + "\n").encode("utf-8")
    if not fresh:
        path.write_bytes(data)
        return
    descriptor, temporary_name = tempfile.mkstemp(
        prefix=f".{path.name}.", suffix=".tmp", dir=path.parent
    )
    temporary = Path(temporary_name)
    try:
        with os.fdopen(descriptor, "wb") as stream:
            stream.write(data)
            stream.flush()
            os.fsync(stream.fileno())
        # Linking a completed temporary file publishes atomically and fails if
        # another process created the requested per-run receipt meanwhile.
        os.link(temporary, path)
        if os.name == "nt":
            # Windows cannot open directories with os.open for POSIX fsync.
            # The file was flushed above and publication still refuses overwrite.
            return
        descriptor_parent = os.open(path.parent, os.O_RDONLY)
        try:
            os.fsync(descriptor_parent)
        finally:
            os.close(descriptor_parent)
    finally:
        try:
            temporary.unlink()
        except FileNotFoundError:
            pass


def stage_sandbox_helper(staging: Path, source: Path | None, helper_name: str, digest_name: str) -> bool:
    """Copy a helper only when its signed bundle proves current-source lineage."""
    if source is None:
        return False
    source = source.expanduser()
    if source.is_symlink():
        raise SystemExit(f"Requested sandbox helper artifact must not be a symlink: {source}")
    source = source.resolve()
    executable = "afs-roto-sandbox" if helper_name == "AetherFlowRotoSandbox.app" else "afs-camera-sandbox"
    helper = "roto" if executable == "afs-roto-sandbox" else "camera"
    source_executable = source / "Contents/MacOS" / executable
    if not source.is_dir() or source.is_symlink() or not source_executable.is_file() or source_executable.is_symlink():
        raise SystemExit(f"Requested sandbox helper artifact is incomplete: {source}")
    provenance = verify_requested_helper(source, helper, executable)
    destination = staging / "Contents/Helpers" / helper_name
    destination.parent.mkdir(parents=True, exist_ok=True)
    if destination.exists():
        raise SystemExit(f"Template unexpectedly already contains requested helper: {destination}")
    shutil.copytree(source, destination, symlinks=True)
    copied_executable = destination / "Contents/MacOS" / executable
    if sha256(copied_executable) != provenance["signed_executable_sha256"]:
        raise SystemExit(f"Copied {helper} helper does not match its signed provenance")
    if tree_fingerprint(destination) != provenance["signed_bundle_tree_sha256"]:
        raise SystemExit(f"Copied {helper} helper bundle differs from its signed provenance")
    app_receipt = staging / "Contents/Resources" / f"{helper}-sandbox-provenance.json"
    if sidecar_path(source).is_file():
        app_receipt.write_bytes(sidecar_path(source).read_bytes())
    else:
        raise SystemExit(f"Requested {helper} helper is missing its external signed sidecar")
    digest = sha256(destination / "Contents/MacOS" / executable)
    (staging / "Contents/Resources" / digest_name).write_text(digest + "\n", encoding="ascii")
    return True


def verify_requested_helper(source: Path | None, helper: str, executable: str) -> dict | None:
    """Preflight current source lineage before profile or staging mutations."""
    if source is None:
        return None
    candidate = source.expanduser()
    if candidate.is_symlink():
        raise SystemExit(f"Requested sandbox helper artifact must not be a symlink: {candidate}")
    candidate = candidate.resolve()
    try:
        return verify_bundle_attestation(candidate, ROOT, helper, f"Contents/MacOS/{executable}")
    except (OSError, ValueError) as error:
        raise SystemExit(f"Requested {helper} helper lacks current build provenance: {error}") from error


def _payload_inventory(root: Path) -> tuple[list[dict], int]:
    entries: list[dict] = []
    total_bytes = 0
    for current, directory_names, file_names in os.walk(root, followlinks=False):
        current_path = Path(current)
        names = sorted(directory_names + file_names)
        for name in names:
            path = current_path / name
            if path.is_symlink():
                raise ValueError("Caption install payload must not contain symbolic links")
            relative = path.relative_to(root).as_posix()
            owner = _caption_component_owner(relative)
            info = path.lstat()
            mode = stat.S_IMODE(info.st_mode)
            if stat.S_ISDIR(info.st_mode):
                entries.append({"path": relative, "kind": "dir", "size": 0, "mode": mode, "sha256": None, "owner": owner})
            elif stat.S_ISREG(info.st_mode):
                total_bytes += info.st_size
                if total_bytes > CAPTION_PAYLOAD_LIMIT:
                    raise ValueError("Caption install payload exceeds the 350 MiB limit")
                digest = hashlib.sha256()
                with path.open("rb") as source:
                    for block in iter(lambda: source.read(1024 * 1024), b""):
                        digest.update(block)
                entries.append({"path": relative, "kind": "file", "size": info.st_size, "mode": mode, "sha256": digest.hexdigest(), "owner": owner})
            else:
                raise ValueError("Caption install payload may contain only regular files and directories")
    entries.sort(key=lambda entry: entry["path"])
    if not entries or len(entries) > CAPTION_ENTRY_LIMIT:
        raise ValueError("Caption install payload has an invalid inventory size")
    return entries, total_bytes


def _caption_component_owner(path: str) -> str:
    """Assign every bundled path explicitly; unknown payload paths fail closed."""
    if path == "models":
        return "shared"
    if path in {"afs-movie", "models/whisper-tiny"} or path.startswith("models/whisper-tiny/"):
        return "transcribe"
    if path == "models/opus-en-es" or path.startswith("models/opus-en-es/"):
        return "translate"
    if (
        path == "afs-language"
        or path.startswith("afs-language/")
        or path == "notices"
        or path.startswith("notices/")
        or path in {
            "dependencies.json",
            "model-sources.json",
            "requirements.lock",
            "faster-whisper-lazy-audio.patch",
        }
    ):
        return "shared"
    raise ValueError(f"Caption install payload path has no component owner: {path}")


def stage_caption_install_payload(staging: Path) -> dict | None:
    """Embed the already-built offline runtime as a separate verified installer source."""
    source = ROOT / "out/language-package"
    if not source.exists():
        return None
    if source.is_symlink() or not source.is_dir():
        raise ValueError("Caption install payload source is not a real directory")
    resources = staging / "Contents/Resources"
    payload = resources / "language-install-payload"
    manifest_path = resources / "language-install-manifest.json"
    if payload.exists() or payload.is_symlink() or manifest_path.exists() or manifest_path.is_symlink():
        raise ValueError("Template unexpectedly already contains a caption install payload")
    shutil.copytree(source, payload, symlinks=True)
    for source_name, destination_name in [
        (ROOT / "native/language/notices", payload / "notices"),
        (ROOT / "native/language/dependencies.json", payload / "dependencies.json"),
        (ROOT / "native/language/model-sources.json", payload / "model-sources.json"),
        (ROOT / "native/language/requirements.lock", payload / "requirements.lock"),
        (ROOT / "native/language/faster-whisper-lazy-audio.patch", payload / "faster-whisper-lazy-audio.patch"),
    ]:
        if destination_name.exists() or destination_name.is_symlink():
            raise ValueError(f"Caption payload provenance name collides with runtime content: {destination_name.name}")
        if source_name.is_dir():
            shutil.copytree(source_name, destination_name, symlinks=True)
        else:
            shutil.copy2(source_name, destination_name)
    entries, total_bytes = _payload_inventory(payload)
    required = {
        "afs-language/afs-language",
        "afs-movie",
        "models/whisper-tiny/config.json",
        "models/whisper-tiny/model.bin",
        "models/whisper-tiny/tokenizer.json",
        "models/whisper-tiny/vocabulary.txt",
        "models/opus-en-es/config.json",
        "models/opus-en-es/model.bin",
        "models/opus-en-es/shared_vocabulary.json",
        "models/opus-en-es/source.spm",
        "models/opus-en-es/target.spm",
    }


    by_path = {entry["path"]: entry for entry in entries}
    if any(path not in by_path or by_path[path]["kind"] != "file" or by_path[path]["size"] == 0 for path in required):
        raise ValueError("Caption install payload is missing a required nonempty runtime component")
    if any(by_path[path]["mode"] & 0o111 == 0 for path in ("afs-language/afs-language", "afs-movie")):
        raise ValueError("Caption install worker/helper permissions are invalid")
    machine = platform.machine().lower()
    target_arch = "aarch64" if machine in {"arm64", "aarch64"} else machine
    manifest = {
        "format": 2,
        "package": "aetherflow-caption-runtime",
        "target_os": "macos",
        "target_arch": target_arch,
        "components": ["transcribe", "translate"],
        "entries": entries,
    }
    manifest_path.write_text(json.dumps(manifest, sort_keys=True, separators=(",", ":")) + "\n", encoding="utf-8")
    copied_entries, copied_bytes = _payload_inventory(payload)
    if copied_entries != entries or copied_bytes != total_bytes:
        raise ValueError("Caption install payload changed during staging")
    return {
        "included": True,
        "entry_count": len(entries),
        "bytes": total_bytes,
        "manifest_sha256": hashlib.sha256(manifest_path.read_bytes()).hexdigest(),
    }


def _flux_node_worker_inventory(root: Path) -> dict[str, dict[str, int | str]]:
    """Hash only the three bounded Python sources imported by the FLUX node."""
    if root.is_symlink() or not root.is_dir():
        raise ValueError("FLUX node source directory is unavailable")
    inventory: dict[str, dict[str, int | str]] = {}
    for name in FLUX_NODE_WORKER_FILES:
        path = root / name
        try:
            info = path.lstat()
        except OSError as error:
            raise ValueError(f"FLUX node source is missing or unavailable: {name}") from error
        if not stat.S_ISREG(info.st_mode) or info.st_size <= 0 or info.st_size > 2 * 1024 * 1024:
            raise ValueError(f"FLUX node source is missing or not a bounded regular file: {name}")
        digest = hashlib.sha256(path.read_bytes()).hexdigest()
        inventory[name] = {"size": info.st_size, "sha256": digest}
    return inventory


def stage_flux_node_worker(staging: Path) -> dict:
    """Bundle and verify the worker and its two imported source modules."""
    resources = staging / "Contents/Resources"
    destination = resources / "generation"
    manifest_path = resources / "flux-node-worker-manifest.json"
    if destination.exists() or destination.is_symlink() or manifest_path.exists() or manifest_path.is_symlink():
        raise ValueError("Template unexpectedly already contains a FLUX node worker")
    source = ROOT / "tools/generation"
    expected = _flux_node_worker_inventory(source)
    destination.mkdir(parents=True)
    for name in FLUX_NODE_WORKER_FILES:
        shutil.copy2(source / name, destination / name)
    actual = _flux_node_worker_inventory(destination)
    if actual != expected:
        raise ValueError("Bundled FLUX worker sources differ from the verified source inventory")
    manifest = {"format": 1, "provider": "flux2-klein-mlx", "entries": expected}
    manifest_path.write_text(json.dumps(manifest, sort_keys=True, separators=(",", ":")) + "\n", encoding="utf-8")
    return {
        "included": True,
        "entries": expected,
        "manifest_sha256": hashlib.sha256(manifest_path.read_bytes()).hexdigest(),
    }


def verify_staged_flux_node_worker(staging: Path, expected: dict) -> None:
    resources = staging / "Contents/Resources"
    manifest_path = resources / "flux-node-worker-manifest.json"
    if manifest_path.is_symlink() or not manifest_path.is_file() or manifest_path.stat().st_size > 8192:
        raise ValueError("FLUX worker manifest is missing or invalid")
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    if manifest != {"format": 1, "provider": "flux2-klein-mlx", "entries": expected["entries"]}:
        raise ValueError("FLUX worker manifest differs from the staged source inventory")
    actual = _flux_node_worker_inventory(resources / "generation")
    if actual != expected["entries"]:
        raise ValueError("FLUX worker source changed after staging")


def remove_previous_generated_app(app_path: Path = APP, bundle_id: str = BUNDLE_ID) -> None:
    if not app_path.exists():
        return
    marker_path = app_path / "Contents/Resources" / MARKER
    try:
        marker = json.loads(marker_path.read_text())
    except (OSError, json.JSONDecodeError) as error:
        raise SystemExit(f"Refusing to replace unrecognized test app: {app_path}") from error
    if marker.get("scope") != "AetherFlow local test staging" or marker.get("bundle_id") != bundle_id:
        raise SystemExit(f"Refusing to replace unrecognized test app: {app_path}")
    shutil.rmtree(app_path)


def validate_movie_helper(path: Path) -> Path:
    """Validate and canonicalize an explicitly selected movie helper before staging side effects."""
    candidate = path.expanduser()
    if candidate.is_symlink() or not candidate.is_file():
        raise SystemExit(f"Explicit movie helper must be an existing regular file: {candidate}")
    return candidate.resolve()


def require_camera_helper(staging: Path) -> dict:
    """Fail closed for tracking-enabled packages, including bespoke reviews.

    Run after staging and again after signing. The runtime and entitlements
    use the normal installer verifier; the current-source attestation is
    independently checked by the regular staging contract.
    """
    helper = staging / "Contents/Helpers/AetherFlowCameraSandbox.app"
    attestation = staging / "Contents/Resources/camera-sandbox-provenance.json"
    try:
        verify_bundle_attestation(helper, ROOT, "camera",
                                  "Contents/MacOS/afs-camera-sandbox", attestation)
        result = verify_camera_sandbox_helper_if_present(staging)
    except (OSError, ValueError) as error:
        raise SystemExit(f"Tracking-enabled build has no verified current Camera helper: {error}") from error
    if not result:
        raise SystemExit("Tracking-enabled build requires the signed strict Camera sandbox helper")
    return result


def stage_app(
    roto_helper_app: Path | None = None,
    camera_helper_app: Path | None = None,
    include_caption_install_payload: bool = False,
    profile_root: Path | None = None,
    app_destination: Path = APP,
    app_name: str = APP_NAME,
    bundle_id: str = BUNDLE_ID,
    validation_report_path: Path | None = None,
    manifest_output: Path | None = None,
    movie_helper_app: Path | None = None,
    template_app: Path | None = None,
    require_camera: bool = False,
) -> dict:
    if sys.platform != "darwin":
        raise SystemExit("The local macOS test app can only be staged on macOS")
    movie_helper = validate_movie_helper(movie_helper_app) if movie_helper_app is not None else None
    manifest_path, fresh_manifest = resolve_manifest_output(manifest_output)
    verify_requested_helper(roto_helper_app, "roto", "afs-roto-sandbox")
    if require_camera and camera_helper_app is None:
        raise SystemExit("Tracking-enabled build requires --camera-helper-app")
    verify_requested_helper(camera_helper_app, "camera", "afs-camera-sandbox")
    profile = prepare_local_test_profile(profile_root)
    base = template_app or OUT.parent / "prototype" / f"AetherFlow External Effects {VERSION} Sandboxed Test.app"
    if not base.is_dir():
        raise SystemExit(f"Missing packaged resource template: {base}")
    validate_source_packages()
    OUT.mkdir(parents=True, exist_ok=True)

    with tempfile.TemporaryDirectory(prefix="aetherflow-local-stage-", dir=OUT) as temporary:
        staging = Path(temporary) / app_name
        subprocess.run(["/bin/cp", "-cRP", str(base), str(staging)], check=True)
        roto_included = stage_sandbox_helper(
            staging, roto_helper_app, "AetherFlowRotoSandbox.app", "roto-sandbox-helper.sha256"
        )
        camera_included = stage_sandbox_helper(
            staging, camera_helper_app, "AetherFlowCameraSandbox.app", "camera-sandbox-helper.sha256"
        )
        effects = staging / "Contents/Resources/Effects"
        if effects.exists():
            shutil.rmtree(effects)
        effects.mkdir(parents=True)
        for package in PACKAGES:
            shutil.copytree(
                ROOT / "examples/plugins" / package,
                effects / package,
                symlinks=True,
                ignore=shutil.ignore_patterns("test_worker.py", "__pycache__"),
            )
        notices = staging / "Contents/Resources/Notices/egui-wgpu"
        notices.mkdir(parents=True, exist_ok=True)
        for filename in ("LICENSE-MIT", "LICENSE-APACHE", "AETHERFLOW-PATCH.md"):
            shutil.copy2(ROOT / "vendor/egui-wgpu" / filename, notices / filename)
        caption_payload = stage_caption_install_payload(staging) if include_caption_install_payload else None
        flux_node_worker = stage_flux_node_worker(staging)

        macos = staging / "Contents/MacOS"
        for executable in ("aetherflow-studio", "afs-bridge", "afs-movie"):
            source = (
                movie_helper
                if executable == "afs-movie" and movie_helper is not None
                else ROOT / "target/release" / executable
            )
            if not source.is_file():
                raise SystemExit(f"Missing release executable: {source}")
            destination = macos / executable
            candidate = destination.with_suffix(".new")
            shutil.copy2(source, candidate)
            candidate.replace(destination)

        info = staging / "Contents/Info.plist"
        plist = plistlib.loads(info.read_bytes())
        plist.update(
            CFBundleIdentifier=bundle_id,
            CFBundleName=app_name.removesuffix(".app"),
            CFBundleDisplayName=app_name.removesuffix(".app"),
            CFBundleShortVersionString=VERSION,
            CFBundleVersion=VERSION.replace(".", ""),
            NSRemovableVolumesUsageDescription=REMOVABLE_VOLUME_USAGE_DESCRIPTION,
        )
        info.write_bytes(plistlib.dumps(plist))
        (staging / "Contents/PkgInfo").write_bytes(b"APPLAETH")
        (staging / "Contents/Resources" / MARKER).write_text(
            json.dumps({"scope": "AetherFlow local test staging", "bundle_id": bundle_id}, indent=2) + "\n"
        )

        ids = validate_bundle(staging, VERSION)
        if len(ids) != len(PACKAGES):
            raise ValueError("Staged plugin count does not match the built-in package catalog")
        run("/usr/bin/codesign", "--force", "--sign", "-", str(staging))
        run("/usr/bin/codesign", "--verify", "--deep", "--strict", str(staging))
        if roto_included:
            verify_bundle_attestation(
                staging / "Contents/Helpers/AetherFlowRotoSandbox.app", ROOT, "roto",
                "Contents/MacOS/afs-roto-sandbox",
                staging / "Contents/Resources/roto-sandbox-provenance.json",
            )
        if camera_included:
            verify_bundle_attestation(
                staging / "Contents/Helpers/AetherFlowCameraSandbox.app", ROOT, "camera",
                "Contents/MacOS/afs-camera-sandbox",
                staging / "Contents/Resources/camera-sandbox-provenance.json",
            )
        if caption_payload is not None:
            payload_root = staging / "Contents/Resources/language-install-payload"
            caption_manifest_path = staging / "Contents/Resources/language-install-manifest.json"
            manifest_data = json.loads(caption_manifest_path.read_text(encoding="utf-8"))
            current_entries, current_bytes = _payload_inventory(payload_root)
            if current_entries != manifest_data["entries"] or current_bytes != caption_payload["bytes"]:
                raise ValueError("Caption install payload changed during app sealing")
        verify_staged_flux_node_worker(staging, flux_node_worker)
        verify_frame_sandbox_helper(staging)
        roto = verify_roto_sandbox_helper_if_present(staging)
        camera = verify_camera_sandbox_helper_if_present(staging)
        if roto_included and not roto:
            raise ValueError("Requested Roto sandbox helper was not present after staging")
        if require_camera:
            require_camera_helper(staging)
        if camera_included and not camera:
            raise ValueError("Requested Camera sandbox helper was not present after staging")

        remove_previous_generated_app(app_destination, bundle_id)
        shutil.move(str(staging), str(app_destination))

    launcher = write_local_test_launcher(profile, app_destination, bundle_id)
    source_digest = source_sha256()
    manifest = {
        "scope": "local test staging; not a release",
        "version": VERSION,
        "bundle_id": bundle_id,
        "app": str(app_destination),
        "local_test_profile": str(profile),
        "launch_environment": {"AETHERFLOW_LOCAL_TEST_PROFILE": str(profile)},
        "launcher": str(launcher),
        "main_executable_sha256": sha256(app_destination / "Contents/MacOS/aetherflow-studio"),
        "executables_sha256": {
            name: sha256(app_destination / "Contents/MacOS" / name)
            for name in ("aetherflow-studio", "afs-bridge", "afs-movie")
        },
        "source_tree_sha256": source_digest,
        "bundled_plugin_count": len(ids),
        "plugin_ids": ids,
        "plugin_tree_sha256": {
            package: tree_sha256(ROOT / "examples/plugins" / package)
            for package in PACKAGES
        },
        "helper_executables_sha256": {
            path.relative_to(app_destination).as_posix(): sha256(path)
            for path in sorted((app_destination / "Contents/Helpers").rglob("*"))
            if path.is_file() and os.access(path, os.X_OK) and path.name.startswith("afs-")
        } if (app_destination / "Contents/Helpers").exists() else {},
        "helper_build_provenance_sha256": {
            helper: sha256(staging_receipt)
            for helper in ("roto", "camera")
            if (staging_receipt := app_destination / "Contents/Resources" / f"{helper}-sandbox-provenance.json").is_file()
        },
        "native_validation": validation_report_metadata(validation_report_path, source_digest),
        "signature": "ad-hoc",
        "sandbox_helpers": {
            "frame": "verified",
            "roto": "verified" if roto else "not included",
            "camera": "verified" if camera else "not included",
        },
        "caption_install_payload": caption_payload or {"included": False},
        "flux_node_worker": flux_node_worker,
    }
    write_manifest_output(manifest_path, manifest, fresh=fresh_manifest)
    return manifest


def build_pkg() -> None:
    if PKG.exists():
        PKG.unlink()
    with tempfile.TemporaryDirectory(prefix="aetherflow-local-pkg-") as temporary:
        root = Path(temporary)
        payload = root / "root"
        payload.mkdir()
        shutil.copytree(APP, payload / APP_NAME, symlinks=True)
        component_plist = root / "components.plist"
        build_component_package(payload, PKG, component_plist, VERSION, PACKAGE_ID, APP_NAME)

        expanded = root / "expanded"
        packaged_app = expand_component_package(PKG, expanded, APP_NAME)
        verify_package_info(expanded / "PackageInfo", VERSION, PACKAGE_ID, APP_NAME, BUNDLE_ID)
        run("/usr/bin/codesign", "--verify", "--deep", "--strict", str(packaged_app))
        verify_frame_sandbox_helper(packaged_app)
        packaged_roto = verify_roto_sandbox_helper_if_present(packaged_app)
        packaged_camera = verify_camera_sandbox_helper_if_present(packaged_app)
        if (APP / "Contents/Helpers/AetherFlowRotoSandbox.app").exists() != bool(packaged_roto):
            raise ValueError("Direct PKG payload lost the staged Roto sandbox helper")
        if (APP / "Contents/Helpers/AetherFlowCameraSandbox.app").exists() != bool(packaged_camera):
            raise ValueError("Direct PKG payload lost the staged Camera sandbox helper")
        if sha256(packaged_app / "Contents/MacOS/aetherflow-studio") != sha256(APP / "Contents/MacOS/aetherflow-studio"):
            raise ValueError("Direct PKG payload differs from the staged test app")
        for helper in ("AetherFlowRotoSandbox.app", "AetherFlowCameraSandbox.app"):
            staged_helper = APP / "Contents/Helpers" / helper
            packaged_helper = packaged_app / "Contents/Helpers" / helper
            if staged_helper.exists() and sha256(staged_helper / "Contents/MacOS" / (
                "afs-roto-sandbox" if helper.startswith("AetherFlowRoto") else "afs-camera-sandbox"
            )) != sha256(packaged_helper / "Contents/MacOS" / (
                "afs-roto-sandbox" if helper.startswith("AetherFlowRoto") else "afs-camera-sandbox"
            )):
                raise ValueError(f"Direct PKG payload differs from staged helper: {helper}")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--template-app", type=Path, help="explicit previous model-free resource template when updating app versions")
    parser.add_argument("--skip-build", action="store_true", help="stage the existing target/release binaries")
    parser.add_argument(
        "--movie-helper",
        type=Path,
        help="explicit afs-movie executable to embed instead of target/release/afs-movie",
    )
    parser.add_argument(
        "--fresh-gpu-profile",
        action="store_true",
        help="stage with a new isolated profile for GPU-default acceptance, preserving the existing local profile",
    )
    parser.add_argument(
        "--gpu-test-id",
        help="stage to a unique side-by-side app/profile, for example resources",
    )
    parser.add_argument("--pkg", action="store_true", help="also create and verify a direct PKG; no DMG")
    parser.add_argument(
        "--validation-report",
        type=Path,
        help="JSON report with source_tree_sha256 and scope/results, attached only when its source hash matches this staging tree",
    )
    parser.add_argument(
        "--manifest-output",
        type=Path,
        help="atomically create a new per-run build receipt directly under out/local-test; refuses existing paths",
    )
    parser.add_argument("--roto-helper-app", type=Path, help="built AetherFlowRotoSandbox.app artifact to include and verify")
    parser.add_argument("--camera-helper-app", type=Path, help="built AetherFlowCameraSandbox.app artifact to include and verify")
    parser.add_argument(
        "--with-caption-install-payload",
        action="store_true",
        help="include the existing verified offline caption runtime as an optional Install source",
    )
    parser.add_argument("--require-camera-helper", action="store_true",
                        help="tracking-enabled review: fail unless exact strict Camera helper verifies")
    parser.add_argument(
        "--require-sandbox-helpers", action="store_true",
        help="fail unless both strict Camera and Roto helper artifacts are supplied and verified",
    )
    args = parser.parse_args()
    if args.fresh_gpu_profile and args.gpu_test_id:
        parser.error("--fresh-gpu-profile and --gpu-test-id are mutually exclusive")
    if args.require_sandbox_helpers and (args.roto_helper_app is None or args.camera_helper_app is None):
        parser.error("--require-sandbox-helpers requires both --roto-helper-app and --camera-helper-app")
    if args.require_camera_helper and args.camera_helper_app is None:
        parser.error("--require-camera-helper requires --camera-helper-app")
    movie_helper = None
    if args.movie_helper is not None:
        try:
            movie_helper = validate_movie_helper(args.movie_helper)
        except SystemExit as error:
            parser.error(str(error))
    try:
        manifest_path, fresh_manifest = resolve_manifest_output(args.manifest_output)
    except (ValueError, FileExistsError) as error:
        parser.error(str(error))
    if not args.skip_build:
        build_binaries()
    if args.gpu_test_id:
        try:
            profile_root, app_destination, app_name, bundle_id = unique_gpu_test_paths(args.gpu_test_id)
        except ValueError as error:
            parser.error(str(error))
        if profile_root.exists() or app_destination.exists():
            raise SystemExit("Refusing to reuse an existing unique GPU test app or profile")
    elif args.fresh_gpu_profile:
        profile_root = GPU_DEFAULT_PROFILE
        app_destination = OUT / "AetherFlow Studio GPU Defaults Test.app"
        app_name = app_destination.name
        bundle_id = "org.aetherflow.studio.gpudefaults.localtest"
    else:
        profile_root = PROFILE
        app_destination = APP
        app_name = APP_NAME
        bundle_id = BUNDLE_ID
    result = stage_app(
        args.roto_helper_app,
        args.camera_helper_app,
        args.with_caption_install_payload,
        profile_root,
        app_destination,
        app_name,
        bundle_id,
        args.validation_report,
        manifest_path if fresh_manifest else None,
        movie_helper_app=movie_helper,
        template_app=args.template_app,
        require_camera=args.require_camera_helper or args.require_sandbox_helpers,
    )
    if args.pkg:
        build_pkg()
        result["package"] = str(PKG)
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
