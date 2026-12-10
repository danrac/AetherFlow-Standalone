#!/usr/bin/env python3
"""Compare worker MPS image resize/morphology kernels with pinned CPU oracles."""
from __future__ import annotations

import importlib.util
from pathlib import Path
import os
import tempfile

os.environ["PYTORCH_ENABLE_MPS_FALLBACK"] = "0"

import numpy as np
from PIL import Image
from pymatting import estimate_alpha_cf
from scipy.ndimage import binary_dilation, binary_erosion
import torch

ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("aetherflow_roto_worker", ROOT / "native/roto/worker.py")
assert spec and spec.loader
worker = importlib.util.module_from_spec(spec)
spec.loader.exec_module(worker)


def main() -> None:
    if not torch.backends.mps.is_available():
        raise RuntimeError("MPS hardware is required; CPU fallback is disabled")
    y, x = np.mgrid[:43, :67]
    image = np.stack(((x * 13 + y * 7) % 256, (x * 3 + y * 19) % 256, (x * 11 + y * 5) % 256), axis=-1).astype(np.uint8)
    raw = image.tobytes()
    cases = ((67, 43, (31, 19)), (67, 43, (128, 81)), (1, 1, (5, 7)))
    resize_errors = []
    resize_means = []
    for width, height, size in cases:
        source = raw if (width, height) == (67, 43) else bytes((17, 91, 233))
        actual = worker._mps_lanczos_resize_rgb(source, width, height, size).cpu().numpy()
        decoded = Image.frombytes("RGB", (width, height), source)
        expected = np.asarray(decoded.resize(size, Image.Resampling.LANCZOS))
        error = int(np.abs(actual.astype(np.int16) - expected.astype(np.int16)).max())
        resize_errors.append(error)
        resize_means.append(float(np.abs(actual.astype(np.int16) - expected.astype(np.int16)).mean()))
        if error > 10 or resize_means[-1] > .5:
            raise AssertionError(f"Lanczos GPU resize differs by {error} in {width}x{height}->{size}")

    pattern = np.zeros((43, 67), dtype=np.bool_)
    pattern[5:37, 8:60] = True
    pattern[12:21, 20:28] = False
    gpu = torch.from_numpy(pattern.copy()).to("mps")
    structure = np.array([[0, 1, 0], [1, 1, 1], [0, 1, 0]], dtype=np.bool_)
    for iterations in (1, 3, 7):
        for dilate, oracle in ((False, binary_erosion), (True, binary_dilation)):
            actual = worker._mps_binary_morphology(gpu, iterations, dilate).cpu().numpy()
            expected = oracle(pattern, structure=structure, iterations=iterations, border_value=0)
            if not np.array_equal(actual, expected):
                raise AssertionError(f"MPS morphology mismatch: dilate={dilate}, iterations={iterations}")
    with tempfile.TemporaryDirectory(prefix="roto-mps-frames-") as scratch:
        frame_dir = Path(scratch)
        source_image = Image.fromarray(image).save(frame_dir / "00000.jpg", quality=100, subsampling=0)
        loaded, source_height, source_width = worker._mps_sam_video_frames(
            frame_dir, 128, compute_device=torch.device("mps")
        )
        with Image.open(frame_dir / "00000.jpg") as decoded:
            pil = np.asarray(decoded.convert("RGB").resize((128, 128), Image.Resampling.BICUBIC)).astype(np.float32) / 255
        mean = np.array([.485, .456, .406], dtype=np.float32)[None, None, :]
        std = np.array([.229, .224, .225], dtype=np.float32)[None, None, :]
        expected = np.moveaxis((pil - mean) / std, -1, 0)
        actual = loaded[0].cpu().numpy()
        loader_error = float(np.abs(actual - expected).max())
        if (source_width, source_height) != (67, 43) or loader_error > .025:
            raise AssertionError(f"SAM MPS frame resize mismatch: max normalized error {loader_error}")
    height, width = 24, 28
    y, x = np.mgrid[:height, :width]
    mask = ((x - 14) ** 2 / 70 + (y - 12) ** 2 / 50) < 1
    rgb = np.stack((x / width, y / height, (x + y) / (width + height)), axis=-1).astype(np.float64)
    strokes = [{"mode": "known_foreground", "points": [[12, 12], [13, 14]], "radius": 2}]
    with tempfile.TemporaryDirectory(prefix="roto-mps-matting-") as scratch:
        root = Path(scratch)
        cpu_alpha, cpu_trimap = worker.refine_cpu_reference(rgb, mask, strokes, 1, root, 2)
        solver_diagnostics = {}
        gpu_alpha, gpu_trimap = worker._mps_refine(
            torch.from_numpy(rgb.astype(np.float32)).to("mps"),
            torch.from_numpy(mask.copy()).to("mps"), strokes, 1, root, 2, solver_diagnostics,
        )
        actual_alpha = gpu_alpha.cpu().numpy()
        actual_trimap = gpu_trimap.cpu().numpy()
        alpha_mean_error = float(np.abs(actual_alpha - cpu_alpha).mean())
        alpha_max_error = float(np.abs(actual_alpha - cpu_alpha).max())
        if not np.array_equal(actual_trimap, cpu_trimap):
            raise AssertionError("MPS trimap/morphology differs from the SciPy/Pillow oracle")
        if alpha_mean_error > .001 or alpha_max_error > .01:
            raise AssertionError(f"MPS closed-form solver differs from PyMatting: {alpha_mean_error}, {alpha_max_error}")
        worker._write_mps_frame(root, 0, torch.from_numpy(mask.copy()).to("mps"), gpu_alpha, gpu_trimap)
        with Image.open(root / "alpha-0.png") as saved:
            if saved.mode != "I;16" or saved.size != (width, height):
                raise AssertionError("MPS alpha PNG encoding has the wrong mode or size")
    torch.mps.synchronize()
    print({"status": "pass", "torch": torch.__version__, "device": "mps:0",
           "fallback": os.environ["PYTORCH_ENABLE_MPS_FALLBACK"], "resize_max_byte_errors": resize_errors,
           "resize_mean_byte_errors": resize_means,
           "morphology_cases": 6, "sam_loader_max_normalized_error": loader_error,
           "matting_mean_error": alpha_mean_error, "matting_max_error": alpha_max_error,
           "matting_cg_iterations": solver_diagnostics.get("cg_iterations"), "trimap_exact": True})


if __name__ == "__main__":
    main()
