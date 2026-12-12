"""Fixed offline Windows FLUX.2 Klein CUDA worker; no CPU inference.

Building or probing this worker does not qualify a distributable runtime.
The native host must independently enroll the built artifact and GPU receipt.
"""
from __future__ import annotations

import hashlib
import importlib.metadata
import json
import os
from pathlib import Path
import platform
import sys
import time

os.environ.update(HF_HUB_OFFLINE="1", TRANSFORMERS_OFFLINE="1",
                  HF_HUB_DISABLE_TELEMETRY="1", DO_NOT_TRACK="1",
                  TOKENIZERS_PARALLELISM="false", PYTHONDONTWRITEBYTECODE="1")
sys.dont_write_bytecode = True
MODEL = "black-forest-labs/FLUX.2-klein-4B"
REVISION = "e7b7dc27f91deacad38e78976d1f2b499d76a294"
VERSIONS = {"torch": "2.10.0+cu128", "diffusers": "0.43.0",
            "transformers": "5.27.1", "accelerate": "1.16.0",
            "numpy": "2.2.6", "pillow": "11.3.0", "kernels": "0.19.1"}
SHAPES = {(128, 128), (512, 512)}
MAX_REQUEST = 65536
EVENTS = sys.stdout


def emit(**event):
    EVENTS.write(json.dumps(event, sort_keys=True, allow_nan=False) + "\n")
    EVENTS.flush()


def parse_request(raw):
    if not raw or len(raw) > MAX_REQUEST:
        raise ValueError("Image request must be at most64KiB")

    def unique(pairs):
        value = {}
        for key, item in pairs:
            if key in value:
                raise ValueError("Duplicate image request field")
            value[key] = item
        return value

    value = json.loads(raw, object_pairs_hook=unique)
    if not isinstance(value, dict) or set(value) != {
        "version", "kind", "prompt", "seed", "width", "height"
    }:
        raise ValueError("Unsupported image request fields")
    if type(value["version"]) is not int or value["version"] != 1 or value["kind"] != "image_generate":
        raise ValueError("Unsupported image operation")
    if not isinstance(value["prompt"], str) or not value["prompt"].strip() or len(value["prompt"].encode()) > 4096:
        raise ValueError("Prompt must contain1..4096 UTF8 bytes")
    if type(value["seed"]) is not int or not 0 <= value["seed"] < 2**32:
        raise ValueError("Seed must be an unsigned32-bit integer")
    if any(type(value[k]) is not int for k in ("width", "height")) or (value["width"], value["height"]) not in SHAPES:
        raise ValueError("CUDA candidate accepts only128x128 or512x512")
    return value


