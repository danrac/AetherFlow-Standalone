#!/usr/bin/env python3
"""Compare the native Metal movie-pixel conversion with an independent oracle.

Requires the macOS `target/release/afs-movie` helper built from native/Movie.swift.
The probe uses the exact converter called by production encode, then reads back
only for this test. Production encoding appends the GPU-written buffer directly.
"""

from __future__ import annotations

import hashlib
import json
import math
import os
import pathlib
import struct
import subprocess
import tempfile
import zlib


ROOT = pathlib.Path(__file__).resolve().parents[1]
HELPER = pathlib.Path(
    os.environ.get("AFS_MOVIE_HELPER", str(ROOT / "target/release/afs-movie"))
)
WIDTH = 6
HEIGHT = 2
PIXELS = [
    (255, 0, 0, 0),
    (255, 0, 0, 1),
    (255, 32, 8, 64),
    (200, 80, 16, 128),
    (64, 128, 192, 192),
    (255, 255, 255, 255),
    (0, 255, 0, 0),
    (12, 37, 91, 32),
    (36, 100, 220, 96),
    (0, 0, 255, 160),
    (173, 211, 47, 224),
    (19, 41, 77, 255),
]


def chunk(kind: bytes, payload: bytes) -> bytes:
    return struct.pack(">I", len(payload)) + kind + payload + struct.pack(">I", zlib.crc32(kind + payload))


def write_fixture(path: pathlib.Path) -> None:
    rows = bytearray()
    for y in range(HEIGHT):
        rows.append(0)
        for x in range(WIDTH):
            rows.extend(PIXELS[y * WIDTH + x])
    header = struct.pack(">IIBBBBB", WIDTH, HEIGHT, 8, 6, 0, 0, 0)
    png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"sRGB", b"\x00")
    png += chunk(b"IDAT", zlib.compress(bytes(rows), 9)) + chunk(b"IEND", b"")
    path.write_bytes(png)


def decode_srgb(value: float) -> float:
    return value / 12.92 if value <= 0.04045 else ((value + 0.055) / 1.055) ** 2.4


def encode_transfer(value: float, transfer: str) -> float:
    value = min(1.0, max(0.0, value))
    if transfer == "srgb":
        return 12.92 * value if value <= 0.0031308 else 1.055 * value ** (1 / 2.4) - 0.055
    return 4.5 * value if value < 0.018 else 1.099 * value**0.45 - 0.099


def expected(alpha_mode: str, transfer: str) -> bytes:
    output = bytearray()
    for red, green, blue, alpha_byte in PIXELS:
        alpha = alpha_byte / 255.0
        channels = []
        for channel in (blue, green, red):
            linear = decode_srgb(channel / 255.0)
            if alpha_mode == "alpha":
                value = linear if alpha > 0 else 0.0
            else:
                value = linear * alpha
            encoded = encode_transfer(value, transfer)
            channels.append(min(255, max(0, math.floor(encoded * 255.0 + 0.5))))
        output.extend(channels)
        output.append(alpha_byte if alpha_mode == "alpha" else 255)
    return bytes(output)


def main() -> None:
    if not HELPER.is_file():
        raise SystemExit(f"missing native helper: {HELPER}")
    with tempfile.TemporaryDirectory(prefix="afs-movie-gpu-pixels-") as temporary:
        directory = pathlib.Path(temporary)
        source = directory / "fixture.png"
        write_fixture(source)
        source_hash = hashlib.sha256(source.read_bytes()).hexdigest()
        failures = []
        for alpha_mode in ("alpha", "opaque"):
            for transfer in ("srgb", "rec709"):
                output = directory / f"{alpha_mode}-{transfer}.bgra"
                process = subprocess.run(
                    [str(HELPER), "pixel-probe", str(source), str(output), alpha_mode, transfer],
                    check=True,
                    capture_output=True,
                    text=True,
                    env={**os.environ, "CI_ENABLE_METAL": "1"},
                )
                metadata = json.loads(process.stdout)
                assert metadata == {
                    "status": "complete",
                    "mode": "gpu-pixel-probe",
                    "width": WIDTH,
                    "height": HEIGHT,
                    "alpha": alpha_mode,
                    "transfer": transfer,
                }, metadata
                actual = output.read_bytes()
                reference = expected(alpha_mode, transfer)
                if actual != reference:
                    differences = [
                        (index, got, want)
                        for index, (got, want) in enumerate(zip(actual, reference))
                        if got != want
                    ]
                    failures.append(
                        f"{alpha_mode}/{transfer}: {len(differences)} byte differences; "
                        f"first={differences[:8]}, lengths={len(actual)}/{len(reference)}, "
                        f"helper stderr={process.stderr.strip()}"
                    )
                else:
                    print(
                        json.dumps(
                            {
                                "alpha": alpha_mode,
                                "transfer": transfer,
                                "pixels": WIDTH * HEIGHT,
                                "byte_differences": 0,
                                "fixture_sha256": source_hash,
                                "output_sha256": hashlib.sha256(actual).hexdigest(),
                            },
                            sort_keys=True,
                        )
                    )
        if failures:
            raise AssertionError("\n".join(failures))


if __name__ == "__main__":
    main()
