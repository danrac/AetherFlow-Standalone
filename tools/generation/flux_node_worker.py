"""Network-denied, single-image FLUX worker for the native Image Generator node."""
from __future__ import annotations

import json
import importlib.metadata
import hashlib
import os
from pathlib import Path
import platform
import sys

# These flags are set before importing the existing FLUX adapter. The Rust
# parent also launches this process inside the pilot's deny-network sandbox.
os.environ.update(
    HF_HUB_OFFLINE="1",
    TRANSFORMERS_OFFLINE="1",
    HF_HUB_DISABLE_TELEMETRY="1",
    TOKENIZERS_PARALLELISM="false",
)
os.environ.pop("HF_HUB_ENABLE_HF_TRANSFER", None)
for name in tuple(os.environ):
    if name.lower() in {"http_proxy", "https_proxy", "all_proxy"}:
        os.environ.pop(name, None)

_EVENTS = sys.stdout
sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))

MODEL_ID = "mlx-community/flux2-klein-4b-4bit"
REVISION = "860e87183ceb29e39627c0612ebd66d8ea66e68c"
MFLUX_VERSION = "0.24.0"
MLX_VERSION = "0.32.5"
STEPS = 4
SHAPES = {(128, 128), (512, 512)}
GIB = 2**30
MIN_SYSTEM_FREE = 5 * GIB
MEMORY_FLOOR = 10 * GIB
MAX_MLX_MEMORY = 8 * GIB


def emit(**event: object) -> None:
    _EVENTS.write(json.dumps(event, sort_keys=True, ensure_ascii=True, allow_nan=False) + "\n")
    _EVENTS.flush()


def validate_request(value: object) -> dict:
    if not isinstance(value, dict) or set(value) != {
        "version", "kind", "prompt", "seed", "width", "height"
    }:
        raise ValueError("invalid FLUX image request fields")
    if type(value["version"]) is not int or value["version"] != 1:
        raise ValueError("unsupported FLUX image request version")
    if value["kind"] != "image_generate":
        raise ValueError("unsupported FLUX generation kind")
    prompt = value["prompt"]
    if not isinstance(prompt, str) or not prompt.strip() or len(prompt.encode("utf-8")) > 4096:
        raise ValueError("enter a prompt of at most 4096 UTF-8 bytes")
    seed = value["seed"]
    if type(seed) is not int or not 0 <= seed < 2**32:
        raise ValueError("seed must be an unsigned 32-bit integer")
    width, height = value["width"], value["height"]
    if type(width) is not int or type(height) is not int or (width, height) not in SHAPES:
        raise ValueError("FLUX supports only its qualified 128×128 and 512×512 node shapes")
    return {"version": 1, "kind": "image_generate", "prompt": prompt,
            "seed": seed, "width": width, "height": height}


def read_request() -> dict:
    raw = sys.stdin.buffer.readline(65537)
    if not raw or len(raw) > 65536:
        raise ValueError("FLUX request is missing or exceeds 64 KiB")

    def reject_duplicate_keys(pairs):
        result = {}
        for key, item in pairs:
            if key in result:
                raise ValueError("duplicate FLUX request field")
            result[key] = item
        return result

    return validate_request(json.loads(raw, object_pairs_hook=reject_duplicate_keys))


def adapter_identity() -> dict[str, str]:
    directory = Path(__file__).resolve().parent
    return {
        name: hashlib.sha256((directory / name).read_bytes()).hexdigest()
        for name in (
            "flux_node_worker.py",
            "storyboard_flux.py",
            "lineart_pilot.py",
            "flux_image_output.py",
        )
    }


def frozen_package_root() -> Path:
    for parent in list(Path(sys.executable).resolve().parents)[:8]:
        if (parent / "runtime-inventory.json").is_file():
            return parent
    raise RuntimeError("Frozen FLUX runtime inventory is missing")


