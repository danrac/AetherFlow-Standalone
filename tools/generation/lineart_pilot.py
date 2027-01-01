"""Run one local, revision-independent line-art review job on the configured local model library."""
import argparse
import fcntl
import hashlib
import hmac
import io
import json
import os
from fractions import Fraction
from pathlib import Path
import shutil
import signal
import stat
import struct
import sys
import tempfile
import time
import uuid

LEGACY_ROOT = (Path(os.environ.get("LOCALAPPDATA", str(Path.home() / "AppData" / "Local"))) / "AetherFlow" / "Models" if os.name == "nt" else Path.home() / "Library" / "Application Support" / "AetherFlow" / "Models" if sys.platform == "darwin" else Path(os.environ.get("XDG_CONFIG_HOME", str(Path.home() / ".config"))) / "AetherFlow" / "Models")
ROOT_ENV = "AETHERFLOW_MODEL_LIBRARY_ROOT"


def library_root_from_value(value):
    """Resolve an explicit library without falling back when it is invalid."""
    if value is None:
        return LEGACY_ROOT
    root = Path(value)
    if not root.is_absolute() or root.resolve(strict=True) != root or not root.is_dir():
        raise ValueError("Configured model library must be an existing canonical directory")
    return root


CONFIGURED_ROOT = os.environ.get(ROOT_ENV)
ROOT = library_root_from_value(CONFIGURED_ROOT)
# Kept as the device anchor imported by storyboard_flux; it now follows the
# selected canonical library instead of assuming a particular volume name.
VOLUME = ROOT
CACHE_LIMIT = 2 * 1024**3
FILE_LIMIT = 24 * 1024**2
MAX_FRAMES = 24
MODEL_ID = "sdxl-inpaint-0.1-fp16"
MODEL_REVISION = "115134f363124c53c7d878647567d04daf26e41e"
RECIPE_ID = "aetherflow.lineart-pilot.v1"


def dump(value):
    return json.dumps(value, sort_keys=True, ensure_ascii=True, allow_nan=False)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def hash_file(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def read_file(path, limit=FILE_LIMIT):
    if path.resolve(strict=True) != path:
        raise ValueError(f"Expected a real file with no redirected path: {path}")
    with os.fdopen(os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK), "rb") as handle:
        info = os.fstat(handle.fileno())
        if not stat.S_ISREG(info.st_mode) or not 0 < info.st_size <= limit:
            raise ValueError(f"File is empty, oversized or not regular: {path.name}")
        raw = handle.read(limit + 1)
    if len(raw) != info.st_size:
        raise ValueError(f"File changed while reading: {path.name}")
    return raw


def require_store():
    if not ROOT.is_dir():
        raise ValueError("Select an existing model library in Runtime Manager or set AETHERFLOW_MODEL_LIBRARY_ROOT")
    root_device = ROOT.stat().st_dev
    for path in (ROOT, ROOT / "models", ROOT / "cache", ROOT / "pilots" / "sugi-nawa"):
        if path.resolve(strict=True) != path or path.stat().st_dev != root_device:
            raise ValueError(f"Storage path must be a real directory on the configured library: {path}")
    if shutil.disk_usage(ROOT).free < 10 * 1024**3:
        raise ValueError("The SSD must have at least 10 GiB free before starting")


def setup_environment(cache):
    os.environ.update(
        HF_HUB_OFFLINE="1",
        TRANSFORMERS_OFFLINE="1",
        HF_HUB_DISABLE_TELEMETRY="1",
        PYTORCH_ENABLE_MPS_FALLBACK="0",
        HF_HOME=str(ROOT / "cache" / "huggingface"),
        XDG_CACHE_HOME=str(ROOT / "cache"),
        TORCH_HOME=str(ROOT / "cache" / "torch"),
        TMPDIR=str(cache),
    )
    os.environ.pop("HF_HUB_ENABLE_HF_TRANSFER", None)
    os.environ["PYTORCH_MPS_HIGH_WATERMARK_RATIO"] = "0.58"
    os.environ["PYTORCH_MPS_LOW_WATERMARK_RATIO"] = "0.50"


def ratio(number):
    q = Fraction(number)
    return {"num": q.numerator, "den": q.denominator}


