#!/usr/bin/env python3
"""Analysis-job adapter for the bundled offline Roto runtime."""
import json
import os
from pathlib import Path
import subprocess
import stat
import sys
import threading

PROTOCOL = "aetherflow.analysis-job.v1"
MAX_REQUEST = 64 * 1024 * 1024
MAX_RUNTIME_EVENT_BYTES = 1024 * 1024
MAX_MATTE_BYTES = 2 * 1024 * 1024


def emit(job_id, kind, **fields):
    message = {"protocol": PROTOCOL, "jobId": job_id, "type": kind, **fields}
    sys.stdout.write(json.dumps(message, separators=(",", ":")) + "\n")
    sys.stdout.flush()


def read_runtime_line(stream):
    raw = stream.readline(MAX_RUNTIME_EVENT_BYTES + 1)
    if len(raw) > MAX_RUNTIME_EVENT_BYTES:
        raise RuntimeError("Roto runtime event exceeds its size limit.")
    if not raw:
        return None
    try:
        return raw.decode("utf-8", errors="strict")
    except UnicodeDecodeError as error:
        raise RuntimeError("Roto runtime emitted invalid UTF-8.") from error


def regular_file_inside(root, name):
    if not isinstance(name, str) or Path(name).name != name or name in ("", ".", ".."):
        raise ValueError("Invalid job artifact name.")
    path = root / name
    try:
        metadata = path.lstat()
        resolved = path.resolve(strict=True)
    except OSError as error:
        raise ValueError("Job artifact is unavailable.") from error
    if stat.S_ISLNK(metadata.st_mode) or not stat.S_ISREG(metadata.st_mode) or resolved.parent != root:
        raise ValueError("Job artifact must be a regular file inside job scratch.")
    return path