def frozen_runtime_identity(root: Path) -> dict:
    if root.resolve(strict=True) != root or frozen_package_root() != root:
        raise RuntimeError("Frozen FLUX runtime root differs from the bound package")
    manifest = json.loads((root / "runtime-inventory.json").read_text())
    if manifest.get("format") != "aetherflow.frozen-mflux-runtime" or manifest.get("version") != 1:
        raise RuntimeError("Frozen FLUX runtime inventory is unsupported")
    files = manifest.get("files")
    if not isinstance(files, list) or not 1 <= len(files) <= 32768:
        raise RuntimeError("Frozen FLUX runtime inventory exceeds its bound")
    for item in files:
        relative = Path(item["path"])
        if not relative.parts or any(part in ("..", ".") for part in relative.parts) or relative.is_absolute():
            raise RuntimeError("Unsafe frozen runtime inventory path")
        path = root / relative
        if path.resolve(strict=True) != path or not path.is_file() or path.stat().st_size != item["bytes"]:
            raise RuntimeError("Frozen runtime inventory differs")
        with path.open("rb") as stream:
            if hashlib.file_digest(stream, "sha256").hexdigest() != item["sha256"]:
                raise RuntimeError("Frozen runtime checksum differs")
    encoded = json.dumps(files, sort_keys=True, separators=(",", ":")).encode()
    versions = {"mflux": importlib.metadata.version("mflux"), "mlx": importlib.metadata.version("mlx"),
                "mlx_metal": importlib.metadata.version("mlx-metal"), "python": platform.python_version(), "architecture": platform.machine()}
    if (versions["mflux"], versions["mlx"], versions["mlx_metal"]) != (MFLUX_VERSION, MLX_VERSION, MLX_VERSION):
        raise RuntimeError("Frozen FLUX dependency versions differ from enrollment")
    inventory_path = root / "runtime-inventory.json"
    receipt_files = files + [{"path": "runtime-inventory.json", "bytes": inventory_path.stat().st_size,
                             "sha256": hashlib.sha256(inventory_path.read_bytes()).hexdigest()}]
    return {"versions": versions, "runtime_identity_sha256": hashlib.sha256(encoded).hexdigest(), "files": receipt_files}


def runtime_identity(venv_root: Path) -> dict:
    if getattr(sys, "frozen", False):
        return frozen_runtime_identity(venv_root)
    if not venv_root.is_absolute() or venv_root.resolve(strict=True) != venv_root:
        raise ValueError("MFLUX runtime must be bound to a canonical virtual-environment directory")
    if Path(sys.prefix).resolve(strict=True) != venv_root:
        raise RuntimeError("The invoked Python is not running in the bound MFLUX virtual environment")
    versions = {
        "mflux": importlib.metadata.version("mflux"),
        "mlx": importlib.metadata.version("mlx"),
        "mlx_metal": importlib.metadata.version("mlx-metal"),
        "python": platform.python_version(),
        "architecture": platform.machine(),
    }
    if (versions["mflux"] != MFLUX_VERSION or versions["mlx"] != MLX_VERSION
            or versions["mlx_metal"] != MLX_VERSION):
        raise RuntimeError("The bound MFLUX runtime does not match the pinned versions")
    records = {}
    files = []
    pyvenv = venv_root / "pyvenv.cfg"
    if pyvenv.is_symlink() or not pyvenv.is_file():
        raise RuntimeError("The bound MFLUX virtual environment is incomplete")
    files.append({"path": "pyvenv.cfg", "bytes": pyvenv.stat().st_size,
                  "sha256": hashlib.sha256(pyvenv.read_bytes()).hexdigest()})
    total_bytes = pyvenv.stat().st_size
    for package in ("mflux", "mlx", "mlx-metal"):
        distribution = importlib.metadata.distribution(package)
        metadata = distribution.read_text("METADATA")
        record = distribution.read_text("RECORD")
        if not metadata or not record:
            raise RuntimeError(f"The bound {package} runtime has no installed wheel inventory")
        records[package] = {
            "metadata_sha256": hashlib.sha256(metadata.encode("utf-8")).hexdigest(),
            "record_sha256": hashlib.sha256(record.encode("utf-8")).hexdigest(),
        }
        package_files = distribution.files or ()
        if not package_files or len(package_files) > 4096:
            raise RuntimeError(f"The bound {package} runtime inventory is invalid")
        verified_files = []
        for entry in package_files:
            if str(entry).endswith(".dist-info/RECORD"):
                continue
            if not entry.hash:
                raise RuntimeError(f"The bound {package} RECORD has an unhashed file")
            path = Path(distribution.locate_file(entry))
            resolved = path.resolve(strict=True)
            if path.is_symlink() or not resolved.is_file():
                raise RuntimeError(f"The bound {package} runtime contains an unsafe file")
            if not resolved.is_relative_to(venv_root):
                raise RuntimeError(f"The bound {package} file escapes its virtual environment")
            relative = resolved.relative_to(venv_root)
            parent = venv_root
            for part in relative.parts[:-1]:
                parent = parent / part
                if parent.is_symlink():
                    raise RuntimeError(f"The bound {package} runtime contains a symlinked directory")
            path = resolved
            size = path.stat().st_size
            total_bytes += size
            if size > 2 * 2**30 or total_bytes > 6 * 2**30:
                raise RuntimeError("The bound MFLUX runtime exceeds its 6 GiB inventory limit")
            hasher = hashlib.new(entry.hash.mode)
            with path.open("rb") as source:
                for block in iter(lambda: source.read(1024 * 1024), b""):
                    hasher.update(block)
            actual_record_hash = __import__("base64").urlsafe_b64encode(hasher.digest()).decode().rstrip("=")
            if actual_record_hash != entry.hash.value.rstrip("="):
                raise RuntimeError(f"The bound {package} runtime file differs from its RECORD")
            if entry.hash.mode == "sha256":
                sha256_hex = hasher.hexdigest()
            else:
                sha256 = hashlib.sha256()
                with path.open("rb") as source:
                    for block in iter(lambda: source.read(1024 * 1024), b""):
                        sha256.update(block)
                sha256_hex = sha256.hexdigest()
            verified_files.append({"path": relative.as_posix(), "bytes": size, "sha256": sha256_hex})
        verified_files.sort(key=lambda item: item["path"])
        record_path = Path(distribution._path) / "RECORD"
        if record_path.is_symlink() or not record_path.is_file() or not record_path.is_relative_to(venv_root):
            raise RuntimeError(f"The bound {package} RECORD file is unsafe")
        verified_files.append({
            "path": record_path.relative_to(venv_root).as_posix(),
            "bytes": record_path.stat().st_size,
            "sha256": hashlib.sha256(record_path.read_bytes()).hexdigest(),
        })
        verified_files.sort(key=lambda item: item["path"])
        files.extend(verified_files)
        records[package]["files_sha256"] = hashlib.sha256(
            json.dumps(verified_files, sort_keys=True, separators=(",", ":")).encode("utf-8")
        ).hexdigest()
    identity = {"versions": versions, "wheel_inventory": records, "total_bytes": total_bytes}
    encoded = json.dumps(identity, sort_keys=True, separators=(",", ":")).encode("utf-8")
    return {**identity, "runtime_identity_sha256": hashlib.sha256(encoded).hexdigest(), "files": files}