def read_shot(path):
    shot = json.loads(read_file(path, 32 * 1024))
    if type(shot) is not dict or set(shot) != {"version", "fps", "startFrame", "frames"}:
        raise ValueError("Use a version 1 shot manifest with fps, startFrame and frames")
    if type(shot["version"]) is not int or shot["version"] != 1:
        raise ValueError("Unsupported shot manifest version")
    fps = shot["fps"]
    if type(fps) is not dict or set(fps) != {"num", "den"} or any(
        type(x) is not int or not 1 <= x <= 100_000 for x in fps.values()
    ):
        raise ValueError("FPS needs bounded positive integer num and den")
    if not 1 <= Fraction(fps["num"], fps["den"]) <= 120:
        raise ValueError("Supported frame rate is 1–120 FPS")
    start = shot["startFrame"]
    frames = shot["frames"]
    if type(start) is not int or not 0 <= start <= 216_000 or type(frames) is not list or not 1 <= len(frames) <= MAX_FRAMES:
        raise ValueError("Provide 1–24 frames and a nonnegative startFrame")
    if start + len(frames) > 216_001:
        raise ValueError("Shot frame labels exceed the supported limit")
    for entry in frames:
        if type(entry) is not dict or "image" not in entry or not entry.keys() <= {"image", "mask"}:
            raise ValueError("Each frame needs an image and may include one editable mask")
        for value in entry.values():
            if not isinstance(value, str) or not value or len(value) > 250:
                raise ValueError("Sequence paths must be relative PNG files")
            relative = Path(value)
            if relative.is_absolute() or ".." in relative.parts or relative.suffix != ".png":
                raise ValueError(f"Sequence path must stay beside the manifest: {relative}")
    return shot


def decode_png(raw, mask=False):
    from PIL import Image

    if len(raw) < 33 or raw[:8] != b"\x89PNG\r\n\x1a\n" or raw[12:16] != b"IHDR":
        raise ValueError("Expected a PNG image")
    width, height, depth = struct.unpack(">IIB", raw[16:25])
    if depth != 8 or min(width, height) < 1 or max(width, height) > 2048 or width * height > 2_073_600:
        raise ValueError("Use 8-bit PNGs up to 2048 pixels per side and 2,073,600 pixels total")
    with Image.open(io.BytesIO(raw)) as image:
        if getattr(image, "n_frames", 1) != 1 or "icc_profile" in image.info or "exif" in image.info:
            raise ValueError("Use single-frame sRGB PNGs without a custom ICC profile or EXIF")
        if "srgb" not in image.info and (
            ("gamma" in image.info and abs(image.info["gamma"] - 0.45455) > 0.0001)
            or "chromaticity" in image.info
        ):
            raise ValueError("Convert input to sRGB before running the pilot")
        allowed = {"L", "RGB", "RGBA", "LA", "P"} if not mask else {"L"}
        if image.mode not in allowed:
            raise ValueError("Use an sRGB source and an 8-bit grayscale mask")
        result = image.copy() if mask else image.convert("RGBA")
    if mask and any(value and index not in (0, 255) for index, value in enumerate(result.histogram())):
        raise ValueError("Use binary masks. White is editable and black is protected")
    return result


def publish_png(image, path):
    from PIL.PngImagePlugin import PngInfo

    metadata = PngInfo()
    metadata.add(b"sRGB", b"\0")
    image.save(path, format="PNG", pnginfo=metadata)


def verify_model(files):
    package = ROOT / "models" / MODEL_ID
    manifest = json.loads(read_file(package / "inventory.json", 64 * 1024))
    entries = manifest.get("files", {})
    if (
        manifest.get("id") != MODEL_ID
        or manifest.get("revision") != MODEL_REVISION
        or manifest.get("scope") != "local-research"
        or set(entries) != set(files)
    ):
        raise ValueError("Model inventory does not match the pilot adapter")
    payload = package / "weights"
    if payload.resolve(strict=True) != payload or payload.stat().st_dev != VOLUME.stat().st_dev:
        raise ValueError("Model weights must be on the SSD")
    print("Checking pinned local weights", flush=True)
    for name, pin in entries.items():
        file = payload / name
        if file.resolve(strict=True) != file or not file.is_file() or not hmac.compare_digest(hash_file(file), pin):
            raise ValueError(f"Model file differs from its inventory: {name}")
    return payload, manifest


