#!/usr/bin/env python3
"""Analysis-job adapter for the bundled offline Roto runtime."""
import json
import os
from pathlib import Path
import subprocess
import sys
import threading

PROTOCOL = "aetherflow.analysis-job.v1"
MAX_REQUEST = 64 * 1024 * 1024


def emit(job_id, kind, **fields):
    message = {"protocol": PROTOCOL, "jobId": job_id, "type": kind, **fields}
    sys.stdout.write(json.dumps(message, separators=(",", ":")) + "\n")
    sys.stdout.flush()


def main():
    raw = sys.stdin.buffer.readline(MAX_REQUEST + 1)
    if len(raw) > MAX_REQUEST or not raw:
        return 2
    request = json.loads(raw)
    if request.get("protocol") != PROTOCOL or request.get("type") != "start":
        return 2
    job_id = request.get("jobId")
    context = request.get("context")
    if not isinstance(job_id, str) or not isinstance(context, dict):
        return 2
    required = ("directory", "runtime", "model", "device", "sourceSize", "seed", "reverse", "band", "refineOnly", "frames", "strokes")
    if any(key not in context for key in required):
        emit(job_id, "error", error={"code": "invalid_request", "message": "Missing Roto job context."})
        return 0
    root = Path(context["directory"]).resolve()
    runtime = Path(context["runtime"]).resolve()
    model = Path(context["model"]).resolve()
    if not root.is_dir() or not runtime.is_file() or not model.is_file():
        emit(job_id, "error", error={"code": "missing_runtime", "message": "Roto runtime or approved model is unavailable."})
        return 0
    frames = context["frames"]
    if not isinstance(frames, list) or not 1 <= len(frames) <= 48:
        emit(job_id, "error", error={"code": "invalid_range", "message": "Roto analysis supports 1–48 frames per job."})
        return 0
    for frame in frames:
        name = frame.get("path") if isinstance(frame, dict) else None
        if not isinstance(name, str) or Path(name).name != name or not (root / name).is_file():
            emit(job_id, "error", error={"code": "invalid_input", "message": "Invalid input frame reference."})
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
    child = subprocess.Popen([str(runtime)], cwd=root, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, bufsize=1)
    outputs = []

    def stop_runtime(graceful=False):
        if child.poll() is not None:
            return
        if graceful:
            try:
                child.stdin.write(json.dumps({"version": 1, "id": job_id, "op": "shutdown"}) + "\n")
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
        ready = child.stdout.readline()
        if not ready:
            raise RuntimeError("Roto runtime exited before initialization.")
        ready_data = json.loads(ready)
        if ready_data.get("stage") != "ready" or ready_data.get("version") != 1:
            raise RuntimeError("Roto runtime protocol mismatch.")
        child.stdin.write(json.dumps(runtime_request, separators=(",", ":")) + "\n")
        child.stdin.flush()
        for line in child.stdout:
            if cancelled.is_set():
                child.terminate()
                emit(job_id, "cancelled")
                return 0
            if len(line.encode("utf-8")) > 1024 * 1024:
                raise RuntimeError("Roto runtime event exceeds its size limit.")
            event = json.loads(line)
            if event.get("id") != job_id:
                continue
            stage = event.get("stage")
            if stage == "frame":
                frame = event.get("frame")
                if not isinstance(frame, int) or not any(item["frame"] == frame for item in frames):
                    raise RuntimeError("Roto runtime returned an out-of-range frame.")
                for field, prefix in (("alpha", "alpha"), ("segmentation", "seg")):
                    expected = f"{prefix}-{frame}.png"
                    if event.get(field) != expected or not (root / expected).is_file():
                        raise RuntimeError("Roto runtime returned an invalid matte artifact.")
                outputs.append({key: event[key] for key in ("frame", "alpha", "segmentation", "size")})
                emit(job_id, "progress", fraction=len(outputs) / len(frames), message=f"Processed matte {len(outputs)} of {len(frames)}")
            elif stage == "complete":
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
