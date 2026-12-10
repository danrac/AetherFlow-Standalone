#!/usr/bin/env python3
"""Bit-exact oracle and persistent-protocol checks for the Hue worker path."""
import importlib.util
import json
import math
import random
import struct
import subprocess
import sys
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
WORKER_PATH = ROOT / "examples/plugins/external-hue/color_worker.py"
SPEC = importlib.util.spec_from_file_location("aetherflow_hue_worker", WORKER_PATH)
WORKER = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(WORKER)


def bound(value, alpha, hdr):
    return value if hdr else max(0.0, min(alpha, value))


def original_transform(mode, rgba, amount, hdr, params):
    """Frozen pre-hoist reference; deliberately retains per-pixel Hue setup."""
    r, g, b, alpha = rgba
    if mode == "color_gain":
        return tuple(bound(channel * amount, alpha, hdr) for channel in (r, g, b)) + (alpha,)
    if mode == "invert":
        return tuple(
            max(0.0, min(alpha, channel * (1.0 - amount) + (alpha - channel) * amount))
            for channel in (r, g, b)
        ) + (alpha,)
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
        values = [float(params[key]) for key in ("black", "shadow", "mid", "light", "white")]
        result = []
        for channel in (r, g, b):
            x = max(0.0, min(1.0, channel / max(alpha, 1.1920928955078125e-7))) * 4.0
            segment = min(int(math.floor(x)), 3)
            curve = values[segment] + (values[segment + 1] - values[segment]) * (x - segment)
            mapped = curve * alpha
            result.append(bound(channel * (1.0 - amount) + mapped * amount, alpha, hdr))
        return tuple(result) + (alpha,)
    raise AssertionError(f"unexpected mode {mode}")


def f32(value):
    return struct.unpack("<f", struct.pack("<f", value))[0]


def image_bytes(pixels):
    return b"".join(struct.pack("<4f", *pixel) for pixel in pixels)


def frame(protocol, header, pixels=b""):
    encoded = json.dumps({"protocol": protocol, **header}, separators=(",", ":")).encode()
    return struct.pack("<I", len(encoded)) + encoded + pixels


def read_response(data, offset, expected_pixels):
    if len(data) - offset < 4:
        raise AssertionError("truncated response length")
    header_size = struct.unpack_from("<I", data, offset)[0]
    offset += 4
    header = json.loads(data[offset : offset + header_size])
    offset += header_size
    if not header["ok"]:
        return header, None, offset
    payload_size = expected_pixels * 16
    payload = data[offset : offset + payload_size]
    if len(payload) != payload_size:
        raise AssertionError("truncated response image")
    pixels = [struct.unpack_from("<4f", payload, i * 16) for i in range(expected_pixels)]
    return header, pixels, offset + payload_size


def assert_f32_equal(actual, expected):
    assert struct.pack("<4f", *actual) == struct.pack("<4f", *expected), (actual, expected)


def test_randomized_hue_matches_frozen_f32_oracle():
    rng = random.Random(0xA37E_F10)
    pixels = [
        (-0.0, 0.0, -1.0, 0.0),
        (0.0, -0.0, 0.0, -0.0),
        (1.0, 0.0, 0.25, 1.0),
        (-8.0, 4.0, 2.0, 0.0),
        (0.25, 0.5, 0.75, 0.125),
    ]
    pixels.extend(
        tuple(f32(rng.uniform(-16.0, 16.0)) for _ in range(4))
        for _ in range(256)
    )
    for amount in (-1_000_000.0, -720.0, -180.0, -45.0, -0.0, 0.0, 45.0, 180.0, 720.0, 1_000_000.0):
        prepared = WORKER.hue_parameters(amount)
        for hdr in (False, True):
            for rgba in pixels:
                expected = original_transform("hue", rgba, amount, hdr, {})
                actual = WORKER.transform("hue", rgba, amount, hdr, {}, prepared)
                assert_f32_equal(actual, expected)


