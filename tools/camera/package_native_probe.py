#!/usr/bin/env python3
"""Package a disposable App Sandbox/inherit probe separately from production."""
from __future__ import annotations

import argparse
import hashlib
import os
from pathlib import Path
import plistlib
import shutil
import subprocess

ROOT = Path(__file__).resolve().parents[2]


def run(args: list[str], timeout: int = 120) -> bytes:
    return subprocess.run(args, check=True, capture_output=True, timeout=timeout).stdout


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def sign(path: Path, entitlements: Path | None = None) -> None:
    args = ["/usr/bin/codesign", "--force", "--sign", "-"]
    if entitlements:
        args.extend(["--entitlements", str(entitlements)])
    run(args + [str(path)])


def verify(path: Path, expected: dict[str, bool]) -> None:
    output = run(["/usr/bin/codesign", "--display", "--entitlements", ":-", str(path)])
    actual = plistlib.loads(output) if output else {}
    if actual != expected:
        raise RuntimeError(f"Unexpected probe entitlements on {path}: {actual!r}")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    output = args.output.expanduser().resolve()
    binary = args.binary.expanduser().resolve()
    if os.uname().sysname != "Darwin" or os.uname().machine != "arm64":
        raise SystemExit("Native sandbox probe packaging requires macOS arm64")
    if not binary.is_file() or output.exists():
        raise SystemExit("Missing probe binary or preserving existing output")
    contents = output / "Contents"
    macos = contents / "MacOS"
    helpers = contents / "Helpers"
    macos.mkdir(parents=True)
    helpers.mkdir()
    launcher = macos / "afs-camera-sandbox-probe"
    child = helpers / "afs-camera-sandbox-probe-child"
    shutil.copy2(binary, launcher)
    shutil.copy2(binary, child)
    info = {
        "CFBundleExecutable": launcher.name,
        "CFBundleIdentifier": "org.aetherflow.CameraSandboxProbe",
        "CFBundleName": "AetherFlowCameraSandboxProbe",
        "CFBundlePackageType": "APPL",
        "CFBundleShortVersionString": "1",
        "CFBundleVersion": "1",
    }
    (contents / "Info.plist").write_bytes(plistlib.dumps(info))
    sign(child, ROOT / "native/camera/inherit.entitlements")
    sign(launcher, ROOT / "native/camera/app-sandbox.entitlements")
    sign(output, ROOT / "native/camera/app-sandbox.entitlements")
    run(["/usr/bin/codesign", "--verify", "--strict", "--deep", str(output)], timeout=180)
    verify(output, {"com.apple.security.app-sandbox": True})
    verify(launcher, {"com.apple.security.app-sandbox": True})
    verify(child, {"com.apple.security.app-sandbox": True, "com.apple.security.inherit": True})
    print(f"launcher_sha256={sha256(launcher)}")
    print(f"inherited_child_sha256={sha256(child)}")
    print(f"probe_bundle={output}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
