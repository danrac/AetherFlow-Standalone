#!/usr/bin/env python3
"""Persistent external workers for deterministic AetherFlow generators."""
import json
import math
import struct
import sys

PROTOCOL = "aetherflow.effect-worker.persistent.v1"
MASK64 = (1 << 64) - 1
MAX_PIXELS = 4 * 1024 * 1024


def read_exact(stream, size):
    data = bytearray()
    while len(data) < size:
        block = stream.read(size - len(data))
        if not block:
            if not data:
                return None
            raise EOFError("truncated worker packet")
        data.extend(block)
    return bytes(data)


def send(header, pixels=b""):
    payload = json.dumps(header, separators=(",", ":")).encode("utf-8")
    out = sys.stdout.buffer
    out.write(struct.pack("<I", len(payload)))
    out.write(payload)
    out.write(pixels)
    out.flush()


def hash_value(x, y, seed):
    n = (((x & MASK64) * 0x9e3779b97f4a7c15) & MASK64) ^ (((y & MASK64) * 0xbf58476d1ce4e5b9) & MASK64) ^ (seed & MASK64)
    n = ((n ^ (n >> 30)) * 0xbf58476d1ce4e5b9) & MASK64
    n = ((n ^ (n >> 27)) * 0x94d049bb133111eb) & MASK64
    return float((n ^ (n >> 31)) >> 11) / float(1 << 53)


def voronoi(nx, ny, seed, jitter=1.0):
    ix, iy = math.floor(nx), math.floor(ny)
    distance = math.inf
    for dy in (-1, 0, 1):
        for dx in (-1, 0, 1):
            cell_x, cell_y = ix + dx, iy + dy
            hash_x = hash_value(cell_x, cell_y, seed)
            hash_y = hash_value(cell_x, cell_y, seed + 19)
            feature_x = hash_x if jitter == 1.0 else 0.5 + (hash_x - 0.5) * jitter
            feature_y = hash_y if jitter == 1.0 else 0.5 + (hash_y - 0.5) * jitter
            px = cell_x + feature_x
            py = cell_y + feature_y
            distance = min(distance, math.hypot(nx - px, ny - py))
    return min(distance, 1.0)


def process_one(mode):
    length = read_exact(sys.stdin.buffer, 4)
    if length is None:
        return False
    header_size = struct.unpack("<I", length)[0]
    if not 1 <= header_size <= 1024 * 1024:
        raise ValueError("invalid request header")
    request = json.loads(read_exact(sys.stdin.buffer, header_size))
    if request.get("protocol") != PROTOCOL:
        raise ValueError("unsupported worker protocol")
    width, height = int(request["width"]), int(request["height"])
    count = width * height
    if width <= 0 or height <= 0 or count > MAX_PIXELS:
        raise ValueError("image dimensions exceed worker limits")
    raw = read_exact(sys.stdin.buffer, count * 16)
    if raw is None:
        raise EOFError("missing image pixels")
    packed = struct.unpack("<" + "f" * count * 4, raw)
    source = [packed[index * 4 : index * 4 + 4] for index in range(count)]
    params = request["params"]
    amount = float(params["amount"])
    time = int(request["timeNum"]) / int(request["timeDen"])
    seed = int(float(params["seed"]))
    if mode == "voronoi":
        scale, evolution = max(float(params["scale"]), 1.0), time * float(params["speed"])
        finite_clamp = lambda key, default, minimum, maximum: (
            min(max(float(params[key]), minimum), maximum)
            if math.isfinite(float(params[key])) else default
        )
        offset_x = finite_clamp("offset_x", 0.0, -100000.0, 100000.0)
        offset_y = finite_clamp("offset_y", 0.0, -100000.0, 100000.0)
        rotation = finite_clamp("rotation", 0.0, -360.0, 360.0)
        pattern_phase = finite_clamp("phase", 0.0, -1000.0, 1000.0)
        jitter = finite_clamp("jitter", 1.0, 0.0, 1.0)
        identity = offset_x == 0.0 and offset_y == 0.0 and rotation == 0.0
        sine, cosine = math.sin(math.radians(rotation)), math.cos(math.radians(rotation))
        center_x, center_y = width / 2.0, height / 2.0
        output = bytearray(count * 16)
        for index, pixel in enumerate(source):
            x, y = index % width, index // width
            if identity and pattern_phase == 0.0:
                # Keep the original sampling expression for old projects.
                nx, ny = x / scale + evolution, y / scale
            elif identity:
                nx, ny = x / scale + evolution + pattern_phase, y / scale
            else:
                dx, dy = x - center_x, y - center_y
                nx = (dx * cosine - dy * sine + center_x + offset_x) / scale + evolution + pattern_phase
                ny = (dx * sine + dy * cosine + center_y + offset_y) / scale
            value = voronoi(nx, ny, seed, jitter)
            for channel in range(3):
                generated = value
                result = pixel[channel] * (1.0 - amount) + generated * pixel[3] * amount
                struct.pack_into("<f", output, index * 16 + channel * 4, result)
            struct.pack_into("<f", output, index * 16 + 12, pixel[3])
    elif mode == "particles":
        radius, speed = float(params["size"]), float(params["speed"])
        output_pixels = [[0.0, 0.0, 0.0, 0.0] for _ in source]
        for particle in range(int(math.floor(amount + 0.5))):
            cx = hash_value(particle, 0, seed) * width
            cy = (hash_value(particle, 1, seed) * height + time * speed) % height
            y_start = max(0, math.floor(cy - radius))
            y_end = min(height, math.ceil(cy + radius + 1.0))
            x_start = max(0, math.floor(cx - radius))
            x_end = min(width, math.ceil(cx + radius + 1.0))
            for y in range(y_start, y_end):
                for x in range(x_start, x_end):
                    index = y * width + x
                    alpha = max(0.0, min(1.0, radius + 0.5 - math.hypot(x + 0.5 - cx, y + 0.5 - cy))) * source[index][3]
                    output_pixels[index] = [alpha + channel * (1.0 - alpha) for channel in output_pixels[index]]
        output = bytearray(count * 16)
        for index, pixel in enumerate(output_pixels):
            struct.pack_into("<4f", output, index * 16, *pixel)
    else:
        raise ValueError("unsupported generator mode")
    send({"protocol": PROTOCOL, "ok": True}, output)
    return True


def main():
    if len(sys.argv) != 2 or sys.argv[1] not in ("voronoi", "particles"):
        raise SystemExit("expected voronoi or particles worker mode")
    try:
        while process_one(sys.argv[1]):
            pass
        return 0
    except Exception as error:
        send({"protocol": PROTOCOL, "ok": False, "error": {"code": "GENERATOR_FAILED", "message": str(error)}})
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
