#!/usr/bin/env python3
"""Create a local, relocatable camera-solver test app bundle on macOS.

This is evaluation packaging only. It does not bundle FFmpeg or assert that
third-party redistribution review is complete.
"""
from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "out/prototype"
BASE = OUT / "AetherFlow Playback Cache Test 1.02.11.app"
VERSION = "1.02.12"
APP = OUT / f"AetherFlow Camera Tracking Test {VERSION}.app"
DEV_RUNTIME = ROOT / ".tooling/openmvg-runtime-v2.1"


def run(args: list[str]) -> str:
    return subprocess.check_output(args, text=True, stderr=subprocess.STDOUT)


def deps(binary: Path) -> list[str]:
    output = run(["/usr/bin/otool", "-L", str(binary)])
    return [line.strip().split(" (compatibility")[0] for line in output.splitlines()[1:]]


def sha(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def bundle_openmvg(runtime: Path) -> dict:
    target = APP / "Contents/Resources/OpenMVG"
    if target.exists():
        shutil.rmtree(target)
    shutil.copytree(runtime, target, symlinks=False)
    binaries = [path for path in (target / "bin").iterdir() if path.is_file()]
    queue = list(binaries)
    copied: dict[str, Path] = {}
    original_sources: dict[str, Path] = {}
    references: dict[Path, list[str]] = {}
    while queue:
        image = queue.pop()
        references[image] = deps(image)
        for dependency in references[image]:
            if dependency.startswith(("/usr/lib/", "/System/Library/", "@")):
                continue
            if not dependency.startswith("/opt/homebrew/"):
                raise RuntimeError(f"Unclassified OpenMVG dependency: {dependency}")
            source = Path(dependency)
            if not source.is_file():
                raise RuntimeError(f"Missing OpenMVG dependency: {dependency}")
            name = source.name
            destination = target / "lib" / name
            destination.parent.mkdir(parents=True, exist_ok=True)
            previous = copied.get(name)
            if previous:
                if sha(previous) != sha(source):
                    raise RuntimeError(f"Conflicting dylib basename: {name}")
                continue
            shutil.copy2(source, destination)
            copied[name] = destination
            original_sources[name] = source.resolve()
            queue.append(destination)

    # Repoint every Homebrew reference to a library next to its loader. Editing
    # only a copy keeps the locally built developer runtime untouched.
    for image, dependencies in references.items():
        is_library = image.parent.name == "lib"
        for dependency in dependencies:
            if dependency.startswith("/opt/homebrew/"):
                name = Path(dependency).name
                relative = f"@loader_path/{name}" if is_library else f"@loader_path/../lib/{name}"
                run(["/usr/bin/install_name_tool", "-change", dependency, relative, str(image)])
        if is_library:
            run(["/usr/bin/install_name_tool", "-id", f"@loader_path/{image.name}", str(image)])

    unresolved = []
    for image in [*binaries, *copied.values()]:
        for dependency in deps(image):
            if dependency.startswith("/opt/homebrew/"):
                unresolved.append(f"{image.name}: {dependency}")
    if unresolved:
        raise RuntimeError("Non-relocated Homebrew dependencies:\n" + "\n".join(unresolved))

    # Retain upstream and Homebrew license texts with the test package. The
    # inventory makes any missing text visible; this is not a legal approval.
    licenses = APP / "Contents/Resources/Licenses/OpenMVG"
    licenses.mkdir(parents=True, exist_ok=True)
    for source in [ROOT / ".tooling/openMVG-v2.1/LICENSE", ROOT / ".tooling/openMVG-v2.1/COPYRIGHT.md"]:
        if source.is_file():
            shutil.copy2(source, licenses / source.name)
    inventory = []
    for name, library in sorted(copied.items()):
        resolved = original_sources[name]
        match = re.search(r"/Cellar/([^/]+)/([^/]+)/", str(resolved))
        formula, version = match.groups() if match else ("unknown", "unknown")
        cellared = Path("/opt/homebrew/Cellar") / formula / version
        candidates = [p for p in cellared.glob("*") if p.is_file() and p.name.lower().startswith(("license", "copying", "notice", "copyright"))]
        license_names = []
        for source in candidates:
            dest_dir = licenses / formula
            dest_dir.mkdir(parents=True, exist_ok=True)
            shutil.copy2(source, dest_dir / source.name)
            license_names.append(source.name)
        inventory.append({"library": name, "formula": formula, "version": version,
                          "sha256": sha(library), "licenseFiles": license_names,
                          "licenseReview": "pending independent redistribution review"})
    report = {"format": "aetherflow.camera-solver-runtime.v1", "backend": "OpenMVG 2.1",
              "platform": "macOS arm64", "relocated": True,
              "systemLibraries": ["Apple system frameworks and /usr/lib entries remain OS-provided"],
              "ffmpeg": "not bundled; AVFoundation remains primary, external fallback paths documented",
              "licenseReview": "NOT COMPLETE; local evaluation package only",
              "libraries": inventory}
    (APP / "Contents/Resources/OpenMVG-RUNTIME-MANIFEST.json").write_text(json.dumps(report, indent=2) + "\n")
    return report


def main() -> None:
    if sys.platform != "darwin":
        raise SystemExit("This test packager requires macOS")
    if APP.exists():
        raise SystemExit(f"Preserving existing output; remove/rename it before rebuilding: {APP}")
    if not BASE.is_dir() or not DEV_RUNTIME.is_dir():
        raise SystemExit("Expected AetherFlow Studio 1.01.app and local OpenMVG 2.1 runtime")
    subprocess.run(["/bin/cp", "-cRP", str(BASE), str(APP)], check=True)
    for name in ("aetherflow-studio", "afs-bridge", "afs-movie"):
        destination = APP / "Contents/MacOS" / name
        temporary = destination.with_suffix(".new")
        shutil.copy2(ROOT / "target/release" / name, temporary)
        os.replace(temporary, destination)
    runtime_report = bundle_openmvg(DEV_RUNTIME)
    info = APP / "Contents/Info.plist"
    plist = plistlib.loads(info.read_bytes())
    bundle_suffix = VERSION.replace(".", "")
    plist.update(CFBundleIdentifier=f"org.aetherflow.studio.cameratracking{bundle_suffix}",
                 CFBundleName=f"AetherFlow Camera Tracking Test {VERSION}",
                 CFBundleDisplayName=f"AetherFlow Camera Tracking Test {VERSION}",
                 CFBundleShortVersionString=VERSION, CFBundleVersion=bundle_suffix)
    plist["CFBundleDocumentTypes"] = [dict(CFBundleTypeName="AetherFlow Project", CFBundleTypeRole="Editor",
        LSHandlerRank="Alternate", LSItemContentTypes=["org.aetherflow.project"])]
    plist["UTExportedTypeDeclarations"] = [dict(UTTypeIdentifier="org.aetherflow.project",
        UTTypeDescription="AetherFlow Project", UTTypeConformsTo=["public.data"],
        UTTypeTagSpecification={"public.filename-extension": ["afp", "aetherflow"]})]
    info.write_bytes(plistlib.dumps(plist))
    runtime = APP / "Contents/Resources/OpenMVG"
    for binary in sorted((runtime / "bin").iterdir()):
        if binary.is_file():
            subprocess.run(["/usr/bin/codesign", "--force", "--sign", "-", str(binary)], check=True)
    for library in sorted((runtime / "lib").glob("*.dylib")):
        subprocess.run(["/usr/bin/codesign", "--force", "--sign", "-", str(library)], check=True)
    subprocess.run(["/usr/bin/codesign", "--force", "--deep", "--sign", "-", str(APP)], check=True)
    subprocess.run(["/usr/bin/codesign", "--verify", "--deep", "--strict", str(APP)], check=True)
    (OUT / "camera-tracking-runtime-package.json").write_text(json.dumps({
        "app": str(APP), "appSha256": sha(APP / "Contents/MacOS/aetherflow-studio"),
        "openmvg": runtime_report, "ffmpegBundled": False,
        "scope": "local test package only; not a release; third-party redistribution review pending",
    }, indent=2) + "\n")
    print(APP)


if __name__ == "__main__":
    main()
