"""Private ordered component staging primitives for the Z-Image prototype.

No production worker imports this module. Every component starts on meta,
only the named current component is materialized, and a retained result must
stay on the selected device across eviction.
"""
from __future__ import annotations

from collections.abc import Callable, Mapping

from lazy_safetensors import (DeviceSafeTensorMap, compatible_device,
                              evict_module_to_meta, stream_state_dict_to_device)


def initialize_supported_buffers(module, device: str) -> None:
    """Recreate the model's known config-derived, nonpersistent Qwen3 RoPE."""
    import torch
    nonpersistent_meta = [(name, child, child.inv_freq)
                          for name, child in module.named_modules()
                          if child.__class__.__name__ == "Qwen3RotaryEmbedding"
                          and hasattr(child, "inv_freq")
                          and child.inv_freq.device.type == "meta"]
    for name, child, _old in nonpersistent_meta:
        config = child.config
        rope_type = (config.rope_scaling or {}).get("rope_type", "default")
        if rope_type != "default":
            raise RuntimeError(f"unsupported Qwen3 RoPE buffer profile at {name}: {rope_type}")
        head_dim = getattr(config, "head_dim", None) or config.hidden_size // config.num_attention_heads
        theta = float(config.rope_theta)
        indices = torch.arange(0, head_dim, 2, dtype=torch.int64, device=device).to(torch.float32)
        inv_freq = 1.0 / (theta ** (indices / head_dim))
        child._buffers["inv_freq"] = inv_freq
        child.original_inv_freq = inv_freq
    remaining = [(name, str(value.device)) for name, value in module.named_buffers()
                 if value.device.type == "meta"]
    if remaining:
        raise RuntimeError(f"uninitialized meta buffers remain: {remaining[:8]}")


def evict_component(module) -> None:
    evict_module_to_meta(module)
    # Qwen3's dynamic RoPE keeps this Python attribute as an alias of its
    # nonpersistent buffer, outside named_buffers/state_dict registration.
    for child in module.modules():
        if child.__class__.__name__ == "Qwen3RotaryEmbedding" and hasattr(child, "inv_freq"):
            import torch
            child._buffers["inv_freq"] = torch.empty_like(child.inv_freq, device="meta")
            child.original_inv_freq = child.inv_freq
            if hasattr(child, "long_inv_freq"):
                del child.long_inv_freq


class OrderedComponentStages:
    ORDER = ("text_encoder", "transformer", "vae")

    def __init__(self, modules: Mapping[str, object], device: str,
                 cancelled: Callable[[], bool] = lambda: False,
                 streamed_components: Mapping[str, object] | None = None):
        if tuple(modules) != self.ORDER:
            raise ValueError("components must be supplied in text_encoder, transformer, vae order")
        if not device or device == "meta":
            raise ValueError("a concrete execution device is required")
        self.modules = dict(modules)
        self.device = device
        self.cancelled = cancelled
        self.streamed_components = dict(streamed_components or {})
        if not set(self.streamed_components).issubset(self.ORDER):
            raise ValueError("streamed component is outside the fixed stage order")
        self.index = 0
        self.active: str | None = None
        self.finished = False
        self._assert_all_meta()

    def _assert_all_meta(self) -> None:
        for name, module in self.modules.items():
            misplaced = [(n, str(p.device)) for n, p in module.named_parameters()
                         if p.device.type != "meta"]
            misplaced.extend((n, str(b.device)) for n, b in module.named_buffers()
                             if b.device.type != "meta")
            if misplaced:
                raise RuntimeError(f"inactive component {name} is materialized: {misplaced[:2]}")

    def load(self, name: str, tensors: DeviceSafeTensorMap) -> int:
        if self.finished or self.active is not None or self.index >= len(self.ORDER):
            raise RuntimeError("component stage is not ready for a load")
        expected = self.ORDER[self.index]
        if name != expected:
            raise RuntimeError(f"out-of-order component load: expected {expected}, got {name}")
        if self.cancelled():
            raise InterruptedError("cancelled before component materialization")
        self._assert_all_meta()
        module = self.modules[name]
        streamed = self.streamed_components.get(name)
        try:
            if streamed is None:
                loaded_bytes = stream_state_dict_to_device(module, tensors, self.device, self.cancelled)
                initialize_supported_buffers(module, self.device)
            else:
                loaded_bytes = streamed.begin(tensors)
        except BaseException:
            if streamed is None:
                evict_component(module)
            else:
                streamed.abort()
            self._assert_all_meta()
            raise
        self.active = name
        if streamed is None:
            self._assert_only_active_device()
        else:
            streamed._assert_residency(None)
        return loaded_bytes

    def _assert_only_active_device(self) -> None:
        for name, module in self.modules.items():
            active = name == self.active
            misplaced = [(n, str(p.device)) for n, p in module.named_parameters()
                         if not (compatible_device(p.device, self.device) if active
                                 else p.device.type == "meta")]
            misplaced.extend((n, str(b.device)) for n, b in module.named_buffers()
                             if not (compatible_device(b.device, self.device) if active
                                     else b.device.type == "meta"))
            if misplaced:
                raise RuntimeError(f"component residency violation in {name}: {misplaced[:2]}")

    def check_retained(self, *values) -> None:
        def visit(value):
            import torch
            if isinstance(value, torch.Tensor) and value.device.type != self.device.split(":", 1)[0]:
                raise RuntimeError(f"retained pipeline tensor left {self.device}: {value.device}")
            if isinstance(value, (tuple, list)):
                for item in value:
                    visit(item)
            elif isinstance(value, dict):
                for item in value.values():
                    visit(item)
        for value in values:
            visit(value)

    def release(self, name: str) -> None:
        if self.active != name:
            raise RuntimeError(f"cannot release inactive component {name}")
        streamed = self.streamed_components.get(name)
        if streamed is None:
            evict_component(self.modules[name])
        else:
            streamed.finish()
        self.active = None
        self.index += 1
        self._assert_all_meta()
        if self.index == len(self.ORDER):
            self.finished = True

    def abort(self) -> None:
        if self.active is not None:
            streamed = self.streamed_components.get(self.active)
            if streamed is None:
                evict_component(self.modules[self.active])
            else:
                streamed.abort()
            self.active = None
        self._assert_all_meta()
        self.finished = True


