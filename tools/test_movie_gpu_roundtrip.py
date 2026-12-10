#!/usr/bin/env python3
"""Exercise the production Metal converter through AVAssetWriter/Reader."""

from __future__ import annotations

import hashlib
import json
import os
import pathlib
import struct
import subprocess
import time
import zlib


ROOT = pathlib.Path(__file__).resolve().parents[1]
HELPER = pathlib.Path(os.environ.get("AFS_MOVIE_HELPER", str(ROOT / "target/release/afs-movie")))
WIDTH = 64
HEIGHT = 64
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


def png_chunk(kind: bytes, payload: bytes) -> bytes:
    return (
        struct.pack(">I", len(payload))
        + kind
        + payload
        + struct.pack(">I", zlib.crc32(kind + payload))
    )


def write_fixture(path: pathlib.Path) -> None:
    rows = bytearray()
    for y in range(HEIGHT):
        rows.append(0)
        for x in range(WIDTH):
            rows.extend(PIXELS[(y % 2) * 6 + (x % 6)])
    header = struct.pack(">IIBBBBB", WIDTH, HEIGHT, 8, 6, 0, 0, 0)
    png = b"\x89PNG\r\n\x1a\n"
    png += png_chunk(b"IHDR", header) + png_chunk(b"sRGB", b"\x00")
    png += png_chunk(b"IDAT", zlib.compress(bytes(rows), 9)) + png_chunk(b"IEND", b"")
    path.write_bytes(png)


def run(*args: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [str(HELPER), *args],
        check=True,
        capture_output=True,
        text=True,
        env={**os.environ, "CI_ENABLE_METAL": "1"},
    )


def main() -> None:
    if not HELPER.is_file():
        raise SystemExit(f"missing native helper: {HELPER}")
    output_root = pathlib.Path(
        os.environ.get(
            "AFS_MOVIE_ROUNDTRIP_OUT",
            str(ROOT / "out/perf-audit-2026-10-08/movie-gpu-roundtrip" / f"run-{time.time_ns()}"),
        )
    )
    output_root.mkdir(parents=True, exist_ok=False)
    sequence = output_root / "sequence"
    sequence.mkdir()
    fixture = sequence / "frame-000000.png"
    write_fixture(fixture)
    manifest = {
        "status": "complete",
        "firstFrame": 0,
        "lastFrame": 0,
        "completedFrames": 1,
        "width": WIDTH,
        "height": HEIGHT,
        "fps": {"num": 30, "den": 1},
    }
    (sequence / "manifest.json").write_text(json.dumps(manifest, sort_keys=True))

    cases = []
    for codec, suffix, expected_codec, preserves_alpha in (
        ("h264", "mp4", "avc1", False),
        ("prores422", "mov", "apcn", False),
        ("prores4444", "mov", "ap4h", True),
    ):
        movie = output_root / f"roundtrip-{codec}.{suffix}"
        run("encode", str(sequence), str(movie), codec)
        report_path = output_root / f"inspect-{codec}.json"
        run("inspect", str(movie), str(report_path))
        report = json.loads(report_path.read_text())
        rgba_path = report_path.with_suffix(report_path.suffix + ".rgba")
        rgba = rgba_path.read_bytes()
        assert report["codec"] == expected_codec, (codec, report)
        assert report["frames"] == 1 and report["times"] == [0], (codec, report)
        assert (report["width"], report["height"]) == (WIDTH, HEIGHT), (codec, report)
        assert len(rgba) == WIDTH * HEIGHT * 4, (codec, len(rgba))

        # Pixel 0 is fully transparent red in the source. The production
        # encoder must black-matte opaque codecs and preserve alpha in 4444.
        first = list(rgba[:4])
        if preserves_alpha:
            assert first[3] == 0, (codec, first)
            assert rgba[7] in (0, 1, 2), (codec, list(rgba[4:8]))
        else:
            assert first[3] == 255 and max(first[:3]) <= 3, (codec, first)
            assert rgba[7] == 255, (codec, list(rgba[4:8]))
        # Opaque white must survive every codec and exercise a nonblack frame.
        white_offset = (5 * 4)
        assert min(rgba[white_offset : white_offset + 3]) >= 220, (
            codec,
            list(rgba[white_offset : white_offset + 4]),
        )
        cases.append(
            {
                "codec": codec,
                "sample_entry": report["codec"],
                "frames": report["frames"],
                "times": report["times"],
                "dimensions": [report["width"], report["height"]],
                "first_pixel_rgba": first,
                "partial_alpha": list(rgba[4:8]),
                "white_pixel_rgba": list(rgba[white_offset : white_offset + 4]),
                "movie_sha256": hashlib.sha256(movie.read_bytes()).hexdigest(),
                "decoded_rgba_sha256": hashlib.sha256(rgba).hexdigest(),
            }
        )

    evidence = {
        "status": "passed",
        "helper": str(HELPER),
        "fixture_sha256": hashlib.sha256(fixture.read_bytes()).hexdigest(),
        "dimensions": [WIDTH, HEIGHT],
        "cases": cases,
    }
    (output_root / "report.json").write_text(json.dumps(evidence, indent=2, sort_keys=True) + "\n")
    print(json.dumps({"report": str(output_root / "report.json"), **evidence}, sort_keys=True))


if __name__ == "__main__":
    main()
