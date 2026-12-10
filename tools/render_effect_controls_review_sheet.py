#!/usr/bin/env python3
"""Tile output from `render_effect_controls_review` for quick visual review."""
import argparse
import textwrap
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont


CASES = [
    "curves-untreated-source",
    "curves-master-contrast",
    "curves-red-channel",
    "curves-green-channel",
    "curves-blue-channel",
    "curves-alpha-channel",
    "turbulence-identity",
    "turbulence-offset-rotation-phase",
    "voronoi-legacy-identity",
    "voronoi-transformed",
    "voronoi-low-jitter",
]
DETAILS = {
    "curves-untreated-source": "Untreated multicolor source",
    "curves-master-contrast": "Master points (0.32, 0.16) and (0.68, 0.84)",
    "curves-red-channel": "Red midpoint (0.50, 0.08)",
    "curves-green-channel": "Green midpoint (0.50, 0.92)",
    "curves-blue-channel": "Blue midpoint (0.50, 0.08)",
    "curves-alpha-channel": "Grayscale ramp · alpha midpoint (0.50, 0.08)",
    "turbulence-identity": "Scale 34 · seed 23 · no transform",
    "turbulence-offset-rotation-phase": "Offset 28 / −16 · rotation 32° · phase 0.4",
    "voronoi-legacy-identity": "Scale 32 · seed 23 · jitter 1.0",
    "voronoi-transformed": "Offset 24 / −12 · rotation 28° · phase 0.35",
    "voronoi-low-jitter": "Same transform · jitter 0.18",
}


def title(slug: str) -> str:
    return slug.replace("-", " ").title()


def over_checker(image: Image.Image) -> Image.Image:
    image = image.convert("RGBA")
    background = Image.new("RGB", image.size, (48, 50, 57))
    draw = ImageDraw.Draw(background)
    square = 16
    for y in range(0, image.height, square):
        for x in range(0, image.width, square):
            if (x // square + y // square) % 2:
                draw.rectangle((x, y, x + square - 1, y + square - 1), fill=(74, 77, 86))
    background.paste(image, mask=image.getchannel("A"))
    return background


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument(
        "directory",
        nargs="?",
        type=Path,
        default=Path("out/review/effect-controls-20260927"),
    )
    args = parser.parse_args()
    directory = args.directory
    first = Image.open(directory / f"{CASES[0]}-host.png").convert("RGB")
    width, height = first.size
    columns = 4
    rows = (len(CASES) + columns - 1) // columns
    gap, margin, header, footer = 16, 18, 34, 52
    tile_width = width * 2 + 8
    tile_height = height + header + footer
    sheet = Image.new(
        "RGB",
        (margin * 2 + columns * tile_width + (columns - 1) * gap,
         margin * 2 + rows * tile_height + (rows - 1) * gap),
        (26, 28, 34),
    )
    draw = ImageDraw.Draw(sheet)
    try:
        font = ImageFont.truetype("/System/Library/Fonts/Supplemental/Arial.ttf", 15)
        small = ImageFont.truetype("/System/Fonts/Supplemental/Arial.ttf", 12)
    except OSError:
        font = small = ImageFont.load_default()
    report_lines = (directory / "render-report.txt").read_text(encoding="utf-8").splitlines()
    for index, case in enumerate(CASES):
        x = margin + (index % columns) * (tile_width + gap)
        y = margin + (index // columns) * (tile_height + gap)
        draw.text((x, y), title(case), font=font, fill=(243, 244, 248))
        draw.text((x, y + 19), "HOST", font=small, fill=(182, 190, 205))
        draw.text((x + width + 8, y + 19), "EXTERNAL", font=small, fill=(182, 190, 205))
        host = over_checker(Image.open(directory / f"{case}-host.png"))
        external = over_checker(Image.open(directory / f"{case}-external.png"))
        sheet.paste(host, (x, y + header))
        sheet.paste(external, (x + width + 8, y + header))
        line = report_lines[len(CASES) + index]
        metric = line.split(": ", 1)[-1]
        caption = f"{DETAILS[case]}\n{metric}"
        draw.multiline_text(
            (x, y + header + height + 4),
            "\n".join(textwrap.wrap(caption, width=52)),
            font=small,
            fill=(197, 201, 211),
            spacing=1,
        )
    sheet.save(directory / "contact-sheet.png")
    (directory / "index.html").write_text(
        "<!doctype html><meta charset='utf-8'><title>Effect control review</title>"
        "<style>body{background:#181a20;color:#eee;font:16px system-ui;margin:2rem}"
        "img{max-width:100%;height:auto}</style>"
        "<h1>Curves, Turbulence, and Voronoi review</h1>"
        "<p>Each comparison uses a deterministic 224×144 RGBA input and shows host output beside the external worker."
        "Alpha is composited over a checkerboard for visual review. The render report separately records exact repeat determinism,"
        " linear RGBA comparison, and 8-bit display conversion deltas.</p>"
        "<img src='contact-sheet.png'>\n",
        encoding="utf-8",
    )
    print(directory / "contact-sheet.png")


if __name__ == "__main__":
    main()
