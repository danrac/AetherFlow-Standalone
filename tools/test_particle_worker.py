#!/usr/bin/env python3
"""Focused protocol-worker regression tests for particle compositing/budgets."""
import importlib.util
import hashlib
import json
import subprocess
import struct
import sys
import unittest
from pathlib import Path


WORKER_PATH = (
    Path(__file__).resolve().parents[1]
    / "examples/plugins/external-builtin-particles/generator_worker.py"
)
SPEC = importlib.util.spec_from_file_location("particle_worker", WORKER_PATH)
worker = importlib.util.module_from_spec(SPEC)
assert SPEC.loader is not None
SPEC.loader.exec_module(worker)


def params(**overrides):
    result = {
        "particle_system_version": 1.0,
        "seed": 1.0,
        "emitter_shape": 0.0,
        "emitter_x": 0.0,
        "emitter_y": 0.0,
        "emitter_width": 0.0,
        "emitter_height": 0.0,
        "emission_mode": 0.0,
        "rate": 1.0,
        "start_time": 0.0,
        "end_time": 3.0,
        "burst_count": 0.0,
        "burst_time": 0.0,
        "lifetime": 5.0,
        "velocity_x": 0.5,
        "velocity_y": 0.0,
        "sprite_size": 1.5,
    }
    result.update(overrides)
    return result


