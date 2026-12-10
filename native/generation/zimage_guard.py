#!/usr/bin/env python3
"""Private guarded Z-Image 128x128 diagnostic; never loads unless preflight passes."""
from __future__ import annotations
import argparse
import datetime as dt
import json
import math
import os
import pathlib
import shutil
import signal
import struct
import subprocess
import sys
import tempfile
import time
import stat

# Current checkpoint metadata: BF16-converted tensor bytes, not a measured peak.
MODEL_WEIGHT_BYTES = 20_522_393_030
DEFAULT_ACTIVATION_RESERVE = 4 * (1 << 30)
DEFAULT_OS_RESERVE = 3 * (1 << 30)
EXPECTED_DENOISE_STEPS = 9
MAX_TIMEOUT_SECONDS = 900
CPU_CONTROL_SCALAR_OPS = {
    # Diffusers/FlowMatch control code may materialize a one-element tensor to
    # choose a Python branch. These operators may read that scalar only; all
    # tensor arithmetic remains MPS-only.
    "aten._local_scalar_dense.default",
    "aten.is_nonzero.default",
}
CPU_CONTROL_DTYPES = {"torch.bool", "torch.int64", "torch.float32", "torch.float64"}


def activation_shape_estimate(model_root: pathlib.Path, width: int = 128, height: int = 128) -> dict:
    # Read only small JSON config files; no checkpoint tensors or model import.
    transformer = json.loads((model_root / "transformer/config.json").read_text())
    text = json.loads((model_root / "text_encoder/config.json").read_text())
    vae = json.loads((model_root / "vae/config.json").read_text())
    scale = 2 ** (len(vae["block_out_channels"]) - 1) * 2
    latent_h, latent_w = height // scale, width // scale
    latent_tokens = (latent_h // 2) * (latent_w // 2)
    text_tokens = 512
    total_tokens = latent_tokens + text_tokens
    bf16_bytes = 2
    return {
        "output_px": [width, height],
        "vae_scale_factor_in_pipeline": scale,
        "latent_shape_bchw": [1, transformer["in_channels"], latent_h, latent_w],
        "latent_token_count": latent_tokens,
        "max_text_tokens": text_tokens,
        "text_encoder_layer_count": int(text["num_hidden_layers"]),
        "transformer_token_count": total_tokens,
        "transformer_hidden_bytes_per_layer_output": total_tokens * transformer["dim"] * bf16_bytes,
        "approx_attention_score_bytes_per_layer": transformer["n_heads"] * total_tokens * total_tokens * bf16_bytes,
        "text_hidden_state_stack_upper_estimate_bytes": (text["num_hidden_layers"] + 1) * text_tokens * text["hidden_size"] * bf16_bytes,
        "latent_f32_bytes": transformer["in_channels"] * latent_h * latent_w * 4,
        "note": "Shape-only estimates; workspaces, allocator cache and actual peaks require instrumentation.",
    }


def model_loading_estimate(model_root: pathlib.Path) -> dict:
    """Header-only conservative peak estimate for the ordered sharded CPU load."""
    if os.name != "posix" or not hasattr(os, "O_NOFOLLOW") or not hasattr(os, "pread"):
        raise RuntimeError("safe header preflight requires POSIX no-follow/pread support")
    dtype_bytes = {"F64": 8, "F32": 4, "F16": 2, "BF16": 2, "I64": 8,
                   "I32": 4, "I16": 2, "I8": 1, "U8": 1, "BOOL": 1}
    assigned = 0
    peak = 0
    details = []
    component_bytes = {name: 0 for name in ("text_encoder", "transformer", "vae")}
    component_largest_source = {name: 0 for name in component_bytes}
    component_largest_target = {name: 0 for name in component_bytes}
    transformer_blocks = {}
    text_blocks = {}
    text_resident = {"source_bytes": 0, "target_bf16_bytes": 0,
                     "largest_source_tensor_bytes": 0,
                     "largest_target_tensor_bytes": 0}
    transformer_resident = {"source_bytes": 0, "target_bf16_bytes": 0,
                            "largest_source_tensor_bytes": 0,
                            "largest_target_tensor_bytes": 0}
    for component in ("text_encoder", "transformer", "vae"):
        component_dir = model_root / component
        if not component_dir.is_dir() or component_dir.is_symlink():
            raise ValueError(f"unsafe component directory: {component}")
        for path in sorted(component_dir.glob("*.safetensors")):
            fd = os.open(path, os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0))
            try:
                before = os.fstat(fd)
                if not stat.S_ISREG(before.st_mode):
                    raise ValueError(f"safetensors shard is not a regular file: {path.name}")
                prefix = os.pread(fd, 8, 0)
                if len(prefix) != 8:
                    raise ValueError(f"truncated safetensors header: {path.name}")
                header_size = struct.unpack("<Q", prefix)[0]
                if header_size > 64 * 1024 * 1024:
                    raise ValueError(f"oversized safetensors header: {path.name}")
                raw_header = os.pread(fd, header_size, 8)
                after = os.fstat(fd)
                named = path.lstat()
                identity = lambda st: (st.st_dev, st.st_ino, st.st_size, st.st_mtime_ns, st.st_ctime_ns)
                if (len(raw_header) != header_size or identity(before) != identity(after)
                        or identity(after) != identity(named) or path.is_symlink()):
                    raise ValueError(f"safetensors shard changed during header read: {path.name}")
                header = json.loads(raw_header)
            finally:
                os.close(fd)
            source_bytes = 0
            converted_extra = 0
            assigned_bytes = 0
            for name, entry in header.items():
                if name == "__metadata__":
                    continue
                offsets = entry["data_offsets"]
                size = offsets[1] - offsets[0]
                source_bytes += size
                source_dtype = entry["dtype"]
                component_largest_source[component] = max(component_largest_source[component], size)
                target_size = size
                if source_dtype in ("F64", "F32", "F16", "BF16"):
                    elements = 1
                    for axis in entry["shape"]:
                        elements *= axis
                    target_size = elements * 2
                    if source_dtype not in ("BF16", "F16"):
                        converted_extra += target_size
                elif source_dtype not in dtype_bytes:
                    raise ValueError(f"unsupported safetensors dtype {source_dtype}")
                assigned_bytes += target_size
                if component == "transformer":
                    parts = name.split(".", 2)
                    if (len(parts) == 3 and parts[0] in
                            ("noise_refiner", "context_refiner", "layers")
                            and parts[1].isdigit()):
                        owner = f"{parts[0]}.{int(parts[1])}"
                        group = transformer_blocks.setdefault(owner, {
                            "source_bytes": 0, "target_bf16_bytes": 0,
                            "largest_source_tensor_bytes": 0,
                            "largest_target_tensor_bytes": 0,
                            "tensor_count": 0,
                        })
                    else:
                        owner = None
                        group = transformer_resident
                    group["source_bytes"] += size
                    group["target_bf16_bytes"] += target_size
                    group["largest_source_tensor_bytes"] = max(
                        group["largest_source_tensor_bytes"], size)
                    group["largest_target_tensor_bytes"] = max(
                        group["largest_target_tensor_bytes"], target_size)
                    if owner is not None:
                        group["tensor_count"] += 1
                elif component == "text_encoder":
                    # Safetensors keys retain the checkpoint's `model.` prefix;
                    # the runtime PrefixNormalizedTensorMap removes it before
                    # loading Qwen3Model, whose module path is `layers.i`.
                    normalized = name[len("model."):] if name.startswith("model.") else name
                    parts = normalized.split(".", 2)
                    if len(parts) == 3 and parts[0] == "layers" and parts[1].isdigit():
                        owner = f"layers.{int(parts[1])}"
                        group = text_blocks.setdefault(owner, {
                            "source_bytes": 0, "target_bf16_bytes": 0,
                            "largest_source_tensor_bytes": 0,
                            "largest_target_tensor_bytes": 0, "tensor_count": 0,
                        })
                    else:
                        owner = None
                        group = text_resident
                    group["source_bytes"] += size
                    group["target_bf16_bytes"] += target_size
                    group["largest_source_tensor_bytes"] = max(
                        group["largest_source_tensor_bytes"], size)
                    group["largest_target_tensor_bytes"] = max(
                        group["largest_target_tensor_bytes"], target_size)
                    if owner is not None:
                        group["tensor_count"] += 1
                component_largest_target[component] = max(component_largest_target[component], target_size)
            # F32 source shard coexists with already assigned weights and the
            # converted entries accumulated from this shard. Same-dtype shards
            # are referenced by the model without an extra converted copy.
            shard_peak = assigned + source_bytes + converted_extra
            peak = max(peak, shard_peak)
            details.append({"component": component, "file": path.name,
                            "source_bytes": source_bytes, "assigned_bytes": assigned_bytes,
                            "estimated_peak_bytes": shard_peak})
            component_bytes[component] += assigned_bytes
            assigned += assigned_bytes
    return {"ordered_components": ["text_encoder", "transformer", "vae"],
            "estimated_final_weight_bytes": assigned,
            "component_bf16_bytes": component_bytes,
            "component_largest_source_tensor_bytes": component_largest_source,
            "component_largest_target_tensor_bytes": component_largest_target,
            "transformer_streaming_groups": {
                "resident": transformer_resident,
                "blocks": transformer_blocks,
                "block_count": len(transformer_blocks),
                "largest_block_target_bf16_bytes": max(
                    (item["target_bf16_bytes"] for item in transformer_blocks.values()), default=0),
                "largest_block_source_bytes": max(
                    (item["source_bytes"] for item in transformer_blocks.values()), default=0),
                "note": "Header-derived, grouped by exact top-level block prefix; not a runtime peak measurement.",
            },
            "text_encoder_streaming_groups": {
                "resident": text_resident,
                "blocks": text_blocks,
                "block_count": len(text_blocks),
                "largest_block_target_bf16_bytes": max(
                    (item["target_bf16_bytes"] for item in text_blocks.values()), default=0),
                "largest_block_source_bytes": max(
                    (item["source_bytes"] for item in text_blocks.values()), default=0),
                "largest_tensor_source_bytes": component_largest_source["text_encoder"],
                "largest_tensor_target_bytes": component_largest_target["text_encoder"],
                "note": "Header-derived; groups normalized model.layers.i checkpoint keys to Qwen3Model layers.i.",
            },
            "estimated_sharded_load_peak_bytes": peak,
            "shards": details,
            "note": "Conservative header-derived estimate; safetensors mmap/page reclamation and allocator behavior require measurement."}


