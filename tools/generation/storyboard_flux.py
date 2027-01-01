"""Run one verified, network-denied MLX batch of vertical storyboard panels."""
import gc
import hashlib
import json
import os
from pathlib import Path
import resource
import subprocess
import sys
import time

from lineart_pilot import ROOT, VOLUME, decode_png, publish_png, read_file, require_store

MODEL = "mlx-community/flux2-klein-4b-4bit"
REVISION = "860e87183ceb29e39627c0612ebd66d8ea66e68c"
WEIGHTS = ROOT / "models/flux2-klein-4b-4bit"
PYTHON = ROOT / "runtime/flux2-klein-4b/bin/python"
SIZE = (432, 768)
STEPS = 4
GIB = 2**30
MIN_SYSTEM_FREE = 5 * GIB
MAX_MLX_MEMORY = 8 * GIB
MEMORY_FLOOR = 10 * GIB
PROFILE = "(version 1) (allow default) (deny network*)"
# Large files use Hugging Face's LFS SHA-256. Small files use pinned Git blob IDs.
FILES = {
    "README.md": (607, "a48f40ca9d971ac444e025cb4f3e1509a5ab04da"),
    "text_encoder/0.safetensors": (2135435122, "c2d90b9bcb81b6f4205033e592af5117b13bda0e2ef1e4c5d910920d20102234"),
    "text_encoder/1.safetensors": (127582140, "6f9fd41251913a84119daf7ddb3620f37f7ab65d1bcfdffcd33e858cb36774f7"),
    "text_encoder/model.safetensors.index.json": (51369, "a6695de5146c5ccb4f3ffcb103693f015220a2e4"),
    "tokenizer/chat_template.jinja": (4168, "01be9b307daa2d425f7c168c9fb145a286e0afb4"),
    "tokenizer/tokenizer.json": (11422650, "be75606093db2094d7cd20f3c2f385c212750648bd6ea4fb2bf507a6a4c55506"),
    "tokenizer/tokenizer_config.json": (703, "3ee05b3fdc8db76babb37dbc3730682c4b080b87"),
    "transformer/0.safetensors": (2145323732, "3a75fc123a9ceb583b0d0202cc37166da3e1fc0ac8cd4a430987ceaf8e845b27"),
    "transformer/1.safetensors": (34727761, "06998c075c1d9543f17f1cc7ae7170c365cdb3c09a1f78056804a252bb168fd5"),
    "transformer/model.safetensors.index.json": (26945, "ab03c374ccf768ba3f5950d370a1e2c29e53b13c"),
    "vae/0.safetensors": (165107943, "efd1802b013d6b17f30946574b1d23c89b8c8e8181876220c00089efac6a0a2c"),
    "vae/model.safetensors.index.json": (17584, "034182fb9bdf2c7da9c7fe8798d1a99bb4eb3884"),
}


class FluxModelSession:
    """Keep one 4-bit pipeline resident and replace it when conditioning changes."""

    def __init__(self, text_to_image, image_edit, mx, model_root=WEIGHTS):
        self.text_to_image = text_to_image
        self.image_edit = image_edit
        self.mx = mx
        self.model_root = Path(model_root)
        self.model = None
        self.mode = None

    def for_references(self, references):
        mode = "edit" if references else "text-to-image"
        if mode != self.mode:
            self.close()
            model_type = self.image_edit if mode == "edit" else self.text_to_image
            model = model_type(model_path=str(self.model_root))
            if model.bits != 4:
                raise RuntimeError("The installed model did not load at 4-bit precision")
            self.model = model
            self.mode = mode
        return self.model

    def close(self):
        if self.model is not None:
            self.model = None
            self.mode = None
            gc.collect()
            self.mx.clear_cache()


def generate_panel(model, row, size=SIZE, steps=STEPS):
    options = {
        "seed": row["seed"],
        "prompt": row["prompt"],
        "width": size[0],
        "height": size[1],
        "num_inference_steps": steps,
    }
    if row["references"]:
        options["image_paths"] = row["references"]
    else:
        options["image_path"] = None
    return model.generate_image(**options).image


def model_inventory_digest():
    inventory = {
        name: {"bytes": size, "identity": expected}
        for name, (size, expected) in sorted(FILES.items())
    }
    payload = json.dumps(
        {"model": MODEL, "revision": REVISION, "files": inventory},
        sort_keys=True, separators=(",", ":"),
    ).encode("utf-8")
    return hashlib.sha256(payload).hexdigest()


def model_inventory_entries():
    return [
        {"path": name, "bytes": size, "identity": expected}
        for name, (size, expected) in sorted(FILES.items())
    ]


def verify_weights(model_root=WEIGHTS, *, require_framefusion_volume=True):
    model_root = Path(model_root)
    components = {Path(name).parent.name for name in FILES if "/" in name}
    for component in components:
        directory = model_root / component
        if directory.resolve(strict=True) != directory:
            raise ValueError("FLUX component directory must be canonical")
        if require_framefusion_volume and directory.stat().st_dev != VOLUME.stat().st_dev:
            raise ValueError("FLUX weights must be on the configured local model library")
        names = {entry.relative_to(model_root).as_posix() for entry in directory.iterdir()}
        if names != {name for name in FILES if name.startswith(component + "/")}:
            raise ValueError(f"FLUX package inventory differs for {component}")
    for name, (size, expected) in FILES.items():
        path = model_root / name
        if path.resolve(strict=True) != path or not path.is_file() or path.stat().st_size != size:
            raise ValueError(f"Missing or changed FLUX file: {name}")
        if len(expected) == 64:
            with path.open("rb") as source:
                actual = hashlib.file_digest(source, "sha256").hexdigest()
        else:
            data = read_file(path, 128 * 1024)
            actual = hashlib.sha1(f"blob {size}\0".encode() + data, usedforsecurity=False).hexdigest()
        if actual != expected:
            raise ValueError(f"FLUX file hash differs: {name}")
    return model_inventory_digest()


