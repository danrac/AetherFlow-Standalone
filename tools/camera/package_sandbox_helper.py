#!/usr/bin/env python3
"""Assemble a local App Sandbox OpenMVG helper bundle for Camera analysis."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))
from helper_provenance import (BUILD_RECEIPT_NAME, make_bundle_attestation, sidecar_path,
                               verify_build_receipt, verify_bundle_attestation, write_json_atomic)
DEFAULT_RUNTIME = ROOT / ".tooling/openmvg-runtime-v2.1"
BINARIES = (
    "openMVG_main_SfMInit_ImageListing",
    "openMVG_main_ComputeFeatures",
    "openMVG_main_PairGenerator",
    "openMVG_main_ComputeMatches",
    "openMVG_main_GeometricFilter",
    "openMVG_main_SfM",
    "openMVG_main_ConvertSfM_DataFormat",
)


def run(args: list[str], timeout: int = 120) -> subprocess.CompletedProcess[bytes]:
    return subprocess.run(args, check=True, capture_output=True, timeout=timeout)


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def dependencies(binary: Path) -> list[str]:
    output = run(["/usr/bin/otool", "-L", str(binary)]).stdout.decode("utf-8", "replace")
    return [line.strip().split(" (compatibility")[0] for line in output.splitlines()[1:]]


def rpaths(binary: Path) -> list[str]:
    output = run(["/usr/bin/otool", "-l", str(binary)]).stdout.decode("utf-8", "replace")
    lines = output.splitlines()
    result = []
    for index, line in enumerate(lines):
        if line.strip() != "cmd LC_RPATH":
            continue
        for candidate in lines[index + 1 : index + 5]:
            match = re.match(r"\s*path (\S+) \(offset \d+\)", candidate)
            if match:
                result.append(match.group(1))
                break
    return result


def resolve_dependency(image: Path, dependency: str, executable: Path) -> Path:
    """Resolve a Mach-O load command or fail; never silently skip @rpath refs."""
    if dependency.startswith("/"):
        if dependency.startswith(("/usr/lib/", "/System/Library/")):
            # macOS ships many system dylibs in the dyld shared cache rather
            # than as ordinary files at their historical filesystem paths.
            return Path(dependency)
        candidate = Path(dependency)
    elif dependency.startswith("@loader_path/"):
        candidate = image.parent / dependency.removeprefix("@loader_path/")
    elif dependency.startswith("@executable_path/"):
        candidate = executable.parent / dependency.removeprefix("@executable_path/")
    elif dependency.startswith("@rpath/"):
        suffix = dependency.removeprefix("@rpath/")
        search = []
        for owner in (image, executable):
            for value in rpaths(owner):
                if value == "@loader_path":
                    base = owner.parent
                elif value.startswith("@loader_path/"):
                    base = owner.parent / value.removeprefix("@loader_path/")
                elif value == "@executable_path":
                    base = executable.parent
                elif value.startswith("@executable_path/"):
                    base = executable.parent / value.removeprefix("@executable_path/")
                elif value.startswith("/"):
                    base = Path(value)
                else:
                    # Ignore unrelated tokens such as a Homebrew library's
                    # literal `$ORIGIN`; if an actual @rpath load command
                    # depends on it, no candidate resolves and packaging fails.
                    continue
                search.append(base / suffix)
        candidate = next((path for path in search if path.exists()), None)
        if candidate is None:
            raise RuntimeError(f"Unresolved @rpath dependency {dependency!r} in {image}")
    else:
        raise RuntimeError(f"Unsupported Mach-O dependency {dependency!r} in {image}")
    try:
        return candidate.resolve(strict=True)
    except OSError as error:
        raise RuntimeError(f"Unresolved Mach-O dependency {dependency!r} in {image}") from error


def sign(path: Path, entitlements: Path | None = None) -> None:
    args = ["/usr/bin/codesign", "--force", "--sign", "-"]
    if entitlements:
        args.extend(["--entitlements", str(entitlements)])
    run(args + [str(path)])


def verify_entitlements(path: Path, expected: dict[str, bool]) -> None:
    output = run(["/usr/bin/codesign", "--display", "--entitlements", ":-", str(path)]).stdout
    actual = plistlib.loads(output) if output else {}
    if actual != expected:
        raise RuntimeError(f"unexpected sandbox entitlements on {path}: {actual!r}")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--runtime", type=Path, default=DEFAULT_RUNTIME)
    parser.add_argument("--binary", type=Path, default=ROOT / "target/release/afs-camera-sandbox")
    parser.add_argument("--binary-provenance", type=Path)
    args = parser.parse_args()
    output = args.output.expanduser().resolve()
    runtime_source = args.runtime.expanduser().resolve()
    binary_source = args.binary.expanduser().resolve()
    provenance_path = args.binary_provenance or binary_source.with_name(binary_source.name + ".build-provenance.json")
    if sys.platform != "darwin" or os.uname().machine != "arm64":
        raise SystemExit("Camera sandbox helper packaging requires macOS arm64")
    if output.exists() or sidecar_path(output).exists():
        raise SystemExit(f"Preserving existing output: {output}")
    if not runtime_source.is_dir() or not binary_source.is_file():
        raise SystemExit("Missing pinned OpenMVG runtime or release helper binary")
    try:
        build_receipt = json.loads(provenance_path.read_text(encoding="utf-8"))
        verify_build_receipt(build_receipt, ROOT, "camera", binary_source)
    except (OSError, ValueError, json.JSONDecodeError) as error:
        raise SystemExit(f"Camera helper binary has no current build provenance; rebuild it first: {error}") from error
    if any(not (runtime_source / "bin" / name).is_file() for name in BINARIES):
        raise SystemExit("Pinned OpenMVG runtime is missing required solver stages")
    sensor = runtime_source / "share/openMVG/sensor_width_camera_database.txt"
    if not sensor.is_file():
        raise SystemExit("Pinned OpenMVG runtime is missing its sensor database")

    contents = output / "Contents"
    macos = contents / "MacOS"
    resources = contents / "Resources"
    openmvg = resources / "OpenMVG"
    write_json_atomic(resources / BUILD_RECEIPT_NAME, build_receipt)
    (macos).mkdir(parents=True)
    openmvg.mkdir(parents=True)
    (openmvg / "bin").mkdir()
    (openmvg / "share/openMVG").mkdir(parents=True)
    for name in BINARIES:
        shutil.copy2(runtime_source / "bin" / name, openmvg / "bin" / name)
    shutil.copy2(sensor, openmvg / "share/openMVG/sensor_width_camera_database.txt")
    shutil.copy2(binary_source, macos / "afs-camera-sandbox")
    notices = resources / "Licenses/OpenMVG"
    notices.mkdir(parents=True)
    for name in ("LICENSE", "COPYRIGHT.md"):
        source = ROOT / ".tooling/openMVG-v2.1" / name
        if source.is_file():
            shutil.copy2(source, notices / name)

    binaries = [openmvg / "bin" / name for name in BINARIES]
    source_binaries = [runtime_source / "bin" / name for name in BINARIES]
    queue = list(zip(binaries, source_binaries, binaries, source_binaries))
    copied: dict[str, Path] = {}
    original_sources: dict[str, Path] = {}
    refs: dict[Path, list[tuple[str, Path | None]]] = {}
    contexts = {image: image for image in binaries}
    while queue:
        image, source_image, executable, source_executable = queue.pop()
        contexts[image] = executable
        refs[image] = []
        for dependency in dependencies(source_image):
            source = resolve_dependency(source_image, dependency, source_executable)
            if str(source).startswith(("/usr/lib/", "/System/Library/")):
                refs[image].append((dependency, None))
                continue
            if openmvg in source.parents:
                refs[image].append((dependency, None))
                continue
            if not str(source).startswith("/opt/homebrew/"):
                raise RuntimeError(f"Unclassified non-system OpenMVG dependency: {dependency} -> {source}")
            name = source.name
            destination = openmvg / "lib" / name
            destination.parent.mkdir(parents=True, exist_ok=True)
            previous = copied.get(name)
            if previous:
                if sha256(previous) != sha256(source):
                    raise RuntimeError(f"Conflicting dependency basename: {name}")
                refs[image].append((dependency, destination))
                continue
            shutil.copy2(source, destination)
            copied[name] = destination
            original_sources[name] = source
            refs[image].append((dependency, destination))
            contexts[destination] = executable
            queue.append((destination, source, executable, source_executable))

    for image, dependencies_before_edit in refs.items():
        library = image.parent.name == "lib"
        for dependency, bundled_target in dependencies_before_edit:
            if bundled_target is not None:
                # Dependencies already inside this helper stay at their
                # original loader-relative reference. Copied Homebrew files
                # are flattened into OpenMVG/lib and explicitly relocated.
                if str(bundled_target).startswith(str(openmvg / "lib")):
                    name = bundled_target.name
                else:
                    continue
                replacement = f"@loader_path/{name}" if library else f"@loader_path/../lib/{name}"
                run(["/usr/bin/install_name_tool", "-change", dependency, replacement, str(image)])
        if library:
            run(["/usr/bin/install_name_tool", "-id", f"@loader_path/{image.name}", str(image)])
    for image in [*binaries, *copied.values()]:
        executable = contexts[image]
        for dependency in dependencies(image):
            resolved = resolve_dependency(image, dependency, executable)
            if str(resolved).startswith("/opt/homebrew/"):
                raise RuntimeError(f"OpenMVG dependency was not relocated in {image.name}: {dependency}")
            if str(resolved).startswith(str(openmvg)) and not resolved.is_file():
                raise RuntimeError(f"OpenMVG bundled dependency is missing: {dependency} in {image.name}")

    # Signing Mach-O executables changes their bytes. Sign children before
    # hashing the immutable runtime enrollment manifest.
    for library in copied.values():
        sign(library)
    for binary in binaries:
        sign(binary, ROOT / "native/camera/inherit.entitlements")

    licenses = resources / "Licenses/Homebrew"
    inventory = []
    for name, library in sorted(copied.items()):
        match = re.search(r"/Cellar/([^/]+)/([^/]+)/", str(original_sources[name]))
        formula, version = match.groups() if match else ("unknown", "unknown")
        cellared = Path("/opt/homebrew/Cellar") / formula / version
        license_files = []
        for source in sorted(cellared.glob("*")):
            if source.is_file() and source.name.lower().startswith(("license", "copying", "notice", "copyright")):
                dest = licenses / formula
                dest.mkdir(parents=True, exist_ok=True)
                shutil.copy2(source, dest / source.name)
                license_files.append(source.name)
        inventory.append({"name": name, "formula": formula, "version": version,
                          "sha256": sha256(library), "license_files": license_files,
                          "license_review": "pending independent redistribution review"})

    files = {
        f"bin/{path.name}": sha256(path)
        for path in binaries
    }
    files["share/openMVG/sensor_width_camera_database.txt"] = sha256(
        openmvg / "share/openMVG/sensor_width_camera_database.txt"
    )
    files.update({f"lib/{name}": sha256(path) for name, path in copied.items()})
    manifest = {
        "bundle_identifier": "org.aetherflow.CameraSandbox",
        "protocol": 1,
        "backend": "OpenMVG 2.1",
        "platform": "macOS arm64",
        "files": files,
        "dependency_inventory": inventory,
        "license_review": "NOT COMPLETE; local evaluation only; do not claim public distribution clearance",
    }
    (openmvg / "MANIFEST.json").write_text(json.dumps(manifest, indent=2, sort_keys=True) + "\n")
    info = {
        "CFBundleExecutable": "afs-camera-sandbox",
        "CFBundleIdentifier": "org.aetherflow.CameraSandbox",
        "CFBundleName": "AetherFlowCameraSandbox",
        "CFBundlePackageType": "APPL",
        "CFBundleShortVersionString": "1",
        "CFBundleVersion": "1",
    }
    (contents / "Info.plist").write_bytes(plistlib.dumps(info))
    (contents / "PkgInfo").write_bytes(b"APPL????")

    app_entitlements = ROOT / "native/camera/app-sandbox.entitlements"
    child_entitlements = ROOT / "native/camera/inherit.entitlements"
    helper = macos / "afs-camera-sandbox"
    sign(helper, app_entitlements)
    sign(output, app_entitlements)
    run(["/usr/bin/codesign", "--verify", "--strict", "--deep", str(output)], timeout=180)
    verify_entitlements(output, {"com.apple.security.app-sandbox": True})
    verify_entitlements(helper, {"com.apple.security.app-sandbox": True})
    for binary in binaries:
        verify_entitlements(binary, {"com.apple.security.app-sandbox": True,
                                     "com.apple.security.inherit": True})
    attestation = make_bundle_attestation(
        ROOT, "camera", output, "Contents/MacOS/afs-camera-sandbox",
        {f"Contents/Resources/OpenMVG/{relative}": digest for relative, digest in files.items()},
    )
    write_json_atomic(sidecar_path(output), attestation)
    verify_bundle_attestation(output, ROOT, "camera", "Contents/MacOS/afs-camera-sandbox")
    print(json.dumps({"bundle": str(output), "files": len(files),
                      "helper_sha256": sha256(helper), "license_review": "pending"}, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
