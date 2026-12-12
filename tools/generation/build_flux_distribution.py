#!/usr/bin/env python3
"""Developer-only frozen MLX runtime builder; model weights are never packaged."""
from __future__ import annotations
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import plistlib

ROOT = Path(__file__).resolve().parents[2]
SOURCES = ("flux_node_worker.py", "storyboard_flux.py", "lineart_pilot.py", "flux_image_output.py")

def sha(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--python", type=Path, required=True)
    parser.add_argument("--build-tools", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--allow-ad-hoc", action="store_true", help="also finalize an explicitly unnotarized development archive")
    args=parser.parse_args()
    output=args.output.resolve()
    if output.exists():raise SystemExit("Preserving existing runtime build output")
    output.mkdir(parents=True)
    command=[str(args.python),"-m","PyInstaller","--noconfirm","--clean","--onedir","--name","python","--distpath",str(output/"dist"),"--workpath",str(output/"work"),"--specpath",str(output/"spec"),"--additional-hooks-dir",str(ROOT/"tools/generation/pyinstaller_hooks")]
    for module in ("mflux","mlx","transformers","tokenizers","safetensors","PIL","numpy","psutil","huggingface_hub"):
        command += ["--collect-all",module]
    for package in ("mflux","mlx","mlx-metal","transformers","huggingface-hub","safetensors","tokenizers"):
        command += ["--copy-metadata",package]
    for module in ("tensorflow","jax","flax","matplotlib","IPython","pytest","cv2","torchvision","torchaudio","torch"):
        command += ["--exclude-module",module]
    for name in SOURCES: command += ["--add-data",f"{ROOT/'tools/generation'/name}:sources"]
    command.append(str(ROOT/"tools/generation/frozen_flux_runtime.py"))
    environment=dict(os.environ,PYTHONPATH=str(args.build_tools.resolve()),PYINSTALLER_CONFIG_DIR=str(output/"pyinstaller-config"),PYTHONDONTWRITEBYTECODE="1")
    subprocess.run(command,env=environment,check=True)
    package=output/"package"
    package.mkdir()
    app=package/"AetherFlowFluxRuntime.app"
    launcher=app/"Contents/MacOS"
    launcher.parent.mkdir(parents=True)
    shutil.copytree(output/"dist/python",launcher,symlinks=False)
    (launcher/"python").rename(launcher/"afs-flux-runtime")
    (app/"Contents/Info.plist").write_bytes(plistlib.dumps(dict(CFBundleIdentifier="org.aetherflow.FluxRuntime",CFBundleName="AetherFlow FLUX Runtime",CFBundleExecutable="afs-flux-runtime",CFBundlePackageType="APPL",CFBundleVersion="1.0.0",CFBundleShortVersionString="1.0.0",LSMinimumSystemVersion="13.0")))
    # Flattened dylib aliases load from _internal; Metal resolves the kernel
    # library beside libmlx.dylib, so preserve that adjacent resource too.
    shutil.copy2(launcher/"_internal/mlx/lib/mlx.metallib", launcher/"_internal/mlx.metallib")
    (package/"pyvenv.cfg").write_text("aetherflow-frozen-mflux-runtime = 1\n")
    # Preserve license notices for every installed dependency; no code/model
    # files are copied from the provisioning environment by this notice step.
    notice_code="""import importlib.metadata as m,json;print(json.dumps([{'name':d.metadata.get('Name','unknown'),'version':d.version,'files':[str(d.locate_file(f)) for f in (d.files or ()) if ('license' in str(f).lower() or 'notice' in str(f).lower()) and '.dist-info/' in str(f)]} for d in m.distributions()]))"""
    notices=json.loads(subprocess.check_output([str(args.python),"-c",notice_code],text=True))
    for row in notices:
        for index,name in enumerate(row["files"]):
            source=Path(name)
            if source.is_file():
                target=package/"licenses"/(row["name"]+"-"+row["version"])/(str(index)+"-"+source.name)
                target.parent.mkdir(parents=True,exist_ok=True);shutil.copy2(source,target)
    for path in package.rglob("*"):
        if path.is_file() and path.suffix.lower() in (".safetensors", ".pt", ".pth", ".ckpt", ".gguf"):
            path.unlink()
    from normalize_flux_app import normalize
    normalize(package)
    if args.allow_ad_hoc:
        from package_flux_distribution import finalize
        finalize(package, output, allow_ad_hoc=True)
    else:
        print(json.dumps(dict(package=str(package),app=str(package/"AetherFlowFluxRuntime.app"),models_included=False,qualification="ad-hoc staging only; sign, notarize and staple before finalizing release assets")))

if __name__=="__main__":main()
