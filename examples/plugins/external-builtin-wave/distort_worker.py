#!/usr/bin/env python3
"""Persistent external workers for AetherFlow spatial distortions."""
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


def f32(value):
    return struct.unpack("<f", struct.pack("<f", value))[0]


def hash_value(x, y, seed):
    n = (((x & MASK64) * 0x9e3779b97f4a7c15) & MASK64) ^ (((y & MASK64) * 0xbf58476d1ce4e5b9) & MASK64) ^ (seed & MASK64)
    n = ((n ^ (n >> 30)) * 0xbf58476d1ce4e5b9) & MASK64
    n = ((n ^ (n >> 27)) * 0x94d049bb133111eb) & MASK64
    return float((n ^ (n >> 31)) >> 11) / float(1 << 53)


def noise(x, y, seed):
    ix, iy = math.floor(x), math.floor(y)
    fx, fy = x - ix, y - iy
    sx, sy = fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy)
    top = hash_value(ix, iy, seed) * (1.0 - sx) + hash_value(ix + 1, iy, seed) * sx
    bottom = hash_value(ix, iy + 1, seed) * (1.0 - sx) + hash_value(ix + 1, iy + 1, seed) * sx
    return top * (1.0 - sy) + bottom * sy


def fractal(x, y, seed):
    return (noise(x, y, seed) + noise(x * 2.0, y * 2.0, seed + 1) * 0.5 + noise(x * 4.0, y * 4.0, seed + 2) * 0.25 + noise(x * 8.0, y * 8.0, seed + 3) * 0.125) / 1.875


def sample(source, width, height, x, y):
    ix, iy = math.floor(x), math.floor(y)
    fx, fy = f32(x - ix), f32(y - iy)
    weights = [f32(f32(1.0 - fx) * f32(1.0 - fy)), f32(fx * f32(1.0 - fy)), f32(f32(1.0 - fx) * fy), f32(fx * fy)]
    offsets = [(0, 0), (1, 0), (0, 1), (1, 1)]
    result = [0.0, 0.0, 0.0, 0.0]
    for (dx, dy), weight in zip(offsets, weights):
        sx, sy = ix + dx, iy + dy
        if 0 <= sx < width and 0 <= sy < height:
            pixel = source[sy * width + sx]
            for channel in range(4):
                result[channel] = f32(result[channel] + f32(pixel[channel] * weight))
    return result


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
    amount, scale, speed = float(params["amount"]), float(params["scale"]), float(params["speed"])
    seed = int(float(params["seed"]))
    time = int(request["timeNum"]) / int(request["timeDen"])
    phase = time * speed
    output = bytearray(count * 16)
    if mode == "wave":
        # Wave displacement is constant across each row. Hoist the division,
        # sine and horizontal offset without changing the sampled coordinates
        # or the generic sampler's float32 accumulation order.
        for y in range(height):
            ny = y / scale
            dx = math.sin(ny * math.tau + phase)
            row_dx = dx * amount
            row_dy = 0.0 * amount
            for x in range(width):
                result = sample(source, width, height, x + row_dx, y + row_dy)
                struct.pack_into("<4f", output, (y * width + x) * 16, *result)
    else:
        for y in range(height):
            for x in range(width):
                nx, ny = x / scale, y / scale
                if mode == "fractal_distort":
                    dx = fractal(nx + phase, ny, seed) * 2.0 - 1.0
                    dy = fractal(nx, ny + phase, seed + 31) * 2.0 - 1.0
                else:
                    dx = noise(nx + phase, ny, seed) * 2.0 - 1.0
                    dy = noise(nx, ny + phase, seed + 31) * 2.0 - 1.0
                result = sample(source, width, height, x + dx * amount, y + dy * amount)
                struct.pack_into("<4f", output, (y * width + x) * 16, *result)
    send({"protocol": PROTOCOL, "ok": True}, output)
    return True


def main():
    if len(sys.argv) != 2 or sys.argv[1] not in ("wave", "turbulence_distort", "fractal_distort"):
        raise SystemExit("unsupported distortion worker mode")
    try:
        while process_one(sys.argv[1]):
            pass
        return 0
    except Exception as error:
        send({"protocol": PROTOCOL, "ok": False, "error": {"code": "DISTORT_FAILED", "message": str(error)}})
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
