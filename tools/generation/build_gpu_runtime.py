"""Build an HDRI-only GPU generation runtime into a caller-selected private directory.

This builder never copies model weights. The app provisions the model tree separately.
"""
from __future__ import annotations

import argparse
import hashlib
import importlib.metadata as metadata
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys

SUPPORTED_WORKER_SHA256 = "560a5b22b4b6cece83339e918e487fe652a9c2076f3d8ec02d230a24951125eb"
SUPPORTED_PANORAMA_SHA256 = "5397866cdac6a956a29c4ad20c93a8e0bec1ccc3d9a111c2e9319fa23f9667cb"


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def package_manifest(worker: Path, executable: Path, platform_name: str) -> dict:
    source_matches = (
        sha256(worker) == SUPPORTED_WORKER_SHA256
        and sha256(worker.with_name("panorama.py")) == SUPPORTED_PANORAMA_SHA256
    )
    macos = platform_name == "darwin" and source_matches
    return {
        "format": "aetherflow.generation-runtime",
        "version": 1,
        "platform": platform_name,
        "adapter_source_sha256": sha256(worker),
        "adapter_sources": {
            "worker.py": sha256(worker),
            "panorama.py": sha256(worker.with_name("panorama.py")),
        },
        "worker_sha256": sha256(executable),
        "operations": {
            "hdri_generate": {
                "accepted": macos,
                "gpu_required": True,
                "backends": ["mps"] if macos else [],
                "quality": "research",
            },
            "image_generate": {
                "accepted": False,
                "gpu_required": True,
                "backends": [],
            },
        },
    }


def write_notices(output: Path, distributions=None) -> dict:
    """Copy installed dependency notices beneath this build's output only."""
    if distributions is None:
        distributions = metadata.distributions()
    notice_root = output / "notices"
    notice_root.mkdir(parents=True, exist_ok=True)
    inventory = {}
    for distribution in distributions:
        name = distribution.metadata.get("Name", "unknown")
        safe_name = re.sub(r"[^A-Za-z0-9._-]+", "_", name) or "unknown"
        selected = []
        for entry in distribution.files or ():
            if not any(part.lower().startswith(("license", "copying", "notice")) for part in entry.parts):
                continue
            source = Path(distribution.locate_file(entry))
            if not source.is_file():
                continue
            safe_parts = ["parent" if part in ("", ".", "..") else part for part in entry.parts]
            target = notice_root / safe_name / Path(*safe_parts)
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source, target)
            selected.append(str(target.relative_to(output)))
        inventory[name] = {"version": distribution.version, "files": selected}
    (output / "notice-inventory.json").write_text(json.dumps(inventory, indent=2) + "\n", encoding="utf-8")
    return inventory


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    output = args.output.resolve()
    if output.exists():
        raise SystemExit(f"Refusing to replace existing output: {output}")
    source = Path(__file__).resolve().parents[2]
    worker = source / "native/generation/worker.py"
    panorama = source / "native/generation/panorama.py"
    if sha256(worker) != SUPPORTED_WORKER_SHA256 or sha256(panorama) != SUPPORTED_PANORAMA_SHA256:
        raise SystemExit("Worker source is not the native-validated HDRI GPU implementation")
    output.mkdir(parents=True, exist_ok=False)
    work = output / "work"
    dist = output
    env = dict(
        os.environ,
        PYTORCH_ENABLE_MPS_FALLBACK="0",
        PYINSTALLER_CONFIG_DIR=str(output / "pyinstaller-config"),
        HF_HUB_OFFLINE="1",
        PYTHONDONTWRITEBYTECODE="1",
    )
    subprocess.run(
        [
            sys.executable,
            "-m",
            "PyInstaller",
            "--noconfirm",
            "--onedir",
            "--name",
            "afs-generation",
            "--distpath",
            str(dist),
            "--workpath",
            str(work),
            "--specpath",
            str(output),
            "--paths",
            str(worker.parent),
            "--hidden-import",
            "panorama",
            "--exclude-module",
            "diffusers",
            "--exclude-module",
            "transformers",
            "--exclude-module",
            "tokenizers",
            "--exclude-module",
            "jinja2",
            "--exclude-module",
            "accelerate",
            "--exclude-module",
            "safetensors",
            "--exclude-module",
            "tensorflow",
            "--exclude-module",
            "jax",
            "--exclude-module",
            "flax",
            "--exclude-module",
            "matplotlib",
            "--exclude-module",
            "IPython",
            str(worker),
        ],
        cwd=source,
        env=env,
        check=True,
    )
    runtime = output / "afs-generation"
    executable = runtime / ("afs-generation.exe" if sys.platform == "win32" else "afs-generation")
    if not executable.is_file():
        raise SystemExit("PyInstaller did not produce the expected worker")
    (output / "dependencies.json").write_text(
        json.dumps(
            {
                distribution.metadata["Name"]: {
                    "version": distribution.version,
                    "license": distribution.metadata.get("License"),
                    "source": distribution.metadata.get("Home-page"),
                }
                for distribution in metadata.distributions()
                if distribution.metadata.get("Name")
            },
            indent=2,
        )
        + "\n",
        encoding="utf-8",
    )
    write_notices(output)
    manifest = package_manifest(worker, executable, sys.platform)
    (output / "package.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    print(output)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
