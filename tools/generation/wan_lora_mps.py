"""Minimal local Wan VACE adapter training using existing SafeTensors."""
import argparse
from contextlib import ExitStack
import fcntl
import hashlib
import json
import math
import os
import sys
from pathlib import Path
import re
import resource
import signal
import subprocess
import time

import psutil
import torch
from torch import nn
from safetensors import safe_open
from safetensors.torch import load_file, save_file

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
MODELS = BASE / "models/wan2.1-vace-1.3b-pilot"
WAN = MODELS / "vace-fp16/split_files/diffusion_models/wan2.1_vace_1.3B_fp16.safetensors"
VAE = MODELS / "vae/split_files/vae/wan_2.1_vae.safetensors"
WAN_SHA = "640ccc0577e6a5d4bb15cd91b11b699ef914fc55f126c5a1c544e152130784f2"
VAE_SHA = "2fc39d31359a4b0a64f55876d8ff7fa8d780956ae2cb13463b0223e15148976b"
GIB = 2**30
DIMS = 192
TARGETS = {
    f"blocks.{i}.attn1.{part}": f"blocks.{i}.self_attn.{native}"
    for i in range(26, 30)
    for part, native in (("to_q", "q"), ("to_v", "v"))
}
CANCEL = False
GPU_TELEMETRY = re.compile(r'\"Device Utilization %\"\s*=\s*(\d+)')


def pin(path, checksum):
    if path.resolve(strict=True) != path or path.stat().st_dev != BASE.stat().st_dev:
        raise ValueError("Redirected model path")
    with path.open("rb") as f:
        if hashlib.file_digest(f, "sha256").hexdigest() != checksum:
            raise ValueError(f"Model fingerprint mismatch: {path.name}")


