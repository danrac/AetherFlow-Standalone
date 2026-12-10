#!/usr/bin/env python3
"""Run a deterministic eight-view fixture through the exact packaged helper."""
from __future__ import annotations

import argparse
import fcntl
import json
import math
import os
import resource
from pathlib import Path
import struct
import subprocess
import signal
import socket
import tempfile
import threading
import time
import zlib


def png_chunk(kind: bytes, payload: bytes) -> bytes:
    return (struct.pack(">I", len(payload)) + kind + payload +
            struct.pack(">I", zlib.crc32(kind + payload) & 0xFFFFFFFF))


def synthetic_png(frame: int) -> bytes:
    width, height = 640, 360
    image = bytearray([22, 24, 28] * width * height)
    camera_x = -0.50 + frame * 0.14
    for point_id in range(260):
        x = ((point_id * 37) % 101 / 50.0 - 1.0) * 2.35
        y = ((point_id * 61) % 97 / 48.0 - 1.0) * 1.5
        z = 3.6 + ((point_id * 17) % 53) / 53.0 * 4.8
        px = round(520.0 * (x - camera_x) / z + 320.0)
        py = round(520.0 * y / z + 180.0)
        for dy in range(-4, 5):
            for dx in range(-4, 5):
                xx, yy = px + dx, py + dy
                if xx < 1 or yy < 1 or xx >= 639 or yy >= 359:
                    continue
                bits = ((point_id * 0x9E3779B9) & 0xFFFFFFFF)
                bits = ((bits << (((dx + 4) * 3 + dy + 4) % 32)) |
                        (bits >> (32 - (((dx + 4) * 3 + dy + 4) % 32 or 32)))) & 0xFFFFFFFF
                bits ^= (dx * 0x045D9F3B + dy * 0x119DE1F3) & 0xFFFFFFFF
                value = 245 if bits & 1 == 0 else 16
                offset = (yy * width + xx) * 3
                image[offset:offset + 3] = bytes((value, value, value))
    rows = b"".join(b"\0" + image[row * width * 3:(row + 1) * width * 3]
                    for row in range(height))
    header = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return (b"\x89PNG\r\n\x1a\n" + png_chunk(b"IHDR", header) +
            png_chunk(b"IDAT", zlib.compress(rows, 6)) + png_chunk(b"IEND", b""))


def all_paths_are_scrubbed(value: object) -> bool:
    if isinstance(value, dict):
        for key, child in value.items():
            if key in ("local_path", "root_path") and child not in ("", None):
                return False
            if not all_paths_are_scrubbed(child):
                return False
    elif isinstance(value, list):
        return all(all_paths_are_scrubbed(item) for item in value)
    return True


def read_response(process: subprocess.Popen[bytes], *, timeout: int) -> tuple[dict, bytes]:
    stdout, stderr = process.communicate(timeout=timeout)
    if len(stdout) < 4:
        raise SystemExit(
            f"Helper returned no framed result (exit {process.returncode}): "
            f"{stderr[-1024:].decode(errors='replace')}"
        )
    header_length = struct.unpack(">I", stdout[:4])[0]
    if not (1 <= header_length <= 256 * 1024) or len(stdout) < 4 + header_length:
        raise SystemExit("Helper returned an invalid response header")
    response = json.loads(stdout[4:4 + header_length])
    return response, stdout[4 + header_length:]


def denial_probe(helper: Path) -> None:
    # Unknown source-path fields are rejected before image bytes are read or
    # OpenMVG is launched. The production protocol has no path/command fields.
    header = json.dumps({
        "protocol": 1,
        "project_path": "/Users/Shared/aetherflow-camera-denial-probe",
    }, separators=(",", ":")).encode()
    process = subprocess.run(
        [str(helper)], input=struct.pack(">I", len(header)) + header,
        capture_output=True, timeout=20, check=False,
    )
    if len(process.stdout) < 4:
        raise SystemExit(f"Malformed-request probe had no response (exit {process.returncode})")
    response_size = struct.unpack(">I", process.stdout[:4])[0]
    if not (1 <= response_size <= 256 * 1024) or len(process.stdout) < response_size + 4:
        raise SystemExit("Malformed-request probe returned an invalid response header")
    response = json.loads(process.stdout[4:4 + response_size])
    if (
        process.returncode == 0
        or response.get("status") != "error"
        or len(process.stdout) != 4 + response_size
    ):
        raise SystemExit(f"Helper accepted a request containing a source path: {response}")
    print(json.dumps({"probe": "untrusted-path-field-rejected", "exit_status": process.returncode}))


