#!/usr/bin/env python3
"""Persistent replacement worker for AetherFlow's thresholded Glow effect."""
import json
import math
import struct
import sys

PROTOCOL = "aetherflow.effect-worker.persistent.v1"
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
    output = sys.stdout.buffer
    output.write(struct.pack("<I", len(payload)))
    output.write(payload)
    output.write(pixels)
    output.flush()


def box_pass(source, width, height, radius, horizontal):
    destination = [[0.0, 0.0, 0.0, 0.0] for _ in source]
    span = float(2 * radius + 1)
    outer, inner = (height, width) if horizontal else (width, height)
    for row in range(outer):
        sums = [0.0, 0.0, 0.0, 0.0]
        for position in range(min(radius, inner - 1) + 1):
            index = row * width + position if horizontal else position * width + row
            for channel in range(4):
                sums[channel] += source[index][channel]
        for position in range(inner):
            index = row * width + position if horizontal else position * width + row
            destination[index] = [value / span for value in sums]
            if position >= radius:
                remove = row * width + position - radius if horizontal else (position - radius) * width + row
                for channel in range(4):
                    sums[channel] -= source[remove][channel]
            if position + radius + 1 < inner:
                add = row * width + position + radius + 1 if horizontal else (position + radius + 1) * width + row
                for channel in range(4):
                    sums[channel] += source[add][channel]
    return destination


def extraction_mask(pixel, threshold, softness):
    """Return a premultiplied-safe glow mask with a smooth optional knee."""
    luminance = pixel[0] * 0.2126 + pixel[1] * 0.7152 + pixel[2] * 0.0722
    alpha = pixel[3]
    if alpha <= 0.0 or luminance <= 0.0:
        return 0.0
    if softness <= 0.0:
        return 1.0 if luminance > threshold * alpha else 0.0
    if alpha <= 0.0:
        return 0.0
    relative_luminance = luminance / alpha
    lower = threshold - softness * 0.5
    t = min(1.0, max(0.0, (relative_luminance - lower) / softness))
    return t * t * (3.0 - 2.0 * t)


def process_one():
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
    source = [list(packed[index * 4 : index * 4 + 4]) for index in range(count)]
    params = request["params"]
    amount, radius, threshold = float(params["amount"]), float(params["radius"]), float(params["threshold"])
    threshold_softness = float(params.get("threshold_softness", 0.0))
    if not all(map(math.isfinite, (amount, radius, threshold, threshold_softness))) or not 0 <= amount <= 5 or not 0 <= radius <= 100 or not 0 <= threshold <= 1 or not 0 <= threshold_softness <= 1:
        raise ValueError("glow parameter is outside its manifest bounds")
    bright = [
        [channel * mask for channel in pixel]
        for pixel in source
        for mask in [extraction_mask(pixel, threshold, threshold_softness)]
    ]
    radius = int(math.floor(radius + 0.5))
    glow = box_pass(box_pass(bright, width, height, radius, True), width, height, radius, False)
    result = []
    for pixel, light in zip(source, glow):
        alpha = min(pixel[3] + light[3] * amount, 1.0)
        result.append([min(pixel[channel] + light[channel] * amount, alpha) for channel in range(3)] + [alpha])
    flattened = [channel for pixel in result for channel in pixel]
    send({"protocol": PROTOCOL, "ok": True}, struct.pack("<" + "f" * len(flattened), *flattened))
    return True


def main():
    try:
        while process_one():
            pass
        return 0
    except Exception as error:
        send({"protocol": PROTOCOL, "ok": False, "error": {"code": "GLOW_FAILED", "message": str(error)}})
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
