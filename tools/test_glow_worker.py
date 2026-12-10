#!/usr/bin/env python3
"""Acceptance checks and deterministic before/after render for Glow softness."""
from __future__ import annotations

import importlib.util
import json
import math
from pathlib import Path
import struct
import subprocess
import sys
import unittest
import zlib

ROOT = Path(__file__).resolve().parents[1]
WORKER_PATH = ROOT / "examples/plugins/external-builtin-glow/glow_worker.py"
SPEC = importlib.util.spec_from_file_location("glow_worker", WORKER_PATH)
assert SPEC and SPEC.loader
worker = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(worker)


class GlowSoftnessTests(unittest.TestCase):
    def test_zero_softness_is_the_legacy_binary_threshold(self) -> None:
        for alpha in (0.0, 0.25, 0.5, 1.0):
            for luminance in (0.0, 0.2, 0.6, 0.60001, 1.0):
                pixel = [luminance * alpha] * 3 + [alpha]
                expected = 1.0 if luminance * alpha > 0.6 * alpha else 0.0
                self.assertEqual(worker.extraction_mask(pixel, 0.6, 0.0), expected)

    def test_soft_knee_is_continuous_monotonic_and_alpha_safe(self) -> None:
        threshold, softness = 0.6, 0.4
        samples = [index / 100 for index in range(30, 91)]
        masks = [
            worker.extraction_mask([value * alpha] * 3 + [alpha], threshold, softness)
            for alpha in (0.25, 0.5, 1.0)
            for value in samples
        ]
        self.assertTrue(all(0.0 <= mask <= 1.0 for mask in masks))
        for offset in range(0, len(samples) * 3, len(samples)):
            alpha_masks = masks[offset : offset + len(samples)]
            self.assertTrue(all(a <= b for a, b in zip(alpha_masks, alpha_masks[1:])))
            self.assertAlmostEqual(alpha_masks[30], 0.5, places=7)
            self.assertAlmostEqual(alpha_masks[10], 0.0, places=7)
            self.assertAlmostEqual(alpha_masks[50], 1.0, places=7)
        self.assertEqual(worker.extraction_mask([0.0, 0.0, 0.0, 0.0], threshold, softness), 0.0)
        self.assertEqual(worker.extraction_mask([0.0, 0.0, 0.0, 1.0], 0.0, softness), 0.0)

    def test_manifest_parameter_is_optional_default_zero(self) -> None:
        manifest = json.loads((WORKER_PATH.parent / "aetherflow-effect.json").read_text())
        self.assertEqual(manifest["version"], "1.1.0")
        softness = next(parameter for parameter in manifest["parameters"] if parameter["id"] == "threshold_softness")
        self.assertEqual((softness["default"], softness["minimum"], softness["maximum"]), (0, 0, 1))


def linear_to_srgb(value: float) -> int:
    value = min(1.0, max(0.0, value))
    srgb = 12.92 * value if value <= 0.0031308 else 1.055 * value ** (1.0 / 2.4) - 0.055
    return round(srgb * 255)


def png(path: Path, pixels: list[list[float]], width: int, height: int) -> None:
    def chunk(kind: bytes, data: bytes) -> bytes:
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)

    rows = bytearray()
    for y in range(height):
        rows.append(0)
        for pixel in pixels[y * width : (y + 1) * width]:
            alpha = min(1.0, max(0.0, pixel[3]))
            for channel in pixel[:3]:
                straight = channel / alpha if alpha > 1e-8 else 0.0
                rows.append(linear_to_srgb(straight))
            rows.append(round(alpha * 255))
    data = b"\x89PNG\r\n\x1a\n"
    data += chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0))
    data += chunk(b"IDAT", zlib.compress(bytes(rows), 9))
    data += chunk(b"IEND", b"")
    path.write_bytes(data)


def scene(width: int, height: int) -> list[list[float]]:
    pixels = []
    shapes = [
        (0.25, 0.47, 0.095, (0.95, 0.48, 0.18), 1.05),
        (0.51, 0.49, 0.135, (0.22, 0.55, 1.00), 1.25),
        (0.78, 0.45, 0.105, (0.95, 0.30, 0.62), 1.10),
        (0.63, 0.72, 0.045, (0.80, 0.95, 0.30), 0.90),
    ]
    for y in range(height):
        for x in range(width):
            u, v = x / width, y / height
            base = 0.006 + 0.035 * u + 0.014 * v
            rgb = [base, base * 0.88, base * 1.12]
            for cx, cy, radius, color, peak in shapes:
                distance = math.hypot((u - cx) * width / height, v - cy)
                falloff = max(0.0, 1.0 - distance / radius) ** 1.6
                intensity = peak * falloff
                for channel in range(3):
                    rgb[channel] += color[channel] * intensity
            pixels.append([*rgb, 1.0])
    return pixels


