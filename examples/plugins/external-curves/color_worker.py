#!/usr/bin/env python3
"""Persistent reference worker for AetherFlow manifest-backed color effects."""
import json
import math
import struct
import sys

PROTOCOL = "aetherflow.effect-worker.persistent.v1"
MODES = {"color_gain", "invert", "exposure", "grayscale", "contrast", "saturation", "hue", "tint", "curves"}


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


def bound(value, alpha, hdr):
    return value if hdr else max(0.0, min(alpha, value))


def curve_value(params, channel, x, legacy_fallback=False):
    count_value = float(params.get("curve_" + channel + "_count", 0.0))
    if not math.isfinite(count_value) or count_value != math.floor(count_value):
        raise ValueError("curve point count must be an integer")
    count = int(count_value)
    if count == 0:
        if not legacy_fallback:
            return x
        values = [float(params[key]) for key in ("black", "shadow", "mid", "light", "white")]
        scaled = max(0.0, min(1.0, x)) * 4.0
        segment = min(int(math.floor(scaled)), 3)
        return values[segment] + (values[segment + 1] - values[segment]) * (scaled - segment)
    if count < 2 or count > 10:
        raise ValueError("curve point count must be zero or between 2 and 10")
    endpoint_defaults = ((float(params["black"]), float(params["white"]))
                         if channel == "master" else (0.0, 1.0))
    points = [(0.0, float(params.get("curve_" + channel + "_start_y", endpoint_defaults[0])))]
    previous_x = 0.0
    for index in range(count - 2):
        point_x = float(params.get("curve_" + channel + "_x" + str(index), 0.0))
        point_y = float(params.get("curve_" + channel + "_y" + str(index), 0.0))
        if not (math.isfinite(point_x) and math.isfinite(point_y)
                and 0.0 <= point_x <= 1.0 and 0.0 <= point_y <= 1.0
                and point_x > previous_x):
            raise ValueError("curve interior points must be finite and ordered")
        points.append((point_x, point_y))
        previous_x = point_x
    if previous_x >= 1.0:
        raise ValueError("curve interior points must precede the fixed endpoint")
    points.append((1.0, float(params.get("curve_" + channel + "_end_y", endpoint_defaults[1]))))
    for left, right in zip(points, points[1:]):
        if x <= right[0]:
            t = (x - left[0]) / (right[0] - left[0])
            return left[1] + (right[1] - left[1]) * t
    left, right = points[-2], points[-1]
    t = (x - left[0]) / (right[0] - left[0])
    return left[1] + (right[1] - left[1]) * t


def transform(mode, rgba, amount, hdr, params):
    r, g, b, alpha = rgba
    if mode == "color_gain":
        return tuple(bound(channel * amount, alpha, hdr) for channel in (r, g, b)) + (alpha,)
    if mode == "invert":
        return tuple(max(0.0, min(alpha, channel * (1.0 - amount) + (alpha - channel) * amount)) for channel in (r, g, b)) + (alpha,)
    if mode == "exposure":
        multiplier = math.pow(2.0, amount)
        return tuple(bound(channel * multiplier, alpha, hdr) for channel in (r, g, b)) + (alpha,)
    if mode == "grayscale":
        luminance = r * 0.2126 + g * 0.7152 + b * 0.0722
        return tuple(channel * (1.0 - amount) + luminance * amount for channel in (r, g, b)) + (alpha,)
    if mode == "contrast":
        midpoint = alpha * 0.5
        return tuple(bound((channel - midpoint) * amount + midpoint, alpha, hdr) for channel in (r, g, b)) + (alpha,)
    if mode == "saturation":
        luminance = r * 0.2126 + g * 0.7152 + b * 0.0722
        return tuple(bound(luminance + (channel - luminance) * amount, alpha, hdr) for channel in (r, g, b)) + (alpha,)
    if mode == "hue":
        angle = amount * math.pi / 180.0
        sine, cosine = math.sin(angle), math.cos(angle)
        unit = 1.0 / math.sqrt(3.0)
        dot = (r + g + b) * unit
        old = (r, g, b)
        result = []
        for index in range(3):
            value = old[index] * cosine + (old[(index + 2) % 3] * unit - old[(index + 1) % 3] * unit) * sine + unit * dot * (1.0 - cosine)
            result.append(bound(value, alpha, hdr))
        return tuple(result) + (alpha,)
    if mode == "tint":
        luminance = r * 0.2126 + g * 0.7152 + b * 0.0722
        result = []
        for index, suffix in enumerate(("R", "G", "B")):
            black = float(params["black" + suffix]) * alpha
            white = float(params["white" + suffix]) * alpha
            mapped = black + (white - black) * (luminance / max(alpha, 1.1920928955078125e-7))
            result.append(bound((r, g, b)[index] * (1.0 - amount) + mapped * amount, alpha, hdr))
        return tuple(result) + (alpha,)
    if mode == "curves":
        extended = any(float(params.get("curve_" + channel + "_count", 0.0)) > 0.0
                       for channel in ("master", "red", "green", "blue", "alpha"))
        if not extended:
            values = [float(params[key]) for key in ("black", "shadow", "mid", "light", "white")]
            result = []
            for channel in (r, g, b):
                x = max(0.0, min(1.0, channel / max(alpha, 1.1920928955078125e-7))) * 4.0
                segment = min(int(math.floor(x)), 3)
                curve = values[segment] + (values[segment + 1] - values[segment]) * (x - segment)
                mapped = curve * alpha
                result.append(bound(channel * (1.0 - amount) + mapped * amount, alpha, hdr))
            return tuple(result) + (alpha,)

        original_alpha = alpha
        straight = tuple(channel / alpha if alpha > 1.1920928955078125e-7 else 0.0
                         for channel in (r, g, b))
        mastered = tuple(curve_value(params, "master", channel, True) for channel in straight)
        mapped_rgb = tuple(curve_value(params, name, value)
                           for name, value in zip(("red", "green", "blue"), mastered))
        mapped_alpha = curve_value(params, "alpha", original_alpha)
        output_alpha = original_alpha * (1.0 - amount) + mapped_alpha * amount
        output_rgb = tuple(bound((old * (1.0 - amount) + mapped * amount) * output_alpha,
                                 output_alpha, hdr)
                           for old, mapped in zip(straight, mapped_rgb))
        output_alpha = output_alpha if hdr else max(0.0, min(1.0, output_alpha))
        return output_rgb + (output_alpha,)
    raise ValueError("unsupported worker effect")


def process(mode):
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
        raise ValueError("image dimensions exceed the supported range")
    raw = read_exact(sys.stdin.buffer, count * 16)
    if raw is None:
        raise EOFError("missing image pixels")
    params = request["params"]
    amount = float(params["amount"])
    if not math.isfinite(amount):
        raise ValueError("amount must be finite")
    hdr = bool(request.get("hdr", False))
    output = bytearray(len(raw))
    for offset in range(0, len(raw), 16):
        rgba = struct.unpack_from("<4f", raw, offset)
        struct.pack_into("<4f", output, offset, *transform(mode, rgba, amount, hdr, params))
    send({"protocol": PROTOCOL, "ok": True}, output)
    return True


def main():
    if len(sys.argv) != 2 or sys.argv[1] not in MODES:
        raise SystemExit("unsupported color effect worker mode")
    try:
        while process(sys.argv[1]):
            pass
        return 0
    except Exception as error:
        send({"protocol": PROTOCOL, "ok": False, "error": {"code": "COLOR_EFFECT_FAILED", "message": str(error)}})
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