def read_frames(path):
    import numpy as np
    from PIL import Image
    from PIL import ImageSequence
    if path.is_dir():
        frames = []
        for file in sorted(path.glob("frame-*.png")):
            with Image.open(file) as image:
                frames.append(image.convert("RGB"))
    else:
        with Image.open(path) as image:
            frames = [
                im.convert("RGB") for im in ImageSequence.Iterator(image)
            ]
    if len(frames) < 9:
        raise ValueError("Need at least nine approved preview frames")
    labels = [round(x * (len(frames) - 1) / 8) for x in range(9)]
    photos = []
    for i in labels:
        rgb = frames[i].convert("RGB")
        rgb.thumbnail((DIMS, DIMS), Image.Resampling.LANCZOS)
        canvas = Image.new("RGB", (DIMS, DIMS), "white")
        canvas.paste(rgb, ((DIMS - rgb.width) // 2, (DIMS - rgb.height) // 2))
        photos.append(np.asarray(canvas))
    return torch.from_numpy(np.stack(photos)).permute(
        3, 0, 1, 2).unsqueeze(0), labels, len(frames)


def available():
    return psutil.virtual_memory().available


def system_pressure():
    report = subprocess.run(["/usr/bin/memory_pressure", "-Q"],
                            capture_output=True,
                            text=True,
                            timeout=5,
                            check=False)
    for line in report.stdout.splitlines():
        if "System-wide memory free percentage" in line:
            return int(line.rsplit(":", 1)[1].strip().rstrip("%"))
    return None


def command_read(command):
    try:
        return subprocess.run(command,
                              capture_output=True,
                              text=True,
                              timeout=3,
                              check=True).stdout
    except (OSError, subprocess.SubprocessError):
        return ""


def machine_sample():
    log = command_read(
        ["/usr/sbin/ioreg", "-r", "-c", "IOAccelerator", "-d", "1"])
    reading = GPU_TELEMETRY.search(log)
    thermal_helper = os.environ.get("AFS_LORA_THERMAL_HELPER")
    return {
        "systemGpuUtilizationPercent":
        int(reading.group(1)) if reading else None,
        "thermalState":
        command_read([thermal_helper]).strip() or None
        if thermal_helper else None,
    }


def telemetry():
    data = {
        "availableBytes": available(),
        "systemSwapUsedBytes": psutil.swap_memory().used,
        "mpsAllocatedBytes": torch.mps.current_allocated_memory(),
        "mpsDriverBytes": torch.mps.driver_allocated_memory(),
        "maxRssBytes": resource.getrusage(resource.RUSAGE_SELF).ru_maxrss,
        "ssdFreeBytes": psutil.disk_usage(BASE).free,
        "systemFreePercentage": system_pressure()
    }
    return data


def check_memory(before):
    current = telemetry()
    if (current["availableBytes"] < 4 * GIB
            or current["systemSwapUsedBytes"] - before["systemSwapUsedBytes"]
            > 2 * GIB or current["mpsDriverBytes"] > 16 * GIB
            or (current["systemFreePercentage"] is not None
                and current["systemFreePercentage"] < 10)):
        raise RuntimeError(f"Training stopped at memory guard: {current}")
    return current


def allocate(cls, config, weights, convert):
    from accelerate import init_empty_weights
    with init_empty_weights():
        model = cls(**config)
    state = convert(load_file(weights))
    model.load_state_dict(state, strict=True, assign=True)
    del state
    model.requires_grad_(False)
    return model.to(device="mps", dtype=torch.bfloat16)


def load_backbone(cls, config, convert, stack, baseline):
    """Keep the trainable tail resident and stream frozen blocks to Metal."""
    from collections import defaultdict
    from accelerate import init_empty_weights

    with init_empty_weights():
        model = cls(**config)
    model.requires_grad_(False)
    expected = dict(model.named_parameters())
    if expected.keys() != model.state_dict().keys():
        raise ValueError("Unexpected persistent buffers in Wan backbone")
    weights = stack.enter_context(safe_open(WAN, framework="pt", device="cpu"))
    keys = convert({key: key for key in weights.keys()})
    if keys.keys() != expected.keys():
        raise ValueError(
            f"Weight manifest mismatch: missing {expected.keys()-keys.keys()}, extra {keys.keys()-expected.keys()}"
        )
    groups = defaultdict(list)
    frozen_blocks = {
        f"vace_blocks.{i}"
        for i in range(len(config["vace_layers"]))
    }
    frozen_blocks.update(f"blocks.{i}" for i in range(26))
    for key, original in keys.items():
        parts = key.split(".")
        prefix = ".".join(parts[:2])
        owner = model.get_submodule(key.rsplit(".",
                                               1)[0]) if "." in key else model
        groups[prefix if prefix in frozen_blocks else "resident"].append(
            (key, original, owner, parts[-1]))

    def place(tensors):
        for key, original, owner, name in tensors:
            value = weights.get_tensor(original)
            if value.shape != expected[key].shape:
                raise ValueError(f"Wrong shape for {key}")
            setattr(
                owner, name,
                nn.Parameter(value.to(device="mps", dtype=torch.bfloat16),
                             requires_grad=False))

    def admit(module, _):
        if CANCEL:
            raise InterruptedError("Cancelled between frozen GPU blocks")
        tensors = groups[block_names[module]]
        check_memory(baseline)
        place(tensors)

    def release(module, _, result):
        torch.mps.synchronize()
        for key, original, owner, name in groups[block_names[module]]:
            setattr(owner, name, expected[key])
        return result

    place(groups["resident"])
    for submodule in model.modules():
        for name, value in submodule.named_buffers(recurse=False):
            setattr(submodule, name, value.to(device="mps"))
    block_names = {
        model.get_submodule(path): path
        for path in sorted(frozen_blocks)
    }
    for module in block_names:
        stack.enter_context(module.register_forward_pre_hook(admit))
        stack.enter_context(module.register_forward_hook(release))
    print(
        f"Admitted {len(keys)} pinned tensors, with {len(block_names)} frozen blocks streamed on demand",
        flush=True)
    return model


def cache_clip(args):
    from diffusers import AutoencoderKLWan
    from diffusers.loaders.single_file_utils import convert_wan_vae_to_diffusers
    pin(VAE, VAE_SHA)
    frames, labels, count = read_frames(args.clip)
    print("Encoding real approved motion frames with frozen Wan VAE",
          flush=True)
    vae = allocate(AutoencoderKLWan, {}, VAE,
                   convert_wan_vae_to_diffusers).eval()
    with torch.no_grad():
        value = frames.to("mps", dtype=torch.bfloat16) / 127.5 - 1
        encoded = vae.encode(value).latent_dist.mode()
        mu = encoded.new_tensor(vae.config.latents_mean).view(1, 16, 1, 1, 1)
        std = encoded.new_tensor(vae.config.latents_std).view(1, 16, 1, 1, 1)
        latent = ((encoded - mu) / std).cpu().contiguous()
    assert tuple(
        latent.shape) == (1, 16, 3, 24, 24) and torch.isfinite(latent).all()
    dest = args.cache or args.output / "clip-latent.safetensors"
    if dest.exists():
        raise FileExistsError(dest)
    save_file({"latent": latent}, dest)
    (args.output / "clip-receipt.json"
     if args.cache is None else dest.with_suffix(".json")).write_text(
         json.dumps(
             {
                 "frames": labels,
                 "sourcePreviewFrameCount": count,
                 "source": str(args.clip),
                 "vaeSha256": VAE_SHA,
                 "mode": "mean, frozen VAE on MPS, square letterbox"
             },
             indent=2) + "\n")


class Lora(nn.Module):

    def __init__(self, base, rank):
        super().__init__()
        self.base = base
        self.down = nn.Linear(base.in_features,
                              rank,
                              bias=False,
                              device="mps",
                              dtype=torch.float32)
        self.up = nn.Linear(rank,
                            base.out_features,
                            bias=False,
                            device="mps",
                            dtype=torch.float32)
        nn.init.zeros_(self.up.weight)

    def forward(self, x):
        return self.base(x) + self.up(self.down(x.float())).to(x.dtype)


def checkpoint(root, adapters, optimizer, step, metadata):
    staging = root / f".checkpoint-{step:04}"
    staging.mkdir()
    plain = {}
    for name, adapter in adapters.items():
        native = "diffusion_model." + TARGETS[name]
        plain[native + ".lora_down.weight"] = adapter.down.weight.detach().cpu(
        ).contiguous()
        plain[
            native +
            ".lora_up.weight"] = adapter.up.weight.detach().cpu().contiguous()
    save_file(plain,
              staging / "adapter.safetensors",
              metadata={
                  "network_dim": "4",
                  "base_sha256": WAN_SHA
              })
    torch.save(optimizer.state_dict(), staging / "optimizer.pt")
    (staging / "step.json"
     ).write_text(json.dumps(dict(metadata, step=step), indent=2) + "\n")
    published = root / f"checkpoint-{step:04}"
    staging.rename(published)
    return published


def load_latents(args):
    files = args.latent or [args.output / "clip-latent.safetensors"]
    result = []
    for path in files:
        value = load_file(path)["latent"]
        if value.shape != (1, 16, 3, 24,
                           24) or not torch.isfinite(value).all():
            raise ValueError(
                "Only verified finite 9-frame 192px latents are supported")
        result.append(value.to(device="mps", dtype=torch.bfloat16))
    return result


def run(args, stack):
    from diffusers import WanVACETransformer3DModel
    from diffusers.loaders.single_file_utils import convert_wan_transformer_to_diffusers
    pin(WAN, WAN_SHA)
    latents = load_latents(args)
    metadata = {
        "baseSha256":
        WAN_SHA,
        "vaeSha256":
        VAE_SHA,
        "rank":
        4,
        "dtype":
        "bf16 backbone / fp32 LoRA",
        "conditioning":
        "zero text embeddings and zero VACE control tensors for the smoke test",
        "loss":
        "flow-matching MSE on real Wan VAE video latent",
        "checkpointing":
        True,
        "seed":
        42,
        "placement":
        "mmap frozen blocks, compute and train on MPS",
        "latentFiles": [p.name for p in (args.latent or [])]
        or ["clip-latent.safetensors"]
    }
    print("Opening exact local 1.3B VACE backbone for streamed MPS execution",
          flush=True)
    config = dict(num_attention_heads=12,
                  attention_head_dim=128,
                  ffn_dim=8960,
                  num_layers=30,
                  vace_layers=list(range(0, 30, 2)),
                  text_dim=4096)
    model = load_backbone(WanVACETransformer3DModel, config,
                          convert_wan_transformer_to_diffusers, stack,
                          telemetry())
    model.enable_gradient_checkpointing()
    model.train()
    adapters = {}
    torch.manual_seed(42)
    for target in TARGETS:
        name = target.rsplit(".", 1)
        owner = model.get_submodule(name[0])
        adapter = Lora(getattr(owner, name[1]), 4)
        setattr(owner, name[1], adapter)
        adapters[target] = adapter
    trainable = [p for p in model.parameters() if p.requires_grad]
    assert len(trainable) == 2 * len(TARGETS) and all(p.device.type == "mps"
                                                      for p in trainable)
    optimizer = torch.optim.AdamW(trainable, lr=1e-4, foreach=False)
    begin = 0
    if args.resume:
        entry = json.loads((args.resume / "step.json").read_text())
        assert entry["baseSha256"] == WAN_SHA
        loaded = load_file(args.resume / "adapter.safetensors")
        for name, a in adapters.items():
            native = "diffusion_model." + TARGETS[name]
            with torch.no_grad():
                a.down.weight.copy_(loaded[native + ".lora_down.weight"])
                a.up.weight.copy_(loaded[native + ".lora_up.weight"])
        optimizer.load_state_dict(
            torch.load(args.resume / "optimizer.pt",
                       weights_only=True,
                       map_location="cpu"))
        begin = entry["step"]
    for step in range(begin + 1, begin + 1 + args.steps):
        if (args.output / f"checkpoint-{step:04}").exists():
            raise FileExistsError(f"Step {step} already exists in this job")
    before = telemetry()
    print(f"Backbone resident on MPS: {before}", flush=True)
    for step in range(begin + 1, begin + 1 + args.steps):
        if CANCEL:
            break
        latent = latents[(step - 1) % len(latents)]
        checked = check_memory(before)
        started = time.monotonic()
        torch.manual_seed(42 + step)
        sigma = .45
        noise = torch.randn_like(latent)
        noisy = (1 - sigma) * latent + sigma * noise
        cond = torch.zeros((1, 16, 4096), device="mps", dtype=latent.dtype)
        guide = torch.zeros((1, 96, *latent.shape[2:]),
                            device="mps",
                            dtype=latent.dtype)
        predicted = model(hidden_states=noisy,
                          timestep=torch.tensor([450], device="mps"),
                          encoder_hidden_states=cond,
                          control_hidden_states=guide,
                          return_dict=False)[0]
        loss = (predicted.float() - (noise - latent).float()).square().mean()
        print("Wan forward complete", flush=True)
        loss.backward()
        grads = [p.grad for p in trainable if p.grad is not None]
        grad = math.sqrt(
            sum(float(g.detach().float().square().sum()) for g in grads))
        if not math.isfinite(grad) or grad <= 0 or not torch.isfinite(loss):
            raise RuntimeError("LoRA gradients are zero or nonfinite")
        prior = [p.detach().clone() for p in trainable]
        optimizer.step()
        torch.mps.synchronize()
        elapsed = time.monotonic() - started
        delta = max(
            float((p.detach() - q).abs().max())
            for p, q in zip(trainable, prior))
        if delta <= 0:
            raise RuntimeError("LoRA weights did not update")
        optimizer.zero_grad(set_to_none=True)
        data = dict(check_memory(before),
                    step=step,
                    seconds=elapsed,
                    loss=float(loss.detach()),
                    gradientNorm=grad,
                    largestWeightUpdate=delta,
                    trainableParameters=sum(p.numel() for p in trainable),
                    startAvailableBytes=checked["availableBytes"],
                    **machine_sample())
        directory = checkpoint(args.output, adapters, optimizer, step,
                               metadata)
        with (args.output / "Metrics.jsonl").open("a") as f:
            f.write(
                json.dumps(
                    dict(data,
                         checkpoint=directory.name,
                         adapterBytes=(directory / "adapter.safetensors"
                                       ).stat().st_size)) + "\n")
        print(json.dumps(data), flush=True)


def main():
    if BASE.resolve(strict=True) != BASE or not BASE.is_dir():
        raise ValueError("Configured model library is unavailable or redirected")
    base_device = BASE.stat().st_dev
    parser = argparse.ArgumentParser()
    parser.add_argument("output", type=Path)
    parser.add_argument("--clip", type=Path)
    parser.add_argument("--steps", type=int, default=0)
    parser.add_argument("--benchmark", action="store_true")
    parser.add_argument("--cache", type=Path)
    parser.add_argument("--latent", type=Path, action="append")
    parser.add_argument("--resume", type=Path)
    args = parser.parse_args()
    if not 0 <= args.steps <= (20 if args.benchmark else 5) or not (
            args.clip or args.steps):
        parser.error(
            "Provide --clip, 1–5 smoke steps, or --benchmark for up to 20 steps"
        )
    if args.benchmark and len(args.latent or []) < 2:
        parser.error("The benchmark requires several real latent files")
    if args.cache and not args.clip:
        parser.error("--cache is the destination for --clip")
    if os.environ.get("PYTORCH_ENABLE_MPS_FALLBACK"
                      ) != "0" or not torch.backends.mps.is_available():
        raise RuntimeError("Require MPS with CPU fallback explicitly disabled")
    admission = available()
    print(f"Admission available: {admission/GIB:.2f} GiB", flush=True)
    required = (8 if args.clip else 5) * GIB
    if admission < required:
        raise RuntimeError(
            "Insufficient memory for the requested video experiment")
    if not args.output.is_relative_to(BASE) or args.output.resolve(
    ) != args.output:
        raise ValueError("Stage outputs in the local AI store")
    if args.output.stat().st_dev != base_device:
        raise ValueError("Stage outputs on the configured model library volume")
    for path in [
            *([args.cache] if args.cache else []), *(args.latent or []),
            *([args.resume] if args.resume else [])
    ]:
        if not path.is_relative_to(args.output) or path.resolve() != path:
            raise ValueError("Use paths inside the current pilot job")

    def stop(*_):
        global CANCEL
        CANCEL = True

    signal.signal(signal.SIGTERM, stop)
    signal.signal(signal.SIGINT, stop)
    with (args.output / "job.lock").open("a+b") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        if args.clip:
            cache_clip(args)
        if args.steps and not CANCEL:
            with ExitStack() as stack:
                try:
                    run(args, stack)
                except InterruptedError:
                    if not CANCEL:
                        raise
        if CANCEL:
            print("Cancelled. Published checkpoints are preserved.",
                  flush=True)
            raise SystemExit(130)


if __name__ == "__main__":
    main()
