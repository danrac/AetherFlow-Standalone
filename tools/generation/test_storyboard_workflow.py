"""Focused tests for the portable board and the selected-shot review transaction."""
import hashlib
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from PIL import Image

from storyboard_motion import motion
from storyboard_pilot import read_project, render, write_project
from storyboard_studio_prompt import validate_plan
from storyboard_studio_writer import EXT, HEIGHT, WIDTH, write_board

SHOT = {
    "scene_id": "scene-01", "title": "Handoff", "visual_prompt": "Nawa hands Sugi ten balloons.",
    "director_note": "Keep the original balloon visible.", "duration_frames": 24, "hold_frames": 0,
    "reference_ids": [], "dialogue": [],
}


class StoryboardWorkflowTests(unittest.TestCase):
    def setUp(self):
        workspace = tempfile.TemporaryDirectory()
        self.addCleanup(workspace.cleanup)
        self.root = Path(workspace.name).resolve()
        source = self.root / "art.png"
        Image.new("RGB", (WIDTH, HEIGHT), "white").save(source)
        boards = self.root / "Story"
        boards.mkdir()
        plan = {"version": 1, "aspect_ratio": "9:16", "shots": [SHOT, dict(SHOT, title="Liftoff")],
                "unsupported": []}
        self.project = write_board(boards, "A vertical balloon storyboard.", validate_plan(plan, []),
                                   {}, {"shot-02": source})["project"]

    def test_placeholder_and_relative_markers(self):
        doc = read_project(self.project)
        rows = doc["extensions"][EXT]["shots"]
        self.assertTrue(rows[0]["placeholder"])
        self.assertFalse(rows[1]["placeholder"])
        self.assertEqual(rows[1]["startFrame"], 24)
        self.assertEqual(doc["extensions"]["org.aetherflow.markers"][1]["time"], {"num": 0, "den": 1})
        self.assertEqual(doc["compositions"][0]["layers"][1]["timing"]["inPoint"], {"num": 1, "den": 1})

    def test_motion_keeps_retimed_source_and_original_first_frame(self):
        authored = read_project(self.project)
        clip = authored["compositions"][0]["layers"][1]
        clip["timing"]["outPoint"] = {"num": 17, "den": 12}  # now 10 rather than 24 frames
        write_project(self.project, authored)
        original = self.project.read_bytes()

        def fake_worker(name, request, stage):
            row = json.loads(request.read_text())
            self.assertEqual(name, "storyboard_ltx.py")
            self.assertEqual(row["frames"], 17)
            self.assertIn(SHOT["director_note"], row["prompt"])
            for index in range(row["frames"]):
                Image.new("RGB", (288, 512), "gray").save(Path(row["output"]) / f"{index:04d}.png")
            return {}

        def validate_render(project, path, frames):
            self.assertEqual(frames, [24, 33])
            doc = read_project(project)
            self.assertIn("transform-2d.v1", doc["requiredFeatures"])
            self.assertEqual(doc["compositions"][0], authored["compositions"][0])
            review_layer = dict(doc["compositions"][-1]["layers"][0], id=authored["compositions"][0]["layers"][0]["id"])
            self.assertEqual(review_layer, authored["compositions"][0]["layers"][0])
            layer_ids = [layer["id"] for comp in doc["compositions"] for layer in comp["layers"]]
            self.assertEqual(len(layer_ids), len(set(layer_ids)))
            if os.environ.get("AFS_STORYBOARD_NATIVE_TEST") == "1":
                render(project, path, frames)

        with patch("storyboard_motion.PILOT", self.root), patch("storyboard_motion.render", validate_render):
            motion(self.project, "shot-02", fake_worker)
        draft, = self.project.parent.glob("shot-02-motion-*")
        receipt = json.loads((draft / "Draft.json").read_text())
        self.assertEqual(len(list((draft / "Motion").glob("*.png"))), 10)
        self.assertEqual(receipt["sourcePanelSha256"], receipt["exactFirstFrameSha256"])
        self.assertEqual(receipt["sourceDocumentSha256"], hashlib.sha256(original).hexdigest())
        self.assertEqual(self.project.read_bytes(), original)

    def test_placeholder_motion_refuses_before_worker(self):
        with patch("storyboard_motion.PILOT", self.root):
            with self.assertRaisesRegex(ValueError, "illustrated"):
                motion(self.project, "shot-01", self.fail)


if __name__ == "__main__":
    unittest.main()