def render_worker(pixels: list[list[float]], width: int, height: int, softness: float) -> list[list[float]]:
    params = {"amount": 1.15, "radius": 10.0, "threshold": 0.42, "threshold_softness": softness}
    header = json.dumps({"protocol": worker.PROTOCOL, "width": width, "height": height, "time_num": 0, "time_den": 24, "hdr": False, "params": params}, separators=(",", ":")).encode()
    body = struct.pack("<I", len(header)) + header + struct.pack("<" + "f" * len(pixels) * 4, *(channel for pixel in pixels for channel in pixel))
    result = subprocess.run([sys.executable, str(WORKER_PATH)], input=body, stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=True)
    header_size = struct.unpack_from("<I", result.stdout)[0]
    response = json.loads(result.stdout[4 : 4 + header_size])
    if not response.get("ok"):
        raise RuntimeError(response)
    values = struct.unpack("<" + "f" * len(pixels) * 4, result.stdout[4 + header_size :])
    return [list(values[index : index + 4]) for index in range(0, len(values), 4)]


def render_fixture(output: Path) -> None:
    output.mkdir(parents=True, exist_ok=False)
    width, height = 480, 270
    source = scene(width, height)
    hard = render_worker(source, width, height, 0.0)
    soft = render_worker(source, width, height, 0.3)
    differences = [
        abs(hard[index][channel] - soft[index][channel])
        for index in range(len(hard))
        for channel in range(3)
    ]
    changed_pixels = sum(
        any(abs(hard[index][channel] - soft[index][channel]) > 1e-5 for channel in range(3))
        for index in range(len(hard))
    )
    transitioned = sum(
        0.27 <= (pixel[0] * 0.2126 + pixel[1] * 0.7152 + pixel[2] * 0.0722) / max(pixel[3], 1e-8) <= 0.57
        for pixel in source
    )
    png(output / "source.png", source, width, height)
    png(output / "threshold-softness-0.png", hard, width, height)
    png(output / "threshold-softness-0.3.png", soft, width, height)
    comparison_pixels = [
        pixel
        for y in range(height)
        for pixel in (
            hard[y * width : (y + 1) * width]
            + soft[y * width : (y + 1) * width]
        )
    ]
    png(output / "comparison.png", comparison_pixels, width * 2, height)
    crop_x0, crop_y0, crop_width, crop_height = 170, 60, 150, 150
    zoom_pixels = []
    for y in range(crop_y0, crop_y0 + crop_height):
        zoom_pixels.extend(hard[y * width + crop_x0 : y * width + crop_x0 + crop_width])
        zoom_pixels.extend(soft[y * width + crop_x0 : y * width + crop_x0 + crop_width])
    png(output / "threshold-edge-zoom.png", zoom_pixels, crop_width * 2, crop_height)
    metrics = {
        "mean_absolute_linear_rgb_difference": sum(differences) / len(differences),
        "maximum_absolute_linear_rgb_difference": max(differences),
        "changed_pixel_count_at_1e-5": changed_pixels,
        "input_pixels_in_softness_band": transitioned,
        "softness_band": [0.27, 0.57],
    }
    (output / "settings.json").write_text(json.dumps({
        "renderer": "external-builtin-glow/glow_worker.py",
        "dimensions": [width, height],
        "common_parameters": {"amount": 1.15, "radius": 10.0, "threshold": 0.42},
        "before": {"threshold_softness": 0.0},
        "after": {"threshold_softness": 0.3},
        "comparison_metrics": metrics,
        "note": "Same source and exposure; only threshold softness changes.",
    }, indent=2) + "\n")
    (output / "comparison.html").write_text(f'''<!doctype html>
<html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width">
<title>Glow threshold softness</title>
<style>body{{font:16px system-ui,sans-serif;max-width:1100px;margin:2rem auto;padding:0 1rem;background:#17171b;color:#eee}}img{{max-width:100%;height:auto;display:block;margin:1rem 0}}.labels{{display:grid;grid-template-columns:1fr 1fr;gap:1rem}}.labels h2{{font-size:1rem}}</style>
<h1>Glow threshold softness</h1>
<p>Same dark-gradient source and exposure. Only threshold softness changes.</p>
<div class="labels"><h2>Hard extraction · softness 0</h2><h2>Smooth knee · softness 0.3</h2></div>
<img src="comparison.png" alt="Hard extraction on the left and smooth-knee glow on the right">
<h2>Near-threshold detail</h2><img src="threshold-edge-zoom.png" alt="Magnified hard and soft extraction around the cyan shape edge">
<p>Amount 1.15 · Radius 10 · Threshold 0.42 · 480 × 270 · sRGB display encoding.</p>
<p>Mean absolute linear RGB difference: {metrics['mean_absolute_linear_rgb_difference']:.7f}; maximum: {metrics['maximum_absolute_linear_rgb_difference']:.7f}; changed pixels (&gt;1e-5): {changed_pixels:,}; source pixels inside the softness band [0.27, 0.57]: {transitioned:,}.</p>
<p><a href="source.png">Source</a> · <a href="threshold-softness-0.png">Hard render</a> · <a href="threshold-softness-0.3.png">Soft render</a> · <a href="settings.json">Settings and metrics</a></p>
</html>\n''')
    print(output)


if __name__ == "__main__" and len(sys.argv) == 2 and sys.argv[1] == "--render":
    render_fixture(ROOT / "out/glow-softness-threshold-knee")
elif __name__ == "__main__" and len(sys.argv) == 3 and sys.argv[1] == "--render":
    render_fixture(Path(sys.argv[2]).resolve())
elif __name__ == "__main__":
    unittest.main()