def cancellation_probe(helper: Path, request: bytes, timeout: int, fd_canary: bool) -> None:
    canary_file = None
    passed_fd = None
    old_limits = resource.getrlimit(resource.RLIMIT_NOFILE)
    process = None
    try:
        if fd_canary:
            hard = old_limits[1]
            required = 4097
            if hard != resource.RLIM_INFINITY and hard < required:
                raise SystemExit(f"Cannot create the high descriptor canary under hard limit {hard}")
            if old_limits[0] < required:
                resource.setrlimit(resource.RLIMIT_NOFILE, (required, hard))
            canary_file = tempfile.NamedTemporaryFile(prefix="aetherflow-camera-fd-canary-", delete=False)
            canary_file.write(b"inherited descriptor canary\n")
            canary_file.flush()
            canary_file.close()
            base_fd = os.open(canary_file.name, os.O_RDONLY)
            passed_fd = fcntl.fcntl(base_fd, fcntl.F_DUPFD, 4096)
            os.close(base_fd)
            os.set_inheritable(passed_fd, True)
            resource.setrlimit(resource.RLIMIT_NOFILE, (256, hard))
        process = subprocess.Popen(
            [str(helper)], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            stderr=subprocess.PIPE, start_new_session=True,
            pass_fds=(() if passed_fd is None else (passed_fd,)),
        )
    finally:
        if fd_canary:
            resource.setrlimit(resource.RLIMIT_NOFILE, old_limits)
        if passed_fd is not None:
            os.close(passed_fd)
        if process is None and canary_file is not None:
            canary_file.close()
            Path(canary_file.name).unlink(missing_ok=True)
    try:
        assert process.stdin is not None
        process.stdin.write(request)
        process.stdin.close()
        process.stdin = None
        scratch_root = (
            Path.home()
            / "Library/Containers/org.aetherflow.CameraSandbox/Data/tmp"
        )
        scratch_pattern = f"aetherflow-camera-{process.pid}-*"
        deadline = time.monotonic() + 20
        while not list(scratch_root.glob(scratch_pattern)):
            if process.poll() is not None:
                raise SystemExit(f"Helper exited before creating scratch: {process.returncode}")
            if time.monotonic() >= deadline:
                raise SystemExit("Helper did not create its sandbox scratch directory")
            time.sleep(0.1)
        if fd_canary and canary_file is not None:
            child_seen = False
            deadline = time.monotonic() + 10
            while time.monotonic() < deadline:
                listing = subprocess.run(
                    ["/bin/ps", "-axo", "pid=,pgid="],
                    capture_output=True, timeout=5, check=False,
                )
                if listing.returncode != 0:
                    raise SystemExit(f"Could not inspect helper process group: {listing.stderr!r}")
                members = []
                for line in listing.stdout.decode(errors="replace").splitlines():
                    fields = line.split()
                    if len(fields) == 2 and fields[1].isdigit() and int(fields[1]) == process.pid:
                        if fields[0].isdigit() and int(fields[0]) != process.pid:
                            members.append(int(fields[0]))
                inspected = [process.pid, *members]
                for pid in inspected:
                    descriptors = subprocess.run(
                        ["/usr/sbin/lsof", "-Ffpn", "-p", str(pid)],
                        capture_output=True, timeout=5, check=False,
                    )
                    lines = descriptors.stdout.decode(errors="replace").splitlines()
                    if descriptors.returncode != 0 or f"p{pid}" not in lines or "f0" not in lines:
                        try:
                            os.kill(pid, 0)
                        except ProcessLookupError:
                            continue  # A short OpenMVG stage may exit between ps and lsof.
                        raise SystemExit(
                            f"lsof did not provide a usable descriptor inventory for helper PID {pid}: "
                            f"{descriptors.stderr.decode(errors='replace')}"
                        )
                    if canary_file.name in descriptors.stdout.decode(errors="replace"):
                        raise SystemExit(f"PID {pid} retained the non-CLOEXEC high-FD canary")
                if members:
                    child_seen = True
                    break
                time.sleep(0.1)
            if not child_seen:
                raise SystemExit("No OpenMVG child process was observed for the inherited-FD probe")
        os.kill(process.pid, signal.SIGTERM)
        response, body = read_response(process, timeout=min(timeout, 30))
        if process.returncode == 0 or response.get("status") != "error" or body:
            raise SystemExit(f"Cancellation did not return a bounded error: {response}")
        if "cancel" not in str(response.get("error", "")).lower():
            raise SystemExit(f"Cancellation response was not explicit: {response}")
        deadline = time.monotonic() + 3
        while time.monotonic() < deadline:
            try:
                os.killpg(process.pid, 0)
            except ProcessLookupError:
                break
            time.sleep(0.05)
        else:
            raise SystemExit("Camera helper process group remained after cancellation")
        if list(scratch_root.glob(scratch_pattern)):
            raise SystemExit("Camera helper left scratch data after handled cancellation")
        print(json.dumps({
            "probe": "native-cancel-reaps-process-group",
            "exit_status": process.returncode,
            "response": response.get("error"),
            "scratch_removed": True,
            "high_fd_canary_closed": fd_canary,
        }))
    finally:
        if process.poll() is None:
            try:
                os.killpg(process.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            process.wait(timeout=5)
        if canary_file is not None:
            canary_file.close()
            Path(canary_file.name).unlink(missing_ok=True)


def os_sandbox_probe(probe_app: Path) -> None:
    launcher = probe_app / "Contents/MacOS/afs-camera-sandbox-probe"
    if not launcher.is_file() or launcher.is_symlink():
        raise SystemExit(f"Missing sandbox-probe launcher: {launcher}")
    with tempfile.NamedTemporaryFile(
        mode="wb", dir="/Users/Shared", prefix="aetherflow-camera-canary-", delete=False
    ) as canary_file:
        canary_file.write(b"sandbox read-access canary")
        canary = Path(canary_file.name)
    listener = socket.socket()
    listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    listener.bind(("127.0.0.1", 0))
    listener.listen(4)
    listener.settimeout(0.25)
    accepted = []
    stop = threading.Event()

    def accept_connections() -> None:
        while not stop.is_set():
            try:
                connection, _ = listener.accept()
            except TimeoutError:
                continue
            except OSError:
                return
            accepted.append(True)
            connection.close()

    thread = threading.Thread(target=accept_connections, daemon=True)
    thread.start()
    try:
        process = subprocess.run(
            [str(launcher), "--run", str(listener.getsockname()[1]), str(canary)],
            capture_output=True, timeout=20, check=False,
        )
        if process.returncode != 0:
            raise SystemExit(
                f"Native App Sandbox denial probe failed ({process.returncode}): "
                f"{process.stderr[-1024:].decode(errors='replace')}"
            )
        records = [json.loads(line) for line in process.stdout.decode().splitlines() if line]
        expected_roles = {"app-sandbox-parent", "inherited-child"}
        if {record.get("role") for record in records} != expected_roles:
            raise SystemExit(f"Missing parent/child probe results: {records}")
        for record in records:
            if not all(record.get(key) is True for key in (
                "filesystem_read_denied", "filesystem_write_denied", "network_denied"
            )):
                raise SystemExit(f"Sandbox unexpectedly permitted an operation: {record}")
        if accepted:
            raise SystemExit("App Sandbox process connected to the listening host port")
        print(json.dumps({"probe": "native-app-sandbox-parent-and-inherit-child-denials", "results": records}))
    finally:
        stop.set()
        listener.close()
        thread.join(timeout=1)
        canary.unlink(missing_ok=True)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("helper_app", type=Path)
    parser.add_argument("--timeout", type=int, default=1200)
    parser.add_argument("--scene-out", type=Path)
    parser.add_argument("--denial-probe", action="store_true")
    parser.add_argument("--cancel-probe", action="store_true")
    parser.add_argument("--fd-canary", action="store_true")
    parser.add_argument("--sandbox-probe-app", type=Path)
    args = parser.parse_args()
    helper = args.helper_app / "Contents/MacOS/afs-camera-sandbox"
    if not helper.is_file() or helper.is_symlink():
        raise SystemExit(f"Missing regular helper executable: {helper}")
    if args.denial_probe:
        denial_probe(helper)
        return 0
    if args.sandbox_probe_app:
        os_sandbox_probe(args.sandbox_probe_app.expanduser().resolve())
        return 0
    frames = [synthetic_png(index) for index in range(8)]
    descriptors = [
        {"ordinal": index, "width": 640, "height": 360, "png_len": len(png)}
        for index, png in enumerate(frames)
    ]
    header = json.dumps({
        "protocol": 1,
        "focal_pixels": 520.0,
        "overlap": 4,
        "seed_a": 0,
        "seed_b": 4,
        "frames": descriptors,
    }, separators=(",", ":")).encode()
    request = struct.pack(">I", len(header)) + header + b"".join(frames)
    if args.cancel_probe:
        cancellation_probe(helper, request, args.timeout, args.fd_canary)
        return 0
    process = subprocess.run(
        [str(helper)], input=request, capture_output=True,
        timeout=args.timeout, check=False,
    )
    if len(process.stdout) < 4:
        raise SystemExit(f"Helper returned no framed result (exit {process.returncode})")
    header_length = struct.unpack(">I", process.stdout[:4])[0]
    if not (1 <= header_length <= 256 * 1024) or len(process.stdout) < 4 + header_length:
        raise SystemExit("Helper returned an invalid response header")
    response = json.loads(process.stdout[4:4 + header_length])
    if response.get("protocol") != 1 or response.get("status") != "ok":
        raise SystemExit(f"Native helper solve failed (exit {process.returncode}): {response.get('error')}")
    length = response.get("scene_len")
    scene_bytes = process.stdout[4 + header_length:]
    if not isinstance(length, int) or length <= 0 or length > 64 * 1024 * 1024 or len(scene_bytes) != length:
        raise SystemExit("Helper returned invalid scene length")
    scene = json.loads(scene_bytes)
    if args.scene_out:
        args.scene_out.parent.mkdir(parents=True, exist_ok=True)
        args.scene_out.write_bytes(scene_bytes)
    if process.returncode != 0:
        raise SystemExit(f"Helper returned a scene with exit {process.returncode}")
    if not all_paths_are_scrubbed(scene):
        raise SystemExit("Helper scene leaked a filesystem path")
    poses = scene.get("extrinsics")
    views = scene.get("views")
    if not isinstance(poses, list) or not isinstance(views, list) or len(poses) < 3:
        summary = {
            "scene_fields": sorted(scene) if isinstance(scene, dict) else type(scene).__name__,
            "extrinsics_type": type(poses).__name__,
            "extrinsics_count": len(poses) if isinstance(poses, list) else None,
            "views_count": len(views) if isinstance(views, list) else None,
        }
        raise SystemExit(f"OpenMVG returned too few reconstructed poses: {summary}")
    numbers = []
    for pose in poses:
        data = pose.get("value", pose)
        while isinstance(data, dict) and isinstance(data.get("value"), dict):
            data = data["value"]
        numbers.extend(data.get("center", []))
        rotation = data.get("rotation", [])
        for row in rotation:
            numbers.extend(row if isinstance(row, list) else [row])
    if not numbers or not all(isinstance(number, (int, float)) and math.isfinite(number) for number in numbers):
        raise SystemExit("OpenMVG returned missing or non-finite pose values")
    print(json.dumps({
        "helper": str(helper),
        "exit_status": process.returncode,
        "input_bytes": len(request),
        "solved_views": len(poses),
        "scene_bytes": length,
        "path_fields_scrubbed": True,
    }, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
