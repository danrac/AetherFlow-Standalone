#!/usr/bin/env python3
"""Package a local test app for the selected-layer Effects Properties UI."""
from __future__ import annotations

import hashlib
import json
from pathlib import Path
import plistlib
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "out/prototype"
BASE = OUT / "AetherFlow Playback Cache Test 1.02.13.app"
VERSION = "1.02.14"
APP = OUT / f"AetherFlow Effects Properties {VERSION}.app"


def digest(path: Path) -> str:
    value = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            value.update(block)
    return value.hexdigest()


def main() -> None:
    if sys.platform != "darwin":
        raise SystemExit("This local application bundle requires macOS")
    report = json.loads((ROOT / "out/validation-report.json").read_text())
    if report.get("status") != "pass":
        raise SystemExit("Run tools/validate.py successfully before packaging")
    if APP.exists():
        raise SystemExit(f"Preserving existing bundle: {APP}")
    if not BASE.is_dir():
        raise SystemExit(f"Missing base bundle: {BASE}")

    subprocess.run(["/bin/cp", "-cRP", str(BASE), str(APP)], check=True)
    for name in ("aetherflow-studio", "afs-bridge", "afs-movie"):
        binary = APP / "Contents/MacOS" / name
        temporary = binary.with_suffix(".new")
        shutil.copy2(ROOT / "target/release" / name, temporary)
        temporary.replace(binary)

    info = APP / "Contents/Info.plist"
    plist = plistlib.loads(info.read_bytes())
    suffix = VERSION.replace(".", "")
    plist.update(
        CFBundleIdentifier=f"org.aetherflow.studio.effectsproperties{suffix}",
        CFBundleName=f"AetherFlow Effects Properties {VERSION}",
        CFBundleDisplayName=f"AetherFlow Effects Properties {VERSION}",
        CFBundleShortVersionString=VERSION,
        CFBundleVersion=suffix,
    )
    info.write_bytes(plistlib.dumps(plist))
    shutil.copy2(
        ROOT / "docs/EFFECTS-PROPERTIES-10214.md",
        APP / "Contents/Resources/EFFECTS-PROPERTIES-10214.md",
    )
    subprocess.run(["/usr/bin/codesign", "--force", "--deep", "--sign", "-", str(APP)], check=True)
    subprocess.run(["/usr/bin/codesign", "--verify", "--deep", "--strict", str(APP)], check=True)
    manifest = {
        "version": VERSION,
        "scope": "local test build; not a published release",
        "bundle": str(APP),
        "binary_sha256": digest(APP / "Contents/MacOS/aetherflow-studio"),
        "validation": report,
        "manual_effects_properties_check": "pending native UI inspection",
    }
    (OUT / f"effects-properties-{VERSION}-manifest.json").write_text(
        json.dumps(manifest, indent=2) + "\n"
    )
    print(APP)


if __name__ == "__main__":
    main()
