#!/usr/bin/env python3
"""Exercise the real Roto broker parser with a stub inference and host-like EOF."""
from __future__ import annotations

import json
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
WORKER = ROOT / "native/roto/worker.py"

CHILD = r'''
import importlib.util, json, os, sys, time
from pathlib import Path
from PIL import Image
spec=importlib.util.spec_from_file_location("roto_worker",sys.argv[1])
worker=importlib.util.module_from_spec(spec);spec.loader.exec_module(worker)
def mock_analyze(request):
 root=Path(request['directory'])
 if os.environ.get('MOCK_WAIT_CANCEL')=='1':
  deadline=time.monotonic()+8
  while time.monotonic()<deadline and not (root/'cancel').exists():time.sleep(.01)
  if (root/'cancel').exists():
   print(json.dumps({'stage':'cancelled','message':'test cancellation'}),flush=True)
   return
 if os.environ.get('MOCK_SEED_GATE')=='1':
  import torch
  mask=torch.zeros((64,64),device='mps',dtype=torch.bool)
  if request['_seed_gate'](mask,0)=='retry':
   request['_seed_gate'](torch.ones_like(mask),1)
 frames=request['frames']
 for item in frames:
  ordinal=item['frame']; width,height=Image.open(root/item['path']).size
  Image.new('I;16',(width,height),32768).save(root/f'alpha-{ordinal}.png')
  Image.new('L',(width,height),255).save(root/f'seg-{ordinal}.png')
  print(json.dumps({'stage':'frame','frame':ordinal}),flush=True)
 print(json.dumps({'stage':'complete'}),flush=True)
worker.analyze=mock_analyze
raise SystemExit(worker.broker_main())
'''


def exact(stream, count: int) -> bytes:
    result = bytearray()
    while len(result) < count:
        chunk = stream.read(count - len(result))
        if not chunk:
            raise AssertionError("broker closed stdout before the response was complete")
        result.extend(chunk)
    return bytes(result)


def request(frame_count: int = 1) -> bytes:
    width, height = 64, 64
    frames = [
        {
            "ordinal": ordinal,
            "width": width,
            "height": height,
            "rgb_len": width * height * 3,
            "prior_mask_len": 0,
        }
        for ordinal in range(frame_count)
    ]
    header = {
        "protocol": 3,
        "operation": "analyze",
        "token": "0123456789abcdef0123456789abcdef",
        "device": "mps",
        "seed_ordinal": 0,
        "reverse": False,
        "band": 6,
        "refine_only": False,
        "frames": frames,
        "strokes": [],
    }
    encoded = json.dumps(header, separators=(",", ":")).encode()
    return struct.pack(">I", len(encoded)) + encoded + bytes(width * height * 3 * frame_count)


