#!/usr/bin/env python3
"""Real-GPU acceptance for a private Windows worker, separate from unit tests.

Without independently reviewed expected image hashes this records a candidate,
never qualification. No native artifact is enrolled or published by this tool.
"""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys


def invoke(worker, args, request=None):
    result = subprocess.run([str(worker), *map(str, args)], input=request,
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                            timeout=600)
    if len(result.stdout) > 2**20 or len(result.stderr) > 2**20:
        raise ValueError("Worker transcript exceeds1MiB")
    events = [json.loads(line) for line in result.stdout.splitlines()]
    if result.returncode or any("error" in event for event in events):
        raise ValueError("CUDA worker failed: " + str(events[-1:] or result.returncode))
    return events[-1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--worker", type=Path, required=True)
    parser.add_argument("--worker-sha256", required=True)
    parser.add_argument("--models", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--expected-images", type=Path,
                        help="independently reviewed JSON mapping128x128/512x512 to SHA256")
    args = parser.parse_args()
    if sys.platform != "win32":
        parser.error("Actual Windows CUDA hardware is required")
    worker = args.worker.resolve(strict=True)
    if hashlib.sha256(worker.read_bytes()).hexdigest() != args.worker_sha256:
        parser.error("Worker SHA256 differs from explicitly supplied artifact")
    output = args.output.absolute()
    if output.exists():
        parser.error("Choose a new output directory")
    output.mkdir(parents=True)
    probe = invoke(worker, ["--probe"])["probe"]
    if probe["status"] != "probe_passed" or not probe["quantization_matches"] or not probe["matrix_matches"]:
        raise ValueError("Native CUDA operator probe failed")
    expected = json.loads(args.expected_images.read_text()) if args.expected_images else None
    jobs = []
    for size in (128, 512):
        hashes = []
        for run in ("cold", "repeat"):
            directory = output / f"{size}-{run}"
            request = {"version": 1, "kind": "image_generate", "prompt": "A red cube on a blue table",
                       "seed": 1, "width": size, "height": size}
            event = invoke(worker, [args.models.resolve(strict=True), directory],
                           json.dumps(request).encode() + b"\n")["result"]
            if event["backend"] != "torch-cuda" or event["compute_devices"] != ["cuda:0"] or not event["cpu_image_conversion_forbidden"]:
                raise ValueError("Inference did not retain strict GPU placement")
            from PIL import Image
            path = directory / "result.png"
            with Image.open(path) as image:
                image.load()
                if image.size != (size, size) or image.mode != "RGB":
                    raise ValueError("Unexpected model output")
            digest = hashlib.sha256(path.read_bytes()).hexdigest()
            hashes.append(digest)
            jobs.append({"width": size, "height": size, "run": run,
                         "png_sha256": digest, "result": event})
        if len(set(hashes)) != 1:
            raise ValueError("Same pinned seed/runtime produced different repeat output")
        if expected is not None and expected.get(f"{size}x{size}") != hashes[0]:
            raise ValueError("Output differs from independent accepted baseline")
    receipt = {"format": "aetherflow.flux-cuda-acceptance.v1", "platform": "win32",
               "qualified": expected is not None, "cuda_required": True, "cpu_fallback": False,
               "worker_sha256": args.worker_sha256, "probe": probe, "jobs": jobs,
               "scope": "GPU operator math, actual model inference, placement and repeat bytes; not artistic quality",
               "enrolled_artifact": False}
    (output / "acceptance.json").write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps({"qualified": receipt["qualified"], "receipt": str(output / "acceptance.json")}))


if __name__ == "__main__":
    main()
