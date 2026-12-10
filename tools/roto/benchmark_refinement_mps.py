#!/usr/bin/env python3
"""Compare the Roto CPU reference and MPS refinement on identical inputs."""
from __future__ import annotations

import importlib.util
import json
import os
from pathlib import Path
import statistics
import tempfile
import time

os.environ["PYTORCH_ENABLE_MPS_FALLBACK"] = "0"

import numpy as np
import torch

ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("aetherflow_roto_worker", ROOT / "native/roto/worker.py")
assert spec and spec.loader
worker = importlib.util.module_from_spec(spec)
spec.loader.exec_module(worker)


def median(values: list[float]) -> float:
    return float(statistics.median(values))


def benchmark(width: int, height: int) -> dict[str, object]:
    y, x = np.mgrid[:height, :width]
    mask = ((x - width / 2) ** 2 / (width * .29) ** 2 + (y - height / 2) ** 2 / (height * .34) ** 2) < 1
    rgb = np.stack((((x * 13 + y * 7) % 256) / 255,
                    ((x * 3 + y * 19) % 256) / 255,
                    ((x * 11 + y * 5) % 256) / 255), axis=-1).astype(np.float32)
    strokes = [{"mode": "known_foreground", "points": [[width * .48, height * .5]],
                "radius": max(1, width / 64)}]
    with tempfile.TemporaryDirectory(prefix="roto-mps-benchmark-") as scratch:
        root = Path(scratch)
        start = time.perf_counter()
        gpu_rgb = torch.from_numpy(rgb.copy()).to("mps")
        gpu_mask = torch.from_numpy(mask.copy()).to("mps")
        torch.mps.synchronize()
        upload_seconds = time.perf_counter() - start

        diagnostics: dict[str, int] = {}
        start = time.perf_counter()
        gpu_alpha, gpu_trimap = worker._mps_refine(gpu_rgb, gpu_mask, strokes, 1, root, 2, diagnostics)
        torch.mps.synchronize()
        gpu_cold_seconds = time.perf_counter() - start

        start = time.perf_counter()
        cpu_alpha, cpu_trimap = worker.refine_cpu_reference(rgb.astype(np.float64), mask, strokes, 1, root, 2)
        cpu_cold_seconds = time.perf_counter() - start

        gpu_samples: list[float] = []
        cpu_samples: list[float] = []
        transfer_samples: list[float] = []
        for _ in range(3):
            start = time.perf_counter()
            gpu_alpha, gpu_trimap = worker._mps_refine(gpu_rgb, gpu_mask, strokes, 1, root, 2)
            torch.mps.synchronize()
            gpu_samples.append(time.perf_counter() - start)

            start = time.perf_counter()
            cpu_alpha, cpu_trimap = worker.refine_cpu_reference(rgb.astype(np.float64), mask, strokes, 1, root, 2)
            cpu_samples.append(time.perf_counter() - start)

            start = time.perf_counter()
            gpu_alpha.cpu().numpy()
            gpu_trimap.cpu().numpy()
            torch.mps.synchronize()
            transfer_samples.append(time.perf_counter() - start)

        actual = gpu_alpha.cpu().numpy()
        mean_error = float(np.abs(actual - cpu_alpha).mean())
        max_error = float(np.abs(actual - cpu_alpha).max())
        if not np.array_equal(gpu_trimap.cpu().numpy(), cpu_trimap):
            raise AssertionError("MPS trimap differs from the CPU reference")
        return {
            "size": [width, height],
            "unknown_fraction": float((gpu_trimap == .5).float().mean().item()),
            "input_upload_seconds": upload_seconds,
            "mps_first_refinement_seconds": gpu_cold_seconds,
            "cpu_first_refinement_seconds": cpu_cold_seconds,
            "mps_warm_refinement_median_seconds": median(gpu_samples),
            "cpu_warm_refinement_median_seconds": median(cpu_samples),
            "mps_result_transfer_median_seconds": median(transfer_samples),
            "mps_cg_iterations": diagnostics.get("cg_iterations"),
            "alpha_mean_absolute_error": mean_error,
            "alpha_maximum_absolute_error": max_error,
            "trimap_exact": True,
        }


def main() -> None:
    if not torch.backends.mps.is_available():
        raise RuntimeError("Apple MPS hardware is required; CPU fallback is disabled")
    cases = [benchmark(width, width) for width in (40, 256, 512)]
    print(json.dumps({
        "status": "pass",
        "torch": torch.__version__,
        "device": "mps:0",
        "mps_fallback": os.environ["PYTORCH_ENABLE_MPS_FALLBACK"],
        "cpu_reference": "PyMatting float64",
        "metric_scope": "refinement only: mask morphology/trimap plus solver; model load/inference and frame codecs are not measured",
        "warm_repetitions": 3,
        "cases": cases,
    }, indent=2))


if __name__ == "__main__":
    main()
