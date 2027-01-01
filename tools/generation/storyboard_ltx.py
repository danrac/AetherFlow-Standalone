"""Experimental one-panel LTX-Video animation worker (Apple Metal/MPS only).

Input JSON: {prompt, image, output, frames, seed}. ``prompt`` is passed as-is.
Output is a numbered PNG sequence and a compact JSON receipt on stdout. The
accepted temporal lengths are 1+8n, matching this VAE's temporal compression.
"""
from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
import resource
import subprocess
import sys
import time

LEGACY_BASE = (Path(os.environ.get("LOCALAPPDATA", str(Path.home() / "AppData" / "Local"))) / "AetherFlow" / "Models" if os.name == "nt" else Path.home() / "Library" / "Application Support" / "AetherFlow" / "Models" if sys.platform == "darwin" else Path(os.environ.get("XDG_CONFIG_HOME", str(Path.home() / ".config"))) / "AetherFlow" / "Models")
MODEL_LIBRARY_ROOT_ENV = "AETHERFLOW_MODEL_LIBRARY_ROOT"


def model_library_root_from_value(value):
    if value is None:
        return LEGACY_BASE
    root = Path(value)
    if not root.is_absolute() or root.resolve(strict=True) != root or not root.is_dir():
        raise ValueError("Configured model library must be an existing canonical directory")
    return root


BASE = model_library_root_from_value(os.environ.get(MODEL_LIBRARY_ROOT_ENV))
MODEL = BASE / "models/ltx-video-2b-0.9.5"
T5 = BASE / "models/t5-v1_1-xxl-bf16-from-kontext"
SIZE = (288, 512)  # 9:16; both dimensions divisible by LTX's 32-pixel spatial factor.
ALLOWED_FRAMES = (9, 17, 25, 33)  # LTX temporal grid: 1 + 8n.
GIB = 2**30
INVENTORY = {
    MODEL: "f9f0add1293c7522a081b7f87bee6212e4f1ef3918c1358e14fc48f6c6fc29f9",
    T5: "f6e697b4778b90c6ed144e3b8934afb3478810c5318e1aa7fc07d1db75ec3aec",
}


def verify_checkpoints():
    base_device = BASE.stat().st_dev
    if BASE.resolve(strict=True) != BASE or not BASE.is_dir():
        raise ValueError("Configured model library is unavailable or redirected")
    for folder, pin in INVENTORY.items():
        if folder.stat().st_dev != base_device:
            raise ValueError("LTX checkpoints must be on the configured model library volume")
        manifest = folder / "source-inventory.json"
        if manifest.resolve(strict=True) != manifest or manifest.stat().st_size > 65536:
            raise ValueError("LTX model inventory is redirected or oversized")
        raw = manifest.read_bytes()
        if hashlib.sha256(raw).hexdigest() != pin:
            raise ValueError("LTX model inventory differs from the verified pilot")
        for row in json.loads(raw)["files"]:
            path = folder / row["rfilename"]
            if (
                path.resolve(strict=True) != path
                or not path.is_file()
                or path.stat().st_dev != base_device
                or path.stat().st_size != row["size"]
            ):
                raise ValueError("A verified LTX checkpoint file is missing or changed")
            with path.open("rb") as stream:
                if "lfs" in row:
                    actual = hashlib.file_digest(stream, "sha256").hexdigest()
                    expected = row["lfs"]["sha256"]
                else:
                    data = stream.read()
                    actual = hashlib.sha1(f"blob {len(data)}\0".encode() + data, usedforsecurity=False).hexdigest()
                    expected = row["blobId"]
            if actual != expected:
                raise ValueError(f"Unverified LTX checkpoint file: {row['rfilename']}")

# Offline/local only, disable implicit CPU fallback and cap the MPS allocator.
os.environ.update(
    HF_HUB_OFFLINE="1", TRANSFORMERS_OFFLINE="1", HF_HUB_DISABLE_TELEMETRY="1",
    PYTORCH_ENABLE_MPS_FALLBACK="0", PYTORCH_MPS_HIGH_WATERMARK_RATIO="0.56",
    PYTORCH_MPS_LOW_WATERMARK_RATIO="0.46", TOKENIZERS_PARALLELISM="false",
)


