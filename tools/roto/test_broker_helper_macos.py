#!/usr/bin/env python3
"""Exercise multiframe MPS inference over the separate signed broker."""
from __future__ import annotations

import argparse
import contextlib
import hashlib
import json
import os
from pathlib import Path
import resource
import secrets
import struct
import subprocess
import sys
import threading

MAX_HEADER = 1024 * 1024
MAX_RESULT = 48 * 1024 * 1024


def rgb_frame(frame: int, width: int = 256, height: int = 256) -> bytes:
    pixels = bytearray()
    for y in range(height):
        for x in range(width):
            inside = (x - 126) ** 2 / 58**2 + (y - 128) ** 2 / 90**2 <= 1
            pixels.extend((220, 135, 75) if inside else (32, 38, 48))
    return bytes(pixels)


def make_request(token: str) -> bytes:
    frames = [
        {"ordinal": ordinal, "width": 256, "height": 256, "rgb_len": 256 * 256 * 3, "prior_mask_len": 0}
        for ordinal in range(2)
    ]
    header = {
        "protocol": 3,
        "operation": "analyze",
        "token": token,
        "device": "mps",
        "seed_ordinal": 0,
        "reverse": False,
        "band": 3,
        "refine_only": False,
        "frames": frames,
        "strokes": [
            {"ordinal": 0, "mode": "foreground", "radius": 12, "points": [[126, 76], [128, 128], [126, 180]]},
            {"ordinal": 0, "mode": "background", "radius": 10, "points": [[18, 18], [230, 230], [18, 230], [230, 18]]},
            {"ordinal": 1, "mode": "foreground", "radius": 12, "points": [[126, 76], [128, 128], [126, 180]]},
            {"ordinal": 1, "mode": "background", "radius": 10, "points": [[18, 18], [230, 230], [18, 230], [230, 18]]},
        ],
    }
    encoded = json.dumps(header, separators=(",", ":"), allow_nan=False).encode()
    payload = bytearray(struct.pack(">I", len(encoded)) + encoded)
    for ordinal in range(2):
        payload.extend(rgb_frame(ordinal))
    return bytes(payload)