def build_zimage_rope_phases(transformer, device: str):
    """Return the pinned checkpoint's raw per-axis phases on ``device``.

    Exposing phase tensors lets the native diagnostic compare all phase bits
    before polar conversion. Frequency coefficients are tiny config metadata;
    position tables and phase arithmetic stay on the execution device.
    """
    import struct
    import torch

    rope = getattr(transformer, "rope_embedder", None)
    if rope is None:
        return []
    dims = tuple(rope.axes_dims)
    lengths = tuple(rope.axes_lens)
    theta = float(rope.theta)
    if dims != (32, 48, 48) or lengths != (1536, 512, 512) or theta != 256.0:
        raise RuntimeError("unsupported Z-Image RoPE profile")
    def f32(value):
        return struct.unpack("<f", struct.pack("<f", float(value)))[0]

    def truncate12(value):
        bits = struct.unpack("<I", struct.pack("<f", f32(value)))[0]
        return struct.unpack("<f", struct.pack("<I", bits & ~((1 << 12) - 1)))[0]

    phases = []
    for dimension, length in zip(dims, lengths):
        exponents = torch.arange(0, dimension, 2, dtype=torch.float64, device="cpu") / dimension
        frequencies = (1.0 / (theta ** exponents)).tolist()
        high, middle, low = [], [], []
        for frequency in frequencies:
            first = truncate12(frequency)
            second = truncate12(frequency - first)
            third = f32(frequency - first - second)
            high.append(first)
            middle.append(second)
            low.append(third)
        frequency_high = torch.tensor(high, dtype=torch.float32, device=device)
        frequency_middle = torch.tensor(middle, dtype=torch.float32, device=device)
        frequency_low = torch.tensor(low, dtype=torch.float32, device=device)
        positions = torch.arange(length, dtype=torch.float32, device=device).unsqueeze(1)
        a = positions * frequency_high.unsqueeze(0)
        b = positions * frequency_middle.unsqueeze(0)
        c = positions * frequency_low.unsqueeze(0)
        # Error-free TwoSum combines integer-position products from two
        # 12-significant-bit high parts and a full-f32 residual into the
        # correctly rounded float32 phase.
        first_sum = a + b
        first_virtual = first_sum - a
        first_error = (a - (first_sum - first_virtual)) + (b - first_virtual)
        second_sum = first_sum + c
        second_virtual = second_sum - first_sum
        second_error = (first_sum - (second_sum - second_virtual)) + (c - second_virtual)
        phase = second_sum + (first_error + second_error)
        if phase.device != torch.device(device) and not (device == "mps" and phase.device.type == "mps"):
            raise RuntimeError("Z-Image RoPE phase is on the wrong device")
        if not torch.isfinite(phase).all().item():
            raise RuntimeError("Z-Image RoPE phase is not finite")
        phases.append(phase)
    return phases


def initialize_zimage_rope_cache(transformer, device: str) -> int:
    """Prime the private complex64 Z-Image RoPE cache from target-device phases."""
    import torch

    rope = getattr(transformer, "rope_embedder", None)
    if rope is None:
        return 0
    if rope.freqs_cis is not None:
        raise RuntimeError("Z-Image RoPE cache was already initialized")
    phases = build_zimage_rope_phases(transformer, device)
    tables = []
    byte_count = 0
    for phase in phases:
        table = torch.polar(torch.ones_like(phase), phase).to(torch.complex64)
        if table.device.type != torch.device(device).type or not torch.isfinite(table.real).all().item() or not torch.isfinite(table.imag).all().item():
            raise RuntimeError("Z-Image RoPE table is invalid or on the wrong device")
        byte_count += table.numel() * table.element_size()
        tables.append(table)
    rope.freqs_cis = tables
    return byte_count


def evict_zimage_rope_cache(transformer) -> None:
    """Drop Diffusers' plain-attribute RoPE tables after transformer staging."""
    rope = getattr(transformer, "rope_embedder", None)
    if rope is not None and hasattr(rope, "freqs_cis"):
        rope.freqs_cis = None