def staged_component_budget(load_estimate: dict, activation: dict, *,
                            activation_reserve: int, os_reserve: int,
                            recommended_mps_bytes: int, max_mps_fraction: float) -> dict:
    """Estimate ordered component parking phases without loading tensors.

    Only embeddings survive text-encoder eviction and only latents survive
    transformer eviction. A dtype-converting tensor read counts both its
    source and destination during the copy. This is a planning estimate; it
    does not replace runtime allocator and available-memory checks.
    """
    weights = load_estimate["component_bf16_bytes"]
    largest_source = load_estimate["component_largest_source_tensor_bytes"]
    largest_target = load_estimate["component_largest_target_tensor_bytes"]
    embedding_bytes = int(activation["max_text_tokens"] * activation["text_hidden_size"] * 2)
    latent_bytes = int(activation["latent_f32_bytes"])
    retained_after = {"text_encoder": 0, "transformer": embedding_bytes,
                      "vae": latent_bytes}
    phases = []
    for component in ("text_encoder", "transformer", "vae"):
        source = int(largest_source.get(component, 0))
        target = int(largest_target.get(component, 0))
        transient = source + target if source > target else target
        phase_device = int(weights[component]) + retained_after[component] + transient + activation_reserve
        phase_system = phase_device + os_reserve
        phases.append({"component": component, "resident_component_bytes": int(weights[component]),
                       "retained_prior_outputs_bytes": retained_after[component],
                       "largest_tensor_transfer_transient_bytes": transient,
                       "activation_reserve_bytes": activation_reserve,
                       "os_reserve_bytes": os_reserve,
                       "estimated_mps_required_bytes": phase_device,
                       "estimated_system_available_required_bytes": phase_system})
    required_mps = max((p["estimated_mps_required_bytes"] for p in phases), default=0)
    required_system = max((p["estimated_system_available_required_bytes"] for p in phases), default=0)
    fraction = required_mps / recommended_mps_bytes if recommended_mps_bytes else None
    return {"mode": "ordered_text_transformer_vae_parking",
            "phases": phases,
            "max_estimated_mps_required_bytes": required_mps,
            "max_estimated_system_available_required_bytes": required_system,
            "recommended_mps_bytes": recommended_mps_bytes,
            "required_fraction_of_recommended_mps": fraction,
            "within_configured_mps_fraction": fraction is not None and fraction <= max_mps_fraction,
            "note": "Header and shape estimate only; direct target-device transfer, activation peaks, page-cache reclamation, and allocator overhead remain unmeasured at model scale."}