def make_project(shot, width, height, source_files, output_files, job):
    """Create a portable review project with two timed child compositions."""
    fps = Fraction(shot["fps"]["num"], shot["fps"]["den"])
    duration = ratio(Fraction(len(shot["frames"])) / fps)
    full_size = [width, height]
    assets = []

    def media_layers(label, prefix, files):
        layers = []
        asset_ids = {}
        for index, file in enumerate(files):
            if file not in asset_ids:
                key = f"{prefix}-asset-{len(asset_ids)}"
                assets.append({"id": key, "type": "image", "name": file, "size": full_size,
                               "path": file, "colorLinear": [1, 1, 1, 1]})
                asset_ids[file] = key
            layers.append(layer(f"{prefix}-frame-{index}", asset_ids[file],
                                f"{label} · frame {shot['startFrame'] + index}",
                                timing={"start": ratio(Fraction(index) / fps),
                                        "inPoint": ratio(Fraction(index) / fps),
                                        "outPoint": ratio(Fraction(index + 1) / fps)}))
        return layers

    def layer(key, item, name, visible=True, **extra):
        return dict(id=key, source=item, type="solid", name=name, size=full_size, position=[0, 0],
                    colorLinear=[1, 1, 1, 1], opacity=1, visible=visible, blend="normal", tracks=[], **extra)

    def comp(key, name, layers):
        return dict(id=key, name=name, width=width, height=height, fps=ratio(fps),
                    duration=duration, workingSpace="linear-srgb", coverage="pixel-center-point-v1",
                    layerOrder=[entry["id"] for entry in layers], layers=layers)

    source = comp("source-plates", "Source plates", media_layers("Source", "src", source_files))
    clean = comp("clean-plates", "Clean line art", media_layers("Clean", "out", output_files))
    review = comp("review", "Sugi & Nawa · line-art review", [
        layer("source-shot", source["id"], "Source plates", visible=False),
        layer("clean-shot", clean["id"], "Clean line art"),
    ])
    document = dict(format="aetherflow.project", schemaVersion=1, documentId=f"lineart-{job}",
                    requiredFeatures=["composition.v1", "solid.v1", "linear-tracks.v1", "normal-over.v1",
                                      "project-items.v1", "media-sources.v1", "layer-timing.v1",
                                      "composition-instances.v1"],
                    activeComposition="review", assets=assets, compositions=[review, source, clean],
                    extensions={"org.aetherflow.lineart-pilot": {"manifest": "run.json",
                                                                 "sourceStartFrame": shot["startFrame"]}})
    return "AETHERFLOW PROJECT 1\n" + dump(document) + "\n"


