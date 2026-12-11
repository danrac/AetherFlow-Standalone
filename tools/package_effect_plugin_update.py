#!/usr/bin/env python3
"""Create a local signed test app with enrolled GPU effects and worker packages."""
from __future__ import annotations

import hashlib
import argparse
import base64
import json
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import sys
import tempfile
from urllib.parse import urlsplit

ROOT = Path(__file__).resolve().parents[1]
from helper_provenance import sidecar_path, tree_fingerprint, verify_bundle_attestation
DEFAULT_OUT = ROOT / "out/prototype"
BASE = DEFAULT_OUT / "AetherFlow Effects Properties 1.02.14.app"
VERSION = (ROOT / "APP_VERSION").read_text().strip()
SANDBOX_WORKERS = tuple(
    tuple(line.split("|"))
    for line in (ROOT / "native/sandbox/workers.tsv").read_text().splitlines()
    if line.strip() and not line.lstrip().startswith("#")
)
FRAME_PACKAGES = tuple(worker[1] for worker in SANDBOX_WORKERS)
GPU_EFFECTS = tuple(
    tuple(line.split("|"))
    for line in (ROOT / "native/gpu/effects.tsv").read_text().splitlines()
    if line.strip() and not line.lstrip().startswith("#")
)
GPU_PACKAGES = tuple(effect[1] for effect in GPU_EFFECTS)
PACKAGES = FRAME_PACKAGES + GPU_PACKAGES + ("camera-solver-job", "roto-brush")


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


SPARKLE_ENV = (
    "AETHERFLOW_SPARKLE_FRAMEWORK_DIR",
    "AETHERFLOW_SPARKLE_FEED_URL",
    "AETHERFLOW_SPARKLE_PUBLIC_KEY",
)


def linked_sparkle(executable: Path) -> tuple[bool, str]:
    output = subprocess.run(
        ["/usr/bin/otool", "-L", str(executable)], check=True, capture_output=True, text=True
    ).stdout
    return "Sparkle.framework/Versions/" in output, output


def verify_sparkle_binary_config(feed: str, public_key: str, link_output: str, binary_strings: str) -> None:
    if "Sparkle.framework/Versions/" not in link_output or "@rpath/Sparkle.framework/Versions/" not in link_output:
        raise SystemExit("Configured Sparkle build is missing its relocatable framework linkage")
    if feed not in binary_strings or public_key not in binary_strings:
        raise SystemExit("Sparkle feed/key differ from the values compiled into Studio")


def sparkle_configuration(environment: dict[str, str], executable: Path) -> dict | None:
    values = [environment.get(name) for name in SPARKLE_ENV]
    if all(value is None for value in values):
        is_linked, _output = linked_sparkle(executable)
        if is_linked:
            raise SystemExit("Studio links Sparkle but packaging configuration is absent")
        return None
    if any(value is None or not value for value in values):
        raise SystemExit("Sparkle packaging requires framework directory, HTTPS feed, and public key together")
    framework_value, feed, public_key = values
    validate_sparkle_policy(feed, public_key)
    is_linked, link_output = linked_sparkle(executable)
    strings = subprocess.run(
        ["/usr/bin/strings", str(executable)], check=True, capture_output=True
    ).stdout
    try:
        binary_strings = strings.decode("ascii")
    except UnicodeDecodeError:
        # `strings` should normally emit ASCII tokens; binary noise is ignored.
        binary_strings = strings.decode("ascii", errors="ignore")
    verify_sparkle_binary_config(feed, public_key, link_output if is_linked else "", binary_strings)
    framework_path = Path(framework_value).expanduser().resolve()
    framework = framework_path if framework_path.name == "Sparkle.framework" else framework_path / "Sparkle.framework"
    if not framework.is_dir():
        raise SystemExit(f"Missing pinned Sparkle framework: {framework}")
    cache = framework.parent
    subprocess.run(
        [sys.executable, str(ROOT / "tools/fetch_sparkle.py"), "--verify-cache", str(cache)],
        check=True,
    )
    subprocess.run(["/usr/bin/codesign", "--verify", "--deep", "--strict", str(framework)], check=True)
    return {"framework": framework, "feed_url": feed, "public_key": public_key}


