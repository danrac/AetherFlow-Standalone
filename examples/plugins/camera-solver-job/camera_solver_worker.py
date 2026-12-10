#!/usr/bin/env python3
"""OpenMVG geometry worker consuming host-generated GPU feature artifacts."""
import hashlib
import json
import math
import os
from pathlib import Path, PurePosixPath
import shutil
import stat
import subprocess
import sys
import threading

PROTOCOL = "aetherflow.analysis-job.v1"
ARTIFACT_SCHEMA = "camera.gpu-artifacts.v1"
MAX_WORKSPACE_BYTES = 8 * 1024 * 1024 * 1024
MAX_MANIFEST_BYTES = 4 * 1024 * 1024
MAX_ARTIFACT_BYTES = 160 * 1024 * 1024
MAX_INPUT_BYTES = 256 * 1024 * 1024
MAX_VIEWS = 1536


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
    for root, dirs, files in os.walk(directory, followlinks=False):
        dirs[:] = [name for name in dirs if not (Path(root) / name).is_symlink()]
        for name in files:
            path = Path(root) / name
            try:
                info = path.lstat()
                if not path.is_symlink() and path.is_file():
                    total += info.st_size
            except OSError:
                pass
            if total > MAX_WORKSPACE_BYTES:
                return total
    return total


def digest_regular_file(path, limit, cancelled=None):
    info = path.lstat()
    if path.is_symlink() or not path.is_file() or info.st_size < 0 or info.st_size > limit:
        raise ValueError("GPU artifact is not a bounded regular file")
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        size = 0
        while True:
            if cancelled is not None and cancelled.is_set():
                raise InterruptedError("Camera analysis cancelled while validating GPU artifacts")
            block = stream.read(1024 * 1024)
            if not block:
                break
            size += len(block)
            if size > limit:
                raise ValueError("GPU artifact grew beyond its size limit")
            digest.update(block)
    if size != info.st_size:
        raise ValueError("GPU artifact changed while it was being verified")
    return size, digest.hexdigest()


def read_manifest_snapshot(path, expected_sha256, cancelled):
    if (not isinstance(expected_sha256, str) or len(expected_sha256) != 64
            or any(char not in "0123456789abcdef" for char in expected_sha256)):
        raise ValueError("Host GPU artifact manifest digest is missing or invalid")
    flags = os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0)
    descriptor = os.open(path, flags)
    with os.fdopen(descriptor, "rb") as stream:
        before = os.fstat(stream.fileno())
        if not stat.S_ISREG(before.st_mode) or before.st_size < 0 or before.st_size > MAX_MANIFEST_BYTES:
            raise ValueError("GPU artifact manifest is not a bounded regular file")
        snapshot = bytearray()
        while True:
            if cancelled.is_set():
                raise InterruptedError("Camera analysis cancelled while reading the GPU artifact manifest")
            block = stream.read(64 * 1024)
            if not block:
                break
            snapshot.extend(block)
            if len(snapshot) > MAX_MANIFEST_BYTES:
                raise ValueError("GPU artifact manifest grew beyond its size limit")
        after = os.fstat(stream.fileno())
    if (len(snapshot) != before.st_size or before.st_dev != after.st_dev
            or before.st_ino != after.st_ino or before.st_size != after.st_size
            or before.st_mtime_ns != after.st_mtime_ns):
        raise ValueError("GPU artifact manifest changed while it was being read")
    payload = bytes(snapshot)
    if hashlib.sha256(payload).hexdigest() != expected_sha256:
        raise ValueError("GPU artifact manifest does not match the host-provided digest")
    return payload


def safe_artifact_path(root, relative):
    rel = PurePosixPath(relative)
    if rel.is_absolute() or not rel.parts or any(part in ("", ".", "..") for part in rel.parts):
        raise ValueError("GPU artifact path is invalid")
    if "\\" in relative:
        raise ValueError("GPU artifact path is invalid")
    path = root.joinpath(*rel.parts)
    current = root
    for part in rel.parts:
        current = current / part
        if current.is_symlink():
            raise ValueError("GPU artifact path contains a symbolic link")
    resolved_root = root.resolve(strict=True)
    resolved = path.resolve(strict=True)
    if resolved == resolved_root or resolved_root not in resolved.parents:
        raise ValueError("GPU artifact escaped its host-owned directory")
    return path


