#!/usr/bin/env python3
"""Persistent AetherFlow stdio image worker; stdout is protocol-only."""
import json
import struct
import sys


def read_exact(stream, size):
    data = bytearray()
    while len(data) < size:
        part = stream.read(size - len(data))
        if not part:
            if not data:
                return None
            raise EOFError("truncated AetherFlow request")
        data.extend(part)
    return bytes(data)


def send(stream, header, pixels=b""):
    encoded = json.dumps(header, separators=(",", ":")).encode("utf-8")
    stream.write(struct.pack("<I", len(encoded)))
    stream.write(encoded)
    stream.write(pixels)
    stream.flush()


def process_one(source, destination):
    length = read_exact(source, 4)
    if length is None:
        return False
    header_size = struct.unpack("<I", length)[0]
    if not 1 <= header_size <= 1024 * 1024:
        raise ValueError("invalid header size")
    request = json.loads(read_exact(source, header_size))
    if request.get("protocol") != "aetherflow.effect-worker.persistent.v1":
        raise ValueError("unsupported protocol")
    width, height = int(request["width"]), int(request["height"])
    count = width * height
    if width <= 0 or height <= 0 or count > 4 * 1024 * 1024:
        raise ValueError("invalid image dimensions")
    raw = read_exact(source, count * 16)
    if raw is None:
        raise EOFError("missing image data")
    pixels = struct.unpack("<" + "f" * count * 4, raw)
    gain = float(request["params"].get("gain", 1.0))
    if not 0.0 <= gain <= 4.0:
        raise ValueError("gain must be between 0 and 4")
    output = []
    for index in range(count):
        offset = index * 4
        red, green, blue, alpha = pixels[offset : offset + 4]
        output.extend((red * gain, green * gain, blue * gain, alpha))
    send(
        destination,
        {"protocol": "aetherflow.effect-worker.persistent.v1", "ok": True},
        struct.pack("<" + "f" * len(output), *output),
    )
    return True


def main():
    source = sys.stdin.buffer
    destination = sys.stdout.buffer
    while True:
        try:
            if not process_one(source, destination):
                return 0
        except Exception as error:
            send(
                destination,
                {
                    "protocol": "aetherflow.effect-worker.persistent.v1",
                    "ok": False,
                    "error": {"code": "WORKER_ERROR", "message": str(error)},
                },
            )
            return 1


if __name__ == "__main__":
    raise SystemExit(main())
