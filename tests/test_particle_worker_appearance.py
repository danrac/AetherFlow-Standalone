import importlib.util
import io
import json
import pathlib
import struct
import unittest
from unittest import mock


WORKER_PATH = pathlib.Path(__file__).resolve().parents[1] / "examples/plugins/external-builtin-particles/generator_worker.py"
SPEC = importlib.util.spec_from_file_location("particle_generator_worker", WORKER_PATH)
WORKER = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(WORKER)


class ParticleWorkerAppearanceTests(unittest.TestCase):
    def test_heterogeneous_size_zero_size_and_last_identity_sample(self):
        width, height = 16, 16
        request = {"timeNum": 0, "timeDen": 1}
        params = {
            "seed": 9,
            "emitter_shape": 0,
            "emitter_x": 0,
            "emitter_y": 0,
            "emission_mode": 1,
            "lifetime": 2,
            "velocity_x": 0,
            "velocity_y": 0,
            "sprite_size": 1,
            "burst_count": 3,
            "burst_time": 0,
        }
        positions = [(3.5, 4.5), (8.5, 12.5), (13.5, 4.5)]
        appearance = [
            (2.0, 0.0, 1.0, 1.0, 1.0),
            (0.0, 0.0, 1.0, 1.0, 1.0),
            (1.0, 0.0, 1.0, 1.0, 1.0),
        ]
        output = WORKER.system_particles(
            request,
            params,
            width,
            height,
            positions,
            appearance=appearance,
        )
        pixels = struct.unpack("<" + "f" * width * height * 4, output)
        alpha = [pixels[index * 4 + 3] for index in range(width * height)]
        self.assertEqual(alpha[8 * width + 8], 0.0)
        self.assertEqual(alpha[12 * width + 8], 0.0)
        self.assertAlmostEqual(alpha[4 * width + 1], 0.5)
        self.assertAlmostEqual(alpha[4 * width + 12], 0.5)

    def test_wire_count_rejects_string_coercion(self):
        header = {
            "protocol": WORKER.PROTOCOL,
            "width": 1,
            "height": 1,
            "timeNum": 0,
            "timeDen": 1,
            "bakedParticleCount": 1,
            "particleAppearanceCount": "1",
        }
        encoded = json.dumps(header, separators=(",", ":")).encode()
        packet = struct.pack("<I", len(encoded)) + encoded + bytes(16 + 16)
        stdin = io.TextIOWrapper(io.BytesIO(packet))
        stdout = io.TextIOWrapper(io.BytesIO())
        with mock.patch.object(WORKER.sys, "stdin", stdin), mock.patch.object(WORKER.sys, "stdout", stdout):
            with self.assertRaisesRegex(ValueError, "must be an integer"):
                WORKER.process_one("particles")

    def test_over_life_six_float_applies_opacity_to_premultiplied_rgba(self):
        width, height = 8, 8
        request = {"timeNum": 0, "timeDen": 1}
        params = {
            "seed": 1,
            "emitter_shape": 0,
            "emitter_x": 0,
            "emitter_y": 0,
            "emission_mode": 1,
            "lifetime": 1,
            "velocity_x": 0,
            "velocity_y": 0,
            "sprite_size": 1,
            "burst_count": 1,
            "burst_time": 0,
        }
        output = WORKER.system_particles(
            request,
            params,
            width,
            height,
            [(3.5, 3.5)],
            appearance=[(1.0, 0.0, 2.0, 0.5, 1.0, 0.25)],
        )
        pixels = struct.unpack("<" + "f" * width * height * 4, output)
        pixel = pixels[(3 * width + 3) * 4:(3 * width + 3) * 4 + 4]
        self.assertEqual(pixel, (0.5, 0.125, 0.25, 0.25))


if __name__ == "__main__":
    unittest.main()
