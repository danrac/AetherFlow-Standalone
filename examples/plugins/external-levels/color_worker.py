#!/usr/bin/env python3
"""Persistent Levels worker for AetherFlow's manifest-backed image effects."""
import json
import math
import struct
import sys

PROTOCOL = "aetherflow.effect-worker.persistent.v1"
CHANNELS = ("rgb", "red", "green", "blue", "alpha")
FIELDS = {
    "InputBlack": (0.0, -16.0, 16.0),
    "InputWhite": (1.0, -16.0, 16.0),
    "Gamma": (1.0, 0.01, 10.0),
    "OutputBlack": (0.0, -16.0, 16.0),
    "OutputWhite": (1.0, -16.0, 16.0),
    "ClipBlack": (1.0, 0.0, 1.0),
    "ClipWhite": (1.0, 0.0, 1.0),
}
PARAMETERS = {channel + field for channel in CHANNELS for field in FIELDS}
F32_MAX = float.fromhex("0x1.fffffep+127")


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


def validate_params(params):
    if not isinstance(params, dict):
        raise ValueError("params must be an object")
    unknown = set(params) - PARAMETERS
    if unknown:
        raise ValueError("unknown parameter: " + sorted(unknown)[0])
    validated = {}
    for channel in CHANNELS:
        for field, (default, minimum, maximum) in FIELDS.items():
            name = channel + field
            value = params.get(name, default)
            if isinstance(value, bool) or not isinstance(value, (int, float)):
                raise ValueError(name + " must be numeric")
            value = float(value)
            if channel == "alpha" and field in ("InputBlack", "InputWhite", "OutputBlack", "OutputWhite"):
                minimum, maximum = 0.0, 1.0
            if not math.isfinite(value) or not minimum <= value <= maximum:
                raise ValueError(name + " is outside its supported range")
            if field.startswith("Clip") and value not in (0.0, 1.0):
                raise ValueError(name + " must be exactly 0 or 1")
            validated[name] = value
    return validated


def prepare(params):
    """Validate once, then precompute the five channel maps for the frame."""
    values = validate_params(params)
    prepared = {}
    identity = True
    for channel in CHANNELS:
        input_black = values[channel + "InputBlack"]
        input_white = values[channel + "InputWhite"]
        gamma = values[channel + "Gamma"]
        output_black = values[channel + "OutputBlack"]
        output_white = values[channel + "OutputWhite"]
        clip_black = values[channel + "ClipBlack"] == 1.0
        clip_white = values[channel + "ClipWhite"] == 1.0
        is_identity = (
            input_black == 0.0 and input_white == 1.0 and gamma == 1.0
            and output_black == 0.0 and output_white == 1.0
            and clip_black and clip_white
        )
        identity = identity and is_identity
        prepared[channel] = (
            input_black,
            input_white,
            1.0 / gamma,
            output_black,
            output_white - output_black,
            clip_black,
            clip_white,
            is_identity,
        )
    return prepared, identity


def map_levels(value, mapping):
    input_black, input_white, exponent, output_black, output_delta, clip_black, clip_white, _ = mapping
    if input_black == input_white:
        normalized = 1.0 if value >= input_white else 0.0
    else:
        normalized = (value - input_black) / (input_white - input_black)
    if clip_black and normalized < 0.0:
        normalized = 0.0
    if clip_white and normalized > 1.0:
        normalized = 1.0
    if output_delta == 0.0:
        return output_black
    try:
        magnitude = abs(normalized) ** exponent
    except OverflowError:
        # Saturation is applied after the output transform. Avoid an intermediate
        # infinity so the sign and a possible output offset remain well-defined.
        return math.copysign(F32_MAX, output_delta * normalized)
    curved = math.copysign(magnitude, normalized)
    return output_black + output_delta * curved


def as_f32(value):
    if not math.isfinite(value):
        value = math.copysign(F32_MAX, value)
    return max(-F32_MAX, min(F32_MAX, value))