def run(args, cache_root):
    from lineart_mps import MODEL_FILES, Processor

    shot_path = args.shot.absolute()
    shot = read_shot(shot_path)
    if args.mode == "inpaint" and not all("mask" in frame for frame in shot["frames"]):
        raise ValueError("Experimental inpaint requires an explicit editable mask on every frame")
    adapter_hash = hash_file(Path(__file__).with_name("lineart_mps.py"))
    job = uuid.uuid4().hex[:12]
    destination = ROOT / "pilots" / "sugi-nawa" / f"{args.mode}-{job}"
    start_time = time.monotonic()
    with tempfile.TemporaryDirectory(prefix=".lineart-", dir=cache_root) as temporary:
        stage = Path(temporary)
        publication = stage / "publish"
        for folder in ("source", "frames"):
            (publication / folder).mkdir(parents=True, exist_ok=True)
        records, originals, outputs = [], [], []
        retained = {}
        extent = None
        for index, entry in enumerate(shot["frames"]):
            data = read_file(shot_path.parent / entry["image"])
            image = decode_png(data)
            if extent is not None and extent != image.size:
                raise ValueError("All images must have the same extent")
            if args.mode == "inpaint" and image.size != (512, 512):
                raise ValueError("Experimental inpaint accepts 512 × 512 source frames only")
            extent = image.size
            mask_data = read_file(shot_path.parent / entry["mask"]) if "mask" in entry else None
            if mask_data is not None and decode_png(mask_data, mask=True).size != extent:
                raise ValueError("Editable mask and source dimensions must match")
            source_hash = digest(data)
            source_file = f"source/{source_hash}.png"
            if not (publication / source_file).exists():
                (publication / source_file).write_bytes(data)
            originals.append(source_file)
            mask_key = digest(mask_data) if mask_data is not None else None
            if mask_key:
                mask_file = publication / "source" / f"mask-{mask_key}.png"
                if not mask_file.exists():
                    mask_file.write_bytes(mask_data)
            records.append({"sourceFrame": shot["startFrame"] + index, "sourceSha256": source_hash,
                            "maskSha256": mask_key, "source": source_file})
        model_root, model = verify_model(MODEL_FILES) if args.mode == "inpaint" else (None, None)
        process = Processor(args.mode, model_root=model_root, prompt=args.prompt)
        engine = process.provenance()
        for index, row in enumerate(records):
            print(f"Frame {index + 1}/{len(records)}", flush=True)
            key = digest(dump([RECIPE_ID, adapter_hash, args.mode, args.seed, args.prompt, engine, model,
                               row["sourceSha256"], row["maskSha256"]]).encode())
            cached_frame = cache_root / (key + ".png")
            cached_pin = cache_root / (key + ".sha256")
            output_name = f"frames/frame-{row['sourceFrame']:06d}.png"
            output = publication / output_name
            cached = None
            if key in retained:
                cached = retained[key].read_bytes()
            elif args.mode == "baseline" and cached_frame.is_file() and cached_pin.is_file():
                try:
                    candidate = read_file(cached_frame)
                    if hmac.compare_digest(digest(candidate), read_file(cached_pin, 64).decode("ascii")):
                        cached = candidate
                except (OSError, ValueError):
                    pass
            if cached is None:
                image = decode_png((publication / row["source"]).read_bytes())
                mask = decode_png((publication / "source" / f"mask-{row['maskSha256']}.png").read_bytes(),
                                  mask=True) if row["maskSha256"] else None
                result = process.process(image, mask, args.seed, progress=lambda message: print(dump(message), flush=True))
                if result.size != extent or result.mode != "RGBA":
                    raise ValueError("Unexpected adapter output")
                publish_png(result, output)
                if args.mode == "baseline" and sum(p.stat().st_size for p in cache_root.glob("*.png")) + output.stat().st_size <= CACHE_LIMIT:
                    temp_frame = stage / "cache.png"
                    temp_pin = stage / "cache.sha256"
                    shutil.copyfile(output, temp_frame)
                    temp_pin.write_text(hash_file(temp_frame), encoding="ascii")
                    os.replace(temp_frame, cached_frame)
                    os.replace(temp_pin, cached_pin)
            else:
                output.write_bytes(cached)
            row.update(output=output_name, outputSha256=hash_file(output), reused=cached is not None)
            retained[key] = output
            outputs.append(output_name)
        assert extent is not None
        (publication / "Review.afp").write_text(make_project(shot, *extent, originals, outputs, job))
        (publication / "run.json").write_text(dump(dict(
            format=RECIPE_ID, mode=args.mode, fps=shot["fps"], startFrame=shot["startFrame"], extent=extent,
            seed=args.seed, prompt=args.prompt, model=model and model["id"], modelInventory=model,
            adapterSha256=adapter_hash, engine=engine, frames=records, counters=process.counters,
            wallSeconds=time.monotonic() - start_time,
        )) + "\n")
        if destination.exists():
            raise ValueError("Output already exists")
        publication.rename(destination)
    print(destination / "Review.afp", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("shot", type=Path)
    parser.add_argument("--mode", choices=["baseline", "inpaint"], default="baseline")
    parser.add_argument("--seed", type=int, default=42)
    parser.add_argument("--prompt", default="clean black ink line art, pure white paper, same pose and silhouette")
    args = parser.parse_args()
    if not 0 <= args.seed < 2**32 or not args.prompt.strip() or len(args.prompt.encode()) > 512:
        parser.error("Use a 32-bit unsigned seed and a prompt of 1–512 bytes")
    require_store()
    os.umask(0o077)
    cache = ROOT / "cache" / "lineart-v1"
    cache.mkdir(mode=0o700, exist_ok=True)
    if cache.resolve(strict=True) != cache or cache.stat().st_dev != VOLUME.stat().st_dev:
        raise ValueError("Unexpected cache redirection")
    setup_environment(cache)

    def cancel(signum, frame):
        raise KeyboardInterrupt

    signal.signal(signal.SIGTERM, cancel)
    with os.fdopen(os.open(cache / "job.lock", os.O_RDWR | os.O_NOFOLLOW | os.O_CREAT | os.O_NONBLOCK, 0o600), "r+") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError as error:
            raise ValueError("A line-art pilot is already running on this drive") from error
        run(args, cache)


if __name__ == "__main__":
    try:
        main()
    except KeyboardInterrupt:
        sys.exit("Cancelled. No partial review project was published.")
    except (OSError, ValueError, RuntimeError) as error:
        sys.exit(f"Line-art pilot: {error}")
