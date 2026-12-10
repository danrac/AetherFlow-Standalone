#!/usr/bin/env python3
"""Verify the signed App Sandbox helper can run its bounded MPS probe."""
from __future__ import annotations

import argparse
import json
from pathlib import Path
import subprocess
import sys


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--helper-app", required=True, type=Path)
    args = parser.parse_args()
    helper = args.helper_app.expanduser().resolve() / "Contents/MacOS/afs-roto-sandbox"
    if sys.platform != "darwin" or not helper.is_file():
        raise SystemExit("requires a macOS signed Roto helper app")
    result = subprocess.run(
        [str(helper), "--mps-probe"], capture_output=True, text=True, timeout=120
    )
    if result.returncode != 0:
        raise RuntimeError(
            f"sandboxed MPS probe failed ({result.returncode}): {result.stderr[-2000:]}"
        )
    probe = json.loads(result.stdout)
    expected = {
        "protocol": 1,
        "status": "pass",
        "backend": "mps",
        "device": "mps:0",
        "torch_version": "2.5.1",
        "fallback_disabled": True,
        "matmul_device": "mps:0",
        "conv_device": "mps:0",
        "position_resize_device": "mps:0",
    }
    if probe != expected:
        raise RuntimeError(f"sandboxed MPS capability report mismatch: {probe!r}")
    print("ROTO_SANDBOX_MPS_PROBE=PASS device=mps:0 fallback=disabled operators=3")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
