"""Bounded Windows/DX12 qualification. Studio and native 3D tests are separate."""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import statistics
import subprocess
import tempfile
import time

from source_inventory import source_paths
from verify_png import verify

ROOT = Path(__file__).resolve().parents[1]
TARGET = ROOT / "target/x86_64-pc-windows-msvc/release"


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def check(condition, reason):
    if not condition:
        raise RuntimeError(reason)


def stats(values):
    values = sorted(values)
    return {"n": len(values), "median": statistics.median(values),
            "p95": values[math.ceil(0.95 * len(values)) - 1], "max": max(values)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin-dir", type=Path, default=TARGET)
    args = parser.parse_args()
    check(__debug__, "Run without Python -O so the independent PNG assertions are active")
    binaries = args.bin_dir.resolve(strict=True)
    base = ROOT / "out/windows-gpu"
    base.mkdir(parents=True, exist_ok=True)
    out = Path(tempfile.mkdtemp(dir=base))
    print(out, flush=True)
    profile = out / "profile"
    profile.mkdir()
    (profile / ".aetherflow-local-test-profile").write_bytes(b"AetherFlow local test profile v1\n")
    env = dict(os.environ, AETHERFLOW_GPU_BACKEND="dx12", AETHERFLOW_REQUIRE_NVIDIA="1",
               AETHERFLOW_LOCAL_TEST_PROFILE=str(profile))
    env.pop("AETHERFLOW_EFFECTS_BUNDLE", None)
    report = dict(status="running", os=platform.platform(), arch=platform.machine(),
                  scope="FP32 verifier, production PNG sequence, synchronous stress and soak",
                  studio="separate", scene_3d="separate", commands=[])

    def run(name, exe, *arguments):
        print(name, flush=True)
        cmd = [str(binaries / (exe + ".exe")), *map(str, arguments)]
        start = time.monotonic()
        result = subprocess.run(cmd, cwd=out, capture_output=True, env=env, timeout=300)
        (out / (name + ".json")).write_bytes(result.stdout)
        (out / (name + ".log")).write_bytes(result.stderr)
        report["commands"].append(dict(name=name, argv=cmd, exit=result.returncode,
                                       seconds=round(time.monotonic() - start, 3)))
        check(result.returncode == 0, f"{name}: {result.stderr[-1200:].decode(errors='replace')}")
        return json.loads(result.stdout)

    try:
        inventory = {p.relative_to(ROOT).as_posix(): sha(p) for p in source_paths(ROOT)}
        report["source_sha256"] = hashlib.sha256(json.dumps(inventory, sort_keys=True).encode()).hexdigest()
        report["source_count"] = len(inventory)
        (out / "source.json").write_text(json.dumps(inventory, indent=2), encoding="utf-8")
        report["binary_sha256"] = {p.name: sha(p) for p in sorted(binaries.glob("*.exe"))}
        info = run("diagnostics", "afs-diagnostics")["selected_adapter"]
        report["adapter"] = info
        check(info.get("vendor_id") == 0x10de and info.get("backend") == "Dx12"
              and info.get("device_type") in ("DiscreteGpu", "IntegratedGpu"), "NVIDIA DX12 required")
        frames = out / "frames"
        result = run("correctness", "afs-gpu", "verify", frames)
        adapter = result["adapter"]["adapter"]
        check(info["name"] in adapter and "backend: Dx12" in adapter, "production adapter mismatch")
        check(result["status"] == "pass" and len(result["cases"]) >= 164, "incomplete verifier")
        report["correctness_cases"] = len(result["cases"])
        report["fp32_max_abs"] = max(c["diff"]["max_abs"] for c in result["cases"])
        report["rgba8_changed_channels"] = sum(c["diff"]["rgba8_changed_channels"] for c in result["cases"])
        report["device_injection"] = result["failures"]["device_messages"]
        check(report["fp32_max_abs"] <= 1e-6 and not report["rgba8_changed_channels"], "pixel mismatch")
        verify(frames)
        hashes = {}
        for i in [0, 6, 12, 23]:
            gpu = frames / f"stress-{i:04}-gpu.png"
            check(gpu.read_bytes() == (frames / f"stress-{i:04}-cpu.png").read_bytes(),
                  f"stress PNG mismatch at frame {i}")
            hashes[i] = sha(gpu)
        check(len(set(hashes.values())) >= 3, "stress animation is static")
        report["stress_png_sha256"] = hashes
        del result
        sequence = out / "sequence"
        run("export", "afs", "sequence", ROOT / "examples/two-solids.json",
            "--frames", "0:23", "--output", sequence)
        check(len(list(sequence.glob("frame-*.png"))) == 24, "incomplete PNG sequence")
        selected = out / "selected"
        selected.mkdir()
        for frame in [0, 6, 12, 23]:
            (selected / f"frame-{frame:04}.png").write_bytes(
                (sequence / f"frame-{frame:06}.png").read_bytes())
        verify(selected)
        report["production_export_frames"] = 24
        for mode in ("cold", "warm"):
            samples = run(mode, "afs-gpu", "bench", "stress", mode, out / f"{mode}.png")["samples"]
            report[mode] = dict(render_readback_ms=stats(s["gpu"]["total_ms"] for s in samples),
                                export_ms=stats(s["gpu_export_ms"] for s in samples),
                                first_from_entry_ms=samples[0]["first_completed_since_entry_ms"],
                                resource_bytes=max(s["gpu"]["explicit_gpu_resource_bytes"] for s in samples),
                                readback_bytes=max(s["gpu"]["cpu_readback_bytes"] for s in samples))
        soak = run("soak", "afs-gpu", "soak")
        report["soak"] = {k: soak[k] for k in ("completed_frames", "duration_ms", "device_errors")}
        report["soak"]["render_readback_ms"] = stats(soak["completed_render_ms"])
        check(soak["status"] == "pass" and soak["duration_ms"] >= 60000 and not soak["device_errors"],
              "soak failed")
        report["status"] = "pass"
    except Exception as exc:
        report.update(status="fail", error=str(exc))
        raise
    finally:
        (out / "report.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
        print(report["status"], flush=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
