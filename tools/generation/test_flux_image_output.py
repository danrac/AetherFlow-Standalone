"""MLX Metal byte-parity and scoped MFLUX conversion tests."""
from __future__ import annotations

from contextlib import contextmanager
import sys
from pathlib import Path
from types import SimpleNamespace
import unittest
from unittest import mock

import numpy as np
from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools/generation"))
import flux_image_output


try:
    import mlx.core as mx
    from mflux.utils.image_util import ImageUtil
    _METAL_AVAILABLE = mx.is_available(mx.gpu)
except Exception:
    mx = None
    ImageUtil = None
    _METAL_AVAILABLE = False


def numpy_oracle(decoded, image_util=ImageUtil):
    """Independent test-only replica of pinned MFLUX conversion semantics."""
    if len(decoded.shape) == 5:
        decoded = mx.squeeze(decoded, axis=2)
    decoded = image_util._denormalize(decoded)
    decoded = mx.transpose(decoded, (0, 2, 3, 1))
    decoded = mx.array.astype(decoded, mx.float32)
    expected = np.array(decoded)
    return np.rint(expected * 255.0).astype(np.uint8)[0]


@unittest.skipUnless(_METAL_AVAILABLE, "requires the pinned MFLUX MLX Metal runtime")
class FluxImageOutputMetalTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.previous_default_device = mx.default_device()
        mx.set_default_device(mx.gpu)

    @classmethod
    def tearDownClass(cls):
        mx.set_default_device(cls.previous_default_device)

    def assert_byte_parity(self, latents):
        actual = np.array(flux_image_output.to_pil(mx, latents))
        expected = numpy_oracle(latents)
        np.testing.assert_array_equal(actual, expected)

    def test_dense_bf16_values_bounds_ties_and_random_values_match_numpy_oracle(self):
        rng = np.random.default_rng(20261207)
        dense = np.linspace(-1.25, 1.25, 3 * 97 * 89, dtype=np.float32)
        random_values = rng.uniform(-1.25, 1.25, 3 * 53 * 71).astype(np.float32)
        ties = 2.0 * ((np.arange(256, dtype=np.float32) + 0.5) / 255.0) - 1.0
        tie_adjacent = np.stack(
            (np.nextafter(ties, -np.inf), ties, np.nextafter(ties, np.inf)), axis=1
        ).reshape(-1)
        boundaries = np.array(
            [
                -2.0,
                -1.25,
                np.nextafter(np.float32(-1.0), -np.inf),
                -1.0,
                np.nextafter(np.float32(-1.0), np.inf),
                np.nextafter(np.float32(0.0), -np.inf),
                0.0,
                np.nextafter(np.float32(0.0), np.inf),
                np.nextafter(np.float32(1.0), -np.inf),
                1.0,
                np.nextafter(np.float32(1.0), np.inf),
                1.25,
                2.0,
            ],
            dtype=np.float32,
        )

        cases = {
            "dense": dense,
            "random": random_values,
            "tie-and-adjacent": tie_adjacent,
            "boundaries": boundaries,
        }
        self.assertEqual({name: values.size for name, values in cases.items()}, {
            "dense": 3 * 97 * 89,
            "random": 3 * 53 * 71,
            "tie-and-adjacent": 256 * 3,
            "boundaries": 13,
        })
        for name, values in cases.items():
            with self.subTest(case=name, dtype="bfloat16"):
                self.assertLess(float(values.min()), 0.0)
                self.assertGreater(float(values.max()), 0.0)
                rgb = np.tile(values, 3).reshape(1, 3, 1, values.size)
                self.assert_byte_parity(mx.array(rgb, dtype=mx.bfloat16))
            with self.subTest(case=name, dtype="float32"):
                rgb = np.tile(values, 3).reshape(1, 3, 1, values.size)
                self.assert_byte_parity(mx.array(rgb, dtype=mx.float32))

        self.assertEqual(ties.size, 256)
        self.assertEqual(tie_adjacent.size, 768)
        self.assertTrue(np.all(tie_adjacent[0::3] < tie_adjacent[1::3]))
        self.assertTrue(np.all(tie_adjacent[1::3] < tie_adjacent[2::3]))
        self.assertLess(float(boundaries.min()), -1.0)
        self.assertGreater(float(boundaries.max()), 1.0)

    def test_5d_singleton_axis_matches_4d_layout(self):
        base = mx.array(np.linspace(-1.0, 1.0, 3 * 9 * 11, dtype=np.float32)
                        .reshape(1, 3, 9, 11), dtype=mx.bfloat16)
        four_dimensional = np.array(flux_image_output.to_pil(mx, base))
        five_dimensional = np.array(
            flux_image_output.to_pil(mx, mx.expand_dims(base, axis=2))
        )
        np.testing.assert_array_equal(five_dimensional, four_dimensional)

    def test_invalid_shapes_and_nonfinite_values_are_refused(self):
        invalid_shapes = (
            mx.zeros((3, 8, 8)),
            mx.zeros((1, 3, 2, 8, 8)),
            mx.zeros((1, 2, 8, 8)),
            mx.zeros((1, 3, 0, 8)),
        )
        for tensor in invalid_shapes:
            with self.subTest(shape=tensor.shape), self.assertRaises(ValueError):
                flux_image_output.to_pil(mx, tensor)
        nonfinite_values = np.zeros((1, 3, 8, 8), dtype=np.float32)
        nonfinite_values[0, 0, 0, 0] = np.nan
        nonfinite = mx.array(nonfinite_values)
        with self.assertRaisesRegex(ValueError, "non-finite"):
            flux_image_output.to_pil(mx, nonfinite)

    def test_scope_restores_only_to_pil_on_success_and_error(self):
        original_to_pil = ImageUtil.__dict__["to_pil"]
        original_numpy_helper = ImageUtil.__dict__["_numpy_to_pil"]
        latents = mx.zeros((1, 3, 4, 4), dtype=mx.bfloat16)
        with flux_image_output.image_util_gpu_output(mx):
            self.assertIsNot(ImageUtil.__dict__["to_pil"], original_to_pil)
            image = ImageUtil.to_pil(latents)
            self.assertIsInstance(image, Image.Image)
            self.assertIs(ImageUtil.__dict__["_numpy_to_pil"], original_numpy_helper)
        self.assertIs(ImageUtil.__dict__["to_pil"], original_to_pil)

        with self.assertRaisesRegex(ValueError, "non-finite"):
            with flux_image_output.image_util_gpu_output(mx):
                bad = mx.full((1, 3, 4, 4), float("inf"))
                ImageUtil.to_pil(bad)
        self.assertIs(ImageUtil.__dict__["to_pil"], original_to_pil)

    def test_mlX_output_preserves_expected_rgb_dimensions_and_bytes(self):
        latents = mx.array([[[[-1.0, 0.0, 1.0]],
                             [[1.0, 0.0, -1.0]],
                             [[-0.5, 0.5, 0.0]]]], dtype=mx.float32)
        image = flux_image_output.to_pil(mx, latents)
        self.assertEqual(image.size, (3, 1))
        self.assertEqual(image.mode, "RGB")
        self.assertEqual(np.array(image).tolist(), [[[0, 255, 64], [128, 128, 191], [255, 0, 128]]])