def streamed_component_budget(load_estimate: dict, activation: dict, *,
                              activation_reserve: int, os_reserve: int,
                              recommended_mps_bytes: int, max_mps_fraction: float,
                              driver_baseline_bytes: int, available_system_bytes: int,
                              activation_peak_measured: bool = False) -> dict:
    """Experimental header estimate for loading one transformer block at a time.

    This function is report-only. It never authorizes generation: full-model
    activation peaks and allocator behavior are unmeasured, so `accepted` is
    always false until a separate reviewed native checkpoint gate supplies
    measured evidence.
    """
    inventory = load_estimate.get("transformer_streaming_groups", {})
    blocks = inventory.get("blocks", {})
    if (inventory.get("block_count") != 34
            or len([key for key in blocks if key.startswith("noise_refiner.")]) != 2
            or len([key for key in blocks if key.startswith("context_refiner.")]) != 2
            or len([key for key in blocks if key.startswith("layers.")]) != 30):
        raise ValueError("streaming estimate requires the pinned 2+2+30 transformer topology")

    weights = load_estimate["component_bf16_bytes"]
    largest_source = load_estimate["component_largest_source_tensor_bytes"]
    largest_target = load_estimate["component_largest_target_tensor_bytes"]
    embedding_bytes = int(activation["max_text_tokens"] * activation["text_hidden_size"] * 2)
    latent_bytes = int(activation["latent_f32_bytes"])
    baseline = max(1_320_484_864, int(driver_baseline_bytes))

    def transfer_overlap(source: int, target: int) -> int:
        return int(source) + int(target)

    block_items = list(blocks.values())
    largest_block = max(block_items, key=lambda item: item["target_bf16_bytes"])
    text_transient = transfer_overlap(largest_source["text_encoder"],
                                      largest_target["text_encoder"])
    block_transient = max(transfer_overlap(item["largest_source_tensor_bytes"],
                                           item["largest_target_tensor_bytes"])
                          for item in block_items)
    vae_transient = transfer_overlap(largest_source["vae"], largest_target["vae"])
    phases = [
        {"component": "text_encoder", "resident_weight_bytes": int(weights["text_encoder"]),
         "retained_prior_outputs_bytes": 0, "block_weight_bytes": 0,
         "source_target_transfer_overlap_bytes": text_transient},
        {"component": "transformer", "resident_weight_bytes": int(
            inventory["resident"]["target_bf16_bytes"]),
         "retained_prior_outputs_bytes": embedding_bytes,
         "block_weight_bytes": int(largest_block["target_bf16_bytes"]),
         "source_target_transfer_overlap_bytes": block_transient},
        {"component": "vae", "resident_weight_bytes": int(weights["vae"]),
         "retained_prior_outputs_bytes": latent_bytes, "block_weight_bytes": 0,
         "source_target_transfer_overlap_bytes": vae_transient},
    ]
    for phase in phases:
        phase["activation_reserve_bytes"] = int(activation_reserve)
        phase["sampled_driver_baseline_bytes"] = baseline
        phase["os_reserve_bytes"] = int(os_reserve)
        phase["estimated_mps_bytes"] = (phase["resident_weight_bytes"]
            + phase["retained_prior_outputs_bytes"] + phase["block_weight_bytes"]
            + phase["source_target_transfer_overlap_bytes"]
            + phase["activation_reserve_bytes"] + phase["sampled_driver_baseline_bytes"])
        phase["estimated_system_available_bytes"] = phase["estimated_mps_bytes"] + phase["os_reserve_bytes"]
    required_mps = max(phase["estimated_mps_bytes"] for phase in phases)
    required_system = max(phase["estimated_system_available_bytes"] for phase in phases)
    ratio = required_mps / recommended_mps_bytes if recommended_mps_bytes else None
    fits_mps = ratio is not None and ratio <= max_mps_fraction
    fits_system = required_system <= int(available_system_bytes)
    estimate_fits = fits_mps and fits_system
    estimated_refusals = []
    if not fits_mps:
        estimated_refusals.append("estimated streamed MPS working set exceeds the configured fraction")
    if not fits_system:
        estimated_refusals.append("current system-available memory is below the streamed estimate plus OS reserve")
    return {
        "mode": "experimental_streamed_transformer_one_block_at_a_time",
        "accepted": False,
        "estimate_fits_current_configured_budget": estimate_fits,
        "estimate_fits_mps_fraction": fits_mps,
        "estimate_fits_current_system_available": fits_system,
        "current_system_available_bytes": int(available_system_bytes),
        "estimated_refusals": estimated_refusals,
        "activation_peak_measured": bool(activation_peak_measured),
        "native_full_checkpoint_gate_required": True,
        "block_count": inventory["block_count"],
        "phase_estimates": phases,
        "max_estimated_mps_bytes": required_mps,
        "max_estimated_system_available_bytes": required_system,
        "recommended_mps_bytes": int(recommended_mps_bytes),
        "estimated_fraction_of_recommended_mps": ratio,
        "largest_block_target_bf16_bytes": int(largest_block["target_bf16_bytes"]),
        "largest_block_source_bytes": int(largest_block["source_bytes"]),
        "largest_source_target_transfer_overlap_bytes": block_transient,
        "retained_transformer_target_bf16_bytes": int(inventory["resident"]["target_bf16_bytes"]),
        "note": "Header-derived estimate only. The observed VAE driver allocation is a point baseline, not peak; transformer activations, attention workspace, allocator cache, and full-generation peaks remain unmeasured.",
    }


