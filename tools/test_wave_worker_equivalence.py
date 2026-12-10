#!/usr/bin/env python3
"""Bit-exact regression coverage for the persistent Wave distortion worker."""
import json
import math
import random
import struct
import subprocess
import sys
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
WORKER = ROOT / "examples/plugins/external-builtin-wave/distort_worker.py"
PROTOCOL = "aetherflow.effect-worker.persistent.v1"


def f32(value):
    return struct.unpack("<f", struct.pack("<f", value))[0]


def reference_sample(source, width, height, x, y):
    """Frozen pre-hoist sampler, including its zero-weight edge accumulations."""
    ix, iy = math.floor(x), math.floor(y)
    fx, fy = f32(x - ix), f32(y - iy)
    weights = [
        f32(f32(1.0 - fx) * f32(1.0 - fy)),
        f32(fx * f32(1.0 - fy)),
        f32(f32(1.0 - fx) * fy),
        f32(fx * fy),
    ]
    offsets = [(0, 0), (1, 0), (0, 1), (1, 1)]
    result = [0.0, 0.0, 0.0, 0.0]
    for (dx, dy), weight in zip(offsets, weights):
        sx, sy = ix + dx, iy + dy
        if 0 <= sx < width and 0 <= sy < height:
            pixel = source[sy * width + sx]
            for channel in range(4):
                result[channel] = f32(result[channel] + f32(pixel[channel] * weight))
    return result


def reference_wave(width, height, params, time_num, time_den, raw_pixels):
    """Frozen original per-pixel Wave algorithm used as an independent oracle."""
    packed = struct.unpack("<" + "f" * (width * height * 4), raw_pixels)
    source = [packed[index * 4 : index * 4 + 4] for index in range(width * height)]
    amount = float(params["amount"])
    scale = float(params["scale"])
    speed = float(params["speed"])
    time = int(time_num) / int(time_den)
    phase = time * speed
    output = bytearray(width * height * 16)
    for y in range(height):
        for x in range(width):
            nx, ny = x / scale, y / scale
            dx, dy = math.sin(ny * math.tau + phase), 0.0
            result = reference_sample(
                source,
                width,
                height,
                x + dx * amount,
                y + dy * amount,
            )
            struct.pack_into("<4f", output, (y * width + x) * 16, *result)
    return bytes(output)


def request(width, height, params, time_num, time_den, raw_pixels, protocol=PROTOCOL):
    header = json.dumps(
        {
            "protocol": protocol,
            "width": width,
            "height": height,
            "params": params,
            "timeNum": time_num,
            "timeDen": time_den,
        },
        separators=(",", ":"),
    ).encode("utf-8")
    return struct.pack("<I", len(header)) + header + raw_pixels


def responses(stdout, pixel_counts):
    offset = 0
    result = []
    for count in pixel_counts:
        header_size = struct.unpack_from("<I", stdout, offset)[0]
        offset += 4
        header = json.loads(stdout[offset : offset + header_size])
        offset += header_size
        pixels = stdout[offset : offset + count * 16]
        offset += count * 16
        result.append((header, pixels))
    return result, offset


def special_pixels(count):
    tiny = struct.unpack("<f", struct.pack("<I", 1))[0]
    values = [
        0.0,
        -0.0,
        tiny,
        -tiny,
        1.0,
        -1.0,
        65504.0,
        -65504.0,
        1.25,
        -0.5,
        0.0,
        1.0,
    ]
    packed = struct.pack("<" + "f" * (count * 4), *(values[i % len(values)] for i in range(count * 4)))
    return packed


