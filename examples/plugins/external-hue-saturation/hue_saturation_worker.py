#!/usr/bin/env python3
"""Bounded persistent-worker implementation of Hue/Saturation."""

import json
import math
import struct
import sys

PROTOCOL = "aetherflow.effect-worker.persistent.v1"
MAX_HEADER = 1024 * 1024
MAX_PIXELS = 4 * 1024 * 1024
MAX_F32 = 3.4028234663852886e38

DEFAULTS = {
    "amount": 0.0,
    "saturation": 0.0,
    "lightness": 0.0,
    "colorize": 0.0,
    "colorizeHue": 0.0,
    "colorizeSaturation": 25.0,
    "colorizeLightness": 0.0,
}
RANGES = {
    "amount": (-180.0, 180.0),
    "saturation": (-100.0, 100.0),
    "lightness": (-100.0, 100.0),
    "colorize": (0.0, 1.0),
    "colorizeHue": (0.0, 360.0),
    "colorizeSaturation": (0.0, 100.0),
    "colorizeLightness": (-100.0, 100.0),
}
GROUPS = (
    ("red", 0.0),
    ("yellow", 60.0),
    ("green", 120.0),
    ("cyan", 180.0),
    ("blue", 240.0),
    ("magenta", 300.0),
)
for _name, _center in GROUPS:
    DEFAULTS.update(
        {
            _name + "Hue": 0.0,
            _name + "Saturation": 0.0,
            _name + "Lightness": 0.0,
            _name + "Center": _center,
            _name + "Width": 30.0,
            _name + "FeatherLeft": 30.0,
            _name + "FeatherRight": 30.0,
        }
    )
    RANGES.update(
        {
            _name + "Hue": (-180.0, 180.0),
            _name + "Saturation": (-100.0, 100.0),
            _name + "Lightness": (-100.0, 100.0),
            _name + "Center": (0.0, 360.0),
            _name + "Width": (0.0, 360.0),
            _name + "FeatherLeft": (0.0, 180.0),
            _name + "FeatherRight": (0.0, 180.0),
        }
    )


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


def _params(raw):
    if not isinstance(raw, dict):
        raise ValueError("params must be an object")
    result = DEFAULTS.copy()
    for name, value in raw.items():
        if name not in RANGES:
            raise ValueError("unsupported Hue/Saturation parameter")
        if isinstance(value, bool) or not isinstance(value, (int, float)):
            raise ValueError("Hue/Saturation parameters must be numbers")
        value = float(value)
        low, high = RANGES[name]
        if not math.isfinite(value) or not low <= value <= high:
            raise ValueError("Hue/Saturation parameter is outside its range")
        if name == "colorize" and value not in (0.0, 1.0):
            raise ValueError("Colorize must be 0 or 1")
        result[name] = value
    return result


def _is_identity(p):
    if p["amount"] != 0.0 or p["saturation"] != 0.0 or p["lightness"] != 0.0:
        return False
    if p["colorize"] != 0.0:
        return False
    return all(
        p[name + suffix] == 0.0
        for name, _ in GROUPS
        for suffix in ("Hue", "Saturation", "Lightness")
    )


def _range_weight(hue, center, width, feather_left, feather_right):
    # Signed shortest distance from center in [-180, 180).
    delta = (hue - center + 180.0) % 360.0 - 180.0
    if width >= 360.0:
        return 1.0
    half = width * 0.5
    if -half <= delta <= half:
        return 1.0
    if delta < -half and feather_left > 0.0:
        outer = half + feather_left
        if delta > -outer:
            return (delta + outer) / feather_left
    if delta > half and feather_right > 0.0:
        outer = half + feather_right
        if delta < outer:
            return (outer - delta) / feather_right
    return 0.0


def _hsl(rgb):
    r, g, b = rgb
    high = max(rgb)
    low = min(rgb)
    delta = high - low
    light = (high + low) * 0.5
    if delta == 0.0:
        return 0.0, 0.0, light
    saturation = delta / (1.0 - abs(2.0 * light - 1.0))
    if high == r:
        hue = 60.0 * (((g - b) / delta) % 6.0)
    elif high == g:
        hue = 60.0 * ((b - r) / delta + 2.0)
    else:
        hue = 60.0 * ((r - g) / delta + 4.0)
    return hue % 360.0, saturation, light


def _rgb(hue, saturation, lightness):
    chroma = (1.0 - abs(2.0 * lightness - 1.0)) * saturation
    sector = (hue % 360.0) / 60.0
    x = chroma * (1.0 - abs(sector % 2.0 - 1.0))
    if sector < 1.0:
        values = (chroma, x, 0.0)
    elif sector < 2.0:
        values = (x, chroma, 0.0)
    elif sector < 3.0:
        values = (0.0, chroma, x)
    elif sector < 4.0:
        values = (0.0, x, chroma)
    elif sector < 5.0:
        values = (x, 0.0, chroma)
    else:
        values = (chroma, 0.0, x)
    offset = lightness - chroma * 0.5
    return tuple(value + offset for value in values)


def _adjust_channel(value, amount):
    if amount < 0.0:
        return value * (1.0 + amount / 100.0)
    return value + (1.0 - value) * amount / 100.0


