"""Unit tests for text-to-image and reference-edit pipeline routing."""
import unittest

from storyboard_flux import FluxModelSession, generate_panel


class FakeMx:
    def __init__(self, events):
        self.events = events

    def clear_cache(self):
        self.events.append("clear-cache")


class FakeModel:
    def __init__(self, name, events):
        self.name = name
        self.events = events
        self.bits = 4
        self.calls = []

    def generate_image(self, **options):
        self.calls.append(options)
        return type("Generated", (), {"image": type("Image", (), {"size": (432, 768)})()})()


class StoryboardFluxRoutingTests(unittest.TestCase):
    def setUp(self):
        self.events = []
        self.text_models = []
        self.edit_models = []

        def text_to_image(**kwargs):
            self.events.append("load-text")
            model = FakeModel("text-to-image", self.events)
            self.text_models.append((model, kwargs))
            return model

        def image_edit(**kwargs):
            self.events.append("load-edit")
            model = FakeModel("edit", self.events)
            self.edit_models.append((model, kwargs))
            return model

        self.session = FluxModelSession(text_to_image, image_edit, FakeMx(self.events))

    def tearDown(self):
        self.session.close()

    def test_zero_references_uses_text_to_image_arguments(self):
        row = {"references": [], "prompt": "A quiet landscape", "seed": 7}
        model = self.session.for_references(row["references"])
        generate_panel(model, row)

        self.assertEqual(len(self.text_models), 1)
        self.assertEqual(self.edit_models, [])
        self.assertEqual(self.text_models[0][1], {"model_path": "/Volumes/FrameFusion_C/AetherFlow-Local-AI/models/flux2-klein-4b-4bit"})
        self.assertEqual(model.calls[0]["image_path"], None)
        self.assertNotIn("image_paths", model.calls[0])

    def test_one_or_two_references_use_edit_arguments(self):
        for references in (["reference.png"], ["reference-a.png", "reference-b.png"]):
            row = {"references": list(references), "prompt": "Preserve the subject", "seed": 8}
            model = self.session.for_references(row["references"])
            generate_panel(model, row)
            self.assertEqual(model.calls[-1]["image_paths"], list(references))
            self.assertNotIn("image_path", model.calls[-1])

        self.assertEqual(len(self.edit_models), 1)
        self.assertEqual(self.text_models, [])

    def test_mixed_modes_reuse_same_mode_and_release_before_switch(self):
        first_text = self.session.for_references([])
        self.assertIs(self.session.for_references([]), first_text)
        first_edit = self.session.for_references(["reference.png"])
        self.assertIs(self.session.for_references(["reference-a.png", "reference-b.png"]), first_edit)
        second_text = self.session.for_references([])

        self.assertIsNot(second_text, first_text)
        self.assertEqual(len(self.text_models), 2)
        self.assertEqual(len(self.edit_models), 1)
        self.assertEqual(self.events, ["load-text", "clear-cache", "load-edit", "clear-cache", "load-text"])


if __name__ == "__main__":
    unittest.main()
