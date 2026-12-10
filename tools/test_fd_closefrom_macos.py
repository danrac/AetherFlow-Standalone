#!/usr/bin/env python3
"""Compile and run the shared Darwin inherited-FD closure canary."""
from __future__ import annotations

import platform
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]


def main() -> int:
    if platform.system() != "Darwin":
        print("FD_CLOSE_CANARY=SKIP requires Darwin /dev/fd")
        return 0
    with tempfile.TemporaryDirectory(prefix="afs-fd-close-canary-") as temporary:
        binary = Path(temporary) / "fd-close-canary"
        sdk = subprocess.check_output(
            ["/usr/bin/xcrun", "--sdk", "macosx", "--show-sdk-path"], text=True
        ).strip()
        subprocess.run(
            [
                "/usr/bin/clang",
                "-isysroot",
                sdk,
                "-O2",
                "-Wall",
                "-Wextra",
                "-Werror",
                "-I",
                str(ROOT / "native/sandbox"),
                str(ROOT / "native/sandbox/fd_close_canary.c"),
                "-o",
                str(binary),
            ],
            check=True,
            timeout=30,
        )
        result = subprocess.run(
            [str(binary)], check=False, text=True, capture_output=True, timeout=5
        )
        if result.returncode != 0 or "FD_CLOSE_CANARY=PASS" not in result.stdout:
            raise RuntimeError(
                f"high-FD canary failed ({result.returncode}): {result.stdout}{result.stderr}"
            )
        print(result.stdout.strip())
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
