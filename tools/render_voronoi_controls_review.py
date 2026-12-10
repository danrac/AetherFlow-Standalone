#!/usr/bin/env python3
"""Render a labeled Voronoi controls preview using the shipped worker algorithm."""
import argparse
import importlib.util
import math
import textwrap
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parents[1]
WORKER = ROOT / "examples/plugins/external-builtin-voronoi/generator_worker.py"


def load_voronoi():
    spec = importlib.util.spec_from_file_location("voronoi_worker", WORKER)
    module = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    spec.loader.exec_module(module)
    return module.voronoi


def render_panel(voronoi, width, height, *, scale, seed, evolution, phase, offset_x, offset_y, rotation, jitter):
    canvas = Image.new("RGB", (width, height))
    pixels = canvas.load()
    angle = math.radians(rotation)
    sine, cosine = math.sin(angle), math.cos(angle)
    cx, cy = width / 2, height / 2
    identity = offset_x == 0 and offset_y == 0 and rotation == 0
    for y in range(height):
        for x in range(width):
            if identity:
                nx, ny = x / scale + evolution + phase, y / scale
            else:
                dx, dy = x - cx, y - cy
                nx = (dx * cosine - dy * sine + cx + offset_x) / scale + evolution + phase
                ny = (dx * sine + dy * cosine + cy + offset_y) / scale
            value = voronoi(nx, ny, seed, jitter)
            shade = round(255 * max(0.0, min(1.0, value)))
            pixels[x, y] = (shade, shade, shade)
    return canvas


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path, default=ROOT / "out/voronoi-transform-jitter-review")
    parser.add_argument("--width", type=int, default=288)
    parser.add_argument("--height", type=int, default=192)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    voronoi = load_voronoi()
    settings = [
        ("Legacy identity", dict(offset_x=0, offset_y=0, rotation=0, phase=0, jitter=1.0), "Old project defaults; omitted controls."),
        ("Transformed · full jitter", dict(offset_x=28, offset_y=-14, rotation=31, phase=0.4, jitter=1.0), "Offset X 28 px · Offset Y −14 px · Rotation 31° · Phase 0.4 cells · Jitter 1."),
        ("Transformed · centered points", dict(offset_x=28, offset_y=-14, rotation=31, phase=0.4, jitter=0.15), "Same transform · Jitter 0.15 moves feature points toward cell centers."),
    ]
    scale, seed, evolution = 31.0, 37, 0.18
    gap, heading, caption, margin = 16, 32, 60, 18
    sheet = Image.new("RGB", (margin * 2 + args.width * len(settings) + gap * (len(settings) - 1), margin * 2 + heading + args.height + caption), (26, 28, 34))
    draw = ImageDraw.Draw(sheet)
    try:
        font = ImageFont.truetype("/System/Library/Fonts/Supplemental/Arial.ttf", 15)
        small = ImageFont.truetype("/System/Library/Fonts/Supplemental/Arial.ttf", 12)
    except OSError:
        font, small = ImageFont.load_default(), ImageFont.load_default()
    for index, (title, values, details) in enumerate(settings):
        x = margin + index * (args.width + gap)
        draw.text((x, margin), title, fill=(242, 244, 250), font=font)
        panel = render_panel(voronoi, args.width, args.height, scale=scale, seed=seed, evolution=evolution, **values)
        sheet.paste(panel, (x, margin + heading))
        draw.multiline_text(
            (x, margin + heading + args.height + 5),
            "\n".join(textwrap.wrap(details, width=39)),
            fill=(197, 201, 211),
            font=small,
            spacing=2,
        )
    sheet.save(args.output / "contact-sheet.png")
    (args.output / "comparison.html").write_text(
        "<!doctype html><meta charset='utf-8'><title>Voronoi transform and jitter</title>"
        "<style>body{background:#181a20;color:#eee;font:16px system-ui;margin:2rem}img{max-width:100%;height:auto}p{color:#c5c8d0}</style>"
        "<h1>Voronoi transform, phase, and jitter</h1>"
        f"<p>Generated at {args.width}×{args.height} per panel with the checked-in external worker's Voronoi distance function. All panels use Scale {scale:g}, Evolution {evolution:g} cells/s, Seed {seed}, amount 1, same dimensions and time (1 s). Left preserves the old identity sampling. Middle adds canvas-space offset, rotation and cell-space phase while preserving full random feature positions. Right uses the same transform with lower jitter so cells approach a regular grid. This is a control preview, not an app UI screenshot.</p>"
        "<img src='contact-sheet.png'>\n",
        encoding="utf-8",
    )


if __name__ == "__main__":
    main()
