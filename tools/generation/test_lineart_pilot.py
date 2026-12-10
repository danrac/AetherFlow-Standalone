"""Focused tests for pilot inputs and the portable AetherFlow project contract."""
from fractions import Fraction
import ast
import io
import json
from pathlib import Path
import tempfile
import unittest

from PIL import Image

from lineart_pilot import decode_png, library_root_from_value, make_project, read_shot


def shot(frames):
    return {"version": 1, "fps": {"num": 24000, "den": 1001}, "startFrame": 1001, "frames": frames}


class LineArtPilotTests(unittest.TestCase):
    def test_explicit_library_root_is_canonical_and_never_falls_back(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder).resolve()
            self.assertEqual(library_root_from_value(str(root)), root)
            self.assertEqual(
                library_root_from_value(None),
                Path("/Volumes/FrameFusion_C/AetherFlow-Local-AI"),
            )
            missing = root / "missing"
            with self.assertRaises(FileNotFoundError):
                library_root_from_value(str(missing))
            alias = root.parent / (root.name + "-alias")
            alias.symlink_to(root)
            with self.assertRaisesRegex(ValueError, "canonical"):
                library_root_from_value(str(alias))

    def test_ltx_and_wan_workers_resolve_explicit_library_without_fallback(self):
        generation = Path(__file__).parent
        for name in ("storyboard_ltx.py", "wan_lora_mps.py"):
            with self.subTest(worker=name):
                source = (generation / name).read_text()
                tree = ast.parse(source, filename=name)
                resolver = next(
                    node for node in tree.body
                    if isinstance(node, ast.FunctionDef)
                    and node.name == "model_library_root_from_value"
                )
                isolated = ast.Module(body=[resolver], type_ignores=[])
                namespace = {
                    "Path": Path,
                    "LEGACY_BASE": Path("/Volumes/FrameFusion_C/AetherFlow-Local-AI"),
                }
                exec(compile(isolated, name, "exec"), namespace)
                with tempfile.TemporaryDirectory() as folder:
                    root = Path(folder).resolve()
                    self.assertEqual(namespace[resolver.name](str(root)), root)
                    with self.assertRaises(FileNotFoundError):
                        namespace[resolver.name](str(root / "offline"))
                    self.assertEqual(
                        namespace[resolver.name](None), namespace["LEGACY_BASE"]
                    )

    def test_manifest_rejects_external_paths(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "shot.json"
            for value in ("../outside.png", "/tmp/absolute.png", "plates/frame.mov"):
                with self.subTest(path=value):
                    path.write_text(json.dumps(shot([{"image": value}])))
                    with self.assertRaises(ValueError):
                        read_shot(path)

    def test_manifest_rejects_redirected_paths(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "shot.json"
            path.write_text(json.dumps(shot([{"image": "frame.png"}])))
            alias = Path(folder) / "alias.json"
            alias.symlink_to(path)
            with self.assertRaisesRegex(ValueError, "redirected path"):
                read_shot(alias)

    def test_rejects_nonbinary_masks(self):
        buffer = io.BytesIO()
        Image.new("L", (4, 4), 127).save(buffer, format="PNG")
        with self.assertRaisesRegex(ValueError, "binary"):
            decode_png(buffer.getvalue(), mask=True)

    def test_project_maps_holds_and_rational_ticks(self):
        manifest = shot([{"image": "a.png"}, {"image": "a.png"}, {"image": "b.png"}])
        project = make_project(
            manifest, 512, 512, ["source/a.png", "source/a.png", "source/b.png"],
            ["frames/a.png", "frames/hold.png", "frames/b.png"], "trial",
        )
        magic, payload = project.split("\n", 1)
        self.assertEqual(magic, "AETHERFLOW PROJECT 1")
        document = json.loads(payload)
        self.assertEqual(document["extensions"]["org.aetherflow.lineart-pilot"]["sourceStartFrame"], 1001)
        self.assertEqual(document["activeComposition"], "review")
        review, source, cleaned = document["compositions"]
        self.assertFalse(review["layers"][0]["visible"])
        self.assertTrue(review["layers"][1]["visible"])
        self.assertEqual(source["layers"][0]["source"], source["layers"][1]["source"])
        for comp in (source, cleaned):
            self.assertEqual(comp["fps"], manifest["fps"])
            for index, layer in enumerate(comp["layers"]):
                start, stop = (layer["timing"][key] for key in ("inPoint", "outPoint"))
                self.assertEqual(Fraction(start["num"], start["den"]), Fraction(index * 1001, 24000))
                self.assertEqual(Fraction(stop["num"], stop["den"]), Fraction((index + 1) * 1001, 24000))


if __name__ == "__main__":
    unittest.main()