def main():
    raw = sys.stdin.buffer.readline(MAX_REQUEST + 1)
    if len(raw) > MAX_REQUEST or not raw:
        return 2
    request = json.loads(raw)
    if request.get("protocol") != PROTOCOL or request.get("type") != "start":
        return 2
    job_id = request.get("jobId")
    context = request.get("context")
    if not isinstance(job_id, str) or not job_id or len(job_id) > 128 or not isinstance(context, dict):
        return 2
    required = ("directory", "runtime", "model", "device", "sourceSize", "seed", "reverse", "band", "refineOnly", "frames", "strokes")
    if any(key not in context for key in required):
        emit(job_id, "error", error={"code": "invalid_request", "message": "Missing Roto job context."})
        return 0
    root_value = Path(context["directory"])
    runtime_value = Path(context["runtime"])
    model_value = Path(context["model"])
    if root_value.is_symlink() or runtime_value.is_symlink() or model_value.is_symlink():
        emit(job_id, "error", error={"code": "invalid_path", "message": "Roto paths cannot be symbolic links."})
        return 0
    try:
        root = root_value.resolve(strict=True)
        runtime = runtime_value.resolve(strict=True)
        model = model_value.resolve(strict=True)
    except OSError:
        emit(job_id, "error", error={"code": "missing_runtime", "message": "Roto runtime, model, or job scratch is unavailable."})
        return 0
    if not root.is_dir() or not runtime.is_file() or not os.access(runtime, os.X_OK) or not model.is_file():
        emit(job_id, "error", error={"code": "missing_runtime", "message": "Roto runtime or approved model is unavailable."})
        return 0
    frames = context["frames"]
    source_size = context.get("sourceSize")
    if (not isinstance(source_size, list) or len(source_size) != 2
            or any(not isinstance(value, int) or isinstance(value, bool) or not 1 <= value <= 16384
                   for value in source_size)):
        emit(job_id, "error", error={"code": "invalid_input", "message": "Invalid Roto source dimensions."})
        return 0
    if not isinstance(frames, list) or not 1 <= len(frames) <= 48:
        emit(job_id, "error", error={"code": "invalid_range", "message": "Roto analysis supports 1–48 frames per job."})
        return 0
    frame_ids = []
    for frame in frames:
        frame_number = frame.get("frame") if isinstance(frame, dict) else None
        name = frame.get("path") if isinstance(frame, dict) else None
        if not isinstance(frame_number, int) or isinstance(frame_number, bool) or frame_number < 0:
            emit(job_id, "error", error={"code": "invalid_input", "message": "Invalid input frame identity."})
            return 0
        try:
            regular_file_inside(root, name)
        except (TypeError, ValueError):
            emit(job_id, "error", error={"code": "invalid_input", "message": "Invalid input frame reference."})
            return 0
        frame_ids.append(frame_number)
    if len(set(frame_ids)) != len(frame_ids):
        emit(job_id, "error", error={"code": "invalid_input", "message": "Duplicate input frame identity."})
        return 0

    cancelled = threading.Event()

    def watch_cancel():
        try:
            line = sys.stdin.buffer.readline(4096)
            message = json.loads(line) if line else {}
            if message.get("protocol") == PROTOCOL and message.get("type") == "cancel" and message.get("jobId") == job_id:
                cancelled.set()
                (root / "cancel").write_text("cancel", encoding="ascii")
        except Exception:
            pass

    threading.Thread(target=watch_cancel, daemon=True).start()
    runtime_request = {
        "version": 1,
        "id": job_id,
        "op": "analyze",
        "directory": str(root),
        "model": str(model),
        "device": context["device"],
        "source_size": context["sourceSize"],
        "seed": context["seed"],
        "reverse": context["reverse"],
        "band": context["band"],
        "refine_only": context["refineOnly"],
        "frames": frames,
        "strokes": context["strokes"],
    }
    child = subprocess.Popen([str(runtime)], cwd=root, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, bufsize=0)
    outputs = []
    seen_frames = set()

    def stop_runtime(graceful=False):
        if child.poll() is not None:
            return
        if graceful:
            try:
                child.stdin.write((json.dumps({"version": 1, "id": job_id, "op": "shutdown"}) + "\n").encode("utf-8"))
                child.stdin.flush()
            except (BrokenPipeError, OSError):
                pass
        else:
            child.terminate()
        try:
            child.wait(timeout=2)
        except subprocess.TimeoutExpired:
            child.kill()
            child.wait()

    try:
        ready = read_runtime_line(child.stdout)
        if not ready:
            raise RuntimeError("Roto runtime exited before initialization.")
        ready_data = json.loads(ready)
        if ready_data.get("stage") != "ready" or ready_data.get("version") != 1:
            raise RuntimeError("Roto runtime protocol mismatch.")
        child.stdin.write((json.dumps(runtime_request, separators=(",", ":")) + "\n").encode("utf-8"))
        child.stdin.flush()
        while True:
            line = read_runtime_line(child.stdout)
            if line is None:
                break
            if cancelled.is_set():
                child.terminate()
                emit(job_id, "cancelled")
                return 0
            event = json.loads(line)
            if event.get("id") != job_id:
                continue
            stage = event.get("stage")
            if stage == "frame":
                frame = event.get("frame")
                if (not isinstance(frame, int) or isinstance(frame, bool)
                        or frame not in frame_ids or frame in seen_frames):
                    raise RuntimeError("Roto runtime returned an out-of-range or duplicate frame.")
                scale = min(1.0, 512 / max(source_size))
                expected_size = [max(1, round(source_size[0] * scale)),
                                 max(1, round(source_size[1] * scale))]
                if event.get("size") != expected_size:
                    raise RuntimeError("Roto runtime returned invalid matte dimensions.")
                for field, prefix in (("alpha", "alpha"), ("segmentation", "seg")):
                    expected = f"{prefix}-{frame}.png"
                    if event.get(field) != expected:
                        raise RuntimeError("Roto runtime returned an invalid matte artifact.")
                    artifact = regular_file_inside(root, expected)
                    if artifact.stat().st_size > MAX_MATTE_BYTES:
                        raise RuntimeError("Roto runtime matte artifact exceeds its size limit.")
                seen_frames.add(frame)
                outputs.append({key: event[key] for key in ("frame", "alpha", "segmentation", "size")})
                emit(job_id, "progress", fraction=len(outputs) / len(frames), message=f"Processed matte {len(outputs)} of {len(frames)}")
            elif stage == "complete":
                if seen_frames != set(frame_ids):
                    raise RuntimeError("Roto runtime completed without exactly one matte for every requested frame.")
                stop_runtime(graceful=True)
                emit(job_id, "result", value={"frames": outputs})
                return 0
            elif stage in ("error", "cancelled"):
                stop_runtime()
                if stage == "cancelled":
                    emit(job_id, "cancelled")
                else:
                    emit(job_id, "error", error={"code": "roto_runtime", "message": str(event.get("message", "Roto analysis failed"))[:1024]})
                return 0
        raise RuntimeError("Roto runtime closed its result stream unexpectedly.")
    except Exception as error:
        stop_runtime()
        emit(job_id, "error", error={"code": "roto_adapter", "message": str(error)[:1024]})
        return 0
    finally:
        stop_runtime()


if __name__ == "__main__":
    raise SystemExit(main())
