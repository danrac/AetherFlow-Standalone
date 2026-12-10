"""Compare the strict MPS Hiera positional resize with pinned ATen bicubic."""
from __future__ import annotations

import os

os.environ["PYTORCH_ENABLE_MPS_FALLBACK"] = "0"

import torch
import torch.nn.functional as functional

from pathlib import Path
import importlib.util

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("aetherflow_roto_worker", ROOT / "native/roto/worker.py")
assert SPEC and SPEC.loader
WORKER = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(WORKER)


def main() -> int:
    if not torch.backends.mps.is_available():
        raise SystemExit("MPS is unavailable; run this gate in host context.")
    cases = [
        ((1, 3, 14, 14), (128, 128), torch.float32),
        ((1, 2, 14, 12), (28, 32), torch.float32),
        ((1, 1, 4, 4), (9, 11), torch.float32),
        ((1, 2, 5, 7), (3, 4), torch.float16),
    ]
    results = []
    for case_index, (shape, size, dtype) in enumerate(cases):
        generator = torch.Generator().manual_seed(900 + case_index)
        source = torch.randn(shape, generator=generator, dtype=dtype)
        source[..., 0, 0] = -2
        source[..., -1, -1] = 3
        expected = functional.interpolate(source, size=size, mode="bicubic", align_corners=False)
        actual = WORKER._mps_bicubic_position_resize(source.to("mps"), size)
        torch.mps.synchronize()
        if actual.device.type != "mps" or actual.dtype != dtype:
            raise AssertionError(f"wrong output device/type: {actual.device} {actual.dtype}")
        error = (actual.cpu() - expected).abs()
        max_error = float(error.max())
        tolerance = 2e-3 if dtype == torch.float16 else 3e-6
        if max_error > tolerance:
            raise AssertionError(f"ATen bicubic mismatch for {shape}->{size}: {max_error}")
        results.append({"input": shape, "output": size, "dtype": str(dtype), "max_abs_error": max_error})
    print({
        "status": "pass",
        "torch": torch.__version__,
        "device": "mps",
        "fallback": os.environ["PYTORCH_ENABLE_MPS_FALLBACK"],
        "cases": results,
        "mps_allocated_bytes": torch.mps.current_allocated_memory(),
        "mps_driver_bytes": torch.mps.driver_allocated_memory(),
    })
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
