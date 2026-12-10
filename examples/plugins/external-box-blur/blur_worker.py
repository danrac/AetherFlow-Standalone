#!/usr/bin/env python3
"""Small reference plugin using the persistent AetherFlow image protocol."""
import json
import struct
import sys

PROTOCOL = "aetherflow.effect-worker.persistent.v1"


def read_exact(stream, size):
    chunks = bytearray()
    while len(chunks) < size:
        part = stream.read(size - len(chunks))
        if not part:
            if not chunks:
                return None
            raise EOFError("truncated request")
        chunks.extend(part)
    return bytes(chunks)


def send(header, pixels=b""):
    payload = json.dumps(header, separators=(",", ":")).encode("utf-8")
    sys.stdout.buffer.write(struct.pack("<I", len(payload)))
    sys.stdout.buffer.write(payload)
    sys.stdout.buffer.write(pixels)
    sys.stdout.buffer.flush()


def box_pass(pixels, width, height, radius, horizontal):
    output = [[0.0, 0.0, 0.0, 0.0] for _ in pixels]
    span = 2 * radius + 1
    for y in range(height):
        for x in range(width):
            sums = [0.0, 0.0, 0.0, 0.0]
            for offset in range(-radius, radius + 1):
                sx = x + offset if horizontal else x
                sy = y if horizontal else y + offset
                if 0 <= sx < width and 0 <= sy < height:
                    sample = pixels[sy * width + sx]
                    for channel in range(4):
                        sums[channel] += sample[channel]
            output[y * width + x] = [value / span for value in sums]
    return output


def process_one():
    length = read_exact(sys.stdin.buffer, 4)
    if length is None:
        return False
    header_size = struct.unpack("<I", length)[0]
    if not 1 <= header_size <= 1024 * 1024:
        raise ValueError("invalid request header")
    request = json.loads(read_exact(sys.stdin.buffer, header_size))
    if request.get("protocol") != PROTOCOL:
        raise ValueError("unsupported protocol")
    width, height = int(request["width"]), int(request["height"])
    count = width * height
    if width <= 0 or height <= 0 or count > 4 * 1024 * 1024:
        raise ValueError("image dimensions exceed the supported range")
    raw = read_exact(sys.stdin.buffer, count * 16)
    if raw is None:
        raise EOFError("missing image pixels")
    packed = struct.unpack("<" + "f" * count * 4, raw)
    source = [list(packed[index * 4 : index * 4 + 4]) for index in range(count)]
    params = request["params"]
    radius = int(params["radius"])
    amount = float(params["amount"])
    if not 1 <= radius <= 8 or not 0.0 <= amount <= 1.0:
        raise ValueError("parameter outside manifest bounds")
    blurred = box_pass(box_pass(source, width, height, radius, True), width, height, radius, False)
    result = [
        [source[index][channel] * (1.0 - amount) + blurred[index][channel] * amount for channel in range(4)]
        for index in range(count)
    ]
    flattened = [value for pixel in result for value in pixel]
    send({"protocol": PROTOCOL, "ok": True}, struct.pack("<" + "f" * len(flattened), *flattened))
    return True


def main():
    while True:
        try:
            if not process_one():
                return 0
        except Exception as error:
            send({"protocol": PROTOCOL, "ok": False, "error": {"code": "BLUR_FAILED", "message": str(error)}})
            return 1


if __name__ == "__main__":
    raise SystemExit(main())
