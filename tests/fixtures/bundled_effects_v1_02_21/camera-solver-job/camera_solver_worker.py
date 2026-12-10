#!/usr/bin/env python3
"""OpenMVG analysis package using AetherFlow's cancellable job protocol."""
import json
import math
import os
from pathlib import Path
import subprocess
import sys
import threading
import time

PROTOCOL = "aetherflow.analysis-job.v1"
MAX_WORKSPACE_BYTES = 8 * 1024 * 1024 * 1024


def emit(job_id, event_type, **fields):
    print(json.dumps({"protocol": PROTOCOL, "jobId": job_id, "type": event_type, **fields},
                     separators=(",", ":")), flush=True)


def fail(job_id, code, message):
    emit(job_id, "error", error={"code": code, "message": str(message)[:4096]})


def read_cancel(job_id, cancelled):
    for line in sys.stdin:
        try:
            value = json.loads(line)
        except json.JSONDecodeError:
            continue
        if (value.get("protocol") == PROTOCOL and value.get("jobId") == job_id
                and value.get("type") == "cancel"):
            cancelled.set()
            return


def total_bytes(directory):
    total = 0
    for root, _, files in os.walk(directory):
        for name in files:
            try:
                total += (Path(root) / name).stat().st_size
            except OSError:
                pass
            if total > MAX_WORKSPACE_BYTES:
                return total
    return total


def main():
    start = json.loads(sys.stdin.readline())
    if start.get("protocol") != PROTOCOL or start.get("type") != "start":
        raise SystemExit("invalid analysis-job start request")
    job_id = start.get("jobId")
    params = start.get("parameters", {})
    context = start.get("context", {})
    cancelled = threading.Event()
    threading.Thread(target=read_cancel, args=(job_id, cancelled), daemon=True).start()
    process = None
    try:
        root = Path(context["runtimeRoot"]).resolve(strict=True)
        bin_dir = root / "bin" if (root / "bin").is_dir() else root
        tool = lambda name: bin_dir / name
        sensor_candidates = [
            root / "share/openMVG/sensor_width_camera_database.txt",
            root / "sensor_width_camera_database.txt",
            root / "share/openMVG/sensor_width_camera_database/sensor_width_camera_database.txt",
        ]
        sensor_db = next((p for p in sensor_candidates if p.is_file()), None)
        required = [
            "openMVG_main_SfMInit_ImageListing", "openMVG_main_ComputeFeatures",
            "openMVG_main_PairGenerator", "openMVG_main_ComputeMatches",
            "openMVG_main_GeometricFilter", "openMVG_main_SfM",
            "openMVG_main_ConvertSfM_DataFormat",
        ]
        programs = {name: tool(name) for name in required}
        missing = [str(path) for path in programs.values() if not path.is_file()]
        if sensor_db is None:
            missing.append("sensor_width_camera_database.txt")
        if missing:
            raise ValueError("OpenMVG runtime is incomplete: " + ", ".join(missing))

        images = Path(context["imagesDirectory"]).resolve(strict=True)
        names = context["imageNames"]
        if not names or any(Path(name).name != name or not (images / name).is_file() for name in names):
            raise ValueError("The host-provided analyzed frame set is missing or invalid")
        seed_pair = context["seedPair"]
        if len(seed_pair) != 2 or seed_pair[0] == seed_pair[1] or any(name not in names for name in seed_pair):
            raise ValueError("Initial seed pair must name two different analyzed frames")
        width, height = map(int, context["imageSize"])
        focal = float(params["focalPixels"])
        minimum_points = int(params["minimumPointsPerFrame"])
        if width <= 0 or height <= 0 or not math.isfinite(focal) or focal <= 0 or minimum_points < 8:
            raise ValueError("Invalid source dimensions or camera settings")

        output = Path(context["outputDirectory"])
        if output.exists():
            raise ValueError("Solver output directory already exists")
        matches = output / "matches"
        reconstruction = output / "reconstruction"
        matches.mkdir(parents=True)
        reconstruction.mkdir()
        scene = matches / "sfm_data.json"
        pair_list = matches / "pairs.bin"
        putative = matches / "matches.putative.bin"
        geometric = matches / "matches.e.bin"
        focal_matrix = f"{focal};0;{width / 2};0;{focal};{height / 2};0;0;1"
        overlap = int(context["sequenceOverlap"])
        stages = [
            [programs[required[0]], "-i", images, "-d", sensor_db, "-o", matches,
             "-k", focal_matrix, "-c", "1", "-g", "1"],
            [programs[required[1]], "-i", scene, "-o", matches, "-m", "SIFT", "-f", "1"],
            [programs[required[2]], "-i", scene, "-o", pair_list, "-m", "CONTIGUOUS", "-c", str(overlap)],
            [programs[required[3]], "-i", scene, "-o", putative, "-p", pair_list, "-n", "AUTO", "-f", "1"],
            [programs[required[4]], "-i", scene, "-m", putative, "-o", geometric,
             "-p", pair_list, "-g", "e", "-f", "1"],
            [programs[required[5]], "-s", "INCREMENTAL", "-i", scene, "-m", matches,
             "-o", reconstruction, "-a", seed_pair[0], "-b", seed_pair[1]],
            [programs[required[6]], "-i", reconstruction / "sfm_data.bin",
             "-o", reconstruction / "sfm_data.json", "-V", "-E", "-I", "-S"],
        ]
        log_path = output / "openmvg.log"
        for index, args in enumerate(stages):
            if cancelled.is_set():
                emit(job_id, "cancelled")
                return 0
            with log_path.open("ab") as log:
                process = subprocess.Popen([str(arg) for arg in args], stdout=subprocess.DEVNULL, stderr=log)
                while process.poll() is None:
                    if cancelled.wait(0.05):
                        process.terminate()
                        try:
                            process.wait(timeout=2)
                        except subprocess.TimeoutExpired:
                            process.kill()
                            process.wait()
                        emit(job_id, "cancelled")
                        return 0
                if process.returncode != 0:
                    with log_path.open("rb") as log:
                        log.seek(max(0, log_path.stat().st_size - 3000))
                        tail = log.read(3000).decode(errors="replace")
                    raise RuntimeError(f"OpenMVG stage {index + 1}/7 failed ({process.returncode}): {tail}")
            if total_bytes(output) > MAX_WORKSPACE_BYTES:
                raise RuntimeError("OpenMVG analysis exceeded the 8 GiB scratch limit")
            emit(job_id, "progress", fraction=(index + 1) / len(stages),
                 message=f"OpenMVG stage {index + 1}/{len(stages)}")
        scene_path = reconstruction / "sfm_data.json"
        if not scene_path.is_file():
            raise RuntimeError("OpenMVG completed without a reconstructed scene")
        value = json.loads(scene_path.read_text())
        if not isinstance(value, dict):
            raise RuntimeError("OpenMVG scene result is not an object")
        emit(job_id, "result", value=value)
        return 0
    except Exception as error:  # Worker errors cross the protocol as data.
        if process is not None and process.poll() is None:
            process.kill()
            process.wait()
        if cancelled.is_set():
            emit(job_id, "cancelled")
        else:
            fail(job_id, "CAMERA_SOLVE_FAILED", error)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
