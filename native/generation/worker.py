"""Offline GPU-only HDRI worker; deliberately excludes image generation."""
import hashlib
import json
import os
import re
import sys
from pathlib import Path

os.environ.update(
    HF_HUB_OFFLINE="1",
    TRANSFORMERS_OFFLINE="1",
    HF_HUB_DISABLE_TELEMETRY="1",
    OPENCV_IO_ENABLE_OPENEXR="1",
    PYTORCH_ENABLE_MPS_FALLBACK="0",
)

OUTPUT = sys.stdout

def emit(**event):
    print(json.dumps(event, allow_nan=False), file=OUTPUT, flush=True)

def digest(path):
    hasher = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            hasher.update(block)
    return hasher.hexdigest()

def require_gpu_device(torch):
    if torch.backends.mps.is_available():
        return torch.device("mps")
    raise RuntimeError("This accepted HDRI worker requires MPS; CPU fallback is disabled")

def is_on_device(tensor, device):
    actual = tensor.device
    return actual.type == device.type and (device.index is None or actual.index == device.index)

def require_tensor_device(torch, tensor, device, name):
    if not torch.is_tensor(tensor) or not is_on_device(tensor, device):
        raise RuntimeError(f"{name} left the selected GPU device")

def hdri_linearize(torch, value):
    return torch.clamp(torch.exp2(value * 16.0) - 1.0, min=0.0).to(dtype=torch.float32)

def hdri_codec_bgr(pixels):
    return pixels.flip(dims=(-1,)).contiguous()

def verify_inventory(root):
    manifest = json.loads((root / "files.json").read_text())
    if not isinstance(manifest, dict) or not 1 <= len(manifest) <= 4096:
        raise ValueError("Invalid model inventory")
    root_real = root.resolve()
    for name, expected in manifest.items():
        path = root / name
        if path.is_symlink() or not path.resolve().is_relative_to(root_real) or digest(path) != expected:
            raise ValueError("Model inventory mismatch: reinstall package")
    return digest(root / "files.json")

def run(models, output, request):
    if request.get("version") != 1 or request.get("kind") != "hdri_generate":
        raise ValueError("This package accepts only hdri_generate")
    prompt = request.get("prompt")
    width = request.get("width")
    height = request.get("height")
    seed = request.get("seed")
    if not isinstance(prompt, str) or not prompt.strip() or len(prompt.encode()) > 4096:
        raise ValueError("Enter a prompt of at most 4096 bytes")
    if any(type(n) is not int or not 128 <= n <= 1024 or n % 16 for n in (width, height)) or type(seed) is not int or not 0 <= seed < 2**32:
        raise ValueError("Invalid dimensions or seed")

    root = models / "hdri"
    emit(progress="Verifying local HDRI model files")
    identity = verify_inventory(root)
    import torch
    torch.set_num_threads(min(8, os.cpu_count() or 1))
    device = require_gpu_device(torch)
    if device.type != "mps":
        raise RuntimeError("GPU backend required; CPU fallback is disabled")
    output.mkdir(parents=True, exist_ok=False)
    model_file = root / "model.pt"
    if digest(model_file) != "ec432dab1831f14d9a34becdcb1ed0806ad181ac54a5c26cb7e0087b8bd9bb76":
        raise ValueError("Unsupported HDRI checkpoint")
    import cv2
    from panorama import _build_prompt_model
    checkpoint = torch.load(model_file, map_location="cpu", weights_only=True)
    vocabulary = checkpoint["vocabulary"]
    tokens = re.findall("[a-z0-9]+", prompt.lower())[:32]
    if not tokens:
        raise ValueError("HDRI prompt needs alphanumeric words")
    token_ids = [vocabulary.get(token, vocabulary["<unk>"]) for token in tokens]
    token_ids += [0] * (32 - len(token_ids))
    model = _build_prompt_model(torch, torch.nn, torch.nn.functional, len(vocabulary))
    model.load_state_dict(checkpoint["model"])
    model.to(device)
    model.eval()
    if any(parameter.device.type != device.type for parameter in model.parameters()):
        raise RuntimeError("HDRI model left the selected GPU device")
    tokens_tensor = torch.tensor([token_ids], device=device)
    require_tensor_device(torch, tokens_tensor, device, "HDRI tokens")
    emit(progress=f"Generating research HDRI · {device}")
    with torch.inference_mode():
        value = model(tokens_tensor).squeeze(0).permute(1, 2, 0)
    require_tensor_device(torch, value, device, "HDRI output")
    pixels = hdri_linearize(torch, value)
    require_tensor_device(torch, pixels, device, "HDRI transfer output")
    if tuple(pixels.shape) != (128, 256, 3) or not bool(torch.isfinite(pixels).all().item()):
        raise ValueError("Invalid HDRI output")
    file = output / "result.exr"
    bgr = hdri_codec_bgr(pixels)
    require_tensor_device(torch, bgr, device, "HDRI codec input")
    if not cv2.imwrite(str(file), bgr.cpu().numpy()):
        raise ValueError("EXR encoder failed")
    provider = "hdr-prompt-v0.3-research:" + identity + ":device=" + device.type
    emit(result={"file": file.name, "provider": provider})

if __name__ == "__main__":
    import multiprocessing
    multiprocessing.freeze_support()
    try:
        line = sys.stdin.buffer.readline(16385)
        if len(line) > 16384:
            raise ValueError("Request exceeds limit")
        run(Path(sys.argv[1]), Path(sys.argv[2]), json.loads(line))
    except Exception as error:
        emit(error=str(error)[:2048])
        sys.exit(1)
