#!/usr/bin/env python3
"""Persistent reference workers for deterministic AetherFlow image generators."""
import json
import math
import struct
import sys

PROTOCOL = "aetherflow.effect-worker.persistent.v1"
MASK64 = (1 << 64) - 1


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
    output = sys.stdout.buffer
    output.write(struct.pack("<I", len(payload)))
    output.write(payload)
    output.write(pixels)
    output.flush()


def hash_value(x, y, seed):
    n = ((x & MASK64) * 0x9e3779b97f4a7c15 & MASK64) ^ ((y & MASK64) * 0xbf58476d1ce4e5b9 & MASK64) ^ (seed & MASK64)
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


def fractal(x, y, seed, octaves=4, lacunarity=2.0, persistence=0.5):
    # Keep the original operation order for old projects and the established
    # default values, so adding controls does not alter their pixels.
    if octaves == 4 and lacunarity == 2.0 and persistence == 0.5:
        return (noise(x, y, seed) + noise(x * 2.0, y * 2.0, seed + 1) * 0.5 + noise(x * 4.0, y * 4.0, seed + 2) * 0.25 + noise(x * 8.0, y * 8.0, seed + 3) * 0.125) / 1.875
    total = 0.0
    normalization = 0.0
    frequency = 1.0
    amplitude = 1.0
    for octave in range(octaves):
        total += noise(x * frequency, y * frequency, seed + octave) * amplitude
        normalization += amplitude
        frequency *= lacunarity
        amplitude *= persistence
    return total / normalization


def turbulence_controls(params):
    def bounded(name, default, low, high):
        try:
            value = float(params.get(name, default))
        except (TypeError, ValueError):
            return default
        if not math.isfinite(value):
            return default
        return min(high, max(low, value))

    octave_value = bounded("octaves", 4.0, 1.0, 8.0)
    octaves = math.floor(octave_value + 0.5)
    return (
        octaves,
        bounded("lacunarity", 2.0, 1.0, 4.0),
        bounded("persistence", 0.5, 0.0, 1.0),
    )


def turbulence_transform_controls(params):
    def bounded(name, default, low, high):
        try:
            value = float(params.get(name, default))
        except (TypeError, ValueError):
            return default
        if not math.isfinite(value):
            return default
        return min(high, max(low, value))

    return (
        bounded("offset_x", 0.0, -100000.0, 100000.0),
        bounded("offset_y", 0.0, -100000.0, 100000.0),
        bounded("rotation", 0.0, -360.0, 360.0),
        bounded("phase", 0.0, -1000.0, 1000.0),
    )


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
    if width <= 0 or height <= 0 or count > 4 * 1024 * 1024:
        raise ValueError("image dimensions exceed worker limits")
    raw = read_exact(sys.stdin.buffer, count * 16)
    if raw is None:
        raise EOFError("missing image pixels")
    packed = struct.unpack("<" + "f" * count * 4, raw)
    source = [packed[index * 4 : index * 4 + 4] for index in range(count)]
    params = request["params"]
    amount = float(params["amount"])
    time = int(request["timeNum"]) / int(request["timeDen"])
    if mode == "gradient":
        angle = math.radians(float(params["angle"]))
        sine, cosine = math.sin(angle), math.cos(angle)
        extent = max(width * abs(cosine) + height * abs(sine), 1.0)
        start = (float(params["redA"]), float(params["greenA"]), float(params["blueA"]))
        end = (float(params["redB"]), float(params["greenB"]), float(params["blueB"]))
    else:
        scale, speed, seed = float(params["scale"]), float(params["speed"]), int(float(params["seed"]))
        phase, scale = time * speed, max(scale, 1.0)
        octaves, lacunarity, persistence = turbulence_controls(params) if mode == "turbulence_noise" else (4, 2.0, 0.5)
        if mode == "turbulence_noise":
            offset_x, offset_y, rotation, pattern_phase = turbulence_transform_controls(params)
            rotation = math.radians(rotation)
            rotation_sin, rotation_cos = math.sin(rotation), math.cos(rotation)
            transform_identity = offset_x == 0.0 and offset_y == 0.0 and rotation == 0.0
    output = bytearray(count * 16)
    for y in range(height):
        for x in range(width):
            index = y * width + x
            if mode == "gradient":
                value = max(0.0, min(1.0, ((x - width / 2.0) * cosine + (y - height / 2.0) * sine) / extent + 0.5))
                generated = tuple(start[c] * (1.0 - value) + end[c] * value for c in range(3))
            else:
                if mode == "turbulence_noise":
                    if transform_identity and pattern_phase == 0.0:
                        value = fractal(x / scale + phase, y / scale, seed, octaves, lacunarity, persistence)
                    else:
                        if transform_identity:
                            sample_x, sample_y = x / scale + phase, y / scale
                        else:
                            dx, dy = x - width / 2.0, y - height / 2.0
                            sample_x = (dx * rotation_cos - dy * rotation_sin + width / 2.0 + offset_x) / scale + phase
                            sample_y = (dx * rotation_sin + dy * rotation_cos + height / 2.0 + offset_y) / scale
                        value = fractal(sample_x + pattern_phase, sample_y, seed, octaves, lacunarity, persistence)
                else:
                    value = fractal(x / scale + phase, y / scale, seed, octaves, lacunarity, persistence)
                generated = (value, value, value)
            pixel = source[index]
            rgba = tuple(pixel[c] * (1.0 - amount) + generated[c] * pixel[3] * amount for c in range(3)) + (pixel[3],)
            struct.pack_into("<4f", output, index * 16, *rgba)
    send({"protocol": PROTOCOL, "ok": True}, output)
    return True


def main():
    if len(sys.argv) != 2 or sys.argv[1] not in ("gradient", "turbulence_noise"):
        raise SystemExit("expected gradient or turbulence_noise worker mode")
    try:
        while process_one(sys.argv[1]):
            pass
        return 0
    except Exception as error:
        send({"protocol": PROTOCOL, "ok": False, "error": {"code": "GENERATOR_FAILED", "message": str(error)}})
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