def available_memory() -> int:
    report = subprocess.check_output(["/usr/bin/vm_stat"], text=True)
    page_size = os.sysconf("SC_PAGE_SIZE")
    pages = {name: int(value.strip().rstrip(".")) for name, value in
             (line.split(":", 1) for line in report.splitlines() if line.startswith("Pages "))}
    return (pages["Pages free"] + pages["Pages inactive"]) * page_size


def _safe_file(raw: object, suffix: str | None = None) -> Path:
    if not isinstance(raw, str) or not raw:
        raise ValueError("image/output paths must be non-empty strings")
    path = Path(raw)
    if path.is_symlink() or not path.exists():
        raise ValueError(f"Missing or symlink path: {path}")
    resolved = path.resolve(strict=True)
    if resolved != path.absolute():
        raise ValueError(f"Path must be canonical: {path}")
    if suffix is not None and path.suffix.casefold() != suffix:
        raise ValueError(f"Expected a {suffix} path")
    return path


def read_request(path: Path) -> dict:
    if path.is_symlink() or not path.is_file() or path.stat().st_size > 16 * 1024:
        raise ValueError("request must be a small regular JSON file")
    row = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(row, dict) or set(row) != {"prompt", "image", "output", "frames", "seed"}:
        raise ValueError("request keys must be prompt, image, output, frames, seed")
    if not isinstance(row["prompt"], str) or not row["prompt"].strip() or len(row["prompt"].encode()) > 4096:
        raise ValueError("prompt must be non-empty and at most 4,096 bytes")
    if type(row["frames"]) is not int or row["frames"] not in ALLOWED_FRAMES:
        raise ValueError(f"frames must be one of {ALLOWED_FRAMES}")
    if type(row["seed"]) is not int or not 0 <= row["seed"] < 2**32:
        raise ValueError("seed must be a 32-bit unsigned integer")
    image = _safe_file(row["image"], ".png")
    output = _safe_file(row["output"])
    if not output.is_dir() or any(output.iterdir()):
        raise ValueError("output must be an existing empty directory")
    return {**row, "image_path": image, "output_path": output}


