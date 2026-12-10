"""Request-shape and protocol tests for the standalone Image Generator worker."""
import unittest

from flux_node_worker import validate_request


def request(width=128, height=128):
    return {
        "version": 1,
        "kind": "image_generate",
        "prompt": "A small abstract watercolor study",
        "seed": 11,
        "width": width,
        "height": height,
    }


class FluxNodeWorkerRequestTests(unittest.TestCase):
    def test_exact_node_shapes_are_admitted(self):
        for shape in ((128, 128), (512, 512)):
            with self.subTest(shape=shape):
                checked = validate_request(request(*shape))
                self.assertEqual((checked["width"], checked["height"]), shape)

    def test_other_shapes_and_non_image_operations_are_refused(self):
        for shape in ((256, 256), (432, 768), (512, 128)):
            with self.subTest(shape=shape), self.assertRaisesRegex(ValueError, "qualified"):
                validate_request(request(*shape))
        image = request()
        image["kind"] = "hdri_generate"
        with self.assertRaisesRegex(ValueError, "kind"):
            validate_request(image)

    def test_duplicate_or_missing_fields_and_bad_seed_are_refused(self):
        with self.assertRaisesRegex(ValueError, "fields"):
            validate_request({**request(), "unexpected": True})
        with self.assertRaisesRegex(ValueError, "seed"):
            validate_request({**request(), "seed": -1})
        with self.assertRaisesRegex(ValueError, "prompt"):
            validate_request({**request(), "prompt": " "})


if __name__ == "__main__":
    unittest.main()