def validate_sparkle_policy(feed: str, public_key: str) -> None:
    parsed = urlsplit(feed)
    try:
        port = parsed.port
    except ValueError as error:
        raise SystemExit("Sparkle feed has an invalid port") from error
    if (
        not feed.isascii()
        or any(ord(character) < 0x21 or ord(character) == 0x7F for character in feed)
        or "\\" in feed
        or parsed.scheme != "https"
        or not parsed.hostname
        or parsed.username
        or parsed.password
        or parsed.fragment
        or (port is not None and not 1 <= port <= 65535)
    ):
        raise SystemExit("Sparkle feed must be a credential-free HTTPS URL with a host")
    try:
        decoded_key = base64.b64decode(public_key, validate=True)
    except (ValueError, base64.binascii.Error) as error:
        raise SystemExit("Sparkle public key must be canonical base64") from error
    if len(decoded_key) != 32 or base64.b64encode(decoded_key).decode("ascii") != public_key:
        raise SystemExit("Sparkle public key must encode exactly 32 canonical bytes")


def apply_sparkle_info(plist: dict, sparkle: dict | None) -> None:
    keys = (
        "SUFeedURL", "SUPublicEDKey", "SUEnableAutomaticChecks",
        "SUAutomaticallyUpdate", "SUAllowsAutomaticUpdates",
    )
    if sparkle is None:
        for key in keys:
            plist.pop(key, None)
        return
    plist.update(
        SUFeedURL=sparkle["feed_url"],
        SUPublicEDKey=sparkle["public_key"],
        SUEnableAutomaticChecks=True,
        SUAutomaticallyUpdate=False,
        SUAllowsAutomaticUpdates=False,
    )


def verify_entitlements(path: Path, expected: dict[str, bool]) -> None:
    result = subprocess.run(
        ["/usr/bin/codesign", "--display", "--entitlements", ":-", str(path)],
        check=True, capture_output=True,
    )
    actual = plistlib.loads(result.stdout)
    if actual != expected:
        raise SystemExit(f"Unexpected sandbox entitlements for {path}: {actual!r}")


def validate_roto_bundle_metadata(metadata: dict, enrolled_model: dict) -> None:
    """Keep the packaging verifier aligned with the broker's v3 policy."""
    if (
        metadata.get("bundle_identifier") != "org.aetherflow.RotoSandbox"
        or metadata.get("strict_mode") != "mps-only-stdio-broker-v3"
        or metadata.get("model_sha256") != enrolled_model.get("sha256")
        or (metadata.get("model_included") is False
            and metadata.get("external_model_transport") != "stdio-checkpoint-v1")
    ):
        raise SystemExit("Roto helper metadata does not match the broker policy")


def verify_roto_helper_bundle(app: Path) -> dict:
    contents = app / "Contents"
    resources = contents / "Resources"
    helper = contents / "MacOS/afs-roto-sandbox"
    worker = resources / "afs-roto/afs-roto"
    model = resources / "roto-model/sam2.1_hiera_small.pt"
    bundle_manifest = resources / "roto-sandbox-bundle.json"
    model_manifest = resources / "roto-model/model-manifest.json"
    info_path = contents / "Info.plist"
    try:
        info = plistlib.loads(info_path.read_bytes())
        metadata = json.loads(bundle_manifest.read_text())
        enrolled_model = json.loads(model_manifest.read_text())
    except (OSError, plistlib.InvalidFileException, json.JSONDecodeError) as error:
        raise SystemExit(f"Invalid Roto helper package: {app}: {error}") from error
    if info.get("CFBundleIdentifier") != "org.aetherflow.RotoSandbox":
        raise SystemExit("Roto helper bundle identifier does not match the broker")
    if "helper_sha256" in metadata:
        raise SystemExit(
            "Roto helper manifest must not embed its own executable hash; "
            "the host app's sealed Resources enrollment is authoritative"
        )
    if model_manifest.read_bytes() != (ROOT / "native/roto/model-manifest.json").read_bytes():
        raise SystemExit("Roto helper model manifest differs from the enrolled manifest")
    model_included = metadata.get("model_included", True)
    if not isinstance(model_included, bool):
        raise SystemExit("Roto model_included must be a boolean")
    if not model_included and (model.exists() or model.is_symlink()):
        raise SystemExit("Model-free Roto helper unexpectedly contains a checkpoint")
    required_files = [("helper", helper), ("worker", worker)]
    if model_included:
        required_files.append(("model", model))
    for label, path in required_files:
        if not path.is_file() or path.is_symlink():
            raise SystemExit(f"Roto helper {label} must be a regular packaged file")
        expected = metadata.get(f"{label}_sha256")
        actual = sha256(path)
        # The helper executable hash lives in the host app's sealed Resources,
        # not in its own nested bundle, and is verified as a post-sign invariant.
        if label != "helper" and (not isinstance(expected, str) or actual != expected):
            raise SystemExit(f"Roto helper {label} hash does not match its package manifest")
        if label == "helper":
            metadata["helper_sha256"] = actual
            host_contents = app.parent.parent if app.parent.name == "Helpers" else None
            if host_contents is not None:
                try:
                    enrolled = (host_contents / "Resources/roto-sandbox-helper.sha256").read_text().strip()
                except OSError as error:
                    raise SystemExit("Host app is missing the Roto helper enrollment digest") from error
                if enrolled != actual:
                    raise SystemExit("Roto helper hash differs from the host app enrollment digest")
    validate_roto_bundle_metadata(metadata, enrolled_model)
    subprocess.run(
        ["/usr/bin/codesign", "--verify", "--strict", "--deep", str(app)],
        check=True, timeout=180,
    )
    app_sandbox = {"com.apple.security.app-sandbox": True}
    inherited_sandbox = {
        "com.apple.security.app-sandbox": True,
        "com.apple.security.inherit": True,
    }
    verify_entitlements(app, app_sandbox)
    verify_entitlements(helper, app_sandbox)
    verify_entitlements(worker, inherited_sandbox)
    return metadata