def test_all_color_modes_keep_original_pixel_results():
    rng = random.Random(0xC010_000)
    pixels = [
        (0.0, 0.0, 0.0, 0.0),
        (-0.0, 0.5, -0.25, 0.75),
        (0.5, 0.25, 0.1, 1.0),
    ] + [tuple(f32(rng.uniform(-2.0, 2.0)) for _ in range(4)) for _ in range(32)]
    parameters = {
        "color_gain": (0.7, {}),
        "invert": (0.35, {}),
        "exposure": (0.75, {}),
        "grayscale": (0.4, {}),
        "contrast": (1.35, {}),
        "saturation": (0.6, {}),
        "hue": (127.0, {}),
        "tint": (0.4, {"blackR": 0.1, "blackG": 0.2, "blackB": 0.3, "whiteR": 0.8, "whiteG": 0.9, "whiteB": 1.0}),
        "curves": (0.5, {"black": 0.0, "shadow": 0.2, "mid": 0.5, "light": 0.8, "white": 1.0}),
    }
    for mode, (amount, params) in parameters.items():
        prepared = WORKER.hue_parameters(amount) if mode == "hue" else None
        for hdr in (False, True):
            for rgba in pixels:
                assert_f32_equal(
                    WORKER.transform(mode, rgba, amount, hdr, params, prepared),
                    original_transform(mode, rgba, amount, hdr, params),
                )


def test_persistent_worker_multiframe_output_matches_original_hue():
    pixels_a = [(f32(0.1 * i), f32(0.03 * i), f32(0.07 * i), f32(0.2 + 0.05 * i)) for i in range(1, 5)]
    pixels_b = [(-0.0, 0.0, 0.2, 0.0), (1.0, -0.5, 0.25, 0.75), (0.0, 0.0, 0.0, 1.0), (0.4, 0.3, 0.2, 0.8)]
    requests = []
    for amount, hdr, pixels in ((-33.0, False, pixels_a), (140.0, True, pixels_b)):
        requests.append(
            frame(
                WORKER.PROTOCOL,
                {
                    "width": 2,
                    "height": 2,
                    "timeNum": 12,
                    "timeDen": 24,
                    "params": {"amount": amount},
                    "hdr": hdr,
                },
                image_bytes(pixels),
            )
        )
    completed = subprocess.run(
        [sys.executable, str(WORKER_PATH), "hue"],
        input=b"".join(requests),
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        check=False,
    )
    assert completed.returncode == 0, completed.stderr.decode("utf-8", "replace")
    offset = 0
    for amount, hdr, source in ((-33.0, False, pixels_a), (140.0, True, pixels_b)):
        header, actual, offset = read_response(completed.stdout, offset, len(source))
        assert header == {"protocol": WORKER.PROTOCOL, "ok": True}
        expected = [original_transform("hue", pixel, amount, hdr, {}) for pixel in source]
        for actual_pixel, expected_pixel in zip(actual, expected):
            assert_f32_equal(actual_pixel, expected_pixel)
    assert offset == len(completed.stdout)


def test_persistent_worker_rejects_malformed_and_truncated_requests():
    malformed = struct.pack("<I", 1) + b"{"
    completed = subprocess.run(
        [sys.executable, str(WORKER_PATH), "hue"],
        input=malformed,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        check=False,
    )
    assert completed.returncode == 1
    header, pixels, offset = read_response(completed.stdout, 0, 0)
    assert header["protocol"] == WORKER.PROTOCOL and header["ok"] is False
    assert pixels is None and offset == len(completed.stdout)

    truncated = frame(
        WORKER.PROTOCOL,
        {"width": 2, "height": 1, "timeNum": 0, "timeDen": 1, "params": {"amount": 90.0}},
        b"\0" * 31,
    )
    completed = subprocess.run(
        [sys.executable, str(WORKER_PATH), "hue"],
        input=truncated,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        check=False,
    )
    assert completed.returncode == 1
    header, pixels, offset = read_response(completed.stdout, 0, 0)
    assert header["protocol"] == WORKER.PROTOCOL and header["ok"] is False
    assert pixels is None and offset == len(completed.stdout)


def main():
    for test in (
        test_randomized_hue_matches_frozen_f32_oracle,
        test_all_color_modes_keep_original_pixel_results,
        test_persistent_worker_multiframe_output_matches_original_hue,
        test_persistent_worker_rejects_malformed_and_truncated_requests,
    ):
        test()
        print(f"PASS {test.__name__}")


if __name__ == "__main__":
    main()