def streamed_text_and_transformer_budget(load_estimate: dict, activation: dict, *,
                                         activation_reserve: int, os_reserve: int,
                                         recommended_mps_bytes: int, max_mps_fraction: float,
                                         driver_baseline_bytes: int,
                                         available_system_bytes: int) -> dict:
    """Conservative dual-stream estimate; never reduces configured reserves.

    The text load phase deliberately budgets the largest text tensor source and
    target together while the resident state and one decoder layer are live.
    This includes the large embedding transfer even though it is not a layer.
    """
    if (type(activation_reserve) is not int
            or activation_reserve < DEFAULT_ACTIVATION_RESERVE
            or type(os_reserve) is not int or os_reserve < DEFAULT_OS_RESERVE
            or type(max_mps_fraction) not in (int, float)
            or not math.isfinite(max_mps_fraction)
            or not 0 < max_mps_fraction <= 0.95
            or type(recommended_mps_bytes) is not int or recommended_mps_bytes <= 0
            or type(available_system_bytes) is not int or available_system_bytes < 0):
        raise ValueError("dual-stream memory limits cannot reduce reserves or exceed the 0.95 MPS fraction")
    text = load_estimate.get("text_encoder_streaming_groups", {})
    text_blocks = text.get("blocks", {})
    transformer = load_estimate.get("transformer_streaming_groups", {})
    transformer_blocks = transformer.get("blocks", {})
    expected_text_blocks = {f"layers.{index}" for index in range(36)}
    expected_transformer_blocks = ({f"noise_refiner.{index}" for index in range(2)}
        | {f"context_refiner.{index}" for index in range(2)}
        | {f"layers.{index}" for index in range(30)})
    if (activation.get("text_encoder_layer_count") != 36
            or text.get("block_count") != 36 or set(text_blocks) != expected_text_blocks
            or transformer.get("block_count") != 34
            or set(transformer_blocks) != expected_transformer_blocks):
        raise ValueError("dual streaming requires pinned Qwen3 36-layer and Z-Image 2+2+30 topology")
    weights = load_estimate["component_bf16_bytes"]
    largest_source = load_estimate["component_largest_source_tensor_bytes"]
    largest_target = load_estimate["component_largest_target_tensor_bytes"]
    activation = dict(activation)
    embedding = int(activation["max_text_tokens"] * activation["text_hidden_size"] * 2)
    latent = int(activation["latent_f32_bytes"])
    largest_text_block = max(int(item["target_bf16_bytes"]) for item in text_blocks.values())
    largest_transformer_block = max(int(item["target_bf16_bytes"])
                                    for item in transformer_blocks.values())
    transformer_resident = int(transformer["resident"]["target_bf16_bytes"])
    if (int(text["resident"]["target_bf16_bytes"])
            + sum(int(item["target_bf16_bytes"]) for item in text_blocks.values())
            != int(weights["text_encoder"])):
        raise ValueError("Qwen3 streaming groups do not account for the full text checkpoint")
    if (transformer_resident
            + sum(int(item["target_bf16_bytes"]) for item in transformer_blocks.values())
            != int(weights["transformer"])):
        raise ValueError("Z-Image streaming groups do not account for the full transformer checkpoint")
    transformer_transient = max(
        int(item["largest_source_tensor_bytes"]) + int(item["largest_target_tensor_bytes"])
        for item in transformer_blocks.values())
    vae_transient = int(largest_source["vae"]) + int(largest_target["vae"])
    largest_text_transfer = (int(text["largest_tensor_source_bytes"])
                             + int(text["largest_tensor_target_bytes"]))
    driver = max(1_320_484_864, int(driver_baseline_bytes))
    text_load_projection = {
        "resident_target_bytes": int(text["resident"]["target_bf16_bytes"]),
        "resident_largest_source_bytes": int(text["resident"]["largest_source_tensor_bytes"]),
        "resident_largest_target_bytes": int(text["resident"]["largest_target_tensor_bytes"]),
        "layers": {name: {
            "target_bytes": int(item["target_bf16_bytes"]),
            "largest_source_bytes": int(item["largest_source_tensor_bytes"]),
            "largest_target_bytes": int(item["largest_target_tensor_bytes"]),
        } for name, item in text_blocks.items()},
    }
    phases = [
        {"component": "text_encoder", "resident_weight_bytes": int(text["resident"]["target_bf16_bytes"]),
         "active_block_bytes": largest_text_block,
         "source_target_transfer_overlap_bytes": largest_text_transfer,
         "retained_prior_outputs_bytes": 0},
        {"component": "transformer", "resident_weight_bytes": transformer_resident,
         "active_block_bytes": largest_transformer_block,
         "source_target_transfer_overlap_bytes": transformer_transient,
         "retained_prior_outputs_bytes": embedding},
        {"component": "vae", "resident_weight_bytes": int(weights["vae"]),
         "active_block_bytes": 0, "source_target_transfer_overlap_bytes": vae_transient,
         "retained_prior_outputs_bytes": latent},
    ]
    for phase in phases:
        phase["activation_reserve_bytes"] = int(activation_reserve)
        phase["sampled_driver_baseline_bytes"] = driver
        phase["os_reserve_bytes"] = int(os_reserve)
        phase["estimated_mps_bytes"] = (phase["resident_weight_bytes"]
            + phase["active_block_bytes"] + phase["source_target_transfer_overlap_bytes"]
            + phase["retained_prior_outputs_bytes"] + phase["activation_reserve_bytes"]
            + phase["sampled_driver_baseline_bytes"])
        phase["estimated_system_available_bytes"] = phase["estimated_mps_bytes"] + phase["os_reserve_bytes"]
    required_mps = max(item["estimated_mps_bytes"] for item in phases)
    required_system = max(item["estimated_system_available_bytes"] for item in phases)
    ratio = required_mps / recommended_mps_bytes if recommended_mps_bytes else None
    fits_mps = ratio is not None and ratio <= max_mps_fraction
    fits_system = required_system <= int(available_system_bytes)
    return {
        "mode": "streamed_text_and_transformer",
        "accepted": bool(fits_mps and fits_system),
        "estimate_fits_mps_fraction": bool(fits_mps),
        "estimate_fits_current_system_available": bool(fits_system),
        "current_system_available_bytes": int(available_system_bytes),
        "required_fraction_of_recommended_mps": ratio,
        "estimated_mps_required_bytes": required_mps,
        "estimated_system_available_required_bytes": required_system,
        "phases": phases,
        "text_load_projection": text_load_projection,
        "text_layer_count": len(text_blocks),
        "transformer_block_count": len(transformer_blocks),
        "conservative_text_transfer_overlap_bytes": largest_text_transfer,
        "activation_peak_measured": False,
        "note": "Header-only conservative estimate; the full resident text tensor map is replaced by resident non-layer tensors plus one Qwen3 decoder layer. Largest text-tensor source and target overlap is budgeted with that active layer. No MPS run has established allocator peaks.",
    }