class BrokerStdioLifecycle(unittest.TestCase):
    def run_stub(self, *, wait_cancel: bool = False, seed_gate: bool = False) -> subprocess.Popen:
        self.temp = tempfile.TemporaryDirectory(prefix="roto-stdio-test-")
        self.addCleanup(self.temp.cleanup)
        model = Path(self.temp.name) / "model.pt"
        model.write_bytes(b"test-only model marker")
        environment = os.environ.copy()
        environment["AFS_ROTO_MODEL_RESOURCE"] = str(model)
        if seed_gate:
            environment["MOCK_SEED_GATE"] = "1"
        if wait_cancel:
            environment["MOCK_WAIT_CANCEL"] = "1"
        return subprocess.Popen(
            [sys.executable, "-c", CHILD, str(WORKER)],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            env=environment,
        )

    def collect_response(self, process: subprocess.Popen) -> tuple[dict, bytes]:
        assert process.stdout is not None
        try:
            header_length = struct.unpack(">I", exact(process.stdout, 4))[0]
        except AssertionError as error:
            if process.stdin is not None and not process.stdin.closed:
                process.stdin.close()
            code = process.wait(timeout=15)
            diagnostic = process.stderr.read().decode(errors="replace") if process.stderr else ""
            self.close_process_pipes(process)
            raise AssertionError(f"{error}; child_exit={code}; stderr={diagnostic[-2000:]}") from error
        self.assertGreater(header_length, 0)
        self.assertLessEqual(header_length, 1024 * 1024)
        header = json.loads(exact(process.stdout, header_length))
        self.assertIs(header.get("alpha_ready"), False)
        size = sum(
            frame["alpha16_len"] + frame["selection8_len"]
            for frame in header["frames"]
        )
        return header, exact(process.stdout, size)

    @staticmethod
    def close_process_pipes(process: subprocess.Popen) -> None:
        for stream in (process.stdin, process.stdout, process.stderr):
            if stream is not None and not stream.closed:
                stream.close()

    def finish_success(self, process: subprocess.Popen) -> None:
        assert process.stderr is not None
        code = process.wait(timeout=10)
        diagnostic = process.stderr.read().decode(errors="replace")
        self.close_process_pipes(process)
        self.assertEqual(code, 0, diagnostic)

    def seed_preview(self, process):
        length=struct.unpack(">I",exact(process.stdout,4))[0]
        self.assertLessEqual(length,1024*1024)
        header=json.loads(exact(process.stdout,length))
        self.assertEqual(header['operation'],'seed')
        self.assertEqual(len(exact(process.stdout,header['selection8_len'])),4096)
        return header

    def control(self,process,operation,**fields):
        body=json.dumps({'protocol':3,'operation':operation,'token':'0123456789abcdef0123456789abcdef',**fields},separators=(',',':')).encode()
        process.stdin.write(struct.pack('>I',len(body))+body);process.stdin.flush()

    def test_seed_preview_retry_accept_uses_binary_stdout_during_progress_capture(self):
        process=self.run_stub(seed_gate=True)
        process.stdin.write(request());process.stdin.flush()
        self.assertEqual(self.seed_preview(process)['attempt'],0)
        self.control(process,'seed-decision',attempt=0,decision='retry')
        self.assertEqual(self.seed_preview(process)['attempt'],1)
        self.control(process,'seed-decision',attempt=1,decision='accept')
        header,body=self.collect_response(process)
        self.assertEqual(header['operation'],'complete');self.assertEqual(len(body),4096)
        process.stdin.close();self.finish_success(process)

    def test_wrong_seed_attempt_is_refused_without_completion(self):
        process=self.run_stub(seed_gate=True)
        process.stdin.write(request());process.stdin.flush();self.seed_preview(process)
        self.control(process,'seed-decision',attempt=1,decision='accept')
        process.stdin.close();code=process.wait(timeout=10)
        stdout=process.stdout.read();stderr=process.stderr.read();self.close_process_pipes(process)
        self.assertEqual(code,2);self.assertEqual(stdout,b'');self.assertIn(b'attempt mismatch',stderr)

    def test_cancel_while_waiting_for_seed_decision_exits(self):
        process=self.run_stub(seed_gate=True)
        process.stdin.write(request());process.stdin.flush();self.seed_preview(process)
        self.control(process,'cancel');process.stdin.close();code=process.wait(timeout=10)
        stdout=process.stdout.read();self.close_process_pipes(process)
        self.assertEqual(code,2);self.assertEqual(stdout,b'')

    def test_host_closes_stdin_after_response_without_python_abort(self):
        process = self.run_stub()
        assert process.stdin is not None
        payload = request()
        # Split the header and raster over many writes to exercise exact-read
        # loops instead of relying on BufferedReader read-ahead behavior.
        for offset in range(0, len(payload), 257):
            process.stdin.write(payload[offset : offset + 257])
            process.stdin.flush()
        header, body = self.collect_response(process)
        self.assertEqual(header["operation"], "complete")
        self.assertEqual([frame["ordinal"] for frame in header["frames"]], [0])
        self.assertEqual(header["frames"][0]["alpha16_len"], 0)
        self.assertEqual(header["frames"][0]["selection8_len"], 64 * 64)
        self.assertEqual(len(body), 64 * 64)
        process.stdin.close()
        self.finish_success(process)

    def test_cpu_device_request_is_rejected_before_analysis(self):
        process = self.run_stub()
        assert process.stdin is not None and process.stdout is not None
        payload = request()
        header_length = struct.unpack(">I", payload[:4])[0]
        header = json.loads(payload[4 : 4 + header_length])
        header["device"] = "cpu"
        encoded = json.dumps(header, separators=(",", ":")).encode()
        invalid_payload = struct.pack(">I", len(encoded)) + encoded + payload[4 + header_length :]
        stdout, stderr = process.communicate(invalid_payload, timeout=10)
        self.assertEqual(process.returncode, 2)
        self.assertEqual(stdout, b"")
        self.assertIn(b"GPU device", stderr)

    def test_malformed_cancel_record_is_bounded_and_clean(self):
        process = self.run_stub()
        assert process.stdin is not None
        payload = request()
        process.stdin.write(payload)
        process.stdin.flush()
        # The stub finishes quickly. An invalid control after the request is
        # either rejected by the watcher or arrives after its normal EOF; in
        # both cases the response/exit must remain bounded and non-crashing.
        process.stdin.write(struct.pack(">I", 1) + b"{")
        process.stdin.flush()
        header, body = self.collect_response(process)
        self.assertEqual(header["operation"], "complete")
        self.assertEqual(len(body), 64 * 64)
        process.stdin.close()
        self.finish_success(process)

    def test_valid_cancel_record_during_inference_exits_without_abort(self):
        process = self.run_stub(wait_cancel=True)
        assert process.stdin is not None and process.stderr is not None
        payload = request()
        for offset in range(0, len(payload), 257):
            process.stdin.write(payload[offset : offset + 257])
            process.stdin.flush()
        process.stdin.write(
            struct.pack(">I", len(json.dumps({
                "protocol": 3,
                "operation": "cancel",
                "token": "0123456789abcdef0123456789abcdef",
            }, separators=(",", ":")).encode()))
            + json.dumps({
                "protocol": 3,
                "operation": "cancel",
                "token": "0123456789abcdef0123456789abcdef",
            }, separators=(",", ":")).encode()
        )
        process.stdin.flush()
        process.stdin.close()
        code = process.wait(timeout=10)
        diagnostic = process.stderr.read().decode(errors="replace")
        self.close_process_pipes(process)
        self.assertEqual(code, 2, diagnostic)
        self.assertIn("Roto broker failed: ValueError: Roto analysis stopped", diagnostic)


if __name__ == "__main__":
    unittest.main()
