"""Vision admission/refusal checks; actual inference is qualified separately."""
import base64
import importlib.util
import json
from pathlib import Path
import unittest
from unittest.mock import patch
spec = importlib.util.spec_from_file_location("vision_review",Path(__file__).with_name("vision_review.py"))
worker=importlib.util.module_from_spec(spec);spec.loader.exec_module(worker)
class VisionAdmission(unittest.TestCase):
    def test_native_png_cases_are_bounded_and_paths_are_not_accepted(self):
        png=base64.b64encode(b"\x89PNG\r\n\x1a\n").decode()
        case={"compositionId":"copy","legend":"Reference then native frames","images":[png,png]}
        self.assertEqual(worker.validate({"cases":[case]}),{"cases":[case]})
        for value in [{"cases":[]},{"cases":[case]*4},{"cases":[dict(case,path="/etc/passwd")]},{"cases":[dict(case,images=["/tmp/image.png",png])]},{"cases":[dict(case,images=[png])]}, {"cases":[case],"execute":"approve"}]:
            with self.assertRaises((ValueError,TypeError)):worker.validate(value)
    def test_analysis_deduplicates_static_and_keeps_temporal_samples(self):
        png=base64.b64encode(b"\x89PNG\r\n\x1a\n").decode()
        c={"compositionId":"copy","legend":"Layout","images":[png,png,png],"frames":[0,30,59],"layers":[{"id":"title","effects":[]}]}
        self.assertEqual(len(worker.analysis_batches(c)[0]),1)
        self.assertEqual(worker.validate({"visionMode":"analysis-v1","cases":[c]})["cases"][0],c)
        schema=worker.analysis_schema(c["layers"])
        good={"finding":"legibility","evidence":"Title unreadable","notes":[{"layerId":"title","issue":"Grain obscures type","suggestion":"Remove grain from text"}]}
        self.assertEqual(worker.check_advice(good,schema,True),good)
        invalid=dict(good,notes=[dict(good["notes"][0],layerId="not-native")])
        with self.assertRaises(ValueError):worker.check_advice(invalid,schema,True)
        invalid=dict(good,notes=[dict(good["notes"][0],execute=True)])
        with self.assertRaises(ValueError):worker.check_advice(invalid,schema,True)
    def test_visual_development_requires_explicit_rubric_and_keeps_worst_finding(self):
        schema=worker.analysis_schema([{"id":"shard"}],True)
        good={"finding":"none","evidence":"Developed shard","notes":[],"development":{"conceptFidelity":"approve","focalHierarchy":"approve","intentionalArtwork":"approve","provisionalTitleReadability":"approve","unresolvedPlaceholders":[],"geometryObservations":[]}}
        bad={**good,"finding":"design","development":{**good["development"],"intentionalArtwork":"revise","unresolvedPlaceholders":["shard"]}}
        self.assertEqual(worker.check_advice(good,schema,True),good)
        self.assertEqual(worker.combine_analysis([good,bad])["development"],bad["development"])
        with self.assertRaises(ValueError):worker.check_advice({**bad,"development":{**bad["development"],"unresolvedPlaceholders":["unknown"]}},schema,True)
        with self.assertRaises(ValueError):worker.check_advice({k:v for k,v in good.items() if k!="development"},schema,True)
    def test_reference_analysis_is_independent_bounded_and_digest_bound(self):
        import hashlib
        raw=b"\x89PNG\r\n\x1a\n"
        png=base64.b64encode(raw).decode()
        case={"referenceId":"artist-approved","images":[png],"brief":"Design an original composition","facts":{"referenceId":"artist-approved","analysisPngSha256":hashlib.sha256(raw).hexdigest()}}
        self.assertEqual(worker.validate({"visionMode":worker.REFERENCE_MODE,"cases":[case]})["cases"],[case])
        messages=worker.reference_messages(case)
        self.assertEqual(len(messages),2)
        self.assertNotIn("images",messages[0])
        self.assertEqual(messages[1]["images"],[png])
        self.assertEqual(set(worker.reference_schema()["required"]),set(worker.REFERENCE_TOPICS)|{"estimatedRegions"})
        self.assertFalse(worker.reference_schema()["additionalProperties"])
        for invalid in [dict(case,images=[png,png]),dict(case,facts=dict(case["facts"],analysisPngSha256="bad")),dict(case,execute=True)]:
            with self.assertRaises(ValueError):worker.validate({"visionMode":worker.REFERENCE_MODE,"cases":[invalid]})
    def test_vision_profile_is_host_selected_and_preserves_legacy_models(self):
        for model, expected in [("gemma4:26b", ("gemma4-26b-creative", "gemma4:26b")), ("gemma4:12b", ("gemma4-12b-creative", "gemma4:12b")), ("qwen3.8:27b", ("qwen38-creative", "qwen3.8:27b")), ("qwen3-coder:30b", ("qwen35-vision", "qwen3.5:9b")), ("mistral-small3.2:24b", ("mistral-vision", "mistral-small3.2:24b")), ("qwen3.5:9b", ("qwen35-vision", "qwen3.5:9b")), ("qwen2.5-coder:7b", ("vision", "llava:latest")), ("unknown", ("vision", "llava:latest"))]:
            with patch.dict(worker.os.environ, {"AETHERFLOW_CREATIVE_MODEL":model}):
                self.assertEqual(worker.selected_profile(), expected)

    def test_vision_is_explicitly_advisory_and_cannot_return_commands(self):
        self.assertEqual(set(worker.SCHEMA["properties"]),{"finding","evidence"})
        self.assertFalse(worker.SCHEMA["additionalProperties"])
        self.assertEqual(worker.SCHEMA["properties"]["evidence"]["maxLength"],256)
        self.assertEqual(next(iter(worker.SCHEMA["properties"])),"evidence")
        self.assertIn("uncertain",worker.SCHEMA["properties"]["finding"]["enum"])
if __name__=="__main__":unittest.main()
