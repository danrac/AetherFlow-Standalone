#!/usr/bin/env python3
"""Protocol tests for the GPU-artifact-only canonical Camera Tracker worker."""
import copy
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import unittest

WORKER = Path(__file__).with_name("camera_solver_worker.py")
TOOLS = ["openMVG_main_GeometricFilter", "openMVG_main_SfM", "openMVG_main_ConvertSfM_DataFormat"]
SCHEMA = "camera.gpu-artifacts.v1"


def run_windows_fixture_worker(bin_dir):
    """Let Windows launch the synthetic Python tools without POSIX shebangs."""
    from unittest.mock import patch
    import camera_solver_worker as worker

    popen = subprocess.Popen
    tools = {bin_dir / name for name in TOOLS}

    def launch(args, **kwargs):
        if Path(args[0]) not in tools:
            raise AssertionError(f"Unexpected fixture program: {args[0]}")
        # Start a real child. Only the worker should read the cancellation pipe.
        return popen([sys.executable, *args], stdin=subprocess.DEVNULL, **kwargs)

    with patch.object(worker.subprocess, "Popen", launch):
        return worker.main()


class CameraSolverWorkerTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix="aetherflow-camera-job-")
        self.root = Path(self.temp.name)
        self.runtime = self.root / "runtime"
        self.bin = self.runtime / "bin"
        self.bin.mkdir(parents=True)
        (self.runtime / "share/openMVG").mkdir(parents=True)
        (self.runtime / "share/openMVG/sensor_width_camera_database.txt").write_text("fixture\n")
        self.images = self.root / "images"
        self.images.mkdir()
        self.names = ["a.png", "b.png", "c.png"]
        self.identities = []
        for index, name in enumerate(self.names):
            path = self.images / name
            path.write_bytes(f"synthetic host GPU input {index}".encode())
            self.identities.append({
                "name": name, "compositionFrame": index,
                "identity": {"requested": {"num": index, "den": 24}, "fingerprint": f"source-{index}"},
            })
        self.artifact_root = self.root / "camera-gpu-artifacts"
        matches = self.artifact_root / "matches"
        matches.mkdir(parents=True)
        artifacts = {
            "sfm_data.json": b'{"views": []}',
            "pairs.bin": b"host-generated-pairs",
            "image_describer.json": b'{"image_describer": {}}',
            "matches.putative.txt": b"host-GPU-matches\n",
            "a.feat": b"feat-a", "a.desc": b"desc-a",
            "b.feat": b"feat-b", "b.desc": b"desc-b",
            "c.feat": b"feat-c", "c.desc": b"desc-c",
        }
        entries = []
        for name, data in artifacts.items():
            (matches / name).write_bytes(data)
            entries.append({"path": f"matches/{name}", "size": len(data),
                            "sha256": hashlib.sha256(data).hexdigest()})
        for view in self.identities:
            data = (self.images / view["name"]).read_bytes()
            view["input"] = {"path": view["name"], "size": len(data), "sha256": hashlib.sha256(data).hexdigest()}
        self.manifest = {
            "schema": SCHEMA, "sourceFingerprint": "fixture-fingerprint", "imageSize": [640, 360],
            "sequenceOverlap": 4, "inputViews": copy.deepcopy(self.identities), "artifacts": entries,
            "gpuReport": {"views": 3, "features": 12, "pairs": 3, "matches": 8},
        }
        self.manifest_path = self.artifact_root / "manifest.json"
        self.write_manifest()
        (self.artifact_root / "preparation.log").write_text("host GPU preparation fixture\n")
        self.output = self.root / "external-camera-solve"
        self.invocations = self.root / "invocations.log"

    def tearDown(self):
        self.temp.cleanup()

    def write_manifest(self):
        payload = json.dumps(self.manifest, separators=(",", ":")).encode()
        self.manifest_path.write_bytes(payload)
        self.manifest_sha256 = hashlib.sha256(payload).hexdigest()

    def make_tool(self, name, *, slow=False):
        source = f'''#!/usr/bin/env python3
import json, pathlib, sys, time
args = sys.argv[1:]
with pathlib.Path({str(self.invocations)!r}).open("a") as log: log.write({name!r} + "\\n")
def value(flag): return pathlib.Path(args[args.index(flag) + 1])
{('time.sleep(5)' if slow else '')}
if "-a" in args and "-b" in args:
    out=value("-o"); out.mkdir(exist_ok=True); (out / "sfm_data.bin").write_bytes(b"scene")
elif "-V" in args:
    value("-o").write_text(json.dumps({{"views": [], "extrinsics": [], "intrinsics": [], "structure": []}}))
elif "-m" in args and "-p" in args:
    value("-o").write_bytes(b"geometric")
'''
        path = self.bin / name
        path.write_text(source)
        path.chmod(0o755)

    def request(self):
        return {
            "protocol": "aetherflow.analysis-job.v1", "type": "start", "jobId": "synthetic-camera-job",
            "effectId": "com.aetherflow.builtin.camera-tracker", "sourceUri": "file:///synthetic.mov",
            "sourceFingerprint": "fixture-fingerprint", "startFrame": 0, "endFrameExclusive": 3,
            "frameRate": {"num": 24, "den": 1},
            "parameters": {"focalPixels": 1000.0, "minimumPointsPerFrame": 8},
            "context": {
                "runtimeRoot": str(self.runtime), "imagesDirectory": str(self.images),
                "outputDirectory": str(self.output), "imageNames": self.names, "imageSize": [640, 360],
                "seedPair": ["a.png", "c.png"], "sequenceOverlap": 4,
                "gpuArtifactCapability": SCHEMA, "gpuArtifactRoot": str(self.artifact_root),
                "gpuArtifactManifestSha256": self.manifest_sha256,
                "gpuInputViews": [{key: view[key] for key in ("name", "compositionFrame", "identity")}
                                  for view in self.identities],
            },
        }

    def launch(self):
        for name in TOOLS:
            self.make_tool(name, slow=(name == TOOLS[0]))
        command = [sys.executable, str(WORKER)]
        if sys.platform == "win32":
            command = [sys.executable, "-B", __file__, "--windows-fixture-worker", str(self.bin)]
        return subprocess.Popen(command, stdin=subprocess.PIPE,
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)

    def make_symlink(self, link, destination):
        try:
            link.symlink_to(destination)
        except OSError as error:
            if sys.platform == "win32" and error.winerror == 1314:
                self.skipTest("Windows account lacks symlink creation privilege (WinError 1314)")
            raise

    def run_request(self, request=None):
        process = self.launch()
        process.stdin.write(json.dumps(request or self.request()) + "\n")
        process.stdin.flush()
        events = []
        deadline = time.monotonic() + 10
        while time.monotonic() < deadline:
            line = process.stdout.readline()
            if not line:
                break
            event = json.loads(line)
            events.append(event)
            if event["type"] in ("result", "error", "cancelled"):
                break
        process.stdin.close()
        process.wait(timeout=5)
        process.stdout.close(); process.stderr.close()
        return process.returncode, events

    def test_valid_handoff_runs_only_geometry_tools(self):
        code, events = self.run_request()
        self.assertEqual(code, 0)
        self.assertEqual([e["type"] for e in events], ["progress"] * 3 + ["result"])
        self.assertEqual(self.invocations.read_text().splitlines(), TOOLS)
        self.assertTrue((self.output / "matches/a.feat").is_file())
        self.assertTrue((self.output / "matches/a.desc").is_file())

    def test_bad_digest_refuses_before_any_solver_stage(self):
        path = self.artifact_root / "matches/a.feat"
        path.write_bytes(b"tampered")
        code, events = self.run_request()
        self.assertNotEqual(code, 0)
        self.assertEqual([e["type"] for e in events], ["error"])
        self.assertFalse(self.invocations.exists())
        self.assertFalse(self.output.exists())

    def test_wrong_input_identity_refuses_before_any_solver_stage(self):
        self.manifest["inputViews"][0]["identity"]["fingerprint"] = "another-source"
        self.write_manifest()
        code, events = self.run_request()
        self.assertNotEqual(code, 0)
        self.assertEqual(events[0]["type"], "error")
        self.assertFalse(self.invocations.exists())

    def test_missing_contract_never_falls_back_to_cpu_features(self):
        request = self.request()
        request["context"].pop("gpuArtifactCapability")
        code, events = self.run_request(request)
        self.assertNotEqual(code, 0)
        self.assertEqual(events[0]["type"], "error")
        self.assertFalse(self.invocations.exists())

    def test_missing_artifact_refuses_before_any_solver_stage(self):
        (self.artifact_root / "matches/b.desc").unlink()
        self.manifest["artifacts"] = [item for item in self.manifest["artifacts"]
                                      if item["path"] != "matches/b.desc"]
        self.write_manifest()
        code, events = self.run_request()
        self.assertNotEqual(code, 0)
        self.assertEqual(events[0]["type"], "error")
        self.assertFalse(self.invocations.exists())

    def test_changed_host_input_refuses_before_any_solver_stage(self):
        (self.images / "a.png").write_bytes(b"changed after host feature extraction")
        code, events = self.run_request()
        self.assertNotEqual(code, 0)
        self.assertEqual(events[0]["type"], "error")
        self.assertFalse(self.invocations.exists())

    def test_symlink_artifact_refuses(self):
        path = self.artifact_root / "matches/a.feat"
        data = path.read_bytes()
        elsewhere = self.root / "external-feat"
        elsewhere.write_bytes(data)
        path.unlink()
        self.make_symlink(path, elsewhere)
        code, events = self.run_request()
        self.assertNotEqual(code, 0)
        self.assertEqual(events[0]["type"], "error")
        self.assertFalse(self.invocations.exists())


    def test_expected_view_list_requires_exact_length_and_entry_types(self):
        for mutate in (
            lambda values: values.pop(),
            lambda values: values.append(copy.deepcopy(values[-1])),
            lambda values: values.__setitem__(1, "malformed"),
            lambda values: values.__setitem__(1, {"name": 7}),
        ):
            request = self.request()
            mutate(request["context"]["gpuInputViews"])
            code, events = self.run_request(request)
            self.assertNotEqual(code, 0)
            self.assertEqual(events[0]["type"], "error")
            self.assertFalse(self.invocations.exists())

    def test_coherently_rewritten_manifest_fails_host_digest_before_tools(self):
        request = self.request()
        self.manifest["gpuReport"]["features"] += 1
        self.write_manifest()
        code, events = self.run_request(request)
        self.assertNotEqual(code, 0)
        self.assertIn("manifest does not match the host-provided digest", events[0]["error"]["message"])
        self.assertFalse(self.invocations.exists())
        self.assertFalse(self.output.exists())

    def test_manifest_symlink_is_refused(self):
        request = self.request()
        copy_path = self.root / "manifest-copy.json"
        copy_path.write_bytes(self.manifest_path.read_bytes())
        self.manifest_path.unlink()
        self.make_symlink(self.manifest_path, copy_path)
        code, events = self.run_request(request)
        self.assertNotEqual(code, 0)
        self.assertEqual(events[0]["type"], "error")
        self.assertFalse(self.invocations.exists())

    def test_cancel_stops_active_geometry_stage(self):
        process = self.launch()
        process.stdin.write(json.dumps(self.request()) + "\n")
        process.stdin.flush()
        # Validation happens before the first progress event; wait for that
        # event to prove the child entered the first OpenMVG geometry stage.
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline and not self.invocations.exists():
            time.sleep(0.01)
        self.assertTrue(self.invocations.exists(), "geometry stage did not start")
        process.stdin.write(json.dumps({"protocol": "aetherflow.analysis-job.v1",
            "type": "cancel", "jobId": "synthetic-camera-job"}) + "\n")
        process.stdin.flush()
        terminal = json.loads(process.stdout.readline())
        process.stdin.close(); process.wait(timeout=5)
        process.stdout.close(); process.stderr.close()
        self.assertEqual(terminal["type"], "cancelled")
        self.assertEqual(self.invocations.read_text().splitlines(), [TOOLS[0]])


if __name__ == "__main__":
    if sys.platform == "win32" and sys.argv[1:2] == ["--windows-fixture-worker"]:
        raise SystemExit(run_windows_fixture_worker(Path(sys.argv[2]).resolve(strict=True)))
    unittest.main()
