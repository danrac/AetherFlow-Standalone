import importlib.util
import io
import json
import math
from pathlib import Path
import struct
import subprocess
import sys
import time
import unittest

WORKER_PATH = Path(__file__).with_name("color_worker.py")
SPEC = importlib.util.spec_from_file_location("levels_worker", WORKER_PATH)
worker = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(worker)


def close(actual, expected, tolerance=2e-6):
    return abs(actual - expected) <= tolerance


def packet(params, pixel, hdr=False):
    return packet_request({
        "protocol": worker.PROTOCOL,
        "width": 1,
        "height": 1,
        "timeNum": 0,
        "timeDen": 1,
        "hdr": hdr,
        "params": params,
    }, struct.pack("<4f", *pixel))


def packet_request(request, pixels=b"\0" * 16):
    body = json.dumps(request, separators=(",", ":")).encode()
    return struct.pack("<I", len(body)) + body + pixels


def response(stream, offset):
    size = struct.unpack_from("<I", stream, offset)[0]
    header = json.loads(stream[offset + 4:offset + 4 + size])
    pixels = struct.unpack_from("<4f", stream, offset + 4 + size)
    return header, pixels, offset + 4 + size + 16


class LevelsWorkerTests(unittest.TestCase):
    def test_identity_is_bit_exact(self):
        source = struct.pack("<4f", -0.0, 0.25, -0.4, 0.0)
        pixel = struct.unpack("<4f", source)
        self.assertEqual(worker.transform(pixel, {}, False), pixel)
        self.assertEqual(worker.transform_pixels(source, {}, True), source)

    def test_identity_bytes_preserve_hdr_signed_zero_and_transparent_storage(self):
        source = struct.pack("<8f", -0.0, 4.0, -3.5, 0.0, 0.125, -0.25, 1.5, 0.75)
        self.assertEqual(worker.transform_pixels(source, {}, False), source)

    def test_master_black_white_and_gamma(self):
        endpoints = worker.transform(
            (0.25, 0.5, 0.75, 1.0),
            {"rgbInputBlack": 0.25, "rgbInputWhite": 0.75},
            False,
        )
        self.assertTrue(all(close(a, b) for a, b in zip(endpoints, (0.0, 0.5, 1.0, 1.0))), endpoints)
        gamma = worker.transform(
            (0.25, 0.25, 0.25, 1.0), {"rgbGamma": 2.0}, False
        )
        self.assertTrue(all(close(value, 0.5) for value in gamma[:3]), gamma)

    def test_reversed_input_range_inverts_channel(self):
        low = worker.transform((0.8, 0.0, 0.0, 1.0), {"redInputBlack": 0.8, "redInputWhite": 0.2}, False)
        high = worker.transform((0.2, 0.0, 0.0, 1.0), {"redInputBlack": 0.8, "redInputWhite": 0.2}, False)
        self.assertTrue(close(low[0], 0.0), low)
        self.assertTrue(close(high[0], 1.0), high)

    def test_clipping_sdr_hdr_and_alpha_zero(self):
        sdr = worker.transform((0.0, 0.0, 0.0, 1.0), {"rgbOutputBlack": -0.5}, False)
        unclipped = {
            "rgbOutputBlack": -0.5,
            "redClipBlack": 0,
            "greenClipBlack": 0,
            "blueClipBlack": 0,
        }
        hdr = worker.transform((0.0, 0.0, 0.0, 1.0), unclipped, True)
        self.assertEqual(sdr[0], 0.0)
        self.assertTrue(close(hdr[0], -0.5), hdr)
        raised_alpha = worker.transform((0.0, 0.0, 0.0, 0.0), {"alphaOutputBlack": 0.25}, True)
        self.assertEqual(raised_alpha, (0.0, 0.0, 0.0, 0.25))
        malformed_transparent = worker.transform((0.2, 0.1, 0.05, 0.0), {}, False)
        self.assertEqual(malformed_transparent, (0.2, 0.1, 0.05, 0.0))
        changed_transparent = worker.transform(
            (0.2, 0.1, 0.05, 0.0), {"alphaOutputBlack": 0.25}, True
        )
        self.assertEqual(changed_transparent, (0.0, 0.0, 0.0, 0.25))

    def test_equal_input_points_are_a_step(self):
        before = worker.transform((0.49, 0.49, 0.49, 1.0), {"rgbInputBlack": 0.5, "rgbInputWhite": 0.5}, True)
        at = worker.transform((0.5, 0.5, 0.5, 1.0), {"rgbInputBlack": 0.5, "rgbInputWhite": 0.5}, True)
        self.assertTrue(close(before[0], 0.0), before)
        self.assertTrue(close(at[0], 1.0), at)

    def test_reversed_outputs_and_per_channel_order(self):
        result = worker.transform(
            (0.25, 0.5, 0.75, 1.0),
            {"rgbOutputBlack": 1.0, "rgbOutputWhite": 0.0, "blueOutputWhite": 0.25},
            True,
        )
        self.assertTrue(close(result[0], 0.75), result)
        self.assertTrue(close(result[1], 0.5), result)
        self.assertTrue(close(result[2], 0.0625), result)

    def test_overflow_saturates_to_largest_finite_f32(self):
        largest = float.fromhex("0x1.fffffep+127")
        result = worker.transform(
            (largest, 0.0, 0.0, 1.0),
            {"rgbClipWhite": 0, "redClipWhite": 0, "redGamma": 0.01},
            True,
        )
        self.assertEqual(result[0], largest)
        self.assertTrue(all(math.isfinite(value) for value in result))
        constant = worker.transform(
            (largest, 0.0, 0.0, 1.0),
            {
                "rgbClipWhite": 0,
                "redClipWhite": 0,
                "redGamma": 0.01,
                "redOutputBlack": 0.25,
                "redOutputWhite": 0.25,
            },
            True,
        )
        self.assertEqual(constant[0], 0.25)

    def test_two_requests_share_one_persistent_worker(self):
        requests = packet({}, (0.1, 0.2, 0.3, 0.5)) + packet({"redGamma": 2.0}, (0.25, 0.0, 0.0, 1.0))
        result = subprocess.run(
            [sys.executable, str(WORKER_PATH), "levels"],
            input=requests,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            check=True,
        )
        first_header, first_pixel, offset = response(result.stdout, 0)
        second_header, second_pixel, end = response(result.stdout, offset)
        self.assertEqual(end, len(result.stdout))
        self.assertEqual(first_header["protocol"], worker.PROTOCOL)
        self.assertTrue(first_header["ok"])
        self.assertEqual(first_pixel, struct.unpack("<4f", struct.pack("<4f", 0.1, 0.2, 0.3, 0.5)))
        self.assertTrue(second_header["ok"])
        self.assertTrue(close(second_pixel[0], 0.5), second_pixel)

    def test_validation_rejects_unknown_nonfinite_out_of_range_and_fractional_flags(self):
        for params in (
            {"mystery": 0},
            {"rgbGamma": 0},
            {"alphaInputWhite": 2},
            {"rgbClipBlack": 0.4},
            {"blueClipWhite": True},
            {"redInputBlack": float("nan")},
            {"greenOutputWhite": float("inf")},
            None,
            [],
        ):
            with self.subTest(params=params), self.assertRaises(ValueError):
                worker.prepare(params)

    def test_nonfinite_input_is_rejected_before_identity_fast_path(self):
        for value in (float("nan"), float("inf"), float("-inf")):
            with self.subTest(value=value), self.assertRaisesRegex(ValueError, "finite"):
                worker.transform_pixels(struct.pack("<4f", value, 0, 0, 1), {}, False)

    def test_dimensions_require_integer_values_and_protocol_replies_with_error(self):
        base = {"protocol": worker.PROTOCOL, "width": 1, "height": 1, "params": {}}
        for malformed in (True, 1.0, "1"):
            request = dict(base, width=malformed)
            with self.subTest(width=malformed):
                with self.assertRaisesRegex(ValueError, "integers"):
                    worker.process(io.BytesIO(packet_request(request)), io.BytesIO())
        request = dict(base, params={"rgbClipBlack": 0.5})
        out = io.BytesIO()
        with self.assertRaisesRegex(ValueError, "exactly 0 or 1"):
            worker.process(io.BytesIO(packet_request(request)), out)

    def test_persistent_protocol_serializes_request_errors(self):
        request = {"protocol": worker.PROTOCOL, "width": 1, "height": 1, "params": {"redGamma": float("nan")}}
        bad_params = packet_request(request)
        valid = {"protocol": worker.PROTOCOL, "width": 1, "height": 1, "params": {}}
        bad_pixels = packet_request(valid, struct.pack("<4f", 0, float("inf"), 0, 1))
        valid_header = json.dumps(valid, separators=(",", ":")).encode()
        truncated_pixels = struct.pack("<I", len(valid_header)) + valid_header + b"\0" * 8
        cases = ((bad_params, "supported range"), (bad_pixels, "finite"), (truncated_pixels, "truncated"))
        for payload, message in cases:
            result = subprocess.run(
                [sys.executable, str(WORKER_PATH), "levels"],
                input=payload,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
            )
            self.assertEqual(result.returncode, 1)
            size = struct.unpack_from("<I", result.stdout)[0]
            response_header = json.loads(result.stdout[4:4 + size])
            self.assertFalse(response_header["ok"])
            self.assertEqual(response_header["error"]["code"], "LEVELS_FAILED")
            self.assertIn(message, response_header["error"]["message"])

    def test_truncated_packets_are_rejected(self):
        for payload in (b"\x04", struct.pack("<I", 12) + b"{}", packet({}, (0, 0, 0, 1))[:-1]):
            with self.subTest(length=len(payload)), self.assertRaises(EOFError):
                worker.process(io.BytesIO(payload), io.BytesIO())

    def test_frame_preparation_and_product_sized_timings(self):
        width, height = 640, 360
        raw = struct.pack("<4f", 0.2, 0.3, 0.4, 1.0) * (width * height)
        cases = {
            "identity": {},
            "master_gamma": {"rgbGamma": 1.8},
            "channel": {"redInputBlack": 0.05, "redOutputWhite": 0.8},
            "alpha": {"alphaGamma": 1.4},
        }
        timings = {}
        for name, params in cases.items():
            start = time.perf_counter()
            output = worker.transform_pixels(raw, params, True)
            timings[name] = time.perf_counter() - start
            self.assertEqual(len(output), len(raw))
        self.assertEqual(set(timings), set(cases))
        print("640x360 Levels benchmark (seconds): " + json.dumps(timings, sort_keys=True))


if __name__ == "__main__":
    unittest.main()