def sha256(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def regular(path):
    info = path.lstat()
    if path.resolve(strict=True) != path or path.is_symlink() or getattr(info, "st_file_attributes", 0) & 0x400 or not path.is_file() or info.st_nlink != 1:
        raise ValueError("Links/reparse points and non-regular files are refused")
    return info


def relative_path(value):
    # Enrollment is platform independent: reject Windows alternate streams too.
    if not isinstance(value, str) or "\\" in value or ":" in value or value.startswith("/") or any(p in ("", ".", "..") for p in value.split("/")):
        raise ValueError("Unsafe enrolled file path")
    return Path(*value.split("/"))


def catalog():
    path = Path(__file__).with_name("flux-cuda-model.json")
    if not path.is_file():
        path = Path(__file__).resolve().parents[2] / "native/runtime-distribution/flux-cuda-model.json"
    rows = json.loads(path.read_text())
    if not isinstance(rows, list) or not 1 <= len(rows) <= 64:
        raise ValueError("Unsupported model inventory")
    return rows


def verify_model(root):
    if not root.is_absolute() or root.resolve(strict=True) != root:
        raise ValueError("Model root must be canonical and absolute")
    rows = catalog()
    expected = {r["name"] for r in rows}
    observed = set()
    for directory, dirs, files in os.walk(root, followlinks=False):
        for name in dirs:
            p = Path(directory) / name
            info = p.lstat()
            if p.is_symlink() or getattr(info, "st_file_attributes", 0) & 0x400:
                raise ValueError("Model directory link/reparse point refused")
        for name in files:
            p = Path(directory) / name
            observed.add(p.relative_to(root).as_posix())
            if len(observed) > len(expected):
                raise ValueError("Unexpected model files")
    if observed != expected:
        raise ValueError("Model tree differs from official CUDA inventory")
    for row in rows:
        path = root / relative_path(row["name"])
        if regular(path).st_size != row["bytes"] or sha256(path) != row["sha256"]:
            raise ValueError("Official CUDA model file differs from enrollment")
    encoded = json.dumps(rows, sort_keys=True, separators=(",", ":")).encode()
    return {"model": MODEL, "revision": REVISION,
            "model_inventory_sha256": hashlib.sha256(encoded).hexdigest()}


def require_cuda(torch):
    if sys.platform != "win32" or platform.machine().lower() not in ("amd64", "x86_64"):
        raise RuntimeError("This CUDA runtime targets Windows x64")
    if not torch.cuda.is_available() or torch.version.cuda != "12.8":
        raise RuntimeError("The pinned CUDA12.8 GPU runtime is unavailable; no CPU fallback")
    if not torch.cuda.is_bf16_supported(including_emulation=False):
        raise RuntimeError("Native CUDA BF16 support is required")
    torch.cuda.set_device(0)
    properties = torch.cuda.get_device_properties(0)
    return {"backend": "torch-cuda", "device": "cuda:0", "name": properties.name,
            "compute_capability": list(torch.cuda.get_device_capability(0)),
            "total_vram_bytes": properties.total_memory, "cuda": torch.version.cuda,
            "cpu_fallback": False, "cpu_offload": False}


def require_cuda_modules(pipe):
    devices = set()
    for component in (pipe.transformer, pipe.text_encoder, pipe.vae):
        for tensor in list(component.parameters()) + list(component.buffers()):
            device = str(tensor.device)
            if device != "cuda:0":
                raise RuntimeError("Model parameters/buffers must remain on CUDA0")
            devices.add(device)
    if devices != {"cuda:0"} or str(pipe._execution_device) != "cuda:0":
        raise RuntimeError("Pipeline execution is not CUDA-resident")
    return sorted(devices)


def choose_placement(free_vram, resident_needed, free_host_memory):
    if free_vram >= resident_needed:
        return "cuda-resident"
    # Candidate for the historical16GiB RTX5080 target. This is conservative
    # admission, NOT qualification or a measured supported-hardware guarantee.
    if free_vram < 13 * 2**30:
        raise RuntimeError("CUDA weight-offload candidate needs13GiB free VRAM")
    if free_host_memory < resident_needed:
        raise RuntimeError("Insufficient host RAM for CUDA weight storage")
    return "cuda-model-weight-offload"


def available_host_memory():
    import ctypes
    class Memory(ctypes.Structure):
        _fields_ = [("length", ctypes.c_uint32), ("load", ctypes.c_uint32)] + [
            (name, ctypes.c_uint64) for name in
            ("total", "available", "page_total", "page_available", "virtual_total", "virtual_available", "extended")]
    state = Memory()
    state.length = ctypes.sizeof(state)
    if not ctypes.windll.kernel32.GlobalMemoryStatusEx(ctypes.byref(state)):
        raise RuntimeError("Cannot determine available Windows RAM")
    return state.available


def install_compute_audit(pipe, torch, mode):
    from accelerate.hooks import ModelHook, add_hook_to_module
    seen = {}

    def tensors(value):
        if isinstance(value, torch.Tensor):
            yield value
        elif isinstance(value, dict):
            for item in value.values():
                yield from tensors(item)
        elif isinstance(value, (list, tuple)):
            for item in value:
                yield from tensors(item)
        elif hasattr(value, "to_tuple"):
            yield from tensors(value.to_tuple())

    class Audit(ModelHook):
        def __init__(self, name):
            self.name = name

        def pre_forward(self, module, *args, **kwargs):
            # Appended AFTER Accelerate's weight-transfer hook: inspect active
            # computation placement, while idle weight residency may be CPU.
            for value in list(module.parameters()) + list(module.buffers()) + list(tensors((args, kwargs))):
                if str(value.device) != "cuda:0":
                    raise RuntimeError("CPU tensor reached active model computation")
            seen[self.name] = seen.get(self.name, 0) + 1
            return args, kwargs

        def post_forward(self, module, output):
            if any(str(value.device) != "cuda:0" for value in tensors(output)):
                raise RuntimeError("CPU tensor returned by model computation")
            return output

    if mode == "cuda-model-weight-offload":
        pipe.enable_model_cpu_offload(gpu_id=0, device="cuda")
    else:
        pipe.to("cuda:0")
        require_cuda_modules(pipe)
    for name in ("text_encoder", "transformer", "vae"):
        module = getattr(pipe, name)
        execution_device = getattr(getattr(module, "_hf_hook", None), "execution_device", None)
        add_hook_to_module(module, Audit(name), append=True)
        if execution_device is not None:
            # Accelerate's combined hook does not forward this attribute.
            # Diffusers uses it to place latents and inputs for offloaded models.
            module._hf_hook.execution_device = execution_device
    if str(pipe._execution_device) != "cuda:0":
        raise RuntimeError("Pipeline execution device is not CUDA0 after installing audit hooks")
    return seen


def quantize_gpu(torch, image):
    if str(image.device) != "cuda:0" or image.ndim != 4 or image.shape[0] != 1 or image.shape[1] != 3:
        raise RuntimeError("Pipeline must return one CUDA NCHW RGB tensor")
    if not bool(torch.isfinite(image).all().item()):
        raise ValueError("Non-finite image output")
    # All pixel arithmetic and layout conversion stay on CUDA. Only final bytes
    # cross to host for Pillow's PNG codec; no Pillow resize/color conversion.
    return image.clamp(0, 1).mul(255).round().to(torch.uint8).permute(0, 2, 3, 1).contiguous()


def probe(torch):
    device = require_cuda(torch)
    values = torch.tensor([0., .25, .5, .75, 1., 0.], device="cuda:0").reshape(1, 3, 1, 2)
    quantized = quantize_gpu(torch, values)
    # Independent exact expected bytes in NHWC order, not generated by the
    # implementation being checked.
    if bytes(quantized.cpu().numpy().tobytes()) != bytes([0, 128, 255, 64, 191, 0]):
        raise RuntimeError("CUDA pixel quantization probe differs")
    matrix = torch.tensor([[1., 2.], [3., 4.]], device="cuda:0")
    if (matrix @ matrix).cpu().tolist() != [[7., 10.], [15., 22.]]:
        raise RuntimeError("CUDA matrix probe differs")
    torch.cuda.synchronize()
    return {"format": "aetherflow.flux-cuda-probe.v1", "status": "probe_passed",
            "qualified": False, "device": device, "quantization_matches": True,
            "matrix_matches": True, "scope": "Small native operators only; no model qualification"}


def runtime_identity():
    if not getattr(sys, "frozen", False):
        raise RuntimeError("Inference requires the private frozen runtime, not system Python")
    root = Path(sys.executable).resolve().parent
    path = root / "runtime-inventory.json"
    if regular(path).st_size > 8 * 2**20:
        raise ValueError("Runtime inventory exceeds8MiB")
    manifest = json.loads(path.read_text())
    if manifest.get("format") != "aetherflow.frozen-flux-cuda-runtime" or manifest.get("version") != 1:
        raise ValueError("Unsupported runtime inventory")
    rows = manifest["files"]
    if not 1 <= len(rows) <= 32768:
        raise ValueError("Runtime inventory outside bound")
    for row in rows:
        file = root / relative_path(row["path"])
        if regular(file).st_size != row["bytes"] or sha256(file) != row["sha256"]:
            raise RuntimeError("Private CUDA runtime inventory differs")
    expected = {row["path"] for row in rows} | {"runtime-inventory.json", "package.json"}
    observed = set()
    for directory, dirs, files in os.walk(root, followlinks=False):
        for name in dirs:
            folder = Path(directory) / name
            if folder.resolve(strict=True) != folder or folder.is_symlink() or getattr(folder.lstat(), "st_file_attributes", 0) & 0x400:
                raise ValueError("Runtime directory reparse/link refused")
        for name in files:
            relative = (Path(directory) / name).relative_to(root).as_posix()
            if relative not in expected:
                raise ValueError("Unexpected private runtime file")
            observed.add(relative)
    if observed != expected:
        raise ValueError("Incomplete private runtime inventory")
    versions = {key: importlib.metadata.version(key) for key in VERSIONS}
    if versions != VERSIONS:
        raise RuntimeError("CUDA dependency versions differ from enrollment")
    return hashlib.sha256(json.dumps(rows, sort_keys=True, separators=(",", ":")).encode()).hexdigest()


def run(root, output, request):
    if not output.is_absolute() or output.exists() or output.is_symlink():
        raise ValueError("Output directory must be new and absolute")
    model = verify_model(root)
    identity = runtime_identity()
    import torch
    device = require_cuda(torch)
    # Admission floor derives from exact BF16 checkpoint byte sizes, plus
    # workspace reserve. It is not an advertised supported-hardware minimum.
    needed = sum(x["bytes"] for x in catalog() if x["name"].endswith(".safetensors")) + 2 * 2**30
    mode = choose_placement(torch.cuda.mem_get_info(0)[0], needed, available_host_memory())
    device["cpu_offload"] = mode == "cuda-model-weight-offload"
    from diffusers import Flux2KleinPipeline
    output.mkdir(mode=0o700)
    os.environ.update(HF_HOME=str(output / "hf-cache"), TMP=str(output), TEMP=str(output))
    emit(progress="Loading verified FLUX.2 Klein on CUDA")
    pipe = Flux2KleinPipeline.from_pretrained(str(root), torch_dtype=torch.bfloat16,
                                              local_files_only=True, use_safetensors=True)
    try:
        seen = install_compute_audit(pipe, torch, mode)
        pipe.set_progress_bar_config(disable=True)
        generator = torch.Generator(device="cuda:0").manual_seed(request["seed"])
        emit(progress="Generating image on CUDA")
        started = time.monotonic()
        with torch.inference_mode():
            result = pipe(prompt=request["prompt"], width=request["width"], height=request["height"],
                          num_inference_steps=4, guidance_scale=1., generator=generator, output_type="pt")
            image = result.images
            if tuple(image.shape) != (1, 3, request["height"], request["width"]):
                raise RuntimeError("Unexpected CUDA image dimensions")
            pixels = quantize_gpu(torch, image)
            if set(seen) != {"text_encoder", "transformer", "vae"}:
                raise RuntimeError("Missing CUDA model computation placement evidence")
            if mode == "cuda-resident":
                require_cuda_modules(pipe)
            torch.cuda.synchronize()
            raw = pixels.cpu().numpy().tobytes()
        from PIL import Image
        destination = output / "result.png"
        Image.frombytes("RGB", (request["width"], request["height"]), raw).save(destination, format="PNG")
        return {"file": "result.png", "provider": f"{MODEL}@{REVISION}:torch-cuda:bf16:steps=4",
                "width": request["width"], "height": request["height"], "seed": request["seed"],
                **model, "backend": "torch-cuda", "steps": 4, "runtime_identity_sha256": identity,
                "image_output_conversion": "torch-cuda-uint8-final-readback", "cpu_image_conversion_forbidden": True,
                "compute_devices": ["cuda:0"], "placement_mode": mode,
                "audited_component_calls": seen, "gpu": device, "elapsed_seconds": time.monotonic()-started,
                "peak_cuda_bytes": torch.cuda.max_memory_allocated(0)}
    finally:
        del pipe
        torch.cuda.empty_cache()


def main(argv=None):
    argv = sys.argv[1:] if argv is None else argv
    try:
        if argv == ["--probe"]:
            import torch
            from diffusers import Flux2KleinPipeline
            report = probe(torch)
            report["pipeline"] = Flux2KleinPipeline.__name__
            emit(probe=report)
        elif len(argv) == 2 and argv[0] == "--verify-model":
            emit(verified_model=verify_model(Path(argv[1])))
        elif len(argv) == 2:
            request = parse_request(sys.stdin.buffer.readline(MAX_REQUEST + 1))
            # Third-party log output is not protocol JSON.
            import contextlib
            with contextlib.redirect_stdout(sys.stderr):
                result = run(Path(argv[0]), Path(argv[1]), request)
            emit(result=result)
        else:
            raise ValueError("Expected --probe, --verify-model ROOT, or MODEL_ROOT NEW_OUTPUT_DIR")
        return 0
    except Exception as error:
        emit(error=str(error)[:2048])
        return 1


if __name__ == "__main__":
    import multiprocessing
    multiprocessing.freeze_support()
    raise SystemExit(main())
