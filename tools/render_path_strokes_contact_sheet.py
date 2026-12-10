#!/usr/bin/env python3
"""Build the labeled PNG review sheet from render_path_strokes_review outputs."""
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont
import sys

root = Path(sys.argv[1]) if len(sys.argv) > 1 else Path("out/review/trim-paths-20260927")
cases = [
    ("legacy-baseline", "Legacy source baseline (unchanged)"),
    ("draw-on-start", "Animated open path · frame 0"),
    ("draw-on-middle", "Animated open path · frame 12"),
    ("draw-on-end", "Animated open path · frame 24"),
    ("closed-seam-wrap", "Closed path · trim 75% → 25%"),
    ("two-ended-taper", "Open stroke · tapered start and end"),
    ("self-crossing-taper", "Self-crossing tapered stroke"),
]
thumb_w, thumb_h = 400, 225
label_h, gap, margin = 34, 18, 24
columns = 3
rows = (len(cases) + columns - 1) // columns
sheet = Image.new(
    "RGB",
    (margin * 2 + columns * (thumb_w + gap) - gap,
     margin * 2 + rows * (thumb_h + label_h + gap) - gap),
    (28, 30, 36),
)
draw = ImageDraw.Draw(sheet)
try:
    font = ImageFont.truetype("/System/Library/Fonts/Supplemental/Arial.ttf", 16)
    title_font = ImageFont.truetype("/System/Library/Fonts/Supplemental/Arial.ttf", 22)
except OSError:
    font = ImageFont.load_default()
    title_font = font
draw.text((margin, 6), "Trim Paths and Taper · deterministic render review", fill=(246, 247, 250), font=title_font)

top = 42
for index, (slug, label) in enumerate(cases):
    x = margin + (index % columns) * (thumb_w + gap)
    y = top + (index // columns) * (thumb_h + label_h + gap)
    image = Image.open(root / f"{slug}.png").convert("RGBA")
    image.thumbnail((thumb_w, thumb_h), Image.Resampling.LANCZOS)
    preview = Image.new("RGBA", (thumb_w, thumb_h))
    pixels = preview.load()
    for py in range(thumb_h):
        for px in range(thumb_w):
            c = 0.12 if ((px // 16) + (py // 16)) % 2 == 0 else 0.20
            v = int(c * 255)
            pixels[px, py] = (v, v, v, 255)
    preview.alpha_composite(image.resize((thumb_w, thumb_h), Image.Resampling.LANCZOS))
    sheet.paste(preview.convert("RGB"), (x, y))
    draw.text((x, y + thumb_h + 7), label, fill=(226, 229, 235), font=font)

out = root / "contact-sheet.png"
sheet.save(out)
print(out)
