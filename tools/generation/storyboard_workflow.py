"""Plan a vertical storyboard and optionally illustrate it offline on the configured local model library."""
import argparse
import fcntl
import io
import json
import os
from pathlib import Path
import signal
import struct
import subprocess
import sys
import tempfile

from lineart_pilot import ROOT, VOLUME, hash_file, publish_png, read_file, require_store
from storyboard_flux import PROFILE, PYTHON
from storyboard_pilot import PILOT, PROJECT, render
from storyboard_motion import motion
from storyboard_studio_prompt import plan
from storyboard_studio_writer import write_board


def read_references(paths, staging):
    if len(paths) > 2:
        raise ValueError("Use at most two PNG references")
    from PIL import Image, ImageCms

    refs = []
    for index, path in enumerate(paths, 1):
        if path.suffix.casefold() != ".png":
            raise ValueError("Storyboard references must be opaque sRGB PNGs")
        data = read_file(path.resolve(strict=True))
        if len(data) < 33 or data[:16] != b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR":
            raise ValueError("Storyboard references must be PNGs")
        width, height, depth = struct.unpack(">IIB", data[16:25])
        if depth != 8 or min(width, height) < 16 or max(width, height) > 2048 or width * height > 2_073_600:
            raise ValueError("Use 8-bit PNG reference images between 16 and 2,048 pixels per side")
        with Image.open(io.BytesIO(data)) as image:
            if getattr(image, "n_frames", 1) != 1 or image.convert("RGBA").getchannel("A").getextrema() != (255, 255):
                raise ValueError("Use opaque, single-frame reference images")
            rgb = image.convert("RGB")
            if profile := image.info.get("icc_profile"):
                source_profile = ImageCms.ImageCmsProfile(io.BytesIO(profile))
                rgb = ImageCms.profileToProfile(rgb, source_profile, ImageCms.createProfile("sRGB"))
            elif "srgb" not in image.info and ("chromaticity" in image.info or
                    abs(image.info.get("gamma", 0.45455) - 0.45455) > 0.0001):
                raise ValueError("Convert the non-sRGB reference before using it")
            staged = staging / f"reference-{index}.png"
            publish_png(Image.frombytes("RGB", rgb.size, rgb.tobytes()), staged)
        refs.append({"id": f"reference-{index}", "label": path.stem[:80],
                     "path": str(staged), "sha256": hash_file(staged)})
    return refs


def illustrate(stage, result, ref_paths):
    if not PYTHON.is_file() or PYTHON.parent.parent.resolve() != PYTHON.parent.parent:
        raise ValueError("The the configured local model library FLUX runtime is missing")
    rows, paths = [], {}
    for index, shot in enumerate(result["shots"], 1):
        path = stage / f"{shot['id']}.png"
        references = [ref_paths[identity] for identity in shot["reference_ids"]]
        if not references:
            references = list(ref_paths.values())
        rows.append({"prompt": shot["visual_prompt"], "seed": (42 + index),
                     "references": references, "output": str(path)})
        paths[shot["id"]] = path
    request = stage / "illustrate.json"
    request.write_text(json.dumps({"boards": rows}), encoding="utf-8")
    return paths, run_local_worker("storyboard_flux.py", request, stage)


def run_local_worker(filename, request, stage):
    python = PYTHON if filename == "storyboard_flux.py" else PROJECT / ".tooling/generation/venv/bin/python"
    env = {k: v for k, v in os.environ.items()
           if not k.startswith(("HF_", "HUGGING_FACE_", "PYTHON", "DYLD_")) and "proxy" not in k.lower()}
    env.update(HOME=str(stage), HF_HOME=str(stage / "hf"), TMPDIR=str(stage),
               XDG_CACHE_HOME=str(stage), HF_HUB_OFFLINE="1", HF_HUB_DISABLE_TELEMETRY="1",
               TRANSFORMERS_OFFLINE="1", TOKENIZERS_PARALLELISM="false", MPLCONFIGDIR=str(stage))
    command = ["/usr/bin/sandbox-exec", "-p", PROFILE, str(python), "-I", "-B",
               "-c", "import runpy,sys; src=sys.argv.pop(1); sys.path.insert(0,src.rsplit('/',1)[0]); "
               "runpy.run_path(src,run_name='__main__')", str(Path(__file__).with_name(filename)), str(request)]
    completed = subprocess.run(command, env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                               text=True, check=True, timeout=25 * 60)
    return json.loads(completed.stdout.splitlines()[-1])


def build(destination, prompt, references, draw):
    if destination.exists() or destination.is_symlink() or not destination.is_relative_to(PILOT):
        raise ValueError("Choose a new storyboard folder under the the configured local model library Sugi & Nawa pilot")
    parent = destination.parent
    if parent.resolve(strict=True) != parent or parent.stat().st_dev != VOLUME.stat().st_dev:
        raise ValueError("Choose an existing folder on the configured local model library")
    if not prompt.strip() or len(prompt.encode()) > 4000:
        raise ValueError("Enter a storyboard prompt of up to 4,000 bytes")
    with tempfile.TemporaryDirectory(prefix=".storyboard-", dir=parent) as temp:
        staging = Path(temp)
        refs = read_references(references, staging)
        print("Planning storyboard with local Qwen", flush=True)
        result, receipt = plan(prompt, refs, ROOT, staging / "planner.log", staging / "planner-home")
        output = staging / "publish"
        output.mkdir()
        images, illustration = {}, None
        if draw:
            print(f"Illustrating {len(result['shots'])} panel(s) with local FLUX.2", flush=True)
            images, illustration = illustrate(staging, result, {ref["id"]: ref["path"] for ref in refs})
        board = write_board(output, prompt, result, receipt, images, refs)
        manifest = json.loads(board["plan"].read_text(encoding="utf-8"))
        manifest["illustration"] = illustration
        manifest["references"] = [{key: ref[key] for key in ("id", "label", "sha256")} for ref in refs]
        board["plan"].write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        render(board["project"], staging / "verify", [0, board["frames"] - 1])
        if destination.exists() or destination.is_symlink():
            raise ValueError("The destination appeared while the job was running")
        output.rename(destination)
    print(destination / "Storyboard.afp", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    make = commands.add_parser("plan")
    make.add_argument("destination", type=Path)
    make.add_argument("--prompt", required=True)
    make.add_argument("--reference", action="append", type=Path, default=[])
    make.add_argument("--illustrate", action="store_true")
    animate = commands.add_parser("animate")
    animate.add_argument("project", type=Path)
    animate.add_argument("--shot", required=True)
    args = parser.parse_args()
    require_store()
    os.umask(0o077)
    signal.signal(signal.SIGTERM, lambda *_: signal.raise_signal(signal.SIGINT))
    lock_path = ROOT / "cache/storyboard.lock"
    with os.fdopen(os.open(lock_path, os.O_RDWR | os.O_CREAT | os.O_NOFOLLOW | os.O_NONBLOCK, 0o600), "r+b") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError as error:
            raise ValueError("Another storyboard job is already running") from error
        if args.command == "animate":
            motion(args.project.absolute(), args.shot, run_local_worker)
        else:
            build(args.destination.absolute(), args.prompt, args.reference, args.illustrate)


if __name__ == "__main__":
    try:
        main()
    except KeyboardInterrupt:
        sys.exit("Storyboard job cancelled")
    except (OSError, ValueError, RuntimeError, KeyError, TypeError, subprocess.SubprocessError) as error:
        sys.exit(f"Storyboard workflow: {error}")
