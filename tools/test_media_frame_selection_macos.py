#!/usr/bin/env python3
"""Opt-in macOS acceptance test for AVFoundation/FFmpeg video frame selection.

Example (use fresh output directories):
  python3 tools/test_media_frame_selection_macos.py \
    --afs target/debug/afs --movie-helper target/debug/afs-movie \
    --output-dir out/review/media-frame-selection-run

Requires macOS AVFoundation plus local ffmpeg/ffprobe. It copies the supplied
executables into a temporary isolated directory; it never replaces a shared
helper or modifies an installed application. The output directory must not
already exist and contains the generated VFR movie, rendered frames, and a JSON
report. The PNG reader below intentionally supports only 8-bit RGB/RGBA fixture
images and has no Pillow dependency.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import selectors
import shutil
import struct
import subprocess
import sys
import tempfile
import zlib
from fractions import Fraction
from pathlib import Path
from typing import Any


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def png_chunk(kind: bytes, data: bytes) -> bytes:
    return (
        struct.pack(">I", len(data))
        + kind
        + data
        + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)
    )


def write_rgb_png(path: Path, width: int, height: int, color: tuple[int, int, int]) -> None:
    row = b"\x00" + bytes(color) * width
    pixels = row * height
    header = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    path.write_bytes(
        b"\x89PNG\r\n\x1a\n"
        + png_chunk(b"IHDR", header)
        + png_chunk(b"IDAT", zlib.compress(pixels, level=6))
        + png_chunk(b"IEND", b"")
    )


def _paeth(left: int, above: int, upper_left: int) -> int:
    estimate = left + above - upper_left
    distances = (
        abs(estimate - left),
        abs(estimate - above),
        abs(estimate - upper_left),
    )
    return (left, above, upper_left)[distances.index(min(distances))]


def decode_rgb_png(path: Path) -> tuple[int, int, bytes]:
    data = path.read_bytes()
    if not data.startswith(b"\x89PNG\r\n\x1a\n"):
        raise RuntimeError(f"not a PNG: {path}")
    offset = 8
    width = height = bit_depth = color_type = None
    compressed = bytearray()
    while offset + 12 <= len(data):
        size = struct.unpack_from(">I", data, offset)[0]
        kind = data[offset + 4 : offset + 8]
        start = offset + 8
        end = start + size
        if end + 4 > len(data):
            raise RuntimeError(f"truncated PNG chunk in {path}")
        payload = data[start:end]
        if kind == b"IHDR":
            width, height, bit_depth, color_type, compression, filtering, interlace = (
                struct.unpack(">IIBBBBB", payload)
            )
            if compression != 0 or filtering != 0 or interlace != 0:
                raise RuntimeError(f"unsupported PNG encoding in {path}")
        elif kind == b"IDAT":
            compressed.extend(payload)
        elif kind == b"IEND":
            break
        offset = end + 4
    if width is None or height is None or bit_depth != 8 or color_type not in (2, 6):
        raise RuntimeError(f"unsupported PNG format in {path}")
    if not (1 <= width <= 1920 and 1 <= height <= 1080):
        raise RuntimeError(f"PNG dimensions outside fixture bounds: {width}x{height}")
    channels = 3 if color_type == 2 else 4
    stride = width * channels
    decoded = zlib.decompress(compressed)
    if len(decoded) != height * (stride + 1):
        raise RuntimeError(f"unexpected PNG pixel byte count in {path}")
    pixels = bytearray(height * stride)
    previous = bytearray(stride)
    source_offset = 0
    for y in range(height):
        filter_type = decoded[source_offset]
        source_offset += 1
        row = bytearray(decoded[source_offset : source_offset + stride])
        source_offset += stride
        for x in range(stride):
            left = row[x - channels] if x >= channels else 0
            above = previous[x]
            upper_left = previous[x - channels] if x >= channels else 0
            if filter_type == 1:
                row[x] = (row[x] + left) & 0xFF
            elif filter_type == 2:
                row[x] = (row[x] + above) & 0xFF
            elif filter_type == 3:
                row[x] = (row[x] + ((left + above) // 2)) & 0xFF
            elif filter_type == 4:
                row[x] = (row[x] + _paeth(left, above, upper_left)) & 0xFF
            elif filter_type != 0:
                raise RuntimeError(f"unsupported PNG filter {filter_type} in {path}")
        pixels[y * stride : (y + 1) * stride] = row
        previous = row
    if channels == 3:
        rgba = bytearray(width * height * 4)
        for index in range(width * height):
            rgba[index * 4 : index * 4 + 3] = pixels[index * 3 : index * 3 + 3]
            rgba[index * 4 + 3] = 255
        return width, height, bytes(rgba)
    return width, height, bytes(pixels)


def mean_rgb(path: Path) -> tuple[int, int, int]:
    width, height, rgba = decode_rgb_png(path)
    totals = [0, 0, 0]
    count = width * height
    for offset in range(0, len(rgba), 4):
        for channel in range(3):
            totals[channel] += rgba[offset + channel]
    return tuple(round(value / count) for value in totals)


def color_matches(path: Path, color: str) -> bool:
    red, green, blue = mean_rgb(path)
    if color == "red":
        return red > 150 and green < 100 and blue < 100
    if color == "green":
        return green > 70 and red < 80 and blue < 80
    if color == "blue":
        return blue > 150 and red < 80 and green < 80
    if color == "yellow":
        return red > 150 and green > 150 and blue < 100
    raise ValueError(color)


def run(command: list[str], *, env: dict[str, str], timeout: float = 60) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        command,
        env=env,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        timeout=timeout,
        check=False,
    )


def run_frame_server(helper: Path, video: Path, out_dir: Path) -> list[dict[str, Any]]:
    process = subprocess.Popen(
        [str(helper), "frame-server"],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        text=True,
    )
    samples: list[dict[str, Any]] = []
    selector = selectors.DefaultSelector()
    requests = [(0, 1), (4, 5), (1, 1)]
    try:
        assert process.stdin is not None and process.stdout is not None
        selector.register(process.stdout, selectors.EVENT_READ)
        for index, (num, den) in enumerate(requests):
            png_path = out_dir / f"avf-exact-{index}.png"
            raw_path = out_dir / f"avf-exact-{index}.rgba"
            responses = []
            for path, raw in ((png_path, False), (raw_path, True)):
                request = {
                    "path": str(video),
                    "num": num,
                    "den": den,
                    "output": str(path),
                    "raw": raw,
                }
                process.stdin.write(json.dumps(request, separators=(",", ":")) + "\n")
                process.stdin.flush()
                if not selector.select(timeout=30):
                    raise RuntimeError("AVFoundation frame server did not respond within 30 seconds")
                line = process.stdout.readline()
                if not line:
                    raise RuntimeError("AVFoundation frame server closed before responding")
                response = json.loads(line)
                if "error" in response:
                    raise RuntimeError(f"AVFoundation rejected exact fixture request {num}/{den}: {response['error']}")
                actual = response.get("pts")
                if not isinstance(actual, dict) or Fraction(actual["num"], actual["den"]) != Fraction(num, den):
                    raise RuntimeError(f"AVFoundation returned unexpected PTS for exact request {num}/{den}: {actual}")
                responses.append(response)
            if responses[0]["width"] != responses[1]["width"] or responses[0]["height"] != responses[1]["height"]:
                raise RuntimeError("raw and PNG AVFoundation outputs have different dimensions")
            width, height, png_rgba = decode_rgb_png(png_path)
            raw_rgba = raw_path.read_bytes()
            if len(raw_rgba) != width * height * 4:
                raise RuntimeError("AVFoundation raw output has an unexpected byte count")
            if raw_rgba != png_rgba:
                raise RuntimeError(f"raw RGBA differs from AVFoundation PNG pixels at PTS {num}/{den}")
            samples.append(
                {
                    "requested": {"num": num, "den": den},
                    "actual_pts": responses[0]["pts"],
                    "dimensions": [width, height],
                    "raw_sha256": hashlib.sha256(raw_rgba).hexdigest(),
                    "png_sha256": sha256(png_path),
                    "raw_matches_png_rgba": True,
                }
            )
    finally:
        selector.close()
        if process.stdin is not None:
            process.stdin.close()
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait(timeout=5)
    return samples


def project_document(video: Path) -> dict[str, Any]:
    return {
        "format": "aetherflow.project",
        "schemaVersion": 1,
        "requiredFeatures": [
            "composition.v1",
            "solid.v1",
            "linear-tracks.v1",
            "normal-over.v1",
            "project-items.v1",
            "media-sources.v1",
            "transform-2d.v1",
        ],
        "documentId": "media-frame-selection-vfr-fixture",
        "assets": [
            {
                "id": "motion",
                "name": "VFR frame selection fixture",
                "type": "video",
                "path": str(video),
                "duration": 2.0,
                "size": [320.0, 180.0],
                "colorLinear": [1.0, 1.0, 1.0, 1.0],
            }
        ],
        "compositions": [
            {
                "id": "main",
                "name": "VFR fixture",
                "width": 320,
                "height": 180,
                "fps": {"num": 20, "den": 1},
                "duration": {"num": 21, "den": 10},
                "workingSpace": "linear-srgb",
                "coverage": "pixel-center-point-v1",
                "layerOrder": ["footage"],
                "layers": [
                    {
                        "source": "motion",
                        "transform": {"rotation": 0.0, "scale": [1.0, 1.0], "anchor": [0.0, 0.0]},
                        "id": "footage",
                        "type": "solid",
                        "name": "Fixture video",
                        "size": [320.0, 180.0],
                        "colorLinear": [1.0, 1.0, 1.0, 1.0],
                        "position": [0.0, 0.0],
                        "opacity": 1.0,
                        "visible": True,
                        "blend": "normal",
                        "tracks": [],
                    }
                ],
            }
        ],
    }


def render_case(
    afs: Path,
    project: Path,
    frames: str,
    output: Path,
    env: dict[str, str],
    helper_log: Path,
    decoder_log: Path,
    expected_colors: dict[str, str] | None,
    expected_fallbacks: int,
) -> dict[str, Any]:
    helper_log.unlink(missing_ok=True)
    decoder_log.unlink(missing_ok=True)
    output.mkdir()
    result = run(
        [str(afs), "render", str(project), "--frames", frames, "--output", str(output)],
        env=env,
        timeout=120,
    )
    helper_lines = helper_log.read_text().splitlines() if helper_log.exists() else []
    decoder_lines = decoder_log.read_text().splitlines() if decoder_log.exists() else []
    if len(helper_lines) != 1 or helper_lines[0].split()[-1:] != ["frame-server"]:
        raise RuntimeError(f"expected one persistent helper launch for frame batch, saw {helper_lines}")
    if decoder_lines.count("ffmpeg") != expected_fallbacks or decoder_lines.count("ffprobe") != expected_fallbacks:
        raise RuntimeError(f"unexpected fallback invocation count: {decoder_lines}")
    outputs = sorted(output.glob("frame-*.png"))
    if expected_colors is None:
        if result.returncode == 0 or outputs:
            raise RuntimeError("past-end request unexpectedly rendered a frame")
        return {
            "returncode": result.returncode,
            "helper_launches": helper_lines,
            "fallback_calls": decoder_lines,
            "png_outputs": [],
            "stderr_excerpt": result.stderr[-2000:],
        }
    if result.returncode != 0:
        raise RuntimeError(f"render failed for frames {frames}: {result.stderr[-2000:]}")
    expected_names = {f"frame-{int(index):04}.png": color for index, color in expected_colors.items()}
    if {path.name for path in outputs} != set(expected_names):
        raise RuntimeError(f"unexpected render outputs: {[path.name for path in outputs]}")
    records = {}
    for path in outputs:
        if not color_matches(path, expected_names[path.name]):
            raise RuntimeError(f"{path.name} does not match expected {expected_names[path.name]} frame")
        records[path.name] = {
            "expected_frame": expected_names[path.name],
            "mean_rgb": list(mean_rgb(path)),
            "sha256": sha256(path),
        }
    return {
        "returncode": result.returncode,
        "helper_launches": helper_lines,
        "fallback_calls": decoder_lines,
        "png_outputs": records,
    }


def make_fixture(ffmpeg: Path, ffprobe: Path, out_dir: Path) -> tuple[Path, dict[str, Any]]:
    frames_dir = out_dir / "source-frames"
    frames_dir.mkdir()
    colors = {
        "red": (255, 0, 0),
        "green": (0, 255, 0),
        "blue": (0, 0, 255),
        "yellow": (255, 255, 0),
    }
    for name, color in colors.items():
        write_rgb_png(frames_dir / f"{name}.png", 320, 180, color)
    concat = out_dir / "frames.txt"
    concat.write_text(
        "file 'source-frames/red.png'\n"
        "duration 0.100\n"
        "file 'source-frames/green.png'\n"
        "duration 0.700\n"
        "file 'source-frames/blue.png'\n"
        "duration 0.200\n"
        "file 'source-frames/yellow.png'\n"
    )
    video = out_dir / "irregular-colors.mov"
    result = run(
        [
            str(ffmpeg),
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "concat",
            "-safe",
            "0",
            "-i",
            str(concat),
            "-fps_mode",
            "vfr",
            "-c:v",
            "libx264",
            "-preset",
            "fast",
            "-crf",
            "0",
            "-pix_fmt",
            "yuv420p",
            "-video_track_timescale",
            "1000",
            "-y",
            str(video),
        ],
        env=os.environ.copy(),
        timeout=60,
    )
    if result.returncode != 0:
        raise RuntimeError(f"could not generate VFR fixture: {result.stderr[-2000:]}")
    probe = run(
        [
            str(ffprobe),
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=time_base,codec_name,pix_fmt:frame=best_effort_timestamp,best_effort_timestamp_time",
            "-of",
            "json",
            str(video),
        ],
        env=os.environ.copy(),
    )
    if probe.returncode != 0:
        raise RuntimeError(f"ffprobe could not inspect VFR fixture: {probe.stderr[-2000:]}")
    metadata = json.loads(probe.stdout)
    stream = metadata["streams"][0]
    pts = [int(frame["best_effort_timestamp"]) for frame in metadata["frames"]]
    if stream["time_base"] != "1/1000" or pts != [0, 120, 800, 1000]:
        raise RuntimeError(f"fixture timestamps were not as specified: {metadata}")
    return video, {
        "path": str(video),
        "sha256": sha256(video),
        "codec": stream["codec_name"],
        "pixel_format": stream["pix_fmt"],
        "time_base": stream["time_base"],
        "pts_ticks": pts,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--afs", required=True, type=Path, help="built AetherFlow CLI binary")
    parser.add_argument("--movie-helper", required=True, type=Path, help="matching afs-movie binary")
    parser.add_argument("--output-dir", required=True, type=Path, help="new, non-existing evidence directory")
    parser.add_argument("--ffmpeg", type=Path, default=Path(shutil.which("ffmpeg") or ""))
    parser.add_argument("--ffprobe", type=Path, default=Path(shutil.which("ffprobe") or ""))
    args = parser.parse_args()
    if sys.platform != "darwin":
        print("SKIP: this acceptance test requires macOS AVFoundation", file=sys.stderr)
        return 77
    for label, executable in (("afs", args.afs), ("movie helper", args.movie_helper), ("ffmpeg", args.ffmpeg), ("ffprobe", args.ffprobe)):
        if not executable.is_file():
            parser.error(f"{label} executable does not exist: {executable}")
    output = args.output_dir.expanduser().resolve()
    if output.exists():
        parser.error(f"output directory already exists; choose a fresh path: {output}")
    output.mkdir(parents=True)
    try:
        video, fixture_report = make_fixture(args.ffmpeg.resolve(), args.ffprobe.resolve(), output)
        project = output / "fixture-project.aetherflow.json"
        project.write_text(json.dumps(project_document(video), separators=(",", ":")) + "\n")
        direct_samples = run_frame_server(args.movie_helper.resolve(), video, output)
        report: dict[str, Any] = {
            "test": "macOS AVFoundation/FFmpeg frame selection acceptance",
            "fixture": fixture_report,
            "inputs": {
                "afs_path": str(args.afs.resolve()),
                "afs_sha256": sha256(args.afs.resolve()),
                "movie_helper_path": str(args.movie_helper.resolve()),
                "movie_helper_sha256": sha256(args.movie_helper.resolve()),
            },
            "source_sha256": {
                "media_rs": sha256(Path(__file__).resolve().parents[1] / "src/media.rs"),
                "movie_swift": sha256(Path(__file__).resolve().parents[1] / "native/Movie.swift"),
            },
            "direct_avfoundation_raw_png_equivalence": direct_samples,
        }
        with tempfile.TemporaryDirectory(prefix="afs-media-frame-selection-") as stage_temp:
            stage = Path(stage_temp)
            staged_afs = stage / "afs"
            staged_helper_real = stage / "afs-movie-real"
            staged_helper = stage / "afs-movie"
            shutil.copy2(args.afs.resolve(), staged_afs)
            shutil.copy2(args.movie_helper.resolve(), staged_helper_real)
            staged_afs.chmod(staged_afs.stat().st_mode | 0o100)
            staged_helper_real.chmod(staged_helper_real.stat().st_mode | 0o100)
            helper_log = output / "helper-launches.log"
            ffmpeg_log = output / "media-tools.log"
            staged_helper.write_text(
                "#!/bin/sh\n"
                "printf '%s %s\\n' \"$$\" \"$*\" >> \"$AFS_TEST_HELPER_LOG\"\n"
                "exec \"$AFS_TEST_REAL_HELPER\" \"$@\"\n"
            )
            staged_helper.chmod(0o755)
            ffmpeg_wrapper = stage / "ffmpeg-wrapper"
            ffprobe_wrapper = stage / "ffprobe-wrapper"
            for path, target in ((ffmpeg_wrapper, "AFS_TEST_FFMPEG"), (ffprobe_wrapper, "AFS_TEST_FFPROBE")):
                path.write_text(
                    "#!/bin/sh\n"
                    f"printf '%s\\n' '{target.removeprefix('AFS_TEST_').lower()}' >> \"$AFS_TEST_MEDIA_LOG\"\n"
                    f"exec \"${target}\" \"$@\"\n"
                )
                path.chmod(0o755)
            env = os.environ.copy()
            env.update(
                {
                    "AFS_TEST_HELPER_LOG": str(helper_log),
                    "AFS_TEST_REAL_HELPER": str(staged_helper_real),
                    "AFS_TEST_MEDIA_LOG": str(ffmpeg_log),
                    "AFS_TEST_FFMPEG": str(args.ffmpeg.resolve()),
                    "AFS_TEST_FFPROBE": str(args.ffprobe.resolve()),
                    "AFS_FFMPEG": str(ffmpeg_wrapper),
                    "AFS_FFPROBE": str(ffprobe_wrapper),
                }
            )
            exact = render_case(
                staged_afs,
                project,
                "0,16,20",
                output / "render-exact",
                env,
                helper_log,
                ffmpeg_log,
                {"0": "red", "16": "blue", "20": "yellow"},
                0,
            )
            fallback = render_case(
                staged_afs,
                project,
                "1,12",
                output / "render-nonexact",
                env,
                helper_log,
                ffmpeg_log,
                {"1": "green", "12": "blue"},
                2,
            )
            eof = render_case(
                staged_afs,
                project,
                "21",
                output / "render-past-end",
                env,
                helper_log,
                ffmpeg_log,
                None,
                1,
            )
            report["app_frame_batches"] = {
                "exact_pts_native_only": exact,
                "nonexact_pts_one_ffmpeg_fallback_each": fallback,
                "past_end_no_last_frame_clamp": eof,
            }
        (output / "acceptance-report.json").write_text(json.dumps(report, indent=2) + "\n")
        print(json.dumps(report, indent=2))
        print(f"Evidence directory: {output}")
        return 0
    except Exception as exc:  # Preserve generated artifacts for diagnosis.
        failure = {"status": "FAIL", "error": str(exc), "output_dir": str(output)}
        (output / "failure.json").write_text(json.dumps(failure, indent=2) + "\n")
        print(json.dumps(failure, indent=2), file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
