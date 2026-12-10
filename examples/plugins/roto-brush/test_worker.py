import json
from pathlib import Path
import subprocess
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
PROTOCOL = "aetherflow.analysis-job.v1"


class RotoAdapterTests(unittest.TestCase):
    def request(self, root, runtime, frames=None):
        scratch = root / "scratch"
        scratch.mkdir()
        model = root / "model.pt"
        model.write_bytes(b"approved model fixture")
        frames = frames or [{"frame": 1, "path": "input-1.png"}]
        for frame in frames:
            path = scratch / frame["path"]
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(b"input")
        return {
            "protocol": PROTOCOL, "type": "start", "jobId": "test-job",
            "sourceUri": "file:///fixture.mov", "sourceFingerprint": "fixture",
            "startFrame": 1, "endFrameExclusive": 2,
            "frameRate": {"num": 24, "den": 1}, "parameters": {},
            "context": {
                "directory": str(scratch), "runtime": str(runtime),
                "model": str(model), "device": "cpu", "sourceSize": [2, 2],
                "seed": 1, "reverse": False, "band": 6,
                "refineOnly": False, "frames": frames, "strokes": [],
            },
        }

    def run_adapter(self, request, timeout=10):
        return subprocess.run(
            ["python3", str(HERE / "roto_job_worker.py")],
            input=json.dumps(request) + "\n", text=True, cwd=HERE,
            capture_output=True, check=True, timeout=timeout,
        )

    def test_adapts_runtime_frames_to_analysis_result(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            scratch = root / "scratch"
            scratch.mkdir()
            (scratch / "input-1.png").write_bytes(b"input")
            model = root / "model.pt"
            model.write_bytes(b"approved model fixture")
            runtime = root / "runtime.py"
            runtime.write_text(
                "#!/usr/bin/env python3\n"
                "import json,sys\n"
                "print(json.dumps({'version':1,'stage':'ready'}),flush=True)\n"
                "r=json.loads(sys.stdin.readline())\n"
                "for n in ('alpha-1.png','seg-1.png'):\n"
                " open(n,'wb').write(b'matte')\n"
                "print(json.dumps({'id':r['id'],'stage':'frame','frame':1,'alpha':'alpha-1.png','segmentation':'seg-1.png','size':[2,2]}),flush=True)\n"
                "print(json.dumps({'id':r['id'],'stage':'complete'}),flush=True)\n",
                encoding="utf-8",
            )
            runtime.chmod(0o755)
            request = {
                "protocol": PROTOCOL,
                "type": "start",
                "jobId": "test-job",
                "sourceUri": "file:///fixture.mov",
                "sourceFingerprint": "fixture",
                "startFrame": 1,
                "endFrameExclusive": 2,
                "frameRate": {"num": 24, "den": 1},
                "parameters": {},
                "context": {
                    "directory": str(scratch),
                    "runtime": str(runtime),
                    "model": str(model),
                    "device": "cpu",
                    "sourceSize": [2, 2],
                    "seed": 1,
                    "reverse": False,
                    "band": 6,
                    "refineOnly": False,
                    "frames": [{"frame": 1, "path": "input-1.png"}],
                    "strokes": [],
                },
            }
            result = subprocess.run(
                ["python3", str(HERE / "roto_job_worker.py")],
                input=json.dumps(request) + "\n",
                text=True,
                cwd=HERE,
                capture_output=True,
                check=True,
                timeout=10,
            )
            events = [json.loads(line) for line in result.stdout.splitlines()]
            self.assertEqual([event["type"] for event in events], ["progress", "result"])
            self.assertEqual(events[-1]["value"]["frames"][0]["frame"], 1)
            self.assertTrue((scratch / "alpha-1.png").is_file())

    def test_rejects_frame_path_escape(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            runtime = root / "runtime"
            runtime.write_text("", encoding="utf-8")
            model = root / "model"
            model.write_text("", encoding="utf-8")
            request = {
                "protocol": PROTOCOL,
                "type": "start",
                "jobId": "test-job",
                "sourceUri": "file:///fixture.mov",
                "sourceFingerprint": "fixture",
                "startFrame": 1,
                "endFrameExclusive": 2,
                "frameRate": {"num": 24, "den": 1},
                "parameters": {},
                "context": {
                    "directory": str(root),
                    "runtime": str(runtime),
                    "model": str(model),
                    "device": "cpu",
                    "sourceSize": [2, 2],
                    "seed": 1,
                    "reverse": False,
                    "band": 6,
                    "refineOnly": False,
                    "frames": [{"frame": 1, "path": "../escape.png"}],
                    "strokes": [],
                },
            }
            result = subprocess.run(
                ["python3", str(HERE / "roto_job_worker.py")],
                input=json.dumps(request) + "\n",
                text=True,
                cwd=HERE,
                capture_output=True,
                check=True,
                timeout=10,
            )
            self.assertEqual(json.loads(result.stdout)["type"], "error")

    def test_bounds_runtime_ready_and_event_lines(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            runtime = root / "runtime.py"
            runtime.write_text(
                "#!/usr/bin/env python3\n"
                "print('x' * (1024 * 1024 + 128), flush=True)\n"
                "import time; time.sleep(5)\n",
                encoding="utf-8",
            )
            runtime.chmod(0o755)
            result = self.run_adapter(self.request(root, runtime), timeout=5)
            event = json.loads(result.stdout.splitlines()[0])
            self.assertEqual(event["type"], "error")
            self.assertIn("event exceeds its size limit", event["error"]["message"])

    def test_rejects_duplicate_and_missing_frame_results(self):
        for response_events in (
            "emit({'id':r['id'],'stage':'frame','frame':1,'alpha':'alpha-1.png','segmentation':'seg-1.png','size':[2,2]})\n"
            "emit({'id':r['id'],'stage':'frame','frame':1,'alpha':'alpha-1.png','segmentation':'seg-1.png','size':[2,2]})\n",
            "emit({'id':r['id'],'stage':'complete'})\n",
        ):
            with self.subTest(events=response_events), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                runtime = root / "runtime.py"
                runtime.write_text(
                    "#!/usr/bin/env python3\nimport json,sys\n"
                    "emit=lambda v: print(json.dumps(v),flush=True)\n"
                    "emit({'version':1,'stage':'ready'})\n"
                    "r=json.loads(sys.stdin.readline())\n"
                    "open('alpha-1.png','wb').write(b'matte')\n"
                    "open('seg-1.png','wb').write(b'matte')\n"
                    + response_events,
                    encoding="utf-8",
                )
                runtime.chmod(0o755)
                result = self.run_adapter(self.request(root, runtime))
                events = [json.loads(line) for line in result.stdout.splitlines()]
                event = next(event for event in events if event["type"] == "error")
                self.assertRegex(event["error"]["message"], "duplicate|exactly one")

    def test_rejects_symlink_matte_artifact(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            outside = root / "outside.png"
            outside.write_bytes(b"secret")
            runtime = root / "runtime.py"
            runtime.write_text(
                "#!/usr/bin/env python3\nimport json,os,sys\n"
                "emit=lambda v: print(json.dumps(v),flush=True)\n"
                "emit({'version':1,'stage':'ready'})\n"
                "r=json.loads(sys.stdin.readline())\n"
                f"os.symlink({str(outside)!r},'alpha-1.png')\n"
                "open('seg-1.png','wb').write(b'matte')\n"
                "emit({'id':r['id'],'stage':'frame','frame':1,'alpha':'alpha-1.png','segmentation':'seg-1.png','size':[2,2]})\n",
                encoding="utf-8",
            )
            runtime.chmod(0o755)
            result = self.run_adapter(self.request(root, runtime))
            event = json.loads(result.stdout.splitlines()[0])
            self.assertEqual(event["type"], "error")
            self.assertIn("regular file inside job scratch", event["error"]["message"])


if __name__ == "__main__":
    unittest.main()