class WaveWorkerEquivalenceTests(unittest.TestCase):
    def run_worker(self, payload):
        return subprocess.run(
            [sys.executable, str(WORKER), "wave"],
            input=payload,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            check=False,
            timeout=30,
        )

    def test_wave_matches_frozen_per_pixel_algorithm_bit_for_bit(self):
        rng = random.Random(0xA37E_F10)
        cases = [
            (1, 1, {"amount": 0.0, "scale": 70.0, "speed": 0.2, "seed": 1}, 0, 1, special_pixels(1)),
            (1, 7, {"amount": -0.0, "scale": 2.0, "speed": -10.0, "seed": 0}, 7, 24, special_pixels(7)),
            (8, 1, {"amount": 0.25, "scale": 3.2, "speed": 10.0, "seed": 65535}, -5, 12, special_pixels(8)),
            (2, 3, {"amount": -20.0, "scale": 1000.0, "speed": -0.2, "seed": 37}, 1001, 1000, special_pixels(6)),
        ]
        for index in range(48):
            width = rng.randint(1, 11)
            height = rng.randint(1, 9)
            params = {
                "amount": rng.choice([-200.0, -1.7, -0.25, 0.0, 0.7, 20.0, 200.0]),
                "scale": rng.choice([2.0, 2.0001, 3.2, 17.0, 70.0, 1000.0]),
                "speed": rng.choice([-10.0, -0.45, 0.0, 0.2, 10.0]),
                "seed": rng.randrange(0, 65536),
            }
            time_num, time_den = rng.choice([(0, 1), (7, 24), (-5, 12), (1001, 1000), (3, 2)])
            raw = struct.pack(
                "<" + "f" * (width * height * 4),
                *(f32(rng.uniform(-2.0, 2.0)) for _ in range(width * height * 4)),
            )
            cases.append((width, height, params, time_num, time_den, raw))

        payload = b"".join(
            request(width, height, params, time_num, time_den, raw)
            for width, height, params, time_num, time_den, raw in cases
        )
        completed = self.run_worker(payload)
        self.assertEqual(completed.returncode, 0, completed.stderr.decode("utf-8", "replace"))
        actual, offset = responses(completed.stdout, [width * height for width, height, *_ in cases])
        self.assertEqual(offset, len(completed.stdout))
        self.assertEqual(len(actual), len(cases))

        for index, ((width, height, params, time_num, time_den, raw), (header, pixels)) in enumerate(
            zip(cases, actual)
        ):
            self.assertEqual(header, {"protocol": PROTOCOL, "ok": True}, f"response {index}")
            expected = reference_wave(width, height, params, time_num, time_den, raw)
            self.assertEqual(pixels, expected, f"raw float32 mismatch in case {index}")

    def test_persistent_frames_and_malformed_protocol_response(self):
        params = {"amount": 1.7, "scale": 3.2, "speed": -0.45, "seed": 37}
        width, height = 5, 4
        raw_a = special_pixels(width * height)
        raw_b = struct.pack(
            "<" + "f" * (width * height * 4),
            *(f32((index % 19 - 9) * 0.375) for index in range(width * height * 4)),
        )
        payload = (
            request(width, height, params, 7, 24, raw_a)
            + request(width, height, params, 11, 24, raw_b)
            + request(width, height, params, 1, 1, b"", protocol="wrong.protocol")
        )
        completed = self.run_worker(payload)
        self.assertEqual(completed.returncode, 1)
        results, offset = responses(completed.stdout, [width * height, width * height])
        error_size = struct.unpack_from("<I", completed.stdout, offset)[0]
        offset += 4
        error = json.loads(completed.stdout[offset : offset + error_size])
        offset += error_size
        self.assertEqual(offset, len(completed.stdout))

        for (time_num, raw), (header, pixels) in zip([(7, raw_a), (11, raw_b)], results):
            self.assertEqual(header, {"protocol": PROTOCOL, "ok": True})
            expected = reference_wave(width, height, params, time_num, 24, raw)
            self.assertEqual(pixels, expected)
        self.assertEqual(error["protocol"], PROTOCOL)
        self.assertFalse(error["ok"])
        self.assertEqual(error["error"]["code"], "DISTORT_FAILED")
        self.assertIn("unsupported worker protocol", error["error"]["message"])


if __name__ == "__main__":
    unittest.main()
