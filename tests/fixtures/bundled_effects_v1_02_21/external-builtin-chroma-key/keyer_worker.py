#!/usr/bin/env python3
"""Persistent external worker for AetherFlow Chroma and Luma Key effects."""
import json
import math
import struct
import sys

PROTOCOL = "aetherflow.effect-worker.persistent.v1"
MAX_PIXELS = 4 * 1024 * 1024
EPSILON = 1.1920928955078125e-7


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


def clamp(value, low, high):
    return max(low, min(high, value))


def encode(value):
    return max(0.0, value) * 12.92 if value <= 0.0031308 else 1.055 * math.pow(value, 1.0 / 2.4) - 0.055


def raw_matte(pixel, mode, params):
    r, g, b, alpha = pixel
    if alpha <= 1e-8:
        return 0.0
    c = [r / alpha, g / alpha, b / alpha]
    if mode == "luma_key":
        luminance = c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722
        lo, hi = sorted((float(params["lower"]), float(params["upper"])))
        width = float(params["softness"])
        if width <= 0.0:
            matte = 1.0 if lo <= luminance <= hi else 0.0
        else:
            low = clamp((luminance - lo + width) / width, 0.0, 1.0)
            high = clamp((luminance - hi) / width, 0.0, 1.0)
            smooth_low = low * low * (3.0 - 2.0 * low)
            smooth_high = high * high * (3.0 - 2.0 * high)
            matte = smooth_low * (1.0 - smooth_high)
        return 1.0 - matte if float(params["invert"]) >= 0.5 else matte
    rgb = [encode(channel) for channel in c]
    if sum(rgb) < 1e-5:
        return 1.0
    chroma = [value / max(sum(rgb), 1e-6) for value in rgb]
    screen = [float(params["screenR"]), float(params["screenG"]), float(params["screenB"])]
    screen_sum = max(sum(screen), 1e-6)
    screen = [value / screen_sum for value in screen]
    distance = math.sqrt(sum((left - right) ** 2 for left, right in zip(chroma, screen)))
    softness = max(float(params["softness"]), 1e-4)
    t = clamp((distance - float(params["similarity"])) / softness, 0.0, 1.0)
    return t * t * (3.0 - 2.0 * t)


def shape(value, params):
    black, white = float(params["black"]), float(params["white"])
    return math.pow(clamp((value - min(black, white)) / max(abs(white - black), 1e-4), 0.0, 1.0), 1.0 / float(params["gamma"]))


def filter_axis(values, width, height, radius, axis, mode):
    if radius == 0:
        return values
    output = [0.0] * len(values)
    for y in range(height):
        for x in range(width):
            value = 1.0 if mode < 0 else 0.0
            for offset in range(-radius, radius + 1):
                sx, sy = (clamp(x + offset, 0, width - 1), y) if axis == 0 else (x, clamp(y + offset, 0, height - 1))
                sample = values[sy * width + sx]
                value = min(value, sample) if mode < 0 else max(value, sample) if mode > 0 else value + sample
            output[y * width + x] = value / (2 * radius + 1) if mode == 0 else value
    return output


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
    raw_values = [raw_matte(pixel, mode, params) for pixel in source]
    matte = [shape(value, params) for value in raw_values]
    grow = int(math.floor(float(params["grow"]) + 0.5))
    feather = max(0, int(math.floor(float(params["feather"]) + 0.5)))
    for axis in (0, 1):
        matte = filter_axis(matte, width, height, abs(grow), axis, (grow > 0) - (grow < 0))
    for axis in (0, 1):
        matte = filter_axis(matte, width, height, feather, axis, 0)
    output = bytearray(count * 16)
    amount = float(params["amount"])
    if mode == "chroma_key":
        key_axis = 2 if float(params["screenB"]) > float(params["screenG"]) else 1
        balance, despill = float(params["balance"]), float(params["despill"])
    for index, pixel in enumerate(source):
        alpha = pixel[3]
        color = [channel / alpha for channel in pixel[:3]] if alpha > 1e-8 else [0.0, 0.0, 0.0]
        if mode == "chroma_key" and alpha > 1e-8:
            others = [color[0], color[2]] if key_axis == 1 else [color[0], color[1]]
            target = (others[0] + others[1]) * 0.5 * (1.0 - balance) + max(others) * balance
            excess = max(color[key_axis] - target, 0.0)
            color[key_axis] -= excess * despill * (1.0 - raw_values[index])
        keyed_alpha = alpha * matte[index]
        keyed = [color[channel] * keyed_alpha for channel in range(3)] + [keyed_alpha]
        result = [pixel[channel] * (1.0 - amount) + keyed[channel] * amount for channel in range(4)]
        struct.pack_into("<4f", output, index * 16, *result)
    send({"protocol": PROTOCOL, "ok": True}, output)
    return True


def main():
    if len(sys.argv) != 2 or sys.argv[1] not in ("chroma_key", "luma_key"):
        raise SystemExit("expected chroma_key or luma_key worker mode")
    try:
        while process_one(sys.argv[1]):
            pass
        return 0
    except Exception as error:
        send({"protocol": PROTOCOL, "ok": False, "error": {"code": "KEYER_FAILED", "message": str(error)}})
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
