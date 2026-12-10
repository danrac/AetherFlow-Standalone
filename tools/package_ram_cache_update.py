#!/usr/bin/env python3
"""Package the local timeline-cache responsiveness build beside prior apps."""
from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "out/prototype"
BASE = OUT / "AetherFlow Playback Cache Test 1.02.10.app"
VERSION = "1.02.11"
APP = OUT / f"AetherFlow Playback Cache Test {VERSION}.app"


def digest(path: Path) -> str:
    sha = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            sha.update(block)
    return sha.hexdigest()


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
    binary = APP / "Contents/MacOS/aetherflow-studio"
    temporary = binary.with_suffix(".new")
    shutil.copy2(ROOT / "target/release/aetherflow-studio", temporary)
    os.replace(temporary, binary)
    shutil.copy2(ROOT / "target/release/afs-movie", APP / "Contents/MacOS/afs-movie")

    info = APP / "Contents/Info.plist"
    plist = plistlib.loads(info.read_bytes())
    suffix = VERSION.replace(".", "")
    plist.update(
        CFBundleIdentifier=f"org.aetherflow.studio.playbackcache{suffix}",
        CFBundleName=f"AetherFlow Playback Cache Test {VERSION}",
        CFBundleDisplayName=f"AetherFlow Playback Cache Test {VERSION}",
        CFBundleShortVersionString=VERSION,
        CFBundleVersion=suffix,
    )
    info.write_bytes(plistlib.dumps(plist))
    shutil.copy2(ROOT / "docs/PLAYBACK-CACHE-10211.md", APP / "Contents/Resources/PLAYBACK-CACHE-10211.md")
    subprocess.run(["/usr/bin/codesign", "--force", "--deep", "--sign", "-", str(APP)], check=True)
    subprocess.run(["/usr/bin/codesign", "--verify", "--deep", "--strict", str(APP)], check=True)
    manifest = {
        "version": VERSION,
        "scope": "local test build; not a published release",
        "bundle": str(APP),
        "binary_sha256": digest(binary),
        "validation": report,
        "manual_playback_check": "pending; verify with the user's 1920x1080 cached timeline",
    }
    (OUT / f"playback-cache-{VERSION}-manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
    print(APP)


if __name__ == "__main__":
    main()