def generate(request_path: Path) -> dict:
    row = read_request(request_path)
    if not MODEL.is_dir() or not T5.is_dir():
        raise RuntimeError("local LTX-Video and T5 checkpoint directories are required")
    verify_checkpoints()
    before = available_memory()
    if before < 8 * GIB:
        raise RuntimeError(f"LTX requires at least 8 GiB available before loading (found {before/GIB:.1f} GiB)")

    import gc
    import torch
    from diffusers import (AutoencoderKLLTXVideo, FlowMatchEulerDiscreteScheduler,
                          LTXConditionPipeline, LTXVideoTransformer3DModel)
    from diffusers.pipelines.ltx.pipeline_ltx_condition import LTXVideoCondition
    from PIL import Image
    from transformers import PreTrainedTokenizerFast, T5EncoderModel

    if not torch.backends.mps.is_available():
        raise RuntimeError("Apple Metal MPS is unavailable; CPU inference is disabled")
    torch.manual_seed(row["seed"])
    started = time.monotonic()
    events = []

    def report(message: str) -> None:
        torch.mps.synchronize()
        free = available_memory()
        events.append({"seconds": round(time.monotonic() - started, 3),
                       "event": message, "availableBytes": free,
                       "mpsDriverBytes": torch.mps.driver_allocated_memory()})
        if free < 4 * GIB:
            raise RuntimeError("available system memory dropped below 4 GiB")

    prompt = row["prompt"]
    negative = "color, gray shading, extra limbs, extra characters, text, patterns, camera motion, flicker"
    tokenizer = PreTrainedTokenizerFast(
        tokenizer_file=str(T5 / "tokenizer_2/tokenizer.json"),
        pad_token="<pad>", eos_token="</s>", unk_token="<unk>")
    tokens = tokenizer([negative, prompt], padding=True, truncation=False,
                       return_tensors="pt")
    if tokens.input_ids.shape[1] > 256:
        raise ValueError("prompt and notes exceed the 256-token local T5 limit")
    tokens = tokens.to("mps")
    report("loading local T5 encoder")
    encoder = T5EncoderModel.from_pretrained(
        T5 / "text_encoder_2", local_files_only=True, torch_dtype=torch.bfloat16,
        use_safetensors=True).to("mps")
    with torch.inference_mode():
        embeddings = encoder(tokens.input_ids, attention_mask=tokens.attention_mask).last_hidden_state
    if not torch.isfinite(embeddings).all().item():
        raise RuntimeError("T5 returned non-finite prompt embeddings")
    del encoder
    gc.collect()
    torch.mps.empty_cache()
    embeddings, mask = embeddings.to("mps"), tokens.attention_mask
    report("T5 unloaded; prompt embeddings staged")

    precision = torch.bfloat16
    transformer = LTXVideoTransformer3DModel.from_pretrained(
        MODEL, subfolder="transformer", local_files_only=True, torch_dtype=precision)
    vae = AutoencoderKLLTXVideo.from_pretrained(
        MODEL, subfolder="vae", local_files_only=True, torch_dtype=precision)
    if int(vae.temporal_compression_ratio) != 8:
        raise RuntimeError(f"unexpected LTX temporal compression ratio: {vae.temporal_compression_ratio}")
    vae.enable_tiling(tile_sample_min_height=192, tile_sample_min_width=192,
                      tile_sample_stride_height=128, tile_sample_stride_width=128)
    scheduler = FlowMatchEulerDiscreteScheduler.from_pretrained(
        MODEL, subfolder="scheduler", local_files_only=True)
    pipe = LTXConditionPipeline(scheduler=scheduler, vae=vae, text_encoder=None,
                                tokenizer=None, transformer=transformer).to("mps")
    pipe.set_progress_bar_config(disable=True)
    report("LTX model resident")

    with Image.open(row["image_path"]) as source:
        if source.format != "PNG" or source.size != (432, 768):
            raise ValueError("image must be the normalized 432×768 storyboard panel PNG")
        if row["image_path"].stat().st_size > 64 * 1024 * 1024:
            raise ValueError("storyboard panel PNG exceeds the 64 MiB input bound")
        if getattr(source, "n_frames", 1) != 1 or source.convert("RGBA").getchannel("A").getextrema() != (255, 255):
            raise ValueError("start panel must be an opaque single-frame PNG")
        condition_image = source.convert("RGB").resize(SIZE, Image.Resampling.LANCZOS)
    condition = LTXVideoCondition(image=condition_image, frame_index=0, strength=1.0)

    def on_step(pipeline, index, timestep, callback_kwargs):
        report(f"denoising {index + 1}/20")
        return callback_kwargs

    with torch.inference_mode():
        frames = pipe(
            conditions=[condition], height=SIZE[1], width=SIZE[0], num_frames=row["frames"],
            frame_rate=24, num_inference_steps=20, guidance_scale=3.0,
            image_cond_noise_scale=0.025, decode_timestep=0.05, decode_noise_scale=0.025,
            callback_on_step_end=on_step, prompt_embeds=embeddings[1:2],
            prompt_attention_mask=mask[1:2], negative_prompt_embeds=embeddings[:1],
            negative_prompt_attention_mask=mask[:1],
            generator=torch.Generator(device="cpu").manual_seed(row["seed"]),
            output_type="pil").frames
    report(f"decoded {len(frames[0]) if frames else 0} frames")
    if len(frames) != 1 or len(frames[0]) != row["frames"]:
        raise RuntimeError("LTX returned an unexpected frame count")
    for i, frame in enumerate(frames[0]):
        if frame.size != SIZE:
            raise RuntimeError("LTX returned an unexpected image size")
        target = row["output_path"] / f"{i:04d}.png"
        frame.convert("RGB").save(target, format="PNG")
    report("sequence written")
    return {"model": "ltx-video-2b-0.9.5", "backend": "pytorch-mps",
            "size": SIZE, "frames": row["frames"], "fps": 24, "seed": row["seed"],
            "elapsedSeconds": round(time.monotonic() - started, 3),
            "initialAvailableBytes": before,
            "peakRssBytes": resource.getrusage(resource.RUSAGE_SELF).ru_maxrss,
            "peakMpsDriverBytes": max((e["mpsDriverBytes"] for e in events), default=0),
            "events": events}


if __name__ == "__main__":
    try:
        if len(sys.argv) != 2:
            raise ValueError("usage: ltx_worker.py request.json")
        print(json.dumps(generate(Path(sys.argv[1])), separators=(",", ":")), flush=True)
    except (OSError, ValueError, RuntimeError, KeyError, TypeError, subprocess.SubprocessError) as exc:
        sys.exit(f"LTX storyboard worker: {exc}")