def transform_prepared(rgba, prepared, identity, hdr, pixels_validated=False):
    red, green, blue, alpha = rgba
    if not pixels_validated and not all(math.isfinite(value) for value in rgba):
        raise ValueError("input pixels must be finite")
    # The frame-level identity shortcut in transform_pixels preserves every source
    # bit, including signed zero and transparent pixels with nonzero RGB storage.
    if identity:
        return rgba

    if alpha <= 0.0:
        straight = [0.0, 0.0, 0.0]
    else:
        straight = [red / alpha, green / alpha, blue / alpha]
    rgb_map = prepared["rgb"]
    if not rgb_map[-1]:
        straight = [map_levels(value, rgb_map) for value in straight]
    for index, channel in enumerate(("red", "green", "blue")):
        mapping = prepared[channel]
        if not mapping[-1]:
            straight[index] = map_levels(straight[index], mapping)

    alpha_map = prepared["alpha"]
    output_alpha = alpha if alpha_map[-1] else map_levels(alpha, alpha_map)
    output_alpha = max(0.0, min(1.0, output_alpha))
    if not hdr:
        straight = [max(0.0, min(1.0, value)) for value in straight]
    output_rgb = [as_f32(value * output_alpha) for value in straight]
    return tuple(output_rgb) + (as_f32(output_alpha),)


def transform(rgba, params, hdr):
    """Small pure helper retained for independent single-pixel tests."""
    prepared, identity = prepare(params)
    converted = tuple(float(value) for value in rgba)
    if not all(math.isfinite(value) for value in converted):
        raise ValueError("input pixels must be finite")
    return transform_prepared(converted, prepared, identity, hdr, True)


def transform_pixels(raw, params, hdr):
    if len(raw) % 16:
        raise ValueError("pixel payload length is invalid")
    prepared, identity = prepare(params)
    # Validate payload contents before returning the original bytes for identity.
    for (value,) in struct.iter_unpack("<f", raw):
        if not math.isfinite(value):
            raise ValueError("input pixels must be finite")
    if identity:
        return raw
    output = bytearray(len(raw))
    for offset in range(0, len(raw), 16):
        rgba = struct.unpack_from("<4f", raw, offset)
        struct.pack_into("<4f", output, offset, *transform_prepared(rgba, prepared, False, hdr, True))
    return bytes(output)


def process(input_stream, output_stream):
    length = read_exact(input_stream, 4)
    if length is None:
        return False
    header_size = struct.unpack("<I", length)[0]
    if not 1 <= header_size <= 1024 * 1024:
        raise ValueError("invalid request header")
    header = read_exact(input_stream, header_size)
    if header is None:
        raise EOFError("missing request header")
    request = json.loads(header)
    if not isinstance(request, dict) or request.get("protocol") != PROTOCOL:
        raise ValueError("unsupported worker protocol")
    width, height = request.get("width"), request.get("height")
    if type(width) is not int or type(height) is not int:
        raise ValueError("image dimensions must be integers")
    count = width * height
    if width <= 0 or height <= 0 or count > 4 * 1024 * 1024:
        raise ValueError("image dimensions exceed the supported range")
    raw = read_exact(input_stream, count * 16)
    if raw is None:
        raise EOFError("missing image pixels")
    if len(raw) != count * 16:
        raise EOFError("truncated image pixels")
    hdr = request.get("hdr", False)
    if type(hdr) is not bool:
        raise ValueError("hdr must be a boolean")
    output = transform_pixels(raw, request.get("params"), hdr)
    payload = json.dumps({"protocol": PROTOCOL, "ok": True}, separators=(",", ":")).encode("utf-8")
    output_stream.write(struct.pack("<I", len(payload)))
    output_stream.write(payload)
    output_stream.write(output)
    output_stream.flush()
    return True


def main():
    if len(sys.argv) != 2 or sys.argv[1] != "levels":
        raise SystemExit("unsupported Levels worker mode")
    try:
        while process(sys.stdin.buffer, sys.stdout.buffer):
            pass
        return 0
    except Exception as error:
        send({"protocol": PROTOCOL, "ok": False, "error": {"code": "LEVELS_FAILED", "message": str(error)}})
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
