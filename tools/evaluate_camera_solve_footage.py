#!/usr/bin/env python3
"""Run the local IMG_7330 real-footage camera-solve evaluation end to end.

This extracts a bounded analysis set from a selectable source-time range through
AetherFlow's media decoder, runs the installed OpenMVG CPU tools, then uses AetherFlow's
parser/apply/renderer to write a reviewable AFP scene and marker previews.
"""
import argparse
import json
import os
import shutil
import subprocess
from pathlib import Path


def run(command, *, log=None, env=None):
    command = [str(x) for x in command]
    environment = os.environ.copy()
    if env:
        environment.update(env)
    if log is None:
        subprocess.run(command, check=True, env=environment)
        return
    log.write("$ " + " ".join(command) + "\n")
    log.flush()
    result = subprocess.run(command, stdout=log, stderr=subprocess.STDOUT, env=environment)
    if result.returncode:
        raise subprocess.CalledProcessError(result.returncode, command)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("runtime", type=Path, help="Installed OpenMVG runtime root")
    parser.add_argument("output", type=Path, help="New output directory; it must not exist")
    parser.add_argument("--count", type=int, default=40, help="analysis frame count (default: 40)")
    parser.add_argument("--fps", type=int, default=2, help="analysis sampling rate, 1..30 fps (default: 2)")
    parser.add_argument("--start-seconds", type=int, default=0, help="integer source-time offset for a later clip range")
    parser.add_argument("--seed-start", type=int, default=2, help="OpenMVG seed start time in seconds")
    parser.add_argument("--seed-end", type=int, default=4, help="OpenMVG seed end time in seconds")
    parser.add_argument(
        "--review-seconds", type=float,
        help="limit the saved/review composition to the first N seconds of this range while solving the full sample set",
    )
    parser.add_argument(
        "--sequence-overlap", type=int, default=16,
        help="maximum contiguous image-pair gap in sampled views",
    )
    parser.add_argument(
        "--anchor", type=float, nargs=2, metavar=("X", "Y"),
        help="reference image feature in analysis pixels for the review attachment",
    )
    args = parser.parse_args()
    if not 1 <= args.count <= 1536 or not 1 <= args.fps <= 30:
        raise SystemExit("--count must be 1..1536 and --fps must be 1..30")
    if args.start_seconds < 0:
        raise SystemExit("--start-seconds must be nonnegative")
    if args.seed_start < 0 or args.seed_end <= args.seed_start:
        raise SystemExit("seed end must be after nonnegative seed start")
    if not 1 <= args.sequence_overlap <= 128:
        raise SystemExit("--sequence-overlap must be 1..128")
    seed_a, seed_b = args.seed_start * args.fps, args.seed_end * args.fps
    if seed_b >= args.count:
        raise SystemExit("analysis count must include both requested seed frames")
    repo = Path(__file__).resolve().parents[1]
    source = args.source.expanduser().resolve(strict=True)
    runtime = args.runtime.expanduser().resolve(strict=True)
    output = args.output.expanduser().resolve()
    if output.exists():
        raise SystemExit(f"Refusing to overwrite existing output folder: {output}")
    ffmpeg = shutil.which("ffmpeg") or "/opt/homebrew/bin/ffmpeg"
    ffprobe = shutil.which("ffprobe") or "/opt/homebrew/bin/ffprobe"
    if not ffmpeg or not ffprobe:
        raise SystemExit("Install FFmpeg (ffmpeg and ffprobe) to run this footage-only evaluation")
    bin_dir = runtime / "bin" if (runtime / "bin").is_dir() else runtime
    db_candidates = [
        runtime / "share/openMVG/sensor_width_camera_database.txt",
        runtime / "sensor_width_camera_database.txt",
        runtime / "share/openMVG/sensor_width_camera_database/sensor_width_camera_database.txt",
    ]
    database = next((p for p in db_candidates if p.is_file()), None)
    if not database:
        raise SystemExit("OpenMVG sensor_width_camera_database.txt is missing")
    tools = [
        "openMVG_main_SfMInit_ImageListing", "openMVG_main_ComputeFeatures",
        "openMVG_main_PairGenerator", "openMVG_main_ComputeMatches",
        "openMVG_main_GeometricFilter", "openMVG_main_SfM",
        "openMVG_main_ConvertSfM_DataFormat",
    ]
    exe = {name: bin_dir / name for name in tools}
    missing = [str(path) for path in exe.values() if not path.is_file()]
    if missing:
        raise SystemExit("OpenMVG runtime is incomplete: " + ", ".join(missing))

    output.mkdir(parents=True)
    images = output / "images"
    matches = output / "matches"
    reconstruction = output / "reconstruction"
    images.mkdir(); matches.mkdir(); reconstruction.mkdir()
    map_path = output / "frame-map.json"
    run([
        "sh", repo / "tools/cargo.sh", "run", "--offline", "--locked",
        "--example", "extract_camera_solve_frames", "--", source, images, map_path, args.count, args.fps, args.start_seconds,
    ], env={"AFS_FFMPEG": ffmpeg, "AFS_FFPROBE": ffprobe})
    frame_map = json.loads(map_path.read_text())
    width, height = frame_map["sourceSize"]
    if width * 9 != height * 16:
        raise SystemExit("This reproducible sample profile expects square-pixel 16:9 source footage")
    samples = frame_map["samples"]
    if len(samples) != args.count or len(list(images.glob("*.png"))) != args.count:
        raise SystemExit(f"AetherFlow did not produce all {args.count} requested analysis frames")
    review_count = args.count
    if args.review_seconds is not None:
        if args.review_seconds <= 0:
            raise SystemExit("--review-seconds must be positive")
        exact_frames = args.review_seconds * args.fps
        review_count = round(exact_frames)
        if abs(exact_frames - review_count) > 1e-9 or not 3 <= review_count <= args.count:
            raise SystemExit("--review-seconds must map to 3..--count whole sampled frames")
    review_video = output / "IMG_7330-analysis-plates.mov"
    run([
        ffmpeg, "-hide_banner", "-loglevel", "error", "-y",
        "-framerate", args.fps, "-i", images / "afs_%05d.png",
        "-c:v", "png", "-pix_fmt", "rgb24", "-r", args.fps, review_video,
    ])
    frame_map["reviewVideo"] = str(review_video)
    frame_map["solveSampleCount"] = args.count
    frame_map["sourceStartSeconds"] = args.start_seconds
    map_path.write_text(json.dumps(frame_map, indent=2) + "\n")

    sfm = matches / "sfm_data.json"
    pairs = matches / "pairs.bin"
    putative = matches / "matches.putative.bin"
    geometric = matches / "matches.e.bin"
    scene = reconstruction / "sfm_data.json"
    commands = [
        [exe[tools[0]], "-i", images, "-d", database, "-o", matches,
         "-k", "1650;0;960;0;1650;540;0;0;1", "-c", "1", "-g", "1"],
        [exe[tools[1]], "-i", sfm, "-o", matches, "-m", "SIFT", "-f", "1"],
        [exe[tools[2]], "-i", sfm, "-o", pairs, "-m", "CONTIGUOUS", "-c", str(args.sequence_overlap)],
        [exe[tools[3]], "-i", sfm, "-o", putative, "-p", pairs, "-n", "AUTO", "-f", "1"],
        [exe[tools[4]], "-i", sfm, "-m", putative, "-o", geometric, "-p", pairs, "-g", "e", "-f", "1"],
        [exe[tools[5]], "-s", "INCREMENTAL", "-i", sfm, "-m", matches,
         "-o", reconstruction, "-a", f"afs_{seed_a:05}.png", "-b", f"afs_{seed_b:05}.png"],
        [exe[tools[6]], "-i", reconstruction / "sfm_data.bin", "-o", scene,
         "-V", "-E", "-I", "-S"],
    ]
    with (output / "openmvg.log").open("w") as log:
        for command in commands:
            run(command, log=log)
    review_map_path = map_path
    if review_count != args.count:
        review_frame_map = dict(frame_map)
        review_frame_map["samples"] = samples[:review_count]
        review_map_path = output / "frame-map-review.json"
        review_map_path.write_text(json.dumps(review_frame_map, indent=2) + "\n")
    builder = [
        "sh", repo / "tools/cargo.sh", "run", "--example", "camera_solve_footage", "--",
        review_map_path, scene, images, output / "IMG_7330-camera-solve.afp",
    ]
    if args.anchor:
        builder.extend(str(value) for value in args.anchor)
    run(builder, env={"AFS_FFMPEG": ffmpeg, "AFS_FFPROBE": ffprobe})
    print(output / "img7330-camera-solve-report.json")


if __name__ == "__main__":
    main()