def emit(event: dict) -> None:
    print(json.dumps(event, sort_keys=True, allow_nan=False), flush=True)


def utc_now() -> str:
    return dt.datetime.now(dt.timezone.utc).isoformat()


def memory_pressure_free_percent() -> int | None:
    try:
        proc = subprocess.run(["memory_pressure", "-Q"], capture_output=True, text=True, timeout=3, check=True)
    except (OSError, subprocess.SubprocessError):
        return None
    for line in proc.stdout.splitlines():
        if "System-wide memory free percentage:" in line:
            try:
                return int(line.split(":", 1)[1].strip().rstrip("%"))
            except ValueError:
                return None
    return None


def system_snapshot() -> dict:
    import psutil
    vm = psutil.virtual_memory()
    return {
        "timestamp": utc_now(),
        "physical_total_bytes": vm.total,
        "available_bytes": vm.available,
        "process_rss_bytes": psutil.Process().memory_info().rss,
        "memory_pressure_free_percent": memory_pressure_free_percent(),
    }


def query_mps_recommended(python: str) -> dict:
    # Env is installed before the child imports Torch; no model is loaded here.
    probe_env = mps_allocator_environment(0.95)
    code = (
        "import json,torch; "
        "d={'built':torch.backends.mps.is_built(),'available':torch.backends.mps.is_available()}; "
        "d.update({'recommended':torch.mps.recommended_max_memory(),"
        "'current':torch.mps.current_allocated_memory(),"
        "'driver':torch.mps.driver_allocated_memory()} if d['available'] else {}); "
        "print(json.dumps(d))"
    )
    proc = subprocess.run([python, "-c", code], env=probe_env, capture_output=True, text=True, timeout=30)
    if proc.returncode:
        raise RuntimeError(f"MPS no-load query failed: {proc.stderr[-1000:]}")
    return json.loads(proc.stdout.strip().splitlines()[-1])


def validate_runtime_mps_limit(requested_bytes: int, recommended_bytes: int,
                               configured_high_ratio: float) -> int:
    """Reject a runtime budget that exceeds the allocator's actual hard cap."""
    if type(requested_bytes) is not int or requested_bytes <= 0:
        raise ValueError("runtime MPS limit must be a positive integer")
    if type(recommended_bytes) is not int or recommended_bytes <= 0:
        raise ValueError("recommended MPS memory must be a positive integer")
    if (not isinstance(configured_high_ratio, (int, float))
            or not math.isfinite(configured_high_ratio)
            or not 0.0 < configured_high_ratio <= 0.95):
        raise ValueError("configured MPS high-watermark ratio is invalid")
    cap_bytes = int(recommended_bytes * configured_high_ratio)
    if requested_bytes > cap_bytes:
        raise ValueError("runtime MPS limit exceeds the configured allocator high-watermark")
    return cap_bytes


def mps_allocator_environment(high_ratio: float, base_env: dict[str, str] | None = None) -> dict[str, str]:
    """Set a consistent MPS allocator high/low pair before importing Torch."""
    if not math.isfinite(high_ratio) or not 0.0 < high_ratio <= 0.95:
        raise ValueError("MPS high-watermark ratio must be finite and in (0, 0.95]")
    env = dict(os.environ if base_env is None else base_env)
    low_ratio = high_ratio * 0.8
    if not 0.0 < low_ratio < high_ratio:
        raise ValueError("MPS low-watermark ratio must be positive and lower than high-watermark ratio")
    env["PYTORCH_MPS_HIGH_WATERMARK_RATIO"] = format(high_ratio, ".6f")
    env["PYTORCH_MPS_LOW_WATERMARK_RATIO"] = format(low_ratio, ".6f")
    env["PYTORCH_ENABLE_MPS_FALLBACK"] = "0"
    return env


def assess_budget(args: argparse.Namespace, base: dict, mps: dict, load_estimate: dict) -> dict:
    full_device_weights = MODEL_WEIGHT_BYTES
    largest_component = max(load_estimate["component_bf16_bytes"].values(), default=0)
    device_weights = largest_component if args.parking else full_device_weights
    required_mps = device_weights + args.activation_reserve
    # MPS is unified memory on this target. Component parking changes the
    # accelerator working set, but the module moves between CPU/MPS storage;
    # do not count the active component as a second physical copy.
    load_peak_floor = load_estimate["estimated_sharded_load_peak_bytes"] + args.os_reserve
    inference_floor = MODEL_WEIGHT_BYTES + args.activation_reserve + args.os_reserve
    required_system = max(load_peak_floor, inference_floor)
    reasons = []
    if not mps.get("built") or not mps.get("available"):
        reasons.append("MPS backend is not available")
    recommended = int(mps.get("recommended", 0))
    if recommended < required_mps:
        reasons.append("MPS recommended working set is below weights plus activation reserve")
    if recommended * args.max_mps_fraction < required_mps:
        reasons.append("configured MPS fraction cannot hold estimated weights plus activation reserve")
    if base["available_bytes"] < required_system:
        reasons.append("current system-available memory is below the estimated peak phase plus protected headroom")
    pressure = base["memory_pressure_free_percent"]
    if pressure is not None and pressure < args.min_free_percent:
        reasons.append("system memory pressure is above the configured limit")
    ratio = min(args.max_mps_fraction, required_mps / recommended) if recommended else 0.0
    report = {
        "timestamp": utc_now(), "system": base, "mps": mps,
        "estimated_bf16_weight_bytes": MODEL_WEIGHT_BYTES,
        "estimated_device_weight_bytes": device_weights,
        "parking_mode": args.parking,
        "model_loading_estimate": load_estimate,
        "activation_reserve_bytes": args.activation_reserve,
        "os_reserve_bytes": args.os_reserve,
        "required_mps_bytes": required_mps,
        "required_system_available_bytes": required_system,
        "load_peak_system_floor_bytes": load_peak_floor,
        "resident_inference_system_floor_bytes": inference_floor,
        "selected_mps_limit_fraction": ratio,
        "mps_high_watermark_env": format(ratio, ".6f"),
        "mps_low_watermark_env": format(ratio * 0.8, ".6f") if ratio > 0 else "0.000000",
        "min_free_percent": args.min_free_percent,
        "accepted": not reasons,
        "refusals": reasons,
    }
    return report