class FluxImageOutputGuardTests(unittest.TestCase):
    def test_unavailable_gpu_fails_before_patch_and_context_restores_after_error(self):
        class ImageUtilStub:
            @staticmethod
            def to_pil(value):
                return value

        original = ImageUtilStub.__dict__["to_pil"]
        unavailable = SimpleNamespace(gpu=object(), is_available=lambda _device: False)
        with self.assertRaisesRegex(RuntimeError, "GPU is unavailable"):
            with flux_image_output.image_util_gpu_output(unavailable, ImageUtilStub):
                self.fail("unavailable GPU must refuse before entering scope")
        self.assertIs(ImageUtilStub.__dict__["to_pil"], original)

    def test_exception_inside_scope_restores_descriptor(self):
        class ImageUtilStub:
            @staticmethod
            def to_pil(value):
                return value

        mx_stub = SimpleNamespace(gpu="gpu", is_available=lambda _device: True)
        original = ImageUtilStub.__dict__["to_pil"]
        with self.assertRaisesRegex(RuntimeError, "forced failure"):
            with flux_image_output.image_util_gpu_output(mx_stub, ImageUtilStub):
                raise RuntimeError("forced failure")
        self.assertIs(ImageUtilStub.__dict__["to_pil"], original)


if __name__ == "__main__":
    unittest.main()