class ParticleWorkerTests(unittest.TestCase):
    def test_host_parity_golden_for_v1_system_fixture(self):
        values = params(
            emitter_shape=1.0,
            emitter_width=20.0,
            emitter_height=10.0,
            rate=4.0,
            start_time=0.0,
            end_time=3.0,
            lifetime=2.0,
            velocity_x=3.0,
            velocity_y=5.0,
            sprite_size=2.5,
            seed=37.0,
        )
        output = worker.system_particles({"timeNum": 5, "timeDen": 2}, values, 48, 32)
        # Shared pixel fixture is also asserted by the Rust host renderer test.
        self.assertEqual(
            hashlib.sha256(output).hexdigest(),
            "8e58667e45d75c0975b38019b22192cdaa2b815dcaac190b42d22f1878bff170",
        )

    def test_overlapping_dots_keep_opaque_destination_alpha(self):
        request = {"timeNum": 2, "timeDen": 1}
        output = worker.system_particles(request, params(), 7, 5)
        pixel = struct.unpack_from("<4f", output, (2 * 7 + 5) * 16)
        self.assertEqual(pixel, (1.0, 1.0, 1.0, 1.0))

    def test_long_history_counts_only_live_ordinals(self):
        request = {"timeNum": 200, "timeDen": 1}
        values = params(
            rate=1000.0,
            start_time=0.0,
            end_time=201.0,
            lifetime=0.001,
            velocity_x=0.0,
        )
        output = worker.system_particles(request, values, 8, 8)
        self.assertEqual(len(output), 8 * 8 * 16)
        self.assertTrue(any(value != 0 for value in output))

    def test_raster_budget_rejects_expensive_and_allows_offscreen_dots(self):
        request = {"timeNum": 0, "timeDen": 1}
        values = params(
            amount=1.0,
            emission_mode=1.0,
            burst_count=100_000.0,
            burst_time=0.0,
            velocity_x=0.0,
            sprite_size=100.0,
        )
        with self.assertRaisesRegex(ValueError, "raster-work budget"):
            worker.system_particles(request, values, 512, 512)
        values["emitter_x"] = 10_000.0
        output = worker.system_particles(request, values, 8, 8)
        self.assertEqual(output, bytes(8 * 8 * 16))

    def test_brokered_frozen_positions_match_live_positions(self):
        request = {"timeNum": 1, "timeDen": 1}
        values = params(emission_mode=1.0, burst_count=3.0, burst_time=0.0)
        live = worker.system_particles(request, values, 16, 16)
        frozen_positions = worker.system_particles(
            request, values, 16, 16, baked_positions=[(8.0, 8.0)] * 3
        )
        self.assertNotEqual(live, frozen_positions)
        center = struct.unpack_from("<4f", frozen_positions, (8 * 16 + 8) * 16)
        self.assertEqual(center, (1.0, 1.0, 1.0, 1.0))

    def test_persistent_worker_reads_bounded_brokered_position_tail(self):
        values = params(amount=1.0, emission_mode=1.0, burst_count=0.0, sprite_size=1.5)
        header = {
            "protocol": worker.PROTOCOL,
            "width": 8,
            "height": 8,
            "timeNum": 1,
            "timeDen": 1,
            "hdr": False,
            "params": values,
            "bakedParticleCount": 1,
        }
        encoded = json.dumps(header, separators=(",", ":")).encode()
        pixels = bytes(8 * 8 * 16)
        positions = struct.pack("<dd", 4.0, 4.0)
        packet = struct.pack("<I", len(encoded)) + encoded + pixels + positions
        result = subprocess.run(
            [sys.executable, str(WORKER_PATH), "particles"],
            input=packet,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            check=True,
            timeout=5,
        )
        response_size = struct.unpack_from("<I", result.stdout)[0]
        response = json.loads(result.stdout[4 : 4 + response_size])
        self.assertTrue(response["ok"])
        output = result.stdout[4 + response_size :]
        self.assertEqual(len(output), 8 * 8 * 16)
        center = struct.unpack_from("<4f", output, (4 * 8 + 4) * 16)
        self.assertEqual(center, (1.0, 1.0, 1.0, 1.0))

    def test_persistent_worker_uses_host_precomp_frame_indices(self):
        values = params(
            emission_mode=1.0,
            burst_count=0.0,
            sprite_size=0.5,
            velocity_x=0.0,
            velocity_y=0.0,
        )
        header = {
            "protocol": worker.PROTOCOL,
            "width": 4,
            "height": 1,
            "timeNum": 0,
            "timeDen": 1,
            "hdr": False,
            "params": {**values, "amount": 1.0},
            "bakedParticleCount": 2,
            "particleSpriteAtlas": {
                "width": 1,
                "height": 1,
                "frameCount": 2,
                "totalPixelCount": 2,
                "particleIndexCount": 2,
            },
        }
        encoded = json.dumps(header, separators=(",", ":")).encode()
        pixels = bytes(4 * 16)
        positions = struct.pack("<dddd", 1.5, 0.5, 2.5, 0.5)
        frames = struct.pack("<8f", 1.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0)
        indices = struct.pack("<II", 0, 1)
        packet = struct.pack("<I", len(encoded)) + encoded + pixels + positions + frames + indices
        result = subprocess.run(
            [sys.executable, str(WORKER_PATH), "particles"],
            input=packet,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            check=True,
            timeout=5,
        )
        response_size = struct.unpack_from("<I", result.stdout)[0]
        response = json.loads(result.stdout[4 : 4 + response_size])
        self.assertTrue(response["ok"])
        output = result.stdout[4 + response_size :]
        red = struct.unpack_from("<4f", output, 1 * 16)
        green = struct.unpack_from("<4f", output, 2 * 16)
        self.assertEqual(red, (1.0, 0.0, 0.0, 1.0))
        self.assertEqual(green, (0.0, 1.0, 0.0, 1.0))

    def test_v2_requires_host_brokered_birth_snapshot_positions(self):
        values = params(amount=1.0, particle_system_version=2.0, sprite_size=1.5)
        header = {
            "protocol": worker.PROTOCOL,
            "width": 8,
            "height": 8,
            "timeNum": 1,
            "timeDen": 1,
            "hdr": False,
            "params": values,
            "bakedParticleCount": 1,
        }
        encoded = json.dumps(header, separators=(",", ":")).encode()
        packet = (
            struct.pack("<I", len(encoded))
            + encoded
            + bytes(8 * 8 * 16)
            + struct.pack("<dd", 4.0, 4.0)
        )
        result = subprocess.run(
            [sys.executable, str(WORKER_PATH), "particles"],
            input=packet,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            timeout=5,
        )
        self.assertEqual(result.returncode, 0)
        response_size = struct.unpack_from("<I", result.stdout)[0]
        response = json.loads(result.stdout[4 : 4 + response_size])
        self.assertTrue(response["ok"])
        output = result.stdout[4 + response_size :]
        self.assertEqual(
            struct.unpack_from("<4f", output, (4 * 8 + 4) * 16),
            (1.0, 1.0, 1.0, 1.0),
        )

    def test_persistent_worker_draws_host_brokered_linear_sprite_pixels(self):
        values = params(
            amount=1.0,
            emission_mode=1.0,
            burst_count=1.0,
            burst_time=0.0,
            sprite_size=2.0,
            velocity_x=0.0,
        )
        header = {
            "protocol": worker.PROTOCOL,
            "width": 8,
            "height": 8,
            "timeNum": 1,
            "timeDen": 1,
            "hdr": False,
            "params": values,
            "particleSprite": {"width": 2, "height": 1, "pixelCount": 2},
        }
        encoded = json.dumps(header, separators=(",", ":")).encode()
        pixels = bytes(8 * 8 * 16)
        sprite = struct.pack("<8f", 0.5, 0.0, 0.0, 0.5, 0.0, 0.25, 0.5, 0.5)
        packet = struct.pack("<I", len(encoded)) + encoded + pixels + sprite
        result = subprocess.run(
            [sys.executable, str(WORKER_PATH), "particles"],
            input=packet,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            check=True,
            timeout=5,
        )
        response_size = struct.unpack_from("<I", result.stdout)[0]
        response = json.loads(result.stdout[4 : 4 + response_size])
        self.assertTrue(response["ok"])
        output = result.stdout[4 + response_size :]
        self.assertEqual(
            struct.unpack_from("<4f", output, (3 * 8 + 2) * 16),
            (0.5, 0.0, 0.0, 0.5),
        )
        self.assertEqual(
            struct.unpack_from("<4f", output, (3 * 8 + 5) * 16),
            (0.0, 0.25, 0.5, 0.5),
        )
        self.assertEqual(struct.unpack_from("<4f", output, (3 * 8 + 1) * 16), (0.0,) * 4)
        self.assertEqual(struct.unpack_from("<4f", output, (3 * 8 + 6) * 16), (0.0,) * 4)

    def test_brokered_positions_skip_birth_enumeration(self):
        values = params(rate=float("nan"))
        output = worker.system_particles(
            {"timeNum": 1, "timeDen": 1},
            values,
            8,
            8,
            baked_positions=[(4.0, 4.0)],
        )
        center = struct.unpack_from("<4f", output, (4 * 8 + 4) * 16)
        self.assertEqual(center, (1.0, 1.0, 1.0, 1.0))

    def test_worker_rejects_oversized_sprite_before_reading_tail(self):
        header = {
            "protocol": worker.PROTOCOL,
            "width": 1,
            "height": 1,
            "timeNum": 0,
            "timeDen": 1,
            "hdr": False,
            "params": params(),
            "particleSprite": {"width": 4096, "height": 4096, "pixelCount": 4096 * 4096},
        }
        encoded = json.dumps(header, separators=(",", ":")).encode()
        result = subprocess.run(
            [sys.executable, str(WORKER_PATH), "particles"],
            input=struct.pack("<I", len(encoded)) + encoded + bytes(16),
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            timeout=5,
        )
        response_size = struct.unpack_from("<I", result.stdout)[0]
        response = json.loads(result.stdout[4 : 4 + response_size])
        self.assertFalse(response["ok"])


if __name__ == "__main__":
    unittest.main()