def read_batch(path):
    if not path.is_relative_to(ROOT) or path.parent.stat().st_dev != VOLUME.stat().st_dev:
        raise ValueError("Stage requests on the configured local model library")
    batch = json.loads(read_file(path, 64 * 1024))
    if not isinstance(batch, dict) or set(batch) != {"boards"}:
        raise ValueError("Expected a list of storyboard panels")
    boards = batch["boards"]
    if not isinstance(boards, list) or not 1 <= len(boards) <= 8:
        raise ValueError("A batch supports one to eight storyboard panels")
    outputs = set()
    references_seen = set()
    for panel in boards:
        if not isinstance(panel, dict) or set(panel) != {"prompt", "references", "output", "seed"}:
            raise ValueError("Invalid storyboard panel")
        prompt, refs, seed = panel["prompt"], panel["references"], panel["seed"]
        if not isinstance(prompt, str) or not prompt.strip() or len(prompt.encode()) > 2048:
            raise ValueError("Each panel needs a prompt of up to 2,048 bytes")
        if type(seed) is not int or not 0 <= seed < 2**32:
            raise ValueError("Seed must be a 32-bit unsigned integer")
        if not isinstance(refs, list) or len(refs) > 2 or any(not isinstance(ref, str) for ref in refs):
            raise ValueError("Use up to two staged PNG references per panel")
        for ref in map(Path, refs):
            if ref.suffix.casefold() != ".png" or not ref.is_relative_to(path.parent):
                raise ValueError("Reference images must be staged beside the request")
            if ref not in references_seen:
                image = decode_png(read_file(ref))
                if min(image.size) < 16 or image.getchannel("A").getextrema() != (255, 255):
                    raise ValueError("Use opaque reference images at least 16 × 16 pixels")
                references_seen.add(ref)
        output = Path(panel["output"])
        if (output.suffix != ".png" or not output.is_relative_to(path.parent)
                or output.resolve() != output or output.exists() or output in outputs):
            raise ValueError("Choose a unique panel image beside the staged request")
        outputs.add(output)
    return boards


def available_memory():
    # Same free + inactive accounting used by psutil on macOS. This includes reclaimable pages.
    report = subprocess.check_output(["/usr/bin/vm_stat"], text=True)
    page_size = os.sysconf("SC_PAGE_SIZE")
    pages = {name: int(value.strip().rstrip(".")) for name, value in
             (line.split(":", 1) for line in report.splitlines() if line.startswith("Pages "))}
    return (pages["Pages free"] + pages["Pages inactive"]) * page_size


def generate(manifest):
    require_store()
    boards = read_batch(manifest)
    verify_weights()
    before = available_memory()
    if before < MEMORY_FLOOR:
        raise ValueError(f"FLUX needs at least 10 GiB of available memory (found {before / GIB:.1f} GiB)")
    import mlx.core as mx
    from mflux.models.flux2.variants.txt2img import Flux2Klein
    from mflux.models.flux2.variants import Flux2KleinEdit

    if not mx.is_available(mx.gpu):
        raise RuntimeError("MLX could not access the Metal GPU")
    mx.set_default_device(mx.gpu)
    mx.set_memory_limit(MAX_MLX_MEMORY)
    mx.set_cache_limit(512 * 2**20)
    session = FluxModelSession(Flux2Klein, Flux2KleinEdit, mx)
    load_seconds = []
    timings = []
    lowest_available = before
    try:
        for row in boards:
            mode = "edit" if row["references"] else "text-to-image"
            if mode != session.mode:
                model = None
                start = time.monotonic()
                session.for_references(row["references"])
                load_seconds.append(round(time.monotonic() - start, 3))
            model = session.for_references(row["references"])
            start = time.monotonic()
            image = generate_panel(model, row)
            if image.size != SIZE:
                raise RuntimeError("FLUX returned an unexpected panel size")
            lowest_available = min(lowest_available, available_memory())
            if lowest_available < MIN_SYSTEM_FREE:
                raise RuntimeError("System memory dropped below 5 GiB during the batch")
            publish_png(image, Path(row["output"]))
            timings.append(round(time.monotonic() - start, 3))
    finally:
        model = None
        session.close()
    return {
        "model": MODEL, "revision": REVISION, "backend": "mlx-metal", "bits": 4,
        "size": SIZE, "steps": STEPS, "loadSeconds": round(sum(load_seconds), 3),
        "modelLoadSeconds": load_seconds, "modelLoadCount": len(load_seconds),
        "panelSeconds": timings, "initialAvailableBytes": before, "lowestAvailableBytes": lowest_available,
        "peakMlxBytes": mx.get_peak_memory(),
        "peakRssBytes": resource.getrusage(resource.RUSAGE_SELF).ru_maxrss,
    }


if __name__ == "__main__":
    try:
        if len(sys.argv) != 2:
            raise ValueError("Supply the staged illustration manifest")
        print(json.dumps(generate(Path(sys.argv[1]))), flush=True)
    except (OSError, ValueError, RuntimeError, KeyError, TypeError) as error:
        sys.exit(f"Storyboard illustration: {error}")
