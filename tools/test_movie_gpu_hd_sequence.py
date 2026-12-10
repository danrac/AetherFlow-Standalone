#!/usr/bin/env python3
"""Production-path HD multi-frame Movie GPU conversion acceptance."""

from __future__ import annotations

import hashlib
import json
import os
import pathlib
import platform
import struct
import subprocess
import time
import zlib


ROOT = pathlib.Path(__file__).resolve().parents[1]
HELPER = pathlib.Path(os.environ.get("AFS_MOVIE_HELPER", str(ROOT / "target/release/afs-movie")))
WIDTH, HEIGHT = 1920, 1080
FRAME_COUNT = 8
FPS = 24
MARKER_X = tuple(200 + frame * 24 + 12 for frame in range(FRAME_COUNT))
SAMPLES = ((20, 20), (20, HEIGHT - 20), (52, 3)) + tuple((x, 312) for x in MARKER_X)


def sha(path: pathlib.Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def chunk(kind: bytes, payload: bytes) -> bytes:
    return struct.pack(">I", len(payload)) + kind + payload + struct.pack(">I", zlib.crc32(kind + payload))


def write_png(path: pathlib.Path, frame: int) -> None:
    rows = bytearray()
    for y in range(HEIGHT):
        row = bytearray(WIDTH * 4)
        for x in range(WIDTH):
            if x < 40 and y < 40:
                rgba = (240, 12, 16, 255)  # top orientation marker
            elif x < 40 and y >= HEIGHT - 40:
                rgba = (10, 20, 240, 255)  # bottom orientation marker
            elif 50 <= x < 58 and y < 8:
                rgba = (255, 0, 255, 0)  # transparent color must not leak
            elif 200 + frame * 24 <= x < 224 + frame * 24 and 300 <= y < 324:
                rgba = (30, 190, 60, 24 + frame * 30)
            else:
                rgba = ((x // 8 + frame * 9) & 255, (y // 8 * 3) & 255, (frame * 29) & 255, 255)
            offset = x * 4
            row[offset : offset + 4] = bytes(rgba)
        rows.append(0)
        rows.extend(row)
    header = struct.pack(">IIBBBBB", WIDTH, HEIGHT, 8, 6, 0, 0, 0)
    payload = b"\x89PNG\r\n\x1a\n"
    payload += chunk(b"IHDR", header) + chunk(b"sRGB", b"\x00")
    payload += chunk(b"IDAT", zlib.compress(bytes(rows), 3)) + chunk(b"IEND", b"")
    path.write_bytes(payload)


def run(*args: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [str(HELPER), *args],
        check=True,
        capture_output=True,
        text=True,
        env={**os.environ, "CI_ENABLE_METAL": "1"},
    )


def close_rgb(actual: list[int], expected: tuple[int, int, int], tolerance: int) -> bool:
    return all(abs(actual[channel] - expected[channel]) <= tolerance for channel in range(3))


def main() -> None:
    if not HELPER.is_file():
        raise SystemExit(f"missing native helper: {HELPER}")
    output = pathlib.Path(
        os.environ.get(
            "AFS_MOVIE_HD_OUT",
            str(ROOT / "out/perf-audit-2026-10-08/movie-gpu-hd" / f"run-{time.time_ns()}"),
        )
    )
    output.mkdir(parents=True, exist_ok=False)
    sequence = output / "sequence"
    sequence.mkdir()
    started_fixture = time.perf_counter()
    for frame in range(FRAME_COUNT):
        write_png(sequence / f"frame-{frame:06d}.png", frame)
    manifest = {
        "status": "complete",
        "firstFrame": 0,
        "lastFrame": FRAME_COUNT - 1,
        "completedFrames": FRAME_COUNT,
        "width": WIDTH,
        "height": HEIGHT,
        "fps": {"num": FPS, "den": 1},
    }
    (sequence / "manifest.json").write_text(json.dumps(manifest, sort_keys=True))
    fixture_seconds = time.perf_counter() - started_fixture
    fixture_hashes = [sha(sequence / f"frame-{frame:06d}.png") for frame in range(FRAME_COUNT)]
    coordinates = ";".join(f"{x},{y}" for x, y in SAMPLES)
    cases: list[dict[str, object]] = []

    for codec, suffix, expected_codec, preserves_alpha in (
        ("h264", "mp4", "avc1", False),
        ("prores4444", "mov", "ap4h", True),
    ):
        movie = output / f"hd-{codec}.{suffix}"
        encode_start = time.perf_counter()
        run("encode", str(sequence), str(movie), codec)
        encode_seconds = time.perf_counter() - encode_start
        report_path = output / f"inspect-{codec}.json"
        inspect_start = time.perf_counter()
        run("inspect-samples", str(movie), str(report_path), coordinates)
        inspect_seconds = time.perf_counter() - inspect_start
        report = json.loads(report_path.read_text())
        assert report["codec"] == expected_codec, (codec, report["codec"])
        expected_times = [frame / FPS for frame in range(FRAME_COUNT)]
        assert all(
            abs(actual["time"] - expected) <= 1e-7
            for actual, expected in zip(report["frames"], expected_times)
        ), (codec, report["frames"])
        assert len(report["frames"]) == FRAME_COUNT, (codec, report["frames"])
        assert (report["width"], report["height"]) == (WIDTH, HEIGHT), (codec, report)

        for frame_index, frame_report in enumerate(report["frames"]):
            pixels = frame_report["pixels"]
            top, bottom, transparent = pixels[:3]
            tolerance = 12 if codec == "h264" else 5
            assert close_rgb(top, (240, 12, 16), tolerance), (codec, frame_index, "top", top)
            assert close_rgb(bottom, (10, 20, 240), tolerance), (codec, frame_index, "bottom", bottom)
            expected_marker_alpha = 24 + frame_index * 30
            for marker_index, sample in enumerate(pixels[3:]):
                if preserves_alpha:
                    expected_alpha = expected_marker_alpha if marker_index == frame_index else 255
                    assert abs(sample[3] - expected_alpha) <= 2, (
                        codec,
                        frame_index,
                        marker_index,
                        sample,
                        expected_alpha,
                    )
                else:
                    assert sample[3] == 255, (codec, frame_index, marker_index, sample)
            if preserves_alpha:
                assert transparent[3] == 0, (codec, frame_index, "transparent", transparent)
                assert max(transparent[:3]) <= 2, (codec, frame_index, "transparent RGB leak", transparent)
            else:
                # H.264 4:2:0 quantization can leave a small decoded RGB residue
                # around a black-matted transparent block; ProRes is much tighter.
                black_tolerance = 12 if codec == "h264" else 3
                assert transparent[3] == 255 and max(transparent[:3]) <= black_tolerance, (
                    codec,
                    frame_index,
                    "opaque black matte",
                    transparent,
                )

        cases.append(
            {
                "codec": codec,
                "sample_entry": report["codec"],
                "frame_count": len(report["frames"]),
                "times_seconds": [frame["time"] for frame in report["frames"]],
                "dimensions": [WIDTH, HEIGHT],
                "coordinates_xy": SAMPLES,
                "samples_per_frame_rgba": [frame["pixels"] for frame in report["frames"]],
                "encode_seconds": encode_seconds,
                "inspect_seconds": inspect_seconds,
                "movie_sha256": sha(movie),
            }
        )

    evidence = {
        "status": "passed",
        "helper": str(HELPER),
        "helper_sha256": sha(HELPER),
        "source_movie_swift_sha256": sha(ROOT / "native/Movie.swift"),
        "script_sha256": sha(pathlib.Path(__file__)),
        "fixture_frame_sha256": fixture_hashes,
        "fixture_sequence_sha256": hashlib.sha256("".join(fixture_hashes).encode()).hexdigest(),
        "fixture_generation_seconds": fixture_seconds,
        "dimensions": [WIDTH, HEIGHT],
        "frames": FRAME_COUNT,
        "fps": FPS,
        "pixel_capture": "bounded AVAssetReader sample command; production encode diagnostics disabled",
        "cases": cases,
        "platform": platform.platform(),
    }
    (output / "report.json").write_text(json.dumps(evidence, indent=2, sort_keys=True) + "\n")
    print(json.dumps({"report": str(output / "report.json"), **evidence}, sort_keys=True))


if __name__ == "__main__":
    main()
