#!/usr/bin/env python3
"""Build a private, model-free Windows CUDA runtime from an isolated build venv.

No package installation and no weights download happen here. Provision the venv
from a complete hash-locked requirements file first; artists never need Python.
The output is deliberately unqualified until real CUDA acceptance and enrollment.
"""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import platform
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]


def build(python, output):
    if sys.platform != "win32" or platform.machine().lower() not in ("amd64", "x86_64"):
        raise ValueError("Build the CUDA executable on Windows x64; cross-freezing is unsupported")
    if output.exists() or output.is_symlink():
        raise ValueError("Preserving existing output; choose a new build directory")
    from flux_cuda_worker import VERSIONS
    code = ("import sys,json,importlib.metadata as m;"
            "print(json.dumps({'isolated':sys.prefix!=sys.base_prefix,"
            "'python':list(sys.version_info[:2]),'prefix':sys.prefix,'base_prefix':sys.base_prefix,'versions':{k:m.version(k) for k in "
            + repr(list(VERSIONS) + ["pyinstaller"]) + "}}))")
    facts = json.loads(subprocess.check_output([str(python), "-I", "-c", code], text=True))
    if not facts["isolated"] or facts["python"] != [3, 12]:
        raise ValueError("Provide an isolated CPython3.12 Windows build venv")
    if facts["versions"] != {**VERSIONS, "pyinstaller": "6.22.3"}:
        raise ValueError("Build dependencies differ from pinned CUDA versions")
    output.mkdir(parents=True)
    worker = ROOT / "tools/generation/flux_cuda_worker.py"
    catalog = ROOT / "native/runtime-distribution/flux-cuda-model.json"
    entry = ROOT / "tools/generation/flux_cuda_entry.py"
    args = [str(python), "-I", "-m", "PyInstaller", "--noconfirm", "--clean", "--onedir",
            "--name", "afs-flux-cuda", "--distpath", str(output / "dist"),
            "--workpath", str(output / "work"), "--specpath", str(output / "spec"),
            "--paths", str(worker.parent), "--add-data", str(catalog) + ";.",
            "--copy-metadata", "torch", "--copy-metadata", "diffusers",
            "--copy-metadata", "transformers", "--copy-metadata", "accelerate",
            "--copy-metadata", "kernels", "--collect-data", "kernels",
            "--copy-metadata", "numpy", "--copy-metadata", "pillow",
            "--collect-all", "diffusers", "--collect-all", "transformers",
            "--exclude-module", "tensorflow", "--exclude-module", "jax",
            "--exclude-module", "flax", "--exclude-module", "pytest", str(entry)]
    subprocess.run(args, check=True)
    package = output / "dist/afs-flux-cuda"
    notice_code = ("import importlib.metadata as m,json;print(json.dumps(["
                   "{'name':d.metadata.get('Name','dependency'),'version':d.version,"
                   "'files':[str(d.locate_file(f)) for f in (d.files or ()) "
                   "if '.dist-info/' in str(f).replace(chr(92),'/') and "
                   "any(x in str(f).lower() for x in ('license','notice','copying'))]}"
                   " for d in m.distributions()]))")
    notices = json.loads(subprocess.check_output([str(python), "-I", "-c", notice_code], text=True))
    for row in notices:
        for index, name in enumerate(row["files"]):
            source = Path(name).resolve(strict=True)
            if not source.is_relative_to(Path(facts["prefix"]).resolve()) or not source.is_file():
                raise ValueError("Dependency notice escapes the isolated environment")
            label = row["name"] + "-" + row["version"]
            if any(c in label for c in ('/', '\\', ':')):
                raise ValueError("Unsafe dependency notice name")
            destination = package / "licenses" / label / (str(index) + "-" + source.name)
            destination.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(source, destination)
    python_license = Path(facts["base_prefix"]) / "LICENSE.txt"
    if not python_license.is_file():
        raise ValueError("The Python redistribution license must be present")
    (package / "licenses/Python").mkdir(parents=True)
    shutil.copy2(python_license, package / "licenses/Python/LICENSE.txt")
    files = []
    for path in sorted(package.rglob("*")):
        if path.is_symlink() or getattr(path.lstat(), "st_file_attributes", 0) & 0x400:
            raise ValueError("Runtime links/reparse points refused")
        if not path.is_file():
            continue
        if path.suffix.lower() in {".safetensors", ".pt", ".pth", ".onnx", ".ckpt", ".gguf", ".npz", ".npy", ".bin"} and path.name != "distutils-precedence.pth":
            raise ValueError("Model/test weight-like data must not ship: " + path.name)
        with path.open("rb") as stream:
            digest = hashlib.file_digest(stream, "sha256").hexdigest()
        files.append({"path": path.relative_to(package).as_posix(),
                      "bytes": path.stat().st_size, "sha256": digest})
    if not 1 <= len(files) <= 32768 or sum(f["bytes"] for f in files) > 12 * 2**30:
        raise ValueError("Frozen runtime exceeds file/size bounds")
    manifest = {"format": "aetherflow.frozen-flux-cuda-runtime", "version": 1,
                "platform": "win32", "architecture": "x86_64", "files": files,
                "dependencies": facts["versions"], "models_included": False}
    (package / "runtime-inventory.json").write_text(json.dumps(manifest, indent=2) + "\n")
    digest = hashlib.sha256(json.dumps(files, sort_keys=True, separators=(",", ":")).encode()).hexdigest()
    package_manifest = {"format": "aetherflow.generation-runtime", "version": 1,
                        "platform": "win32", "backend": "torch-cuda",
                        "worker_sha256": hashlib.sha256((package / "afs-flux-cuda.exe").read_bytes()).hexdigest(),
                        "adapter_source_sha256": hashlib.sha256(worker.read_bytes()).hexdigest(),
                        "runtime_identity_sha256": digest, "models_included": False,
                        "operations": {"image_generate": {"accepted": False,
                            "gpu_required": True, "backends": ["cuda"], "validated_shapes": []}},
                        "qualification": "not run; requires real Windows CUDA GPU evidence and source enrollment"}
    (package / "package.json").write_text(json.dumps(package_manifest, indent=2) + "\n")
    # A complete dependency build inventory stays alongside the unqualified
    # output; the downloadable package has explicit redistribution notices.
    freeze = subprocess.check_output([str(python), "-I", "-m", "pip", "freeze", "--all"], text=True)
    (output / "build-environment.txt").write_text(freeze)
    shutil.copy2(ROOT / "tools/generation/requirements-flux-cuda-windows.in", output)
    shutil.copy2(ROOT / "tools/generation/requirements-flux-cuda-windows.lock", output)
    return package_manifest


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--python", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    print(json.dumps(build(args.python.resolve(strict=True), args.output.absolute()), indent=2))


if __name__ == "__main__":
    main()