def verify_camera_helper_bundle(app: Path) -> dict:
    contents = app / "Contents"
    helper = contents / "Helpers/AetherFlowCameraSandbox.app"
    helper_contents = helper / "Contents"
    helper_binary = helper_contents / "MacOS/afs-camera-sandbox"
    runtime_manifest_path = helper_contents / "Resources/OpenMVG/MANIFEST.json"
    info_path = helper_contents / "Info.plist"
    try:
        info = plistlib.loads(info_path.read_bytes())
        manifest = json.loads(runtime_manifest_path.read_text())
    except (OSError, plistlib.InvalidFileException, json.JSONDecodeError) as error:
        raise SystemExit(f"Invalid Camera sandbox helper: {helper}: {error}") from error
    if info.get("CFBundleIdentifier") != "org.aetherflow.CameraSandbox" or manifest.get("bundle_identifier") != "org.aetherflow.CameraSandbox" or manifest.get("protocol") != 1:
        raise SystemExit("Camera sandbox helper identity/protocol is invalid")
    files = manifest.get("files")
    if not isinstance(files, dict) or not files:
        raise SystemExit("Camera OpenMVG resource inventory is missing")
    for relative, expected in files.items():
        rel = Path(relative)
        if rel.is_absolute() or any(part in (".", "..") for part in rel.parts):
            raise SystemExit("Camera runtime manifest contains an unsafe path")
        path = helper_contents / "Resources/OpenMVG" / rel
        if not path.is_file() or path.is_symlink() or sha256(path) != expected:
            raise SystemExit(f"Camera OpenMVG resource hash mismatch: {relative}")
    enrolled_path = contents / "Resources/camera-sandbox-helper.sha256"
    try:
        enrolled = enrolled_path.read_text().strip()
    except OSError as error:
        raise SystemExit("Host app is missing Camera helper hash enrollment") from error
    helper_hash = sha256(helper_binary)
    if enrolled != helper_hash:
        raise SystemExit("Camera helper hash differs from the host app enrollment")
    subprocess.run(["/usr/bin/codesign", "--verify", "--strict", "--deep", str(helper)], check=True, timeout=180)
    verify_entitlements(helper, {"com.apple.security.app-sandbox": True})
    verify_entitlements(helper_binary, {"com.apple.security.app-sandbox": True})
    child_entitlements = {"com.apple.security.app-sandbox": True, "com.apple.security.inherit": True}
    for relative in files:
        if relative.startswith("bin/"):
            verify_entitlements(helper_contents / "Resources/OpenMVG" / relative, child_entitlements)
    manifest["helper_sha256"] = helper_hash
    return manifest


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--output-dir",
        type=Path,
        default=DEFAULT_OUT,
        help="directory for the test app and manifest (default: out/prototype)",
    )
    parser.add_argument(
        "--roto-helper-app", type=Path,
        help="include a separately built and verified MPS-only Roto sandbox helper app",
    )
    parser.add_argument(
        "--camera-helper-app", type=Path,
        help="include the separately built and verified App Sandbox OpenMVG helper app",
    )
    args = parser.parse_args()
    output_dir = args.output_dir.expanduser().resolve()
    roto_helper_source = args.roto_helper_app.expanduser().resolve() if args.roto_helper_app else None
    camera_helper_source = args.camera_helper_app.expanduser().resolve() if args.camera_helper_app else None
    app = output_dir / f"AetherFlow External Effects {VERSION} Sandboxed Test.app"
    report_path = output_dir / f"external-effects-{VERSION}-sandboxed-test-manifest.json"
    if sys.platform != "darwin":
        raise SystemExit("This local application bundle requires macOS")
    report = json.loads((ROOT / "out/validation-report.json").read_text())
    if report.get("status") != "pass":
        raise SystemExit("Run tools/validate.py successfully before packaging")
    if not BASE.is_dir():
        raise SystemExit(f"Missing base bundle: {BASE}")
    roto_metadata = verify_roto_helper_bundle(roto_helper_source) if roto_helper_source else None
    helper_provenance = {}
    if camera_helper_source is not None and not camera_helper_source.is_dir():
        raise SystemExit(f"Missing Camera helper app: {camera_helper_source}")
    for helper, source, executable in (
        ("roto", roto_helper_source, "afs-roto-sandbox"),
        ("camera", camera_helper_source, "afs-camera-sandbox"),
    ):
        if source is not None:
            try:
                helper_provenance[helper] = verify_bundle_attestation(
                    source, ROOT, helper, f"Contents/MacOS/{executable}"
                )
            except (OSError, ValueError) as error:
                raise SystemExit(f"Refusing stale or unproven {helper} helper: {error}") from error
    if app.exists():
        raise SystemExit(f"Preserving existing bundle: {app}")
    if report_path.exists():
        raise SystemExit(f"Preserving existing report: {report_path}")
    output_dir.mkdir(parents=True, exist_ok=True)

    manifests = {}
    for package in PACKAGES:
        source = ROOT / "examples/plugins" / package
        manifest_path = source / "aetherflow-effect.json"
        if not source.is_dir() or not manifest_path.is_file():
            raise SystemExit(f"Missing external effect package: {package}")
        manifest = json.loads(manifest_path.read_text())
        if manifest.get("apiVersion") != 1 or manifest.get("id") in manifests:
            raise SystemExit(f"Invalid or duplicate external package: {package}")
        manifests[manifest["id"]] = package
        implementation = manifest.get("implementation", {})
        implementation_kind = implementation.get("kind")
        if implementation_kind not in {
            "worker.stdio.v1", "worker.stdio.persistent.v1", "worker.job.stdio.v1",
            "gpu.compute.wgsl.v1", "gpu.render.particles.v1",
        }:
            raise SystemExit(f"Unsupported package implementation in {package}")
        if implementation_kind in {"gpu.compute.wgsl.v1", "gpu.render.particles.v1"}:
            descriptor = manifest.get("gpu")
            common_gpu_invalid = (
                implementation.get("version") != 1
                or implementation.get("command") != ""
                or implementation.get("args") != []
                or not isinstance(descriptor, dict)
                or not isinstance(descriptor.get("shaderPath"), str)
                or Path(descriptor["shaderPath"]).name != descriptor["shaderPath"]
                or "\\" in descriptor["shaderPath"]
                or ".." in descriptor["shaderPath"]
                or not descriptor["shaderPath"].endswith(".wgsl")
            )
            if common_gpu_invalid:
                raise SystemExit(f"Invalid GPU compute descriptor in {package}")
            if implementation_kind == "gpu.compute.wgsl.v1":
                if descriptor.get("abi") != "rgba32f-effect.v1" or descriptor.get("entryPoint") != "main" or descriptor.get("workgroupSize") != [8, 8, 1] or "vertexEntryPoint" in descriptor or "fragmentEntryPoint" in descriptor:
                    raise SystemExit(f"Invalid GPU compute descriptor in {package}")
                passes = descriptor.get("passes", [])
                if (
                    not isinstance(passes, list)
                    or len(passes) > 8
                    or any(not isinstance(name, str) or not name.isidentifier() for name in passes)
                ):
                    raise SystemExit(f"Invalid GPU pass list in {package}")
            elif (
                manifest.get("id") != "com.aetherflow.builtin.particles"
                or descriptor.get("abi") != "rgba32f-particles.v1"
                or descriptor.get("vertexEntryPoint") != "vs_main"
                or descriptor.get("fragmentEntryPoint") != "fs_main"
                or any(name in descriptor for name in ("entryPoint", "workgroupSize", "passes"))
            ):
                raise SystemExit(f"Invalid GPU particle render descriptor in {package}")
            shader_path = source / descriptor["shaderPath"]
            if not shader_path.is_file() or shader_path.is_symlink() or shader_path.stat().st_size > 256 * 1024:
                raise SystemExit(f"Missing, linked, or oversized GPU shader in {package}")
        elif "gpu" in manifest:
            raise SystemExit(f"Non-GPU package declares GPU shader metadata in {package}")
        for argument in implementation.get("args", []):
            if argument.endswith(".py") and (Path(argument).name != argument or not (source / argument).is_file()):
                raise SystemExit(f"Missing or unsafe worker entry point in {package}: {argument}")

    subprocess.run(["/bin/cp", "-cRP", str(BASE), str(app)], check=True)
    try:
        for name in ("aetherflow-studio", "afs-bridge", "afs-movie"):
            target = app / "Contents/MacOS" / name
            temporary = target.with_suffix(".new")
            shutil.copy2(ROOT / "target/release" / name, temporary)
            temporary.replace(target)

        sparkle = sparkle_configuration(os.environ, app / "Contents/MacOS/aetherflow-studio")
        packaged_sparkle_path = app / "Contents/Frameworks/Sparkle.framework"
        if sparkle is None and packaged_sparkle_path.exists():
            raise SystemExit("Base app contains Sparkle.framework but the current build is not configured for Sparkle")
        if sparkle is not None:
            framework_destination = packaged_sparkle_path
            if framework_destination.exists():
                raise SystemExit(f"Preserving existing Sparkle framework: {framework_destination}")
            framework_destination.parent.mkdir(parents=True, exist_ok=True)
            shutil.copytree(sparkle["framework"], framework_destination, symlinks=True)
            subprocess.run(
                ["/usr/bin/codesign", "--verify", "--deep", "--strict", str(framework_destination)],
                check=True,
            )
            (app / "Contents/Resources/Sparkle-LICENSE.txt").write_bytes(
                (ROOT / "native/updater/Sparkle-LICENSE.txt").read_bytes()
            )
            (app / "Contents/Resources/Sparkle-PROVENANCE.md").write_bytes(
                (ROOT / "native/updater/Sparkle-2.10.0-PROVENANCE.md").read_bytes()
            )

        if roto_helper_source is not None:
            roto_destination = app / "Contents/Helpers/AetherFlowRotoSandbox.app"
            if roto_destination.exists():
                raise SystemExit(f"Base app already contains a Roto helper: {roto_destination}")
            roto_destination.parent.mkdir(parents=True, exist_ok=True)
            shutil.copytree(roto_helper_source, roto_destination, symlinks=True)
            if tree_fingerprint(roto_destination) != helper_provenance["roto"]["signed_bundle_tree_sha256"]:
                raise SystemExit("Copied Roto helper differs from its signed provenance")
            (app / "Contents/Resources/roto-sandbox-provenance.json").write_bytes(
                sidecar_path(roto_helper_source).read_bytes()
            )
            (app / "Contents/Resources/roto-sandbox-helper.sha256").write_text(
                sha256(roto_destination / "Contents/MacOS/afs-roto-sandbox") + "\n",
                encoding="ascii",
            )

        if camera_helper_source is not None:
            camera_destination = app / "Contents/Helpers/AetherFlowCameraSandbox.app"
            if camera_destination.exists():
                raise SystemExit(f"Base app already contains a Camera helper: {camera_destination}")
            camera_destination.parent.mkdir(parents=True, exist_ok=True)
            shutil.copytree(camera_helper_source, camera_destination, symlinks=True)
            if tree_fingerprint(camera_destination) != helper_provenance["camera"]["signed_bundle_tree_sha256"]:
                raise SystemExit("Copied Camera helper differs from its signed provenance")
            (app / "Contents/Resources/camera-sandbox-provenance.json").write_bytes(
                sidecar_path(camera_helper_source).read_bytes()
            )
            (app / "Contents/Resources/camera-sandbox-helper.sha256").write_text(
                sha256(camera_destination / "Contents/MacOS/afs-camera-sandbox") + "\n",
                encoding="ascii",
            )

        resource_root = app / "Contents/Resources"
        effects_root = resource_root / "Effects"
        effects_root.mkdir(parents=True, exist_ok=True)
        for package in PACKAGES:
            source = ROOT / "examples/plugins" / package
            destination = effects_root / package
            destination.mkdir()
            for entry in source.iterdir():
                if entry.name == "test_worker.py" or entry.name == "__pycache__":
                    continue
                if entry.is_file():
                    shutil.copy2(entry, destination / entry.name)

        info = app / "Contents/Info.plist"
        plist = plistlib.loads(info.read_bytes())
        suffix = VERSION.replace(".", "")
        plist.update(
            CFBundleIdentifier=f"org.aetherflow.studio.externaleffects{suffix}",
            CFBundleName=f"AetherFlow External Effects {VERSION}",
            CFBundleDisplayName=f"AetherFlow External Effects {VERSION}",
            CFBundleShortVersionString=VERSION,
            CFBundleVersion=suffix,
        )
        apply_sparkle_info(plist, sparkle)
        info.write_bytes(plistlib.dumps(plist))
        shutil.copy2(ROOT / "docs/EFFECT-PLUGIN-API-1.md", resource_root)
        shutil.copy2(ROOT / "docs/NEXT-VERSION-ROADMAP.md", resource_root)
        shutil.copy2(ROOT / "docs/PLUGIN-SANDBOX-PLAN.md", resource_root)

        # Build a separate App Sandbox root for the fixed stdlib worker host.
        helper_app = app / "Contents/Helpers/AetherFlowPluginSandbox.app"
        helper_contents = helper_app / "Contents"
        helper_mac = helper_contents / "MacOS"
        helper_resources = helper_contents / "Resources"
        helper_effects = helper_resources / "Effects"
        helper_mac.mkdir(parents=True, exist_ok=True)
        helper_effects.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(prefix="afs-sandbox-header-") as temp_dir:
            header = Path(temp_dir) / "workers_generated.h"
            subprocess.run(
                [sys.executable, str(ROOT / "tools/generate_sandbox_worker_header.py"), str(header)],
                check=True,
            )
            helper_binary = helper_mac / "afs-plugin-sandbox"
            subprocess.run(
                ["/usr/bin/clang", "-O2", "-Wall", "-Wextra", "-Werror",
                 "-I", str(temp_dir), str(ROOT / "native/sandbox/afs-plugin-sandbox.c"),
                 "-o", str(helper_binary)],
                check=True,
            )

        info = {
            "CFBundleExecutable": "afs-plugin-sandbox",
            "CFBundleIdentifier": "org.aetherflow.PluginSandbox",
            "CFBundleName": "AetherFlowPluginSandbox",
            "CFBundlePackageType": "APPL",
            "CFBundleShortVersionString": VERSION,
            "CFBundleVersion": VERSION.replace(".", ""),
        }
        (helper_contents / "Info.plist").write_bytes(plistlib.dumps(info))
        # Only stdlib is shipped; no site-packages or user packages.
        python_executable = Path(sys.executable).resolve()
        framework_source = next(
            parent for parent in python_executable.parents
            if parent.name == "Python.framework"
        )
        python_framework = helper_contents / "Frameworks/Python.framework"
        python_framework.parent.mkdir(parents=True, exist_ok=True)
        shutil.copytree(framework_source, python_framework, symlinks=True)
        # Homebrew makes site-packages a symlink out of Python.framework. The
        # sandbox worker uses -I -S and an explicit stdlib-only sys.path, so do
        # not carry this external package directory (or a dangling link) into
        # the helper bundle.
        site_packages = python_framework / "Versions/3.14/lib/python3.14/site-packages"
        if site_packages.is_symlink():
            if site_packages.readlink() != Path("../../../../../../lib/python3.14/site-packages"):
                raise SystemExit(f"Unexpected external Python site-packages link: {site_packages}")
            site_packages.unlink()
        elif site_packages.exists():
            raise SystemExit(f"Unexpected site-packages content in stdlib-only Python bundle: {site_packages}")
        framework_root = python_framework.resolve()
        for path in python_framework.rglob("*"):
            if path.is_symlink():
                target = path.resolve(strict=True)
                if not target.is_relative_to(framework_root):
                    raise SystemExit(f"Python framework symlink escapes bundle: {path} -> {target}")
        python_app_executable = (
            python_framework / "Versions/3.14/Resources/Python.app/Contents/MacOS/Python"
        )
        if not python_app_executable.is_file():
            raise SystemExit("The bundled CPython framework does not contain Python.app")
        subprocess.run(
            ["/usr/bin/install_name_tool", "-change", str(framework_source / "Versions/3.14/Python"),
             "@executable_path/../../../../Python", str(python_app_executable)],
            check=True,
        )
        license_path = framework_source.parents[1] / "LICENSE.txt"
        if license_path.is_file():
            shutil.copy2(license_path, helper_resources / "Python-LICENSE.txt")
        for folder in [*(worker[1] for worker in SANDBOX_WORKERS), *(effect[1] for effect in GPU_EFFECTS)]:
            source = ROOT / "examples/plugins" / folder
            destination = helper_effects / folder
            destination.mkdir()
            for entry in source.iterdir():
                if entry.is_file() and entry.name != "__pycache__":
                    shutil.copy2(entry, destination / entry.name)
        entitlements = ROOT / "native/sandbox/app-sandbox.entitlements"
        inherited_entitlements = ROOT / "native/sandbox/inherit.entitlements"
        python_app = helper_contents / "Frameworks/Python.framework/Versions/3.14/Resources/Python.app"
        subprocess.run(["/usr/bin/codesign", "--force", "--sign", "-", "--entitlements",
                        str(inherited_entitlements), str(python_app_executable)], check=True)
        subprocess.run(["/usr/bin/codesign", "--force", "--sign", "-", "--entitlements",
                        str(inherited_entitlements), str(python_app)], check=True)
        # The executable rewrite, Python.app signature and site-packages link
        # removal invalidate Homebrew's enclosing framework seal. Re-seal the
        # framework after its nested code, without replacing child entitlements.
        subprocess.run(["/usr/bin/codesign", "--force", "--sign", "-",
                        str(python_framework)], check=True)
        subprocess.run(["/usr/bin/codesign", "--force", "--sign", "-", "--entitlements",
                        str(entitlements), str(helper_binary)], check=True)
        subprocess.run(["/usr/bin/codesign", "--force", "--sign", "-", "--entitlements",
                        str(entitlements), str(helper_app)], check=True)
        (resource_root / "plugin-execution-policy").write_text(
            "macos-app-sandbox-required\n"
        )
        # Sign the outer app last, without --deep so nested sandbox entitlements survive.
        subprocess.run(["/usr/bin/codesign", "--force", "--sign", "-", str(app)], check=True)
        subprocess.run(["/usr/bin/codesign", "--verify", "--strict", str(app)], check=True)
        if sparkle is not None:
            subprocess.run(
                ["/usr/bin/codesign", "--verify", "--deep", "--strict",
                 str(app / "Contents/Frameworks/Sparkle.framework")],
                check=True,
            )
            packaged_info = plistlib.loads((app / "Contents/Info.plist").read_bytes())
            expected_settings = {
                "SUFeedURL": sparkle["feed_url"],
                "SUPublicEDKey": sparkle["public_key"],
                "SUEnableAutomaticChecks": True,
                "SUAutomaticallyUpdate": False,
                "SUAllowsAutomaticUpdates": False,
            }
            if any(packaged_info.get(key) != value for key, value in expected_settings.items()):
                raise SystemExit("Packaged Sparkle settings do not match the configured signed-feed policy")
        for signed_code in (helper_app, helper_binary, python_framework, python_app, python_app_executable):
            subprocess.run(["/usr/bin/codesign", "--verify", "--strict", str(signed_code)], check=True)
        subprocess.run(["/usr/bin/codesign", "--verify", "--deep", "--strict",
                        str(python_framework)], check=True)
        subprocess.run(["/usr/bin/codesign", "--verify", "--deep", "--strict", str(app)], check=True)
        if roto_helper_source is not None:
            verify_bundle_attestation(
                app / "Contents/Helpers/AetherFlowRotoSandbox.app", ROOT, "roto",
                "Contents/MacOS/afs-roto-sandbox",
                app / "Contents/Resources/roto-sandbox-provenance.json",
            )
            verified_roto_metadata = verify_roto_helper_bundle(
                app / "Contents/Helpers/AetherFlowRotoSandbox.app"
            )
            if verified_roto_metadata != roto_metadata:
                raise SystemExit("Roto helper package metadata changed while signing the app")
        if camera_helper_source is not None:
            verify_bundle_attestation(
                app / "Contents/Helpers/AetherFlowCameraSandbox.app", ROOT, "camera",
                "Contents/MacOS/afs-camera-sandbox",
                app / "Contents/Resources/camera-sandbox-provenance.json",
            )
        camera_metadata = verify_camera_helper_bundle(app) if camera_helper_source is not None else None
        app_sandbox = {"com.apple.security.app-sandbox": True}
        inherited_sandbox = {
            "com.apple.security.app-sandbox": True,
            "com.apple.security.inherit": True,
        }
        verify_entitlements(helper_app, app_sandbox)
        verify_entitlements(helper_binary, app_sandbox)
        verify_entitlements(python_app, inherited_sandbox)
        verify_entitlements(python_app_executable, inherited_sandbox)
        report_path.write_text(json.dumps({
            "version": VERSION,
            "scope": "local test build; not published or notarized",
            "bundle": str(app),
            "plugin_count": len(manifests),
            "plugin_ids": sorted(manifests),
            "bundled_plugin_manifest_hashes": {
                plugin: sha256(effects_root / folder / "aetherflow-effect.json")
                for plugin, folder in manifests.items()
            },
            "binary_sha256": sha256(app / "Contents/MacOS/aetherflow-studio"),
            "sparkle": (
                {
                    "status": "configured; Sparkle 2.10.0 framework signature verified",
                    "framework_sha256": sha256(app / "Contents/Frameworks/Sparkle.framework/Versions/B/Sparkle"),
                    "feed_host": urlsplit(sparkle["feed_url"]).hostname,
                    "automatic_install": False,
                }
                if sparkle else {"status": "not configured; manual release-page checker remains active"}
            ),
            "validation": report,
            "bundled_plugin_default_state": "enabled on first launch; startup selection persists and can be disabled",
            "third_party_plugin_default_state": "disabled until explicitly enabled",
            "plugin_permissions_os_sandboxed": "enrolled frame workers plus separately brokered Camera/Roto helpers when included; generic analysis workers unavailable in strict mode",
            "sandboxed_frame_plugin_count": len(FRAME_PACKAGES),
            "sandboxed_frame_plugin_ids": sorted(worker[0] for worker in SANDBOX_WORKERS),
            "gpu_plugin_count": len(GPU_PACKAGES),
            "gpu_plugin_ids": sorted(effect[0] for effect in GPU_EFFECTS),
            "unsupported_analysis_plugin_ids": sorted(
                plugin for plugin, folder in manifests.items()
                if (folder == "camera-solver-job" and camera_metadata is None)
                or (folder == "roto-brush" and roto_metadata is None)
            ),
            "sandbox_policy": "macos-app-sandbox-required for enrolled process workers; WGSL executes in the host GPU runtime and is not an OS-sandboxed process",
            "real_camera_and_roto_model_ui_acceptance": "not run",
            "roto_sandbox_helper": (
                {
                    "status": "packaged and verified; MPS broker capability requires runtime acceptance",
                    "bundle_identifier": roto_metadata["bundle_identifier"],
                    "helper_sha256": roto_metadata["helper_sha256"],
                    "worker_sha256": roto_metadata["worker_sha256"],
                    "model_sha256": roto_metadata["model_sha256"],
                    "provenance_sha256": sha256(
                        app / "Contents/Resources/roto-sandbox-provenance.json"
                    ),
                }
                if roto_metadata else {"status": "not included"}
            ),
            "camera_sandbox_helper": (
                {
                    "status": "packaged and enrolled; native solver acceptance and third-party license review remain pending",
                    "bundle_identifier": camera_metadata["bundle_identifier"],
                    "helper_sha256": camera_metadata["helper_sha256"],
                    "backend": camera_metadata["backend"],
                    "protocol": camera_metadata["protocol"],
                    "license_review": camera_metadata["license_review"],
                    "provenance_sha256": sha256(
                        app / "Contents/Resources/camera-sandbox-provenance.json"
                    ),
                }
                if camera_metadata else {"status": "not included; strict Camera analysis unavailable"}
            ),
        }, indent=2) + "\n")
        print(app)
    except Exception:
        shutil.rmtree(app, ignore_errors=True)
        raise


if __name__ == "__main__":
    main()