def preflight(args: argparse.Namespace, python: str) -> dict:
    base = system_snapshot()
    mps = query_mps_recommended(python)
    model_root = pathlib.Path(args.model_root).resolve(strict=True)
    load_estimate = model_loading_estimate(model_root)
    report = assess_budget(args, base, mps, load_estimate)
    report["activation_shapes"] = activation_shape_estimate(model_root)
    report["activation_shapes"]["text_hidden_size"] = json.loads(
        (model_root / "text_encoder/config.json").read_text())["hidden_size"]
    report["staged_component_budget"] = staged_component_budget(
        load_estimate, report["activation_shapes"],
        activation_reserve=args.activation_reserve, os_reserve=args.os_reserve,
        recommended_mps_bytes=int(mps.get("recommended", 0)),
        max_mps_fraction=args.max_mps_fraction)
    return report


def child_run(args: argparse.Namespace) -> int:
    # This process was started with memory/fallback limits in its environment.
    if os.environ.get("AFS_ZIMAGE_PREFLIGHT_OK") != "1":
        raise RuntimeError("diagnostic child must be launched by the guarded parent preflight")
    import psutil
    if os.environ.get("PYTORCH_ENABLE_MPS_FALLBACK") != "0":
        raise RuntimeError("MPS fallback must be disabled before importing Torch")
    high_ratio = float(os.environ.get("PYTORCH_MPS_HIGH_WATERMARK_RATIO", "nan"))
    low_ratio = float(os.environ.get("PYTORCH_MPS_LOW_WATERMARK_RATIO", "nan"))
    if not (math.isfinite(low_ratio) and math.isfinite(high_ratio) and 0.0 < low_ratio < high_ratio <= 0.95):
        raise RuntimeError("MPS allocator watermarks must be ordered before importing Torch")
    import torch
    if not torch.backends.mps.is_built() or not torch.backends.mps.is_available():
        raise RuntimeError("MPS-only diagnostic requires an available MPS device")
    fraction = float(os.environ["PYTORCH_MPS_HIGH_WATERMARK_RATIO"])
    torch.mps.set_per_process_memory_fraction(fraction)
    device = torch.device("mps")
    proc = psutil.Process()

    def stats() -> dict:
        torch.mps.synchronize()
        return {"rss_bytes": proc.memory_info().rss,
                "mps_current_bytes": torch.mps.current_allocated_memory(),
                "mps_driver_bytes": torch.mps.driver_allocated_memory()}

    def stage(name: str, **extra) -> None:
        emit({"stage": name, "timestamp": utc_now(), "monotonic": time.monotonic(), **stats(), **extra})

    def _walk_tensors(obj):
        if isinstance(obj, torch.Tensor):
            yield obj
        elif isinstance(obj, (tuple, list)):
            for item in obj:
                yield from _walk_tensors(item)
        elif isinstance(obj, dict):
            for item in obj.values():
                yield from _walk_tensors(item)

    class RequireMpsTensorOps(torch.utils._python_dispatch.TorchDispatchMode):
        def __init__(self):
            super().__init__()
            self.cpu_control_scalar_reads = 0

        def _check(self, obj, where: str) -> None:
            if isinstance(obj, torch.Tensor):
                if obj.device.type != "mps":
                    raise RuntimeError(f"CPU/non-MPS tensor encountered in guarded GPU operation at {where}: {obj.device}")
            elif isinstance(obj, (tuple, list)):
                for item in obj:
                    self._check(item, where)
            elif isinstance(obj, dict):
                for item in obj.values():
                    self._check(item, where)

        def __torch_dispatch__(self, func, types, args=(), kwargs=None):
            kwargs = kwargs or {}
            op_name = str(func)
            tensors = list(_walk_tensors((args, kwargs)))
            if (op_name in CPU_CONTROL_SCALAR_OPS and tensors
                    and all(t.device.type == "cpu" and t.numel() == 1
                            and str(t.dtype) in CPU_CONTROL_DTYPES for t in tensors)):
                # A bounded scalar read is control flow only; never allow CPU
                # tensor arithmetic or a vector/latent readback.
                self.cpu_control_scalar_reads += 1
                return func(*args, **kwargs)
            if "_to_copy" in op_name:
                # Explicit CPU↔MPS transfer is allowed for component parking;
                # the next non-transfer tensor operation must be MPS-only.
                for tensor in _walk_tensors((args, kwargs)):
                    if tensor.device.type not in ("mps", "cpu"):
                        raise RuntimeError(f"unexpected transfer input device: {tensor.device}")
                out = func(*args, **kwargs)
                for tensor in _walk_tensors(out):
                    if tensor.device.type not in ("mps", "cpu"):
                        raise RuntimeError(f"unexpected transfer output device: {tensor.device}")
                return out
            self._check(args, f"{func} input")
            self._check(kwargs, f"{func} input")
            out = func(*args, **kwargs)
            self._check(out, f"{func} output")
            return out

    root = pathlib.Path(args.model_root).resolve(strict=True)
    output = pathlib.Path(args.output_dir).resolve()
    output.mkdir(mode=0o700, parents=False, exist_ok=False)
    from diffusers import ZImagePipeline
    import torch.nn as nn

    stage("load_begin", device=str(device), model_root=str(root))
    with torch.inference_mode():
        pipe = ZImagePipeline.from_pretrained(str(root), torch_dtype=torch.bfloat16,
                                              local_files_only=True, use_safetensors=True)
    stage("cpu_load_complete")
    if args.parking:
        pipe.enable_model_cpu_offload(device="mps")
    else:
        pipe.to(device)
    pipe.vae.enable_slicing()
    pipe.vae.enable_tiling()
    for label in ("text_encoder", "transformer", "vae"):
        module = getattr(pipe, label)
        wrong = [(name, str(p.device)) for name, p in module.named_parameters() if p.device.type != "mps"]
        if wrong and not args.parking:
            raise RuntimeError(f"{label} parameters not on MPS after pipe.to: {wrong[:4]}")
        for submodule in module.modules():
            def check_pre(m, inputs, label=label):
                bad = [(n, str(p.device)) for n, p in m.named_parameters(recurse=False) if p.device.type != "mps"]
                if bad:
                    raise RuntimeError(f"{label} module has non-MPS parameters: {bad[:2]}")
            submodule.register_forward_pre_hook(check_pre)
    stage("gpu_move_complete", module_parameter_bytes={
        label: sum(p.numel() * p.element_size() for p in getattr(pipe, label).parameters())
        for label in ("text_encoder", "transformer", "vae")})

    # Keep tokenizer string processing on CPU, then explicitly move token tensors
    # before entering the text encoder. GPU-only tensor ops are enforced thereafter.
    prompt = [{"role": "user", "content": args.prompt}]
    prompt_text = pipe.tokenizer.apply_chat_template(prompt, tokenize=False,
        add_generation_prompt=True, enable_thinking=True)
    token_batch = pipe.tokenizer([prompt_text], padding="max_length", max_length=512,
        truncation=True, return_tensors="pt")
    input_ids = token_batch.input_ids.to(device)
    attention = token_batch.attention_mask.to(device).bool()
    stage("tokenize_cpu_then_transfer", input_ids_device=str(input_ids.device), attention_device=str(attention.device))
    with RequireMpsTensorOps(), torch.inference_mode():
        encoded = pipe.text_encoder(input_ids=input_ids, attention_mask=attention,
                                    output_hidden_states=True).hidden_states[-2]
        embeds = [encoded[i][attention[i]] for i in range(len(encoded))]
    if any(x.device.type != "mps" for x in embeds):
        raise RuntimeError("text embeddings left MPS")
    stage("text_encode_complete", embedding_shapes=[list(x.shape) for x in embeds])

    torch.mps.manual_seed(args.seed)
    step_number = 0
    def callback(_pipe, index, _timestep, callback_kwargs):
        nonlocal step_number
        step_number = index + 1
        latent = callback_kwargs.get("latents")
        if latent is None or latent.device.type != "mps":
            raise RuntimeError("denoising latent is not MPS-resident")
        stage("denoise_step", step=step_number, latent_shape=list(latent.shape), latent_device=str(latent.device))
        return callback_kwargs

    with RequireMpsTensorOps(), torch.inference_mode():
        result = pipe(prompt=None, prompt_embeds=embeds, height=128, width=128,
                      num_inference_steps=EXPECTED_DENOISE_STEPS, guidance_scale=0.0,
                      generator=None, output_type="latent", callback_on_step_end=callback)
    latents = result.images
    if not isinstance(latents, torch.Tensor) or latents.device.type != "mps":
        raise RuntimeError("denoised latent is not an MPS tensor")
    stage("denoise_complete", latent_shape=list(latents.shape), latent_device=str(latents.device))
    with RequireMpsTensorOps(), torch.inference_mode():
        decode_input = latents.to(pipe.vae.dtype)
        decode_input = decode_input / pipe.vae.config.scaling_factor + pipe.vae.config.shift_factor
        decoded = pipe.vae.decode(decode_input, return_dict=False)[0]
    if decoded.device.type != "mps":
        raise RuntimeError("VAE output left MPS")
    stage("vae_decode_complete", decoded_shape=list(decoded.shape), decoded_device=str(decoded.device))
    with RequireMpsTensorOps():
        image = pipe.image_processor.postprocess(decoded, output_type="pt")
    if not isinstance(image, torch.Tensor) or image.device.type != "mps":
        raise RuntimeError("Diffusers postprocess output is not an MPS tensor")
    if tuple(image.shape[-2:]) != (128, 128) or not torch.isfinite(image).all().item():
        raise RuntimeError(f"unexpected image output: {tuple(image.shape)}")
    stage("gpu_postprocess_complete", output_shape=list(image.shape), output_device=str(image.device))
    with RequireMpsTensorOps():
        packed = image[0].clamp(0, 1).mul(255).round().to(torch.uint8).permute(1, 2, 0).contiguous()
    if packed.device.type != "mps" or tuple(packed.shape) != (128, 128, 3):
        raise RuntimeError("GPU packed RGB tensor has unexpected device or dimensions")
    stage("gpu_pack_complete", packed_shape=list(packed.shape), packed_device=str(packed.device))
    raw = packed.cpu().numpy().tobytes()
    from PIL import Image
    image_file = output / "result.png"
    Image.frombytes("RGB", (128, 128), raw).save(image_file, format="PNG")
    stage("codec_write_complete", file_bytes=image_file.stat().st_size, file=str(image_file))
    return 0


