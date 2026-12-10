"""Offline builder for a private combined Python runtime candidate.

The source-compatible HDRI operation retains its existing manifest rule;
image generation stays unaccepted. This builder does not provision or copy
model weights and is not evidence of native runtime behavior.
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

SUPPORTED_HDRI_WORKER_SHA256 = "560a5b22b4b6cece83339e918e487fe652a9c2076f3d8ec02d230a24951125eb"
SUPPORTED_PANORAMA_SHA256 = "5397866cdac6a956a29c4ad20c93a8e0bec1ccc3d9a111c2e9319fa23f9667cb"
MODULES = (
    "generation_dispatcher", "image_worker", "hdri_worker", "panorama",
    "staged_zimage", "staged_components", "staged_transformer_blocks", "staged_text_encoder",
    "transformer_block_cache", "diagnostic_stream_controller", "lazy_safetensors",
    "verified_inventory", "zimage_guard",
)
COLLECT = (
    "torch", "diffusers", "transformers", "accelerate", "safetensors",
    "tokenizers", "jinja2", "PIL", "psutil", "numpy", "cv2",
)
EXCLUDE = ("tensorflow", "jax", "flax", "matplotlib", "IPython")
PYINSTALLER_HOOK = "hook-transformers.models.py"

# Immutable V7/Main source pins. Image remains unaccepted regardless of these checks.
EXPECTED_NATIVE_SHA256 = {
    'diagnostic_stream_controller.py': '23c3bb033fc5bbc6771ad635e2da601d2686695a6053e5be0a09e899a4ed0753',
    'generation_dispatcher.py': 'f359a773aaf302a486c6b7be1dc1aa2b67b928b494693c64d2315c331b6ec984',
    'hdri_worker.py': '560a5b22b4b6cece83339e918e487fe652a9c2076f3d8ec02d230a24951125eb',
    'image_worker.py': '89e8a5e3bff8db601724ce98cc6548eb6d87f2e8b1f5b0677f421e37f07f51fe',
    'lazy_safetensors.py': '4acfdbd17d19d288a9be3fade5feb4d04a4a1fc794125e0eb31967349639305d',
    'panorama.py': '5397866cdac6a956a29c4ad20c93a8e0bec1ccc3d9a111c2e9319fa23f9667cb',
    'staged_components.py': 'f6067e2de2d40a75caddf1e2ae2e6ce7e9cb4993e6724cc5da998792bc5f7922',
    'staged_text_encoder.py': '3eeef6e1ce04c5c81ee3b98d491889f333fd40a684d9f520fc40bbad307d9188',
    'staged_transformer_blocks.py': 'fc8243b38744d09e89e797a95968b3f31a5a747683e999a42a6d91aeb6bbe651',
    'staged_zimage.py': 'fcf7e4e8558bfd756a6aa26e80516ba3bd895ce48670f3e9df788561837ed14e',
    'transformer_block_cache.py': 'ab67ffb3630100131becb3507e0fd0df5cf27b8a2d578fd881505c1593a2deb2',
    'verified_inventory.py': '3d5764bdc4635f51a551c4221b03f3253d098f6b57de7ff11d9a271ba3c49029',
    'worker.py': '560a5b22b4b6cece83339e918e487fe652a9c2076f3d8ec02d230a24951125eb',
    'zimage_guard.py': '13d271113166d00b84be7cf99a95e6aeefc5321de51ec3aa9f0a0e28bd947705',
}

def validate_v7_source_closure(source: Path) -> dict[str, str]:
    """Require the exact pinned adapter sources before packaging a candidate."""
    observed = {}
    for name, expected in EXPECTED_NATIVE_SHA256.items():
        path = source / name
        if not path.is_file() or path.is_symlink() or sha256(path) != expected:
            raise ValueError(f"generation source pin mismatch: {name}")
        observed[name] = expected
    return observed


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def package_manifest(dispatcher: Path, hdri_worker: Path, panorama: Path,
                     executable: Path, *, platform_name: str,
                     adapter_sources: dict[str, str]) -> dict:
    hdri_sources_match = (
        sha256(hdri_worker) == SUPPORTED_HDRI_WORKER_SHA256
        and sha256(panorama) == SUPPORTED_PANORAMA_SHA256
    )
    hdri_accepted = platform_name == "darwin" and hdri_sources_match
    return {
        "format": "aetherflow.generation-runtime",
        "version": 1,
        "platform": platform_name,
        "adapter_source_sha256": sha256(dispatcher),
        "adapter_sources": dict(sorted(adapter_sources.items())),
        "worker_sha256": sha256(executable),
        "operations": {
            "hdri_generate": {"accepted": hdri_accepted, "gpu_required": True,
                               "backends": ["mps"] if hdri_accepted else [],
                               "quality": "research"},
            "image_generate": {
                # Remains false until separate native-runtime and Studio gates are reviewed.
                "accepted": False,
                "gpu_required": True,
                "backends": ["mps"] if platform_name == "darwin" else [],
                "validated_shapes": [{"width": 128, "height": 128}, {"width": 512, "height": 512}],
            },
        },
    }


def _fresh_output(path: Path) -> Path:
    output = Path(os.path.abspath(path))
    cursor = Path(output.anchor)
    for part in output.parts[1:]:
        cursor = cursor / part
        if cursor.is_symlink():
            raise SystemExit(f"Refusing symlink output path component: {cursor}")
    if output.exists():
        raise SystemExit(f"Refusing to replace existing output: {output}")
    if not output.parent.is_dir():
        raise SystemExit(f"Output parent must already exist: {output.parent}")
    return output


def _distribution_inventory() -> dict:
    result = {}
    for distribution in metadata.distributions():
        name = distribution.metadata.get("Name")
        if name:
            result[name] = {
                "version": distribution.version,
                "license": distribution.metadata.get("License"),
                "source": distribution.metadata.get("Home-page"),
            }
    return dict(sorted(result.items()))


def write_notices(output: Path) -> dict:
    notice_root = output / "notices"
    notice_root.mkdir(parents=True, exist_ok=True)
    inventory = {}
    for distribution in metadata.distributions():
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


def main(argv=None) -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args(argv)
    output = _fresh_output(args.output)
    source = Path(__file__).resolve().parents[2] / "native" / "generation"
    worker = source / "generation_dispatcher.py"
    hdri_worker = source / "hdri_worker.py"
    panorama = source / "panorama.py"
    try:
        source_hashes = validate_v7_source_closure(source)
    except ValueError as error:
        raise SystemExit(str(error)) from error
    if not all(path.is_file() for path in (worker, hdri_worker, panorama, source / "image_worker.py")):
        raise SystemExit("One or more generation worker sources are missing")

    hooks = Path(__file__).resolve().parent / "pyinstaller_hooks"
    hook_file = hooks / PYINSTALLER_HOOK
    if not hooks.is_dir() or hook_file.is_symlink() or not hook_file.is_file():
        raise SystemExit("Transformers filesystem-import hook is missing or unsafe")

    output.mkdir(mode=0o700, parents=False, exist_ok=False)
    work = output / "work"
    env = dict(
        os.environ,
        PYTORCH_ENABLE_MPS_FALLBACK="0",
        PYINSTALLER_CONFIG_DIR=str(output / "pyinstaller-config"),
        HF_HUB_OFFLINE="1",
        TRANSFORMERS_OFFLINE="1",
        PIP_NO_INDEX="1",
        PYTHONDONTWRITEBYTECODE="1",
    )
    command = [
        sys.executable, "-m", "PyInstaller", "--noconfirm", "--onedir",
        "--name", "afs-generation", "--distpath", str(output),
        "--workpath", str(work), "--specpath", str(output),
        "--additional-hooks-dir", str(hooks),
        "--paths", str(source), "--hidden-import", "PIL.Image",
        "--hidden-import", "cv2",
    ]
    for module in MODULES:
        command.extend(("--hidden-import", module))
    for module in COLLECT:
        command.extend(("--collect-all", module))
    for module in EXCLUDE:
        command.extend(("--exclude-module", module))
    command.append(str(worker))
    subprocess.run(command, cwd=source, env=env, check=True)

    runtime = output / "afs-generation"
    executable = runtime / ("afs-generation.exe" if sys.platform == "win32" else "afs-generation")
    if not executable.is_file() or executable.is_symlink():
        raise SystemExit("PyInstaller did not produce a regular generation worker")
    sources = {f"{name}": digest for name, digest in sorted(source_hashes.items())}
    (output / "dependencies.json").write_text(json.dumps(_distribution_inventory(), indent=2) + "\n", encoding="utf-8")
    write_notices(output)
    manifest = package_manifest(worker, hdri_worker, panorama, executable, platform_name=(
        "darwin" if sys.platform == "darwin" else "win32" if sys.platform == "win32" else "linux"
    ), adapter_sources=sources)
    manifest["build_sources"] = {
        f"tools/generation/pyinstaller_hooks/{PYINSTALLER_HOOK}": sha256(hook_file)
    }
    (output / "package.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    print(output)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