def _prepare_controls(p):
    if p["colorize"] == 1.0:
        return (
            "colorize",
            p["colorizeHue"] % 360.0,
            p["colorizeSaturation"] / 100.0,
            p["colorizeLightness"],
        )
    active_ranges = []
    for name, _ in GROUPS:
        hue = p[name + "Hue"]
        saturation = p[name + "Saturation"]
        lightness = p[name + "Lightness"]
        if hue != 0.0 or saturation != 0.0 or lightness != 0.0:
            active_ranges.append(
                (
                    p[name + "Center"],
                    p[name + "Width"],
                    p[name + "FeatherLeft"],
                    p[name + "FeatherRight"],
                    hue,
                    saturation,
                    lightness,
                )
            )
    return (
        "master",
        p["amount"],
        p["saturation"],
        p["lightness"],
        tuple(active_ranges),
    )


def _map_pixel(rgba, controls, hdr):
    r, g, b, alpha = rgba
    if alpha == 0.0:
        return (0.0, 0.0, 0.0, alpha)
    straight = [r / alpha, g / alpha, b / alpha]
    if not hdr:
        straight = [min(1.0, max(0.0, value)) for value in straight]
        offset, scale = 0.0, 1.0
    else:
        offset = min(0.0, *straight)
        scale = max(1.0, *(value - offset for value in straight))
        straight = [(value - offset) / scale for value in straight]

    source_achromatic = max(straight) == min(straight)
    hue, saturation, lightness = _hsl(straight)
    if controls[0] == "colorize":
        hue = controls[1]
        saturation = controls[2]
        lightness = _adjust_channel(lightness, controls[3])
    else:
        hue_delta = controls[1]
        saturation_delta = controls[2]
        lightness_delta = controls[3]
        # Selection weights always use the source hue, before any adjustment.
        if not source_achromatic:
            for center, width, left, right, range_hue, range_sat, range_light in controls[4]:
                weight = _range_weight(
                    hue,
                    center,
                    width,
                    left,
                    right,
                )
                hue_delta += range_hue * weight
                saturation_delta += range_sat * weight
                lightness_delta += range_light * weight
        hue = (hue + hue_delta) % 360.0
        if not source_achromatic:
            saturation = _adjust_channel(
                saturation, min(100.0, max(-100.0, saturation_delta))
            )
        lightness = _adjust_channel(
            lightness, min(100.0, max(-100.0, lightness_delta))
        )

    adjusted = _rgb(hue, saturation, min(1.0, max(0.0, lightness)))
    if hdr:
        adjusted = tuple(value * scale + offset for value in adjusted)
    else:
        adjusted = tuple(min(1.0, max(0.0, value)) for value in adjusted)
    output = [value * alpha for value in adjusted] + [alpha]
    return tuple(min(MAX_F32, max(-MAX_F32, value)) for value in output)


def transform_pixels(raw, amount_params, hdr):
    """Pure image transform used by protocol handling and independent tests."""
    p = _params(amount_params)
    if len(raw) % 16:
        raise ValueError("image payload is not a complete RGBA32F image")
    if any(not all(math.isfinite(value) for value in rgba)
           for rgba in struct.iter_unpack("<4f", raw)):
        raise ValueError("image pixels must be finite")
    if _is_identity(p):
        return raw
    controls = _prepare_controls(p)
    output = bytearray(len(raw))
    for offset in range(0, len(raw), 16):
        rgba = struct.unpack_from("<4f", raw, offset)
        struct.pack_into("<4f", output, offset, *_map_pixel(rgba, controls, hdr))
    return bytes(output)


def process(stream_in, stream_out):
    length = read_exact(stream_in, 4)
    if length is None:
        return False
    header_size = struct.unpack("<I", length)[0]
    if not 1 <= header_size <= MAX_HEADER:
        raise ValueError("invalid request header")
    request = json.loads(read_exact(stream_in, header_size))
    if not isinstance(request, dict) or request.get("protocol") != PROTOCOL:
        raise ValueError("unsupported worker protocol")
    width, height = request.get("width"), request.get("height")
    if (isinstance(width, bool) or not isinstance(width, int)
            or isinstance(height, bool) or not isinstance(height, int)
            or width <= 0 or height <= 0 or width * height > MAX_PIXELS):
        raise ValueError("image dimensions exceed the supported range")
    raw = read_exact(stream_in, width * height * 16)
    if raw is None:
        raise EOFError("missing image pixels")
    hdr = request.get("hdr", False)
    if not isinstance(hdr, bool):
        raise ValueError("hdr must be boolean")
    pixels = transform_pixels(raw, request.get("params"), hdr)
    payload = json.dumps({"protocol": PROTOCOL, "ok": True}, separators=(",", ":")).encode()
    stream_out.write(struct.pack("<I", len(payload)))
    stream_out.write(payload)
    stream_out.write(pixels)
    stream_out.flush()
    return True


def main():
    while True:
        try:
            if not process(sys.stdin.buffer, sys.stdout.buffer):
                return 0
        except Exception as error:
            send({"protocol": PROTOCOL, "ok": False,
                  "error": {"code": "HUE_SATURATION_FAILED", "message": str(error)}})
            return 1


if __name__ == "__main__":
    raise SystemExit(main())