def validate_gpu_artifacts(context, image_names, image_size, source_fingerprint, overlap, cancelled):
    if context.get("gpuArtifactCapability") != ARTIFACT_SCHEMA:
        raise ValueError("Canonical Camera Tracker requires host GPU feature artifacts")
    output = Path(context["outputDirectory"]).absolute()
    if output.exists() or not output.parent.is_dir():
        raise ValueError("Solver output path is invalid")
    expected_root = output.parent / "camera-gpu-artifacts"
    requested_root = Path(context["gpuArtifactRoot"])
    if (requested_root.absolute() != expected_root.absolute()
            or requested_root.is_symlink() or expected_root.is_symlink()
            or not expected_root.is_dir()):
        raise ValueError("GPU artifact directory is outside the solver scratch area")
    root = requested_root.resolve(strict=True)
    if set(os.listdir(root)) != {"matches", "manifest.json", "preparation.log"}:
        raise ValueError("GPU artifact directory contains unexpected entries")
    manifest_path = root / "manifest.json"
    manifest_bytes = read_manifest_snapshot(
        manifest_path, context.get("gpuArtifactManifestSha256"), cancelled)
    manifest_size = len(manifest_bytes)
    manifest = json.loads(manifest_bytes)
    if not isinstance(manifest, dict) or set(manifest) != {
            "schema", "sourceFingerprint", "imageSize", "sequenceOverlap",
            "inputViews", "artifacts", "gpuReport"}:
        raise ValueError("GPU artifact manifest fields are invalid")
    if (manifest.get("schema") != ARTIFACT_SCHEMA
            or manifest.get("sourceFingerprint") != source_fingerprint
            or manifest.get("imageSize") != image_size
            or manifest.get("sequenceOverlap") != overlap):
        raise ValueError("GPU artifact manifest does not match this analysis request")
    views = manifest.get("inputViews")
    expected_views = context.get("gpuInputViews")
    if (not isinstance(views, list) or not isinstance(expected_views, list)
            or len(views) != len(image_names) or len(expected_views) != len(image_names)):
        raise ValueError("GPU artifact input identity list is invalid")
    if not all(isinstance(name, str) for name in image_names):
        raise ValueError("GPU artifact requested image names are invalid")
    for actual, expected, requested_name in zip(views, expected_views, image_names):
        if (not isinstance(actual, dict)
                or set(actual) != {"name", "compositionFrame", "identity", "input"}
                or not isinstance(expected, dict)
                or set(expected) != {"name", "compositionFrame", "identity"}
                or not isinstance(actual.get("name"), str)
                or actual.get("name") != requested_name
                or type(actual.get("compositionFrame")) is not int
                or type(expected.get("compositionFrame")) is not int
                or not isinstance(actual.get("identity"), dict)
                or not isinstance(expected.get("identity"), dict)
                or any(actual.get(key) != expected.get(key)
                       for key in ("name", "compositionFrame", "identity"))
                or not isinstance(actual.get("input"), dict)):
            raise ValueError("GPU artifact source identities changed")
    images = Path(context["imagesDirectory"]).resolve(strict=True)
    seen_stems = set()
    expected_files = {"matches/sfm_data.json", "matches/pairs.bin", "matches/image_describer.json",
                      "matches/matches.putative.txt"}
    input_total = 0
    for name, view in zip(image_names, views):
        if cancelled.is_set():
            raise InterruptedError("Camera analysis cancelled while validating host images")
        stem = Path(name).stem
        if not stem or stem in seen_stems or Path(name).name != name:
            raise ValueError("GPU artifact image names are ambiguous")
        seen_stems.add(stem)
        expected_files.update((f"matches/{stem}.feat", f"matches/{stem}.desc"))
        source_path = images / name
        source = view.get("input")
        if (not isinstance(source, dict) or set(source) != {"path", "size", "sha256"}
                or source.get("path") != name or type(source.get("size")) is not int
                or not isinstance(source.get("sha256"), str)):
            raise ValueError("GPU artifact input identity record is invalid")
        size, sha = digest_regular_file(source_path, MAX_INPUT_BYTES, cancelled)
        input_total += size
        if input_total > MAX_WORKSPACE_BYTES:
            raise ValueError("Host camera inputs exceed the 8 GiB workspace limit")
        if source != {"path": name, "size": size, "sha256": sha}:
            raise ValueError("GPU artifact input image identity changed")
    report = manifest.get("gpuReport")
    if (not isinstance(report, dict) or set(report) != {"views", "features", "pairs", "matches"}
            or report.get("views") != len(image_names)):
        raise ValueError("GPU artifact GPU report is invalid")
    artifacts = manifest.get("artifacts")
    if not isinstance(artifacts, list) or len(artifacts) != len(expected_files):
        raise ValueError("GPU artifact file inventory is incomplete")
    seen = set()
    verified = []
    total = manifest_size + input_total
    for item in artifacts:
        if cancelled.is_set():
            raise InterruptedError("Camera analysis cancelled while validating GPU artifacts")
        if (not isinstance(item, dict) or set(item) != {"path", "size", "sha256"}
                or not isinstance(item.get("path"), str) or type(item.get("size")) is not int
                or not isinstance(item.get("sha256"), str)):
            raise ValueError("GPU artifact inventory entry is invalid")
        relative = item["path"]
        if relative not in expected_files or relative in seen:
            raise ValueError("GPU artifact inventory contains an unexpected file")
        seen.add(relative)
        path = safe_artifact_path(root, relative)
        limit = MAX_ARTIFACT_BYTES if relative.endswith((".feat", ".desc")) else MAX_INPUT_BYTES
        size, sha = digest_regular_file(path, limit, cancelled)
        if item["size"] != size or item["sha256"] != sha:
            raise ValueError("GPU artifact size or digest does not match its manifest")
        total += size
        if total > MAX_WORKSPACE_BYTES:
            raise ValueError("GPU inputs and artifacts exceed the bounded workspace")
        verified.append((path, relative))
    expected_names = {PurePosixPath(path).name for path in expected_files}
    matches_dir = root / "matches"
    if (seen != expected_files or total > MAX_WORKSPACE_BYTES
            or set(os.listdir(matches_dir)) != expected_names):
        raise ValueError("GPU artifact set exceeded its bounded inventory")
    log_size, _ = digest_regular_file(root / "preparation.log", 16 * 1024 * 1024, cancelled)
    if total + log_size > MAX_WORKSPACE_BYTES:
        raise ValueError("GPU inputs and artifacts exceed the bounded workspace")
    return root, verified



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
        tool_names = ["openMVG_main_GeometricFilter", "openMVG_main_SfM",
                      "openMVG_main_ConvertSfM_DataFormat"]
        programs = {name: bin_dir / name for name in tool_names}
        missing = [str(path) for path in programs.values() if not path.is_file()]
        sensor_db = next((p for p in [root / "share/openMVG/sensor_width_camera_database.txt",
            root / "sensor_width_camera_database.txt",
            root / "share/openMVG/sensor_width_camera_database/sensor_width_camera_database.txt"] if p.is_file()), None)
        if sensor_db is None:
            missing.append("sensor_width_camera_database.txt")
        if missing:
            raise ValueError("OpenMVG runtime is incomplete: " + ", ".join(missing))

        images = Path(context["imagesDirectory"]).resolve(strict=True)
        names = context["imageNames"]
        if (not isinstance(names, list) or not 2 <= len(names) <= MAX_VIEWS
                or any(not isinstance(name, str) or Path(name).name != name
                       or not (images / name).is_file() or (images / name).is_symlink() for name in names)):
            raise ValueError("The host-provided analyzed frame set is missing or invalid")
        seed_pair = context["seedPair"]
        if len(seed_pair) != 2 or seed_pair[0] == seed_pair[1] or any(name not in names for name in seed_pair):
            raise ValueError("Initial seed pair must name two different analyzed frames")
        width, height = map(int, context["imageSize"])
        focal = float(params["focalPixels"])
        minimum_points = int(params["minimumPointsPerFrame"])
        overlap = int(context["sequenceOverlap"])
        if width <= 0 or height <= 0 or not math.isfinite(focal) or focal <= 0 or minimum_points < 8 or not 1 <= overlap <= 32:
            raise ValueError("Invalid source dimensions or camera settings")

        artifact_root, verified = validate_gpu_artifacts(context, names, [width, height],
            start.get("sourceFingerprint"), overlap, cancelled)
        if cancelled.is_set():
            emit(job_id, "cancelled")
            return 0
        output = Path(context["outputDirectory"])
        if output.exists():
            raise ValueError("Solver output directory already exists")
        reconstruction = output / "reconstruction"
        output.mkdir()
        reconstruction.mkdir()
        matches = output / "matches"
        # Both directories are sibling host-owned scratch paths. Rename the
        # verified artifact directory atomically instead of duplicating large
        # descriptors on disk.
        os.rename(artifact_root / "matches", matches)
        scene = matches / "sfm_data.json"
        pair_list = matches / "pairs.bin"
        putative = matches / "matches.putative.txt"
        geometric = matches / "matches.e.bin"
        focal_matrix = f"{focal};0;{width / 2};0;{focal};{height / 2};0;0;1"
        stages = [
            [programs[tool_names[0]], "-i", scene, "-m", putative, "-o", geometric,
             "-p", pair_list, "-g", "e", "-f", "1"],
            [programs[tool_names[1]], "-s", "INCREMENTAL", "-i", scene, "-m", matches,
             "-o", reconstruction, "-a", seed_pair[0], "-b", seed_pair[1]],
            [programs[tool_names[2]], "-i", reconstruction / "sfm_data.bin",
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
                    raise RuntimeError(f"OpenMVG geometry stage {index + 1}/3 failed ({process.returncode}): {tail}")
            if total_bytes(output.parent) > MAX_WORKSPACE_BYTES:
                raise RuntimeError("OpenMVG analysis exceeded the 8 GiB scratch limit")
            emit(job_id, "progress", fraction=(index + 1) / len(stages),
                 message=f"OpenMVG geometry stage {index + 1}/{len(stages)}")
        scene_path = reconstruction / "sfm_data.json"
        if not scene_path.is_file():
            raise RuntimeError("OpenMVG completed without a reconstructed scene")
        value = json.loads(scene_path.read_text())
        if not isinstance(value, dict):
            raise RuntimeError("OpenMVG scene result is not an object")
        emit(job_id, "result", value=value)
        return 0
    except Exception as error:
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
