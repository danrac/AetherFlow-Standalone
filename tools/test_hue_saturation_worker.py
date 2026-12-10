#!/usr/bin/env python3
"""Independent value/protocol checks for the Hue/Saturation worker."""

import importlib.util
import io
import json
import math
import pathlib
import struct
import unittest


ROOT = pathlib.Path(__file__).resolve().parents[1]
WORKER_PATH = ROOT / "examples/plugins/external-hue-saturation/hue_saturation_worker.py"
SPEC = importlib.util.spec_from_file_location("hue_saturation_worker", WORKER_PATH)
WORKER = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(WORKER)


def pixel_bytes(*rgba):
    return struct.pack("<4f", *rgba)


def unpack_pixel(data):
    return struct.unpack("<4f", data)


def request_bytes(params, rgba, hdr=False):
    header = json.dumps(
        {"protocol": WORKER.PROTOCOL, "width": 1, "height": 1,
         "params": params, "hdr": hdr}, separators=(",", ":")
    ).encode()
    return struct.pack("<I", len(header)) + header + pixel_bytes(*rgba)


def response_bytes(data):
    length = struct.unpack("<I", data[:4])[0]
    header = json.loads(data[4:4 + length])
    return header, data[4 + length:]


class HueSaturationWorkerTests(unittest.TestCase):
    def test_manifest_controls_match_worker_defaults_and_ranges(self):
        manifest = json.loads(
            (ROOT / "examples/plugins/external-hue-saturation/aetherflow-effect.json").read_text()
        )
        params = {item["id"]: item for item in manifest["parameters"]}
        self.assertEqual(set(params), set(WORKER.DEFAULTS))
        self.assertEqual(manifest["id"], "studio.aetherflow.hue-saturation")
        for name, default in WORKER.DEFAULTS.items():
            with self.subTest(parameter=name):
                self.assertEqual(params[name]["default"], default)
                self.assertEqual(
                    (params[name]["minimum"], params[name]["maximum"]),
                    WORKER.RANGES[name],
                )

    def test_default_is_bit_exact_and_zero_alpha_is_safe(self):
        raw = pixel_bytes(-0.0, 0.25, 0.5, 1.0) + pixel_bytes(3.0, -2.0, 1.0, 0.0)
        self.assertEqual(WORKER.transform_pixels(raw, {}, False), raw)
        changed = WORKER.transform_pixels(raw[16:], {"amount": 20.0}, True)
        self.assertEqual(unpack_pixel(changed), (0.0, 0.0, 0.0, 0.0))
        with self.assertRaises(ValueError):
            WORKER.transform_pixels(raw[:15], {}, False)
        for invalid in (float("nan"), float("inf"), -float("inf")):
            with self.subTest(invalid=invalid), self.assertRaises(ValueError):
                WORKER.transform_pixels(pixel_bytes(invalid, 0.0, 0.0, 1.0), {}, False)

    def test_master_hue_saturation_lightness_known_linear_hsl_values(self):
        red = pixel_bytes(1.0, 0.0, 0.0, 1.0)
        green = unpack_pixel(WORKER.transform_pixels(red, {"amount": 120.0}, False))
        self.assertEqual(green, (0.0, 1.0, 0.0, 1.0))
        gray = unpack_pixel(
            WORKER.transform_pixels(pixel_bytes(1.0, 0.0, 0.0, 1.0), {"saturation": -100.0}, False)
        )
        self.assertEqual(gray, (0.5, 0.5, 0.5, 1.0))
        white = unpack_pixel(
            WORKER.transform_pixels(pixel_bytes(1.0, 0.0, 0.0, 1.0), {"lightness": 100.0}, False)
        )
        self.assertEqual(white, (1.0, 1.0, 1.0, 1.0))

    def test_color_ranges_wrap_feather_and_overlap(self):
        self.assertEqual(WORKER._range_weight(359.9, 0.0, 30.0, 30.0, 30.0), 1.0)
        self.assertAlmostEqual(WORKER._range_weight(330.0, 0.0, 30.0, 30.0, 30.0), 0.5)
        self.assertAlmostEqual(WORKER._range_weight(15.0, 0.0, 30.0, 30.0, 30.0), 1.0)
        params = {"redHue": 60.0, "yellowHue": 60.0,
                  "redWidth": 360.0, "yellowWidth": 360.0}
        yellow = unpack_pixel(
            WORKER.transform_pixels(pixel_bytes(1.0, 1.0, 0.0, 1.0), params, False)
        )
        # Both enabled ranges contribute; hue wraps after their combined shift.
        self.assertEqual(yellow, (0.0, 1.0, 1.0, 1.0))

    def test_each_default_color_center_selects_its_color(self):
        cases = [
            ((1.0, 0.0, 0.0), "red", (1.0, 1.0, 0.0)),
            ((1.0, 1.0, 0.0), "yellow", (0.0, 1.0, 0.0)),
            ((0.0, 1.0, 0.0), "green", (0.0, 1.0, 1.0)),
            ((0.0, 1.0, 1.0), "cyan", (0.0, 0.0, 1.0)),
            ((0.0, 0.0, 1.0), "blue", (1.0, 0.0, 1.0)),
            ((1.0, 0.0, 1.0), "magenta", (1.0, 0.0, 0.0)),
        ]
        for rgb, name, expected in cases:
            with self.subTest(group=name):
                actual = unpack_pixel(
                    WORKER.transform_pixels(
                        pixel_bytes(*rgb, 1.0), {name + "Hue": 60.0}, False
                    )
                )
                self.assertEqual(actual, (*expected, 1.0))

    def test_colorize_tints_gray_and_keeps_alpha(self):
        actual = unpack_pixel(
            WORKER.transform_pixels(
                pixel_bytes(0.2, 0.2, 0.2, 0.5),
                {"colorize": 1, "colorizeHue": 240, "colorizeSaturation": 100},
                False,
            )
        )
        self.assertAlmostEqual(actual[2], 0.4, places=6)
        self.assertEqual((actual[0], actual[1], actual[3]), (0.0, 0.0, 0.5))

    def test_master_controls_preserve_achromatic_pixels_without_colorize(self):
        source = pixel_bytes(0.2, 0.2, 0.2, 1.0)
        for hue in (-180.0, 75.0, 180.0):
            actual = unpack_pixel(
                WORKER.transform_pixels(
                    source, {"amount": hue, "saturation": 100.0, "lightness": -20.0}, False
                )
            )
            self.assertAlmostEqual(actual[0], 0.16, places=6)
            self.assertEqual(actual[0], actual[1])
            self.assertEqual(actual[1], actual[2])
            self.assertEqual(actual[3], 1.0)

    def test_unpremultiplies_before_adjustment_and_repremultiplies(self):
        actual = unpack_pixel(
            WORKER.transform_pixels(pixel_bytes(0.25, 0.0, 0.0, 0.5), {"amount": 120.0}, False)
        )
        self.assertEqual(actual, (0.0, 0.25, 0.0, 0.5))

    def test_signed_hdr_affine_normalization_and_finite_output(self):
        actual = unpack_pixel(
            WORKER.transform_pixels(pixel_bytes(-0.5, 0.0, 0.5, 0.5), {"amount": 60.0}, True)
        )
        expected = (0.0, -0.5, 0.5, 0.5)
        for value, reference in zip(actual, expected):
            self.assertAlmostEqual(value, reference, places=6)
            self.assertTrue(math.isfinite(value))

    def test_invalid_params_and_nonfinite_pixels_refuse(self):
        for params in ({"amount": 181.0}, {"redWidth": -1.0}, {"colorize": 0.5},
                       {"colorize": True}, {"noSuchControl": 1.0}):
            with self.subTest(params=params), self.assertRaises(ValueError):
                WORKER.transform_pixels(pixel_bytes(1, 0, 0, 1), params, False)
        with self.assertRaises(ValueError):
            WORKER.transform_pixels(pixel_bytes(float("nan"), 0, 0, 1), {"amount": 1}, False)

    def test_persistent_protocol_handles_multiple_frames_and_errors(self):
        first = request_bytes({}, (0.25, 0.5, 0.75, 1.0))
        second = request_bytes({"amount": 120.0}, (1.0, 0.0, 0.0, 1.0))
        # Run both requests through the same stream, as the persistent parent does.
        stream = io.BytesIO(first + second)
        combined = io.BytesIO()
        self.assertTrue(WORKER.process(stream, combined))
        self.assertTrue(WORKER.process(stream, combined))
        raw = combined.getvalue()
        first_header_size = struct.unpack("<I", raw[:4])[0]
        one_header = json.loads(raw[4:4 + first_header_size])
        one_pixels = raw[4 + first_header_size:4 + first_header_size + 16]
        second_offset = 4 + first_header_size + 16
        two_header, two_pixels = response_bytes(raw[second_offset:])
        self.assertTrue(one_header["ok"])
        self.assertTrue(two_header["ok"])
        self.assertEqual(unpack_pixel(one_pixels), (0.25, 0.5, 0.75, 1.0))
        self.assertEqual(unpack_pixel(two_pixels), (0.0, 1.0, 0.0, 1.0))

    def test_truncated_request_is_rejected(self):
        output = io.BytesIO()
        with self.assertRaises(EOFError):
            WORKER.process(io.BytesIO(b"\x10\x00"), output)
        header = json.dumps(
            {"protocol": WORKER.PROTOCOL, "width": 1, "height": 1, "params": {}, "hdr": False},
            separators=(",", ":"),
        ).encode()
        packet = struct.pack("<I", len(header)) + header + b"\x00" * 8
        with self.assertRaises(EOFError):
            WORKER.process(io.BytesIO(packet), output)


if __name__ == "__main__":
    unittest.main()
