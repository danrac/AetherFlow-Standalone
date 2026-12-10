#!/usr/bin/env python3
"""Example AetherFlow stdio effect worker; stdout is reserved for protocol data."""
import json
import struct
import sys


def read_exact(stream, size):
    parts = []
    remaining = size
    while remaining:
        part = stream.read(remaining)
        if not part:
            raise EOFError("truncated AetherFlow request")
        parts.append(part)
        remaining -= len(part)
    return b"".join(parts)


def write_response(stream, header, pixels=b""):
    encoded = json.dumps(header, separators=(",", ":")).encode("utf-8")
    stream.write(struct.pack("<I", len(encoded)))
    stream.write(encoded)
    stream.write(pixels)
    stream.flush()


def main():
    source = sys.stdin.buffer
    destination = sys.stdout.buffer
    try:
        header_size = struct.unpack("<I", read_exact(source, 4))[0]
        if not 1 <= header_size <= 1024 * 1024:
            raise ValueError("invalid header size")
        request = json.loads(read_exact(source, header_size))
        if request.get("protocol") != "aetherflow.effect-worker.v1":
            raise ValueError("unsupported protocol")
        width, height = int(request["width"]), int(request["height"])
        if width <= 0 or height <= 0 or width * height > 16 * 1024 * 1024:
            raise ValueError("invalid image dimensions")
        count = width * height
        raw = read_exact(source, count * 16)
        pixels = struct.unpack("<" + "f" * (count * 4), raw)
        gain = float(request["params"].get("gain", 1.0))
        if not 0.0 <= gain <= 4.0:
            raise ValueError("gain must be between 0 and 4")
        output = []
        for index in range(count):
            offset = index * 4
            red, green, blue, alpha = pixels[offset : offset + 4]
            output.extend((red * gain, green * gain, blue * gain, alpha))
        write_response(
            destination,
            {"protocol": "aetherflow.effect-worker.v1", "ok": True},
            struct.pack("<" + "f" * len(output), *output),
        )
        return 0
    except Exception as error:  # structured error; never pollute stdout with logs
        write_response(
            destination,
            {
                "protocol": "aetherflow.effect-worker.v1",
                "ok": False,
                "error": {"code": "WORKER_ERROR", "message": str(error)},
            },
        )
        return 0


if __name__ == "__main__":
    raise SystemExit(main())