def parent_run(args: argparse.Namespace) -> int:
    run_root = pathlib.Path(tempfile.mkdtemp(prefix="afs-zimage-mps-"))
    preflight_path = run_root / "preflight.json"
    try:
        report = preflight(args, args.python)
        preflight_path.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n")
        emit({"preflight": report, "preflight_record": str(preflight_path)})
        if not report["accepted"]:
            result_path = run_root / "run-result.json"
            result_path.write_text(json.dumps({"started": False, "refusals": report["refusals"]}, indent=2) + "\n")
            emit({"refused": True, "reason": "preflight budget not satisfied; model was not loaded",
                  "evidence_dir": str(run_root)})
            return 2
    except BaseException as exc:
        (run_root / "preflight-error.txt").write_text(str(exc)[:2000] + "\n")
        emit({"refused": True, "reason": str(exc)[:1000], "evidence_dir": str(run_root)})
        return 2
    env = mps_allocator_environment(float(report["mps_high_watermark_env"]))
    env["AFS_ZIMAGE_PREFLIGHT_OK"] = "1"
    output = run_root / "output"
    command = [args.python, str(pathlib.Path(__file__).resolve()), "--child",
               "--model-root", args.model_root, "--output-dir", str(output),
               "--prompt", args.prompt, "--seed", str(args.seed)]
    if args.parking:
        command.append("--parking")
    started = time.monotonic()
    stdout_path = run_root / "worker.stdout.jsonl"
    stderr_path = run_root / "worker.stderr.log"
    out_file = stdout_path.open("x", encoding="utf-8")
    err_file = stderr_path.open("x", encoding="utf-8")
    child = subprocess.Popen(command, env=env, stdout=out_file, stderr=err_file,
                             text=True, start_new_session=True)
    deadline = started + args.timeout
    lines: list[str] = []
    try:
        while child.poll() is None:
            if time.monotonic() >= deadline:
                raise TimeoutError("Z-Image diagnostic exceeded wall-time limit")
            snap = system_snapshot()
            # Model and activation use are reflected in current availability;
            # preserve only the additional OS headroom here.
            if snap["available_bytes"] < args.os_reserve:
                raise MemoryError("available system memory crossed watchdog floor")
            if snap["memory_pressure_free_percent"] is not None and snap["memory_pressure_free_percent"] < args.min_free_percent:
                raise MemoryError("system memory pressure crossed watchdog floor")
            if stdout_path.stat().st_size > 1_048_576 or stderr_path.stat().st_size > 1_048_576:
                raise RuntimeError("diagnostic output exceeded 1 MiB bound")
            time.sleep(0.5)
        out_file.close()
        err_file.close()
        for line in stdout_path.read_text(encoding="utf-8").splitlines():
            lines.append(line)
            print(line, flush=True)
        err = stderr_path.read_text(encoding="utf-8")
        if err:
            sys.stderr.write(err[-8192:])
        if child.returncode != 0:
            raise RuntimeError(f"Z-Image diagnostic child exited {child.returncode}")
        emit({"complete": True, "seconds": time.monotonic() - started,
              "output": str(output), "events": len(lines)})
        (run_root / "run-result.json").write_text(json.dumps({"complete": True,
            "seconds": time.monotonic() - started, "output": str(output), "events": len(lines)}, indent=2) + "\n")
        return 0
    except BaseException as exc:
        try:
            os.killpg(child.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        try:
            child.wait(timeout=5)
        except subprocess.TimeoutExpired:
            pass
        if not out_file.closed:
            out_file.close()
        if not err_file.closed:
            err_file.close()
        shutil.rmtree(output, ignore_errors=True)
        result_path = run_root / "run-result.json"
        result_path.write_text(json.dumps({"complete": False, "error": str(exc)[:1000],
            "output_removed": not output.exists(), "evidence_dir": str(run_root)}, indent=2) + "\n")
        emit({"complete": False, "error": str(exc)[:1000], "output_removed": not output.exists(),
              "evidence_dir": str(run_root)})
    return 1


def preflight_only(args: argparse.Namespace) -> int:
    """Query current host/MPS capacity and stop before any model process starts."""
    run_root = pathlib.Path(tempfile.mkdtemp(prefix="afs-zimage-preflight-"))
    try:
        report = preflight(args, args.python)
        record = run_root / "preflight.json"
        record.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n")
        emit({"preflight_only": True, "accepted_for_diagnostic": report["accepted"],
              "preflight": report, "preflight_record": str(record),
              "model_loaded": False})
        return 0 if report["accepted"] else 2
    except BaseException as exc:
        (run_root / "preflight-error.txt").write_text(str(exc)[:2000] + "\n")
        emit({"preflight_only": True, "accepted_for_diagnostic": False,
              "model_loaded": False, "error": str(exc)[:1000],
              "evidence_dir": str(run_root)})
        return 2


def parse_args() -> argparse.Namespace:
    p = argparse.ArgumentParser()
    p.add_argument("--model-root", default="out/generation-package/models/z-image-turbo")
    p.add_argument("--python", default=sys.executable)
    p.add_argument("--activation-reserve-gib", type=float, default=4.0)
    p.add_argument("--os-reserve-gib", type=float, default=DEFAULT_OS_RESERVE / (1 << 30))
    p.add_argument("--max-mps-fraction", type=float, default=0.95)
    p.add_argument("--parking", action="store_true", help="test sequential MPS module parking; tensors must still compute on MPS")
    p.add_argument("--min-free-percent", type=int, default=20)
    p.add_argument("--timeout", type=int, default=900)
    p.add_argument("--prompt", default="a small red ceramic sphere on a neutral table")
    p.add_argument("--seed", type=int, default=17)
    p.add_argument("--child", action="store_true")
    p.add_argument("--output-dir")
    p.add_argument("--preflight-only", action="store_true",
                   help="query live system/MPS budget, write a report, and never launch or load a model")
    p.add_argument("--run", action="store_true", help="perform live preflight and run only if all budgets pass")
    args = p.parse_args()
    if not math.isfinite(args.activation_reserve_gib) or not 0.0 <= args.activation_reserve_gib <= 64.0:
        p.error("activation reserve must be finite and between 0 and 64 GiB")
    if not math.isfinite(args.os_reserve_gib) or not 0.0 <= args.os_reserve_gib <= 64.0:
        p.error("additional headroom must be finite and between 0 and 64 GiB")
    if not math.isfinite(args.max_mps_fraction) or not 0.0 < args.max_mps_fraction <= 0.95 or not 0 <= args.min_free_percent <= 100:
        p.error("invalid memory budget parameters")
    if not 1 <= args.timeout <= MAX_TIMEOUT_SECONDS or not 0 <= args.seed < 2**32:
        p.error("invalid timeout or seed")
    if args.child and (args.run or args.preflight_only):
        p.error("--child is an internal mode and cannot be combined with parent actions")
    if args.run and args.preflight_only:
        p.error("choose either --run or --preflight-only")
    args.activation_reserve = int(args.activation_reserve_gib * (1 << 30))
    args.os_reserve = int(args.os_reserve_gib * (1 << 30))
    return args


if __name__ == "__main__":
    arguments = parse_args()
    if arguments.child:
        if not arguments.output_dir:
            raise SystemExit("child mode requires --output-dir")
        raise SystemExit(child_run(arguments))
    if arguments.run:
        raise SystemExit(parent_run(arguments))
    if arguments.preflight_only:
        raise SystemExit(preflight_only(arguments))
    # Dry-run reads static model config/headers only and does not import Torch.
    model_root = pathlib.Path(arguments.model_root).resolve()
    emit({"dry_run": True, "timestamp": utc_now(), "estimated_bf16_weight_bytes": MODEL_WEIGHT_BYTES,
          "activation_reserve_bytes": arguments.activation_reserve,
          "os_reserve_bytes": arguments.os_reserve,
          "activation_shapes": activation_shape_estimate(model_root),
          "model_loading_estimate": model_loading_estimate(model_root),
          "model_root": str(model_root),
          "note": "No MPS query, model load, or tensor allocation in dry-run mode."})
