"""Bounded local MPS compute path for the AetherFlow Sugi & Nawa line-art pilot."""
from __future__ import annotations

import os
from pathlib import Path
from typing import Callable, Optional

from PIL import Image

# Pinned Diffusers SDXL inpainting layout; model_root points at the cloned repo.
MODEL_FILES = (
    "model_index.json",
    "scheduler/scheduler_config.json",
    "text_encoder/config.json",
    "text_encoder/model.fp16.safetensors",
    "text_encoder_2/config.json",
    "text_encoder_2/model.fp16.safetensors",
    "tokenizer/merges.txt",
    "tokenizer/vocab.json",
    "tokenizer/tokenizer_config.json",
    "tokenizer/special_tokens_map.json",
    "tokenizer_2/merges.txt",
    "tokenizer_2/vocab.json",
    "tokenizer_2/tokenizer_config.json",
    "tokenizer_2/special_tokens_map.json",
    "unet/config.json",
    "unet/diffusion_pytorch_model.fp16.safetensors",
    "vae/config.json",
    "vae/diffusion_pytorch_model.fp16.safetensors",
)

MAX_PIXELS = 2_073_600
INPAINT_STEPS = 24
INPAINT_STRENGTH = 0.35


class ProcessingError(RuntimeError):
    """Admission, runtime, or callback cancellation error."""


class Processor:
    def __init__(self, mode, model_root=None, prompt=None):
        if mode not in ("baseline", "inpaint"):
            raise ValueError("mode must be 'baseline' or 'inpaint'")
        self.mode = mode
        self.prompt = prompt or "clean monochrome line art, crisp ink outlines, flat white background"
        if mode == "inpaint":
            os.environ["HF_HUB_OFFLINE"] = "1"
            os.environ["TRANSFORMERS_OFFLINE"] = "1"
            os.environ["HF_HUB_DISABLE_TELEMETRY"] = "1"
        self.model_root = Path(model_root).expanduser() if model_root else None
        self._pipeline = None
        self.counters = {"admitted": 0, "completed": 0, "cancelled": 0}

    @property
    def versions(self):
        """Return installed engine versions without importing heavyweight engines."""
        import importlib.metadata as md
        result = {}
        for name in ("torch", "diffusers", "transformers", "Pillow", "psutil"):
            try:
                result[name] = md.version(name)
            except md.PackageNotFoundError:
                result[name] = None
        return result

    def provenance(self):
        return {"backend": "torch.mps", "torch": self.versions["torch"],
                "device": "mps", "mode": self.mode, "recipe": {
                    "baseline": "source-luminance-contrast-1.12-alpha-preserved",
                    "inpaint": "local-sdxl-inpaint-fp16-512-binary-mask"
                }[self.mode],
                "strength": INPAINT_STRENGTH if self.mode == "inpaint" else None,
                "inference_steps": INPAINT_STEPS if self.mode == "inpaint" else None,
                "guidance_scale": 5.0 if self.mode == "inpaint" else None,
                "prompt": self.prompt if self.mode == "inpaint" else None,
                "model_files": list(MODEL_FILES) if self.mode == "inpaint" else []}

    def _progress(self, callback, stage, **details):
        if callback is not None and callback({"stage": stage, **details}) is False:
            self.counters["cancelled"] += 1
            raise ProcessingError("processing cancelled by progress callback")

    def _admit(self, source, mask):
        if not isinstance(source, Image.Image) or source.mode != "RGBA":
            raise ProcessingError("source must be an RGBA PIL image")
        w, h = source.size
        if not w or not h or w * h > MAX_PIXELS:
            raise ProcessingError("source exceeds the pilot pixel limit")
        if mask is not None and (not isinstance(mask, Image.Image) or mask.mode != "L" or mask.size != source.size):
            raise ProcessingError("mask must be an exact-size 8-bit L image")
        if self.mode == "inpaint":
            if mask is None:
                raise ProcessingError("inpaint mode requires an explicit mask")
            if source.size != (512, 512):
                raise ProcessingError("inpaint requires 512 × 512 frames")
        import psutil

        reserve = 16 if self.mode == "inpaint" and self._pipeline is None else 2
        if psutil.virtual_memory().available < reserve * 1024**3:
            raise ProcessingError(f"At least {reserve} GiB of system memory must be available")

    def process(self, source: Image.Image, mask: Optional[Image.Image], seed: int,
                progress: Optional[Callable] = None) -> Image.Image:
        import numpy as np
        import torch

        self._admit(source, mask)
        if not torch.backends.mps.is_available():
            raise ProcessingError("MPS GPU is unavailable")
        self.counters["admitted"] += 1
        self._progress(progress, "admitted", size=source.size)

        try:
            with torch.inference_mode():
                rgba = torch.from_numpy(np.array(source, dtype=np.uint8)).to("mps")
                rgb = rgba[..., :3]
                edit = torch.from_numpy(np.array(mask, dtype=np.uint8)).to("mps") == 255 if mask else None
                color = rgb.to(torch.float32) / 255
                if self.mode == "inpaint":
                    color = self._inpaint(color, edit, seed, progress, torch)
                y = color[..., 0] * 0.2126 + color[..., 1] * 0.7152 + color[..., 2] * 0.0722
                mean = y.mean()
                clean = ((y - mean) * 1.12 + mean).clamp(0, 1)
                gray = (clean[..., None] * 255).round().to(torch.uint8).expand_as(rgb)
                if edit is not None:
                    gray = torch.where(edit[..., None], gray, rgb)
                image = torch.cat((gray, rgba[..., 3:]), dim=-1)
                result = Image.fromarray(image.to("cpu").numpy(), mode="RGBA")
        except ProcessingError:
            raise
        except Exception as error:
            raise ProcessingError(f"MPS processing failed: {error}") from error
        self._progress(progress, "complete", size=source.size)
        self.counters["completed"] += 1
        return result

    def _inpaint(self, color, edit, seed, progress, torch):
        if self.model_root is None:
            raise ProcessingError("Inpaint requires a pinned local model")
        if self._pipeline is None:
            self._progress(progress, "loading-local-model")
            from diffusers import StableDiffusionXLInpaintPipeline

            self._pipeline = StableDiffusionXLInpaintPipeline.from_pretrained(
                str(self.model_root), torch_dtype=torch.float16, local_files_only=True,
                use_safetensors=True, variant="fp16", add_watermarker=False,
            ).to("mps")
            self._pipeline.set_progress_bar_config(disable=True)

        def report_step(pipeline, step, timestep, tensors):
            self._progress(progress, "inpainting", step=step + 1, steps=pipeline.num_timesteps)
            return tensors

        # Diffusers uses its seeded CPU generator for latent noise on MPS.
        # All model inference and image math remain on MPS.
        generator = torch.Generator(device="cpu").manual_seed(seed)
        generated = self._pipeline(
            prompt=self.prompt, negative_prompt="color, shading, gradients, texture, blur",
            image=color.permute(2, 0, 1).unsqueeze(0),
            mask_image=edit.to(torch.float32).unsqueeze(0).unsqueeze(0),
            width=512, height=512, num_inference_steps=INPAINT_STEPS,
            strength=INPAINT_STRENGTH, guidance_scale=5.0,
            generator=generator, output_type="pt", callback_on_step_end=report_step,
        ).images
        if generated.device.type != "mps":
            raise ProcessingError("Inpaint returned pixels outside MPS")
        return generated[0].permute(1, 2, 0).to(torch.float32)