def verify_model(model_root: Path) -> dict:
    if not model_root.is_absolute() or model_root.resolve(strict=True) != model_root:
        raise ValueError("FLUX model path must be canonical and absolute")
    from storyboard_flux import model_inventory_entries, verify_weights
    inventory = verify_weights(model_root, require_framefusion_volume=False)
    return {"model": MODEL_ID, "revision": REVISION, "model_inventory_sha256": inventory,
            "files": model_inventory_entries()}


def run(model_root: Path, output_dir: Path) -> dict:
    request = read_request()
    if not model_root.is_absolute() or model_root.resolve(strict=True) != model_root:
        raise ValueError("FLUX model path must be canonical and absolute")
    if output_dir.exists() or output_dir.is_symlink() or not output_dir.is_absolute():
        raise ValueError("generation scratch directory must be new and absolute")
    output_dir.mkdir(mode=0o700, parents=False)
    os.environ.update(
        HOME=str(output_dir),
        HF_HOME=str(output_dir / "hf-cache"),
        XDG_CACHE_HOME=str(output_dir / "cache"),
        TMPDIR=str(output_dir),
    )
    os.environ.pop("PYTORCH_ENABLE_MPS_FALLBACK", None)
    from storyboard_flux import (
        FluxModelSession,
        available_memory,
        generate_panel,
    )

    emit(progress="Verifying pinned FLUX model files")
    model_inventory = verify_model(model_root)["model_inventory_sha256"]
    before = available_memory()
    if before < MEMORY_FLOOR:
        raise ValueError(f"FLUX needs at least 10 GiB available memory (found {before / GIB:.1f} GiB)")
    import mlx.core as mx
    from mflux.models.flux2.variants.txt2img import Flux2Klein
    from mflux.models.flux2.variants import Flux2KleinEdit
    from mflux.utils.image_util import ImageUtil
    from flux_image_output import image_util_gpu_output

    runtime = runtime_identity(frozen_package_root() if getattr(sys, "frozen", False) else Path(sys.prefix).resolve())
    if not mx.is_available(mx.gpu):
        raise RuntimeError("MLX Metal GPU is unavailable; CPU inference is not supported")
    mx.set_default_device(mx.gpu)
    mx.set_memory_limit(MAX_MLX_MEMORY)
    mx.set_cache_limit(512 * 2**20)
    size = (request["width"], request["height"])
    session = FluxModelSession(Flux2Klein, Flux2KleinEdit, mx, model_root=model_root)
    model = None
    try:
        emit(progress="Loading verified FLUX.2 Klein on Metal")
        model = session.for_references([])
        emit(progress="Generating image on Metal")
        row = {"prompt": request["prompt"], "seed": request["seed"], "references": []}
        original_to_numpy = ImageUtil.__dict__["_to_numpy"]
        original_numpy_to_pil = ImageUtil.__dict__["_numpy_to_pil"]
        output_calls = 0

        def reject_cpu_image_conversion(*_args, **_kwargs):
            raise RuntimeError("CPU image conversion was reached during FLUX generation")

        with image_util_gpu_output(mx):
            gpu_to_pil = ImageUtil.__dict__["to_pil"]

            def observed_gpu_to_pil(decoded_latents):
                nonlocal output_calls
                output_calls += 1
                return gpu_to_pil.__func__(decoded_latents)

            ImageUtil.to_pil = staticmethod(observed_gpu_to_pil)
            ImageUtil._to_numpy = staticmethod(reject_cpu_image_conversion)
            ImageUtil._numpy_to_pil = staticmethod(reject_cpu_image_conversion)
            try:
                image = generate_panel(model, row, size=size, steps=STEPS)
            finally:
                ImageUtil.to_pil = gpu_to_pil
                ImageUtil._to_numpy = original_to_numpy
                ImageUtil._numpy_to_pil = original_numpy_to_pil
        if output_calls != 1:
            raise RuntimeError(f"Expected exactly one GPU image conversion, observed {output_calls}")
        if image.size != size:
            raise RuntimeError("FLUX returned an image with unexpected dimensions")
        if available_memory() < MIN_SYSTEM_FREE:
            raise RuntimeError("System memory dropped below the 5 GiB post-panel floor")
        output = output_dir / "result.png"
        from lineart_pilot import publish_png
        publish_png(image, output)
        if not output.is_file() or output.is_symlink() or output.stat().st_size <= 0:
            raise RuntimeError("FLUX output was not safely published")
        provider = (
            f"{MODEL_ID}@{REVISION}:mflux={MFLUX_VERSION}:mlx={MLX_VERSION}"
            f":device=metal:bits=4:steps={STEPS}:shape={size[0]}x{size[1]}"
        )
        return {"file": output.name, "provider": provider, "width": size[0], "height": size[1],
                "seed": request["seed"], "model": MODEL_ID, "revision": REVISION,
                "backend": "mlx-metal", "steps": STEPS,
                "model_inventory_sha256": model_inventory,
                "runtime_identity_sha256": runtime["runtime_identity_sha256"],
                "adapter_sha256": adapter_identity(),
                "image_output_conversion": "mlx-metal-imageutil-to-pil",
                "image_util_to_pil_calls": output_calls,
                "cpu_image_conversion_forbidden": True,
                "peak_mlx_bytes": mx.get_peak_memory(), "initial_available_bytes": before,
                "final_available_bytes": available_memory()}
    finally:
        model = None
        session.close()


if __name__ == "__main__":
    sys.stdout = sys.stderr
    try:
        if len(sys.argv) == 3 and sys.argv[1] == "--verify-model":
            emit(verified=verify_model(Path(sys.argv[2])))
        elif len(sys.argv) == 3 and sys.argv[1] == "--verify-runtime":
            import mlx.core as mx
            if not mx.is_available(mx.gpu):
                raise RuntimeError("MLX Metal GPU is unavailable; CPU inference is not supported")
            emit(verified=runtime_identity(Path(sys.argv[2])))
        elif len(sys.argv) == 4 and sys.argv[1] == "--node-request":
            result = run(Path(sys.argv[2]), Path(sys.argv[3]))
            emit(result=result)
        else:
            raise ValueError("worker requires --verify-model, --verify-runtime, or --node-request")
    except Exception as error:
        emit(error=str(error)[:2048])
        raise SystemExit(1)
