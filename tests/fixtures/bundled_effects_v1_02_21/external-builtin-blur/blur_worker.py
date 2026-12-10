#!/usr/bin/env python3
"""Persistent replacement worker for AetherFlow's legacy box Blur effect."""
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
        first = min(radius, inner - 1)
        sums = [0.0, 0.0, 0.0, 0.0]
        for position in range(first + 1):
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
    amount = float(request["params"]["amount"])
    if not math.isfinite(amount) or not 0 <= amount <= 100:
        raise ValueError("blur radius is outside its manifest bounds")
    radius = int(math.floor(amount + 0.5))
    result = source if radius == 0 else box_pass(box_pass(source, width, height, radius, True), width, height, radius, False)
    flattened = [channel for pixel in result for channel in pixel]
    send({"protocol": PROTOCOL, "ok": True}, struct.pack("<" + "f" * len(flattened), *flattened))
    return True


def main():
    try:
        while process_one():
            pass
        return 0
    except Exception as error:
        send({"protocol": PROTOCOL, "ok": False, "error": {"code": "BLUR_FAILED", "message": str(error)}})
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