@contextlib.contextmanager
def inherited_high_fd():
    original = resource.getrlimit(resource.RLIMIT_NOFILE)
    hard = original[1]
    raised_soft = 8192 if hard == resource.RLIM_INFINITY else min(8192, hard)
    if raised_soft <= 4096:
        raise RuntimeError("descriptor hard limit is too small for the Roto high-FD canary")
    source = os.open("/dev/null", os.O_RDONLY)
    high_fd = 4096
    try:
        resource.setrlimit(resource.RLIMIT_NOFILE, (raised_soft, hard))
        os.dup2(source, high_fd, inheritable=True)
        resource.setrlimit(resource.RLIMIT_NOFILE, (256, hard))
        yield high_fd
    finally:
        resource.setrlimit(resource.RLIMIT_NOFILE, original)
        os.close(source)
        try:
            os.close(high_fd)
        except OSError:
            pass


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--helper-app", required=True, type=Path)
    parser.add_argument("--checkpoint", type=Path, help="verified separately installed SAM checkpoint; use model-free helper transport")
    args = parser.parse_args()
    helper = args.helper_app.resolve() / "Contents/MacOS/afs-roto-sandbox"
    if not helper.is_file():
        raise SystemExit(f"missing signed Roto helper: {helper}")
    token = secrets.token_hex(16)
    request = make_request(token)
    with inherited_high_fd() as high_fd:
        process = subprocess.Popen(
            [str(helper)] + (["--external-model"] if args.checkpoint else []),
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            pass_fds=(high_fd,),
        )
        timer=threading.Timer(300,process.kill);timer.start()
        def exact(n):
            result=bytearray()
            while len(result)<n:
                chunk=process.stdout.read(n-len(result))
                if not chunk:raise RuntimeError('Roto helper closed a framed record early')
                result.extend(chunk)
            return bytes(result)
        try:
            if args.checkpoint:
                manifest = json.loads((Path(__file__).resolve().parents[2] / "native/roto/model-manifest.json").read_text())
                if args.checkpoint.stat().st_size != 184_416_285:
                    raise RuntimeError("External checkpoint size differs from enrollment")
                with args.checkpoint.open("rb") as checkpoint:
                    if hashlib.file_digest(checkpoint, "sha256").hexdigest() != manifest["sha256"]:
                        raise RuntimeError("External checkpoint checksum differs from enrollment")
                    checkpoint.seek(0)
                    process.stdin.write(struct.pack(">Q", 184_416_285))
                    while chunk := checkpoint.read(1024 * 1024):
                        process.stdin.write(chunk)
            process.stdin.write(request);process.stdin.flush()
            previews=0
            while True:
                prefix=exact(4);length=struct.unpack('>I',prefix)[0]
                if not 1<=length<=MAX_HEADER:raise RuntimeError('Roto header exceeds limit')
                raw=exact(length);record=json.loads(raw)
                if record.get('operation')!='seed':
                    count=sum(f['alpha16_len']+f['selection8_len'] for f in record['frames'])
                    if count>MAX_RESULT:raise RuntimeError('Roto result exceeds limit')
                    stdout=prefix+raw+exact(count);break
                if record['protocol']!=3 or record['token']!=token or record['attempt']!=previews or previews>0:
                    raise RuntimeError('Roto seed preview identity mismatch')
                if record['selection8_len']!=record['width']*record['height'] or record['selection8_len']>512*512:
                    raise RuntimeError('Roto seed preview exceeds extent')
                exact(record['selection8_len']);previews+=1
                # This fixture checks signed helper inference/FD isolation only.
                # The host/runtime acceptance test runs the actual GPU alpha gate.
                decision=json.dumps({'protocol':3,'operation':'seed-decision','token':token,'attempt':0,'decision':'accept'},separators=(',',':')).encode()
                process.stdin.write(struct.pack('>I',len(decision))+decision);process.stdin.flush()
            if previews!=1:raise RuntimeError('Roto helper omitted seed preview')
            process.stdin.close();trailing=process.stdout.read();stderr=process.stderr.read();process.wait(timeout=10)
            if trailing:raise RuntimeError('Roto helper returned trailing bytes')
        finally:
            timer.cancel()
            if process.poll() is None:process.kill();process.wait()
    if process.returncode != 0:
        raise RuntimeError(f"Roto helper failed ({process.returncode}): {stderr.decode(errors='replace')[:2000]}")
    if len(stdout) > MAX_RESULT + MAX_HEADER + 4:
        raise RuntimeError("Roto response exceeded its aggregate byte limit")
    if len(stdout) < 4:
        raise RuntimeError("Roto helper returned no framed response")
    header_length = struct.unpack(">I", stdout[:4])[0]
    if not 1 <= header_length <= MAX_HEADER or len(stdout) < 4 + header_length:
        raise RuntimeError(
            f"Roto response header is malformed (bytes={len(stdout)}, prefix={stdout[:32].hex()})"
        )
    header = json.loads(stdout[4 : 4 + header_length])
    if set(header) != {"protocol", "operation", "token", "alpha_ready", "frames"}:
        raise RuntimeError("Roto response contains unexpected fields")
    if header["protocol"] != 3 or header["operation"] != "complete" or header["token"] != token:
        raise RuntimeError("Roto response identity mismatch")
    if header["alpha_ready"] is not False:
        raise RuntimeError("Roto v3 helper unexpectedly returned a completed alpha matte")
    descriptors = header["frames"]
    if [frame["ordinal"] for frame in descriptors] != [0, 1]:
        raise RuntimeError("Roto response frame set is incomplete or reordered")
    offset = 4 + header_length
    result_frames = []
    total = 0
    for frame in descriptors:
        if set(frame) != {"ordinal", "width", "height", "alpha16_len", "selection8_len", "absent", "presence_logit"}:
            raise RuntimeError("Roto result descriptor is malformed")
        if frame["width"] != 256 or frame["height"] != 256:
            raise RuntimeError("Roto matte dimensions do not match decoded input")
        count = frame["width"] * frame["height"]
        if frame["alpha16_len"] != 0 or frame["selection8_len"] != count:
            raise RuntimeError("Roto coarse-selection lengths are invalid")
        selection_end = offset + frame["selection8_len"]
        if selection_end > len(stdout):
            raise RuntimeError("truncated Roto selection payload")
        selection = stdout[offset:selection_end]
        offset = selection_end
        total += len(selection)
        result_frames.append(selection)
    if total > MAX_RESULT or offset != len(stdout):
        raise RuntimeError("Roto result exceeded bounds or had trailing bytes")
    if any(not any(selection) for selection in result_frames):
        raise RuntimeError("Roto returned an empty coarse selection")
    print("ROTO_BROKER_MULTIFRAME_MPS=PASS frames=2 dimensions=256x256 inherited_fd=4096 soft_limit=256")
    print(f"ROTO_BROKER_RESULT_BYTES={total}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
