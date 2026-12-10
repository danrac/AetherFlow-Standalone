"""Private image-generation worker candidate; image admission remains disabled."""
from __future__ import annotations

import hashlib
import importlib
import importlib.metadata
import json
import math
import os
from pathlib import Path
import signal
import sys
import subprocess
import threading

os.environ.update(
    PYTORCH_ENABLE_MPS_FALLBACK="0",
    HF_HUB_OFFLINE="1",
    TRANSFORMERS_OFFLINE="1",
    HF_HUB_DISABLE_TELEMETRY="1",
    PYTHONDONTWRITEBYTECODE="1",
)

from diagnostic_stream_controller import prepare_controller_plan
from zimage_guard import (
    activation_shape_estimate,
    mps_allocator_environment,
    model_loading_estimate,
    query_mps_recommended,
    staged_component_budget,
    streamed_component_budget,
    streamed_text_and_transformer_budget,
    system_snapshot,
    validate_runtime_mps_limit,
)

MODEL_FILES_SHA256 = "7b804ec9395cf13ed9a0cd76581e7d01f7d356b1cf5a9dbdeeb05294c6d6fde4"
MAX_REQUEST_BYTES = 16 * 1024
EXPECTED_DENOISE_STEPS = 9
ACTIVATION_RESERVE_BASE_BYTES = 4 * (1 << 30)
OS_RESERVE_BYTES = 3 * (1 << 30)
MAX_MPS_FRACTION = 0.95
MIN_MEMORY_PRESSURE_FREE_PERCENT = 20
SUPPORTED_IMAGE_SHAPES = ((128, 128), (512, 512))

_cancelled = threading.Event()


def _mark_cancelled(_signum, _frame):
    _cancelled.set()


def install_cancel_handlers() -> None:
    signal.signal(signal.SIGTERM, _mark_cancelled)
    signal.signal(signal.SIGINT, _mark_cancelled)


def internal_image_import_gate(models: Path) -> int:
    """Fixed pre-weight gate for the frozen Z-Image class/config skeleton.

    This command imports only pinned runtime classes and bounded local metadata.
    Component parameters are created on `meta`; checkpoint shards are never
    opened or loaded. The gate requires MPS availability but allocates no MPS
    tensors and does not change product admission.
    """
    if not sys.dont_write_bytecode:
        raise RuntimeError("frozen import gate requires bytecode writes to be disabled")
    if os.environ.get("PYTORCH_ENABLE_MPS_FALLBACK") != "0":
        raise RuntimeError("MPS fallback must be disabled for the frozen import gate")
    import torch
    if not torch.backends.mps.is_built() or not torch.backends.mps.is_available():
        raise RuntimeError("frozen import gate requires an available MPS backend")
    model_root = _model_root(models)

    from accelerate import init_empty_weights
    from staged_zimage import (OrderedComponentStages, construct_meta_components,
                               snapshot_verified_metadata, validate_pipeline_index)
    from verified_inventory import VerifiedModelInventory

    metadata_paths = (
        "model_index.json", "scheduler/scheduler_config.json",
        "text_encoder/config.json", "text_encoder/generation_config.json",
        "tokenizer/tokenizer.json", "tokenizer/tokenizer_config.json",
        "tokenizer/vocab.json", "tokenizer/merges.txt",
        "transformer/config.json", "vae/config.json",
    )
    inventory = VerifiedModelInventory(model_root)
    scratch = None
    verified_files = []
    modules = {}
    tokenizer = scheduler = pipeline = None
    try:
        scratch, metadata_root, verified_files = snapshot_verified_metadata(
            inventory, metadata_paths, lambda: False)
        validate_pipeline_index(metadata_root)
        from diffusers import ZImagePipeline
        from diffusers.models.autoencoders import AutoencoderKL
        from diffusers.models.transformers import ZImageTransformer2DModel
        from diffusers.schedulers import FlowMatchEulerDiscreteScheduler
        from transformers import AutoConfig, AutoModel, AutoTokenizer

        modules = construct_meta_components(torch, init_empty_weights, {
            "text_encoder": lambda: AutoModel.from_config(
                AutoConfig.from_pretrained(metadata_root / "text_encoder", local_files_only=True)),
            "transformer": lambda: ZImageTransformer2DModel.from_config(
                ZImageTransformer2DModel.load_config(metadata_root / "transformer")),
            "vae": lambda: AutoencoderKL.from_config(AutoencoderKL.load_config(metadata_root / "vae")),
        })
        tokenizer = AutoTokenizer.from_pretrained(metadata_root / "tokenizer", local_files_only=True)
        scheduler = FlowMatchEulerDiscreteScheduler.from_pretrained(
            metadata_root / "scheduler", local_files_only=True)

        class StagedPipeline(ZImagePipeline):
            @property
            def device(self):
                return torch.device("mps")

            @property
            def _execution_device(self):
                return torch.device("mps")

        pipeline = StagedPipeline(
            scheduler=scheduler, vae=modules["vae"], text_encoder=modules["text_encoder"],
            tokenizer=tokenizer, transformer=modules["transformer"])
        model_package = importlib.import_module("transformers.models")
        models_file = Path(model_package.__file__ or "")
        if models_file.suffix != ".py" or not models_file.is_file():
            raise RuntimeError("transformers.models was not loaded from a physical source file")
        for verified in verified_files:
            verified.check_stable()
        parameters = [parameter for module in modules.values() for parameter in module.parameters()]
        buffers = [buffer for module in modules.values() for buffer in module.buffers()]
        if any(parameter.device.type != "meta" for parameter in parameters):
            raise RuntimeError("frozen import gate constructed a non-meta parameter")
        if any(buffer.device.type != "meta" for buffer in buffers):
            raise RuntimeError("frozen import gate constructed a non-meta buffer")
        meta_parameters = len(parameters)
        meta_buffers = len(buffers)
        del parameters, buffers
        report = {
            "status": "import_and_meta_skeleton_passed",
            "mps": {"built": True, "available": True},
            "model_inventory_sha256": MODEL_FILES_SHA256,
            "metadata_files": [{"path": item.relative, "sha256": item.sha256}
                               for item in verified_files],
            "transformers_models_source": str(models_file),
            "classes": {
                "pipeline": f"{type(pipeline).__module__}.{type(pipeline).__name__}",
                "text_encoder": f"{type(modules['text_encoder']).__module__}.{type(modules['text_encoder']).__name__}",
                "tokenizer": f"{type(tokenizer).__module__}.{type(tokenizer).__name__}",
                "transformer": f"{type(modules['transformer']).__module__}.{type(modules['transformer']).__name__}",
                "vae": f"{type(modules['vae']).__module__}.{type(modules['vae']).__name__}",
                "scheduler": f"{type(scheduler).__module__}.{type(scheduler).__name__}",
            },
            "versions": {name: importlib.metadata.version(name)
                         for name in ("diffusers", "transformers", "torch", "accelerate")},
            "meta_parameter_count": meta_parameters,
            "meta_buffer_count": meta_buffers,
            "checkpoint_shards_loaded": False,
            "bytecode_writes_disabled": sys.dont_write_bytecode,
            "product_admission_enabled": False,
        }
        emit(import_gate=report)
        return 0
    finally:
        pipeline = tokenizer = scheduler = None
        modules.clear()
        for verified in verified_files:
            verified.close()
        if scratch is not None:
            scratch.cleanup()
        inventory.close()



def internal_mps_probe() -> int:
    """Fixed self-probe for frozen builds; never accepts an arbitrary command."""
    import torch

    available = bool(torch.backends.mps.is_built() and torch.backends.mps.is_available())
    result = {"built": bool(torch.backends.mps.is_built()), "available": available}
    if available:
        result.update({
            "recommended": int(torch.mps.recommended_max_memory()),
            "current": int(torch.mps.current_allocated_memory()),
            "driver": int(torch.mps.driver_allocated_memory()),
        })
    print(json.dumps(result, allow_nan=False, sort_keys=True), flush=True)
    return 0


def query_worker_mps(python: str | None = None) -> dict:
    if not getattr(sys, "frozen", False):
        return query_mps_recommended(python or sys.executable)
    probe_env = mps_allocator_environment(0.95)
    completed = subprocess.run(
        [sys.executable, "--internal-mps-probe"], capture_output=True, text=True,
        env=probe_env, timeout=30, check=False,
    )
    if completed.returncode != 0:
        raise RuntimeError("frozen MPS capability probe failed")
    try:
        result = json.loads(completed.stdout)
    except json.JSONDecodeError as error:
        raise RuntimeError("frozen MPS capability probe returned invalid JSON") from error
    if (not isinstance(result, dict) or type(result.get("built")) is not bool
            or type(result.get("available")) is not bool
            or (result["available"] and any(type(result.get(key)) is not int
                for key in ("recommended", "current", "driver")))):
        raise RuntimeError("frozen MPS capability probe returned an invalid schema")
    return result


def validate_request(request: object) -> dict:
    if not isinstance(request, dict) or set(request) != {
        "version", "kind", "prompt", "seed", "width", "height"
    }:
        raise ValueError("invalid image-generation request fields")
    if type(request["version"]) is not int or request["version"] != 1:
        raise ValueError("unsupported image-generation request version")
    if request["kind"] != "image_generate":
        raise ValueError("this package accepts only image_generate")
    prompt = request["prompt"]
    if not isinstance(prompt, str) or not prompt.strip() or len(prompt.encode("utf-8")) > 4096:
        raise ValueError("enter a prompt of at most 4096 UTF-8 bytes")
    seed = request["seed"]
    if type(seed) is not int or not 0 <= seed < 2**32:
        raise ValueError("seed must be an unsigned 32-bit integer")
    width, height = request["width"], request["height"]
    if type(width) is not int or type(height) is not int or (width, height) not in SUPPORTED_IMAGE_SHAPES:
        raise ValueError("image runtime supports only its validated 128×128 and 512×512 shapes")
    return {"version": 1, "kind": "image_generate", "prompt": prompt,
            "seed": seed, "width": width, "height": height}


def parse_request(raw: bytes) -> dict:
    if len(raw) > MAX_REQUEST_BYTES:
        raise ValueError("request exceeds size limit")

    def reject_duplicate_keys(pairs):
        result = {}
        for key, value in pairs:
            if key in result:
                raise ValueError("duplicate request field")
            result[key] = value
        return result

    return validate_request(json.loads(raw, object_pairs_hook=reject_duplicate_keys))


def _model_root(models: Path) -> Path:
    if models.is_symlink() or not models.is_dir():
        raise ValueError("image model root is missing or unsafe")
    root = models / "z-image-turbo"
    if root.is_symlink() or not root.is_dir():
        raise ValueError("Z-Image-Turbo model directory is missing or unsafe")
    manifest = root / "files.json"
    if manifest.is_symlink() or not manifest.is_file() or manifest.stat().st_size > 1 << 20:
        raise ValueError("Z-Image model inventory is missing or unsafe")
    digest = hashlib.sha256(manifest.read_bytes()).hexdigest()
    if digest != MODEL_FILES_SHA256:
        raise ValueError("unsupported Z-Image-Turbo inventory; update this private worker")
    return root


def activation_reserve_bytes(shape: dict) -> int:
    """Shape-based preflight reserve; native full-model peaks remain unmeasured."""
    attention = int(shape["approx_attention_score_bytes_per_layer"])
    hidden = int(shape["transformer_hidden_bytes_per_layer_output"])
    latent = int(shape["latent_f32_bytes"])
    return max(ACTIVATION_RESERVE_BASE_BYTES, 4 * attention + 2 * hidden + 2 * latent)


def memory_preflight(model_root: Path, width: int, height: int, *, python: str | None = None,
                     mps_probe=query_worker_mps) -> dict:
    """Inspect small metadata and memory only; never imports/loads model tensors."""
    system = system_snapshot()
    mps = mps_probe(python)
    loading = model_loading_estimate(model_root)
    shape = activation_shape_estimate(model_root, width=width, height=height)
    shape["text_hidden_size"] = json.loads(
        (model_root / "text_encoder/config.json").read_text(encoding="utf-8")
    )["hidden_size"]
    activation_reserve = activation_reserve_bytes(shape)
    budget = staged_component_budget(
        loading, shape, activation_reserve=activation_reserve,
        os_reserve=OS_RESERVE_BYTES,
        recommended_mps_bytes=int(mps.get("recommended", 0)),
        max_mps_fraction=MAX_MPS_FRACTION,
    )
    try:
        streaming_estimate = streamed_component_budget(
            loading, shape, activation_reserve=activation_reserve,
            os_reserve=OS_RESERVE_BYTES,
            recommended_mps_bytes=int(mps.get("recommended", 0)),
            max_mps_fraction=MAX_MPS_FRACTION,
            driver_baseline_bytes=int(mps.get("driver", 0)),
            available_system_bytes=int(system["available_bytes"]),
            activation_peak_measured=False,
        )
    except ValueError as error:
        # Synthetic/older inventories may not expose the pinned 2+2+30 block
        # map. Preserve current preflight behavior and report no stream estimate.
        streaming_estimate = {
            "mode": "experimental_streamed_transformer_one_block_at_a_time",
            "accepted": False,
            "native_full_checkpoint_gate_required": True,
            "refusals": [str(error)],
        }
    try:
        text_streaming_estimate = streamed_text_and_transformer_budget(
            loading, shape, activation_reserve=activation_reserve,
            os_reserve=OS_RESERVE_BYTES,
            recommended_mps_bytes=int(mps.get("recommended", 0)),
            max_mps_fraction=MAX_MPS_FRACTION,
            driver_baseline_bytes=int(mps.get("driver", 0)),
            available_system_bytes=int(system["available_bytes"]),
        )
    except ValueError as error:
        text_streaming_estimate = {
            "mode": "streamed_text_and_transformer",
            "accepted": False,
            "refusals": [str(error)],
        }
    recommended = int(mps.get("recommended", 0))
    resident_fits = bool(
        recommended
        and streaming_estimate.get("estimate_fits_current_configured_budget", False)
    )
    # The existing transformer-stream route already keeps only text state
    # resident. Its bound is the right resident-text admission test; the
    # all-transformer-resident estimate is needlessly stricter here.
    required_mps = int(streaming_estimate.get("max_estimated_mps_bytes", 0))
    required_system = int(streaming_estimate.get("max_estimated_system_available_bytes", 0))
    # Preserve the existing resident-text route whenever its full-component
    # estimate fits. Text streaming is selected only when that estimate refuses
    # and the independently conservative dual-stream phases fit.
    stream_text_encoder = not resident_fits and bool(text_streaming_estimate.get("accepted"))
    if stream_text_encoder:
        required_mps = int(text_streaming_estimate["estimated_mps_required_bytes"])
        required_system = int(text_streaming_estimate["estimated_system_available_required_bytes"])
    elif not resident_fits:
        # Neither the existing resident-text path nor dual streaming fits.
        # Keep a conservative nonzero requirement in the refusal report.
        required_mps = max(
            int(streaming_estimate.get("max_estimated_mps_bytes", 0)),
            int(text_streaming_estimate.get("estimated_mps_required_bytes", 0)),
            int(budget["max_estimated_mps_required_bytes"]),
        )
        required_system = max(
            int(streaming_estimate.get("max_estimated_system_available_bytes", 0)),
            int(text_streaming_estimate.get("estimated_system_available_required_bytes", 0)),
            int(budget["max_estimated_system_available_required_bytes"]),
        )
    refusals = []
    if not mps.get("built") or not mps.get("available"):
        refusals.append("MPS backend is not available")
    if not resident_fits and not stream_text_encoder:
        refusals.append("neither resident-text nor dual-stream memory estimate fits")
    if not recommended or required_mps > int(recommended * MAX_MPS_FRACTION):
        refusals.append("estimated staged MPS working set exceeds the configured limit")
    if int(system["available_bytes"]) < required_system:
        refusals.append("current system-available memory is below the estimated staged requirement")
    free_percent = system.get("memory_pressure_free_percent")
    if free_percent is not None and free_percent < MIN_MEMORY_PRESSURE_FREE_PERCENT:
        refusals.append("system memory pressure is above the configured limit")
    return {
        "accepted": not refusals,
        "refusals": refusals,
        "model_loaded": False,
        "system": system,
        "mps": mps,
        "width": width,
        "height": height,
        "estimated_activation_reserve_bytes": activation_reserve,
        "estimated_required_mps_bytes": required_mps,
        "estimated_required_system_available_bytes": required_system,
        "selected_text_streaming": stream_text_encoder,
        "selected_memory_mode": ("streamed_text_and_transformer" if stream_text_encoder
                                 else ("resident_text_streamed_transformer" if resident_fits
                                       else "refused")),
        "model_loading_estimate": loading,
        "shape_estimate": shape,
        "staged_component_budget": budget,
        # Preserve the resident-text estimate and report the experimental
        # transformer-only estimate alongside the selected dual-stream bound.
        "streamed_component_estimate_only": streaming_estimate,
        "streamed_text_and_transformer_estimate": text_streaming_estimate,
        "estimate_note": "Header and shape estimates only; actual allocator peak must be measured before image admission.",
    }


def emit(**event) -> None:
    print(json.dumps(event, sort_keys=True, allow_nan=False), flush=True)


def runtime_options_from_controller_plan(plan: dict, cancelled, event_sink) -> dict:
    """Map the reviewed V4 controller decision onto the staged runtime ABI."""
    if not isinstance(plan, dict) or plan.get("diagnostic_only") is not True:
        raise ValueError("V4 controller plan is missing its reviewed contract")
    if plan.get("product_admission_enabled") is not False:
        raise ValueError("V4 controller plan cannot enable image package admission")
    if type(plan.get("stream_text_encoder")) is not bool:
        raise ValueError("V4 controller plan has no text-loading decision")
    if type(plan.get("cache_prefix_ceiling")) is not int or not 0 <= plan["cache_prefix_ceiling"] <= 28:
        raise ValueError("V4 controller plan has an invalid cache prefix ceiling")
    if type(plan.get("release_unused_mps_cache_after_text")) is not bool:
        raise ValueError("V4 controller plan has no exact allocator-cache release decision")
    if plan["release_unused_mps_cache_after_text"] is not True:
        raise ValueError("image generation requires the reviewed post-text allocator-cache release")
    required_ints = ("prestart_mps_cap_bytes", "activation_reserve_bytes", "os_reserve_bytes",
                     "recommended_mps_bytes", "minimum_memory_pressure_free_percent")
    if any(type(plan.get(key)) is not int or plan[key] <= 0 for key in required_ints):
        raise ValueError("V4 controller plan is missing a positive memory bound")
    if not isinstance(plan.get("selected_raw_estimate"), dict) or not isinstance(plan.get("load_estimate"), dict):
        raise ValueError("V4 controller plan is missing component estimates")
    return {
        "cancelled": cancelled,
        "event_sink": event_sink,
        "stream_text_encoder": plan["stream_text_encoder"],
        "runtime_mps_limit_bytes": plan["prestart_mps_cap_bytes"],
        "runtime_activation_reserve_bytes": plan["activation_reserve_bytes"],
        "runtime_os_reserve_bytes": plan["os_reserve_bytes"],
        "runtime_text_projection": plan.get("text_projection"),
        "cache_prefix_ceiling": plan["cache_prefix_ceiling"],
        "cache_text_estimate": plan["selected_raw_estimate"],
        "cache_load_estimate": plan["load_estimate"],
        "cache_prestart_mps_cap_bytes": plan["prestart_mps_cap_bytes"],
        "cache_recommended_mps_bytes": plan["recommended_mps_bytes"],
        "cache_min_pressure_free_percent": plan["minimum_memory_pressure_free_percent"],
        "release_unused_mps_cache_after_text": plan["release_unused_mps_cache_after_text"],
    }


def _remove_owned_output(output: Path, parent: Path) -> None:
    """Remove only the absent-at-entry output child created by this request."""
    if not output.exists() and not output.is_symlink():
        return
    try:
        same_parent = output.parent.resolve(strict=True) == parent
    except OSError:
        same_parent = False
    if (output.is_symlink() or output.parent.is_symlink() or not output.is_dir()
            or not same_parent or output.name in ("", ".", "..")):
        raise RuntimeError("refusing to remove an output path outside this request")
    import shutil
    shutil.rmtree(output)


def _safe_cache_refusal_context(plan):
    """Keep only bounded planner scalars; discard reasons and all other payloads."""
    if (not isinstance(plan, dict) or plan.get("cache_admissible") is not False
            or plan.get("diagnostic_only") is not True
            or plan.get("image_generation_admission_enabled") is not False):
        return None
    cap = plan.get("cap_bytes")
    required = plan.get("required_bytes")
    failed = plan.get("failed_phase")
    completed = plan.get("completed_stage")
    if (type(cap) is not int or type(required) is not int
            or not 0 < cap <= (1 << 63) - 1
            or not 0 < required <= (1 << 63) - 1
            or failed not in ("text_encoder", "transformer", "vae")
            or completed not in (None, "text_encoder", "transformer", "vae")):
        return None
    return {
        "cap_bytes": cap,
        "required_bytes": required,
        "failed_phase": failed,
        "completed_stage": completed,
    }


def _safe_allocator_memory_sample(record, phase):
    """Keep only the numeric fields emitted by the text-boundary sampler."""
    if not isinstance(record, dict) or record.get("phase") != phase:
        return None
    values = {}
    for field in ("mps_current_bytes", "mps_driver_bytes", "host_available_bytes"):
        value = record.get(field)
        if type(value) is not int or not 0 <= value <= (1 << 63) - 1:
            return None
        values[field] = value
    pressure = record.get("memory_pressure_free_percent")
    if pressure is not None:
        if type(pressure) not in (int, float) or not 0 <= pressure <= 100:
            return None
        if type(pressure) is float and not math.isfinite(pressure):
            return None
    values["memory_pressure_free_percent"] = pressure
    return values


def _format_allocator_memory_sample(sample):
    pressure = sample["memory_pressure_free_percent"]
    pressure_text = "unavailable" if pressure is None else f"{pressure:.3f}"
    return (f"mps_current_bytes={sample['mps_current_bytes']}, "
            f"mps_driver_bytes={sample['mps_driver_bytes']}, "
            f"host_available_bytes={sample['host_available_bytes']}, "
            f"memory_pressure_free_percent={pressure_text}")


def _format_cache_refusal(context):
    """Format only the approved bounded planner fields in an error diagnostic."""
    if not isinstance(context, dict):
        return None
    completed = context["completed_stage"] or "none"
    message = ("runtime transformer cache plan refused: fresh phase exceeds the preserved cap "
               f"(failed_phase={context['failed_phase']}, completed_stage={completed}, "
               f"cap_bytes={context['cap_bytes']}, required_bytes={context['required_bytes']})")
    samples = context.get("allocator_cache_release")
    if isinstance(samples, dict):
        before = samples.get("before")
        after = samples.get("after")
        if isinstance(before, dict) and isinstance(after, dict):
            safe_before = _safe_allocator_memory_sample(
                {"phase": "unused_mps_allocator_cache_release_before", **before},
                "unused_mps_allocator_cache_release_before")
            safe_after = _safe_allocator_memory_sample(
                {"phase": "unused_mps_allocator_cache_release_after", **after},
                "unused_mps_allocator_cache_release_after")
            if safe_before is not None and safe_after is not None:
                message += ("; unused_mps_cache_release_before["
                            + _format_allocator_memory_sample(safe_before) + "]"
                            "; unused_mps_cache_release_after["
                            + _format_allocator_memory_sample(safe_after) + "]")
    return message


def _bounded_event_sink():
    # The staged producer emits eight named milestones plus exactly nine
    # denoise_step events. Together with image_saved this stays below 18.
    emitted = set()
    step = 0
    refusal_context = None
    allocator_before_seen = False
    allocator_after_seen = False
    allocator_before = None
    allocator_after = None
    max_messages = EXPECTED_DENOISE_STEPS + 9
    allowed = {
        "metadata_snapshot_started": "Preparing GPU model",
        "pipeline_constructed": "Preparing GPU pipeline",
        "text_encoder_load_start": "Loading text encoder on MPS",
        "text_encode_complete": "Prompt encoded on MPS",
        "transformer_load_start": "Loading transformer on MPS",
        "transformer_inference_complete": "Transformer inference complete",
        "vae_load_start": "Loading VAE on MPS",
        "vae_decode_pack_codec_complete": "Verifying generated image",
        "image_saved": "Verifying generated image",
    }
    def accept(record):
        nonlocal step, refusal_context, allocator_before_seen, allocator_after_seen
        nonlocal allocator_before, allocator_after
        if not isinstance(record, dict):
            return
        phase = record.get("phase")
        if phase == "unused_mps_allocator_cache_release_before":
            if not allocator_before_seen:
                allocator_before_seen = True
                allocator_before = _safe_allocator_memory_sample(record, phase)
            return
        if phase == "unused_mps_allocator_cache_release_after":
            if not allocator_after_seen:
                allocator_after_seen = True
                allocator_after = _safe_allocator_memory_sample(record, phase)
            return
        if phase == "transformer_cache_runtime_plan":
            refusal_context = None
            observed_context = _safe_cache_refusal_context(record.get("plan"))
            if observed_context is not None:
                if allocator_before is not None and allocator_after is not None:
                    observed_context["allocator_cache_release"] = {
                        "before": dict(allocator_before),
                        "after": dict(allocator_after),
                    }
                refusal_context = observed_context
        if phase == "denoise_step":
            value = record.get("step")
            if type(value) is not int or value != step + 1 or value > EXPECTED_DENOISE_STEPS:
                return
            if len(emitted) >= max_messages:
                return
            step = value
            emitted.add(("denoise_step", value))
            emit(progress=f"Generating on MPS (step {value}/{EXPECTED_DENOISE_STEPS})")
            return
        message = allowed.get(phase)
        if message and phase not in emitted and len(emitted) < max_messages:
            emitted.add(phase)
            emit(progress=message)
    accept.refusal_context = lambda: ({
        **refusal_context,
        **({"allocator_cache_release": {
            "before": dict(refusal_context["allocator_cache_release"]["before"]),
            "after": dict(refusal_context["allocator_cache_release"]["after"]),
        }} if "allocator_cache_release" in refusal_context else {}),
    } if refusal_context is not None else None)
    return accept


def run(models: Path, output: Path, raw_request: object) -> dict:
    request = validate_request(raw_request)
    if output.exists() or output.is_symlink():
        raise ValueError("image output directory already exists or is unsafe")
    if not output.parent.is_dir() or output.parent.is_symlink():
        raise ValueError("image output parent is missing or unsafe")
    output_parent = output.parent.resolve(strict=True)
    model_root = _model_root(models)
    emit(progress="Checking local model inventory and MPS memory budget")
    report = memory_preflight(model_root, request["width"], request["height"])
    if report.get("accepted") is not True:
        raise RuntimeError("Image generation refused before checkpoint loading: "
                           + "; ".join(report.get("refusals", ["preflight did not accept this request"])))
    fresh_system = system_snapshot()
    plan = prepare_controller_plan(
        requested_mode="auto", cache_prefix_ceiling=28, preflight=report,
        fresh_system=fresh_system, os_reserve_bytes=OS_RESERVE_BYTES,
        min_pressure_free_percent=MIN_MEMORY_PRESSURE_FREE_PERCENT,
        max_mps_fraction=MAX_MPS_FRACTION,
        release_unused_mps_cache_after_text=True,
    )
    recommended = int(plan["recommended_mps_bytes"])
    cap = int(plan["prestart_mps_cap_bytes"])
    ratio = float(plan["allocator_high_watermark_ratio"])
    if cap > int(recommended * MAX_MPS_FRACTION) or cap <= 0 or ratio <= 0 or ratio > MAX_MPS_FRACTION:
        raise RuntimeError("V4 controller plan exceeded the preserved GPU memory cap")
    os.environ.update(mps_allocator_environment(ratio))
    os.environ.update({
        "HF_HUB_OFFLINE": "1", "TRANSFORMERS_OFFLINE": "1",
        "HF_HUB_DISABLE_TELEMETRY": "1", "PYTHONDONTWRITEBYTECODE": "1",
        "PYTORCH_ENABLE_MPS_FALLBACK": "0",
    })
    if _cancelled.is_set():
        raise InterruptedError("cancelled before loading the image pipeline")
    from staged_zimage import run_staged_image
    event_sink = _bounded_event_sink()
    options = runtime_options_from_controller_plan(plan, _cancelled.is_set, event_sink)
    staged_returned = False
    try:
        result = run_staged_image(
            model_root, output, request["prompt"], request["seed"],
            request["width"], request["height"], **options,
        )
        staged_returned = True
        if _cancelled.is_set():
            raise InterruptedError("cancelled after staged image generation")
        expected = output / "result.png"
        if (Path(result.get("path", "")).resolve() != expected.resolve()
                or result.get("shape") != [request["height"], request["width"], 3]
                or result.get("device") != "mps" or not expected.is_file()):
            raise RuntimeError("staged image result did not match the requested MPS output")
        return {
            "file": expected.name,
            "provider": f"z-image-turbo:{MODEL_FILES_SHA256}:device=mps:steps={EXPECTED_DENOISE_STEPS}",
            "width": request["width"], "height": request["height"], "seed": request["seed"],
        }
    except BaseException as error:
        safe_error = None
        refusal_context = event_sink.refusal_context()
        if (isinstance(error, MemoryError)
                and str(error).startswith("runtime transformer cache plan refused:")
                and refusal_context is not None):
            safe_error = _format_cache_refusal(refusal_context)
        # The staged runtime creates output only after preflight. Recheck ownership
        # because a failure may occur either before or after its exclusive mkdir.
        if staged_returned and (output.exists() or output.is_symlink()):
            _remove_owned_output(output, output_parent)
        if safe_error is not None:
            raise MemoryError(safe_error) from error
        raise


def main(argv=None) -> int:
    argv = list(sys.argv[1:] if argv is None else argv)
    if argv == ["--internal-mps-probe"]:
        return internal_mps_probe()
    if len(argv) != 2:
        emit(error="worker requires model-root and output-directory arguments")
        return 2
    install_cancel_handlers()
    try:
        line = sys.stdin.buffer.readline(MAX_REQUEST_BYTES + 1)
        if len(line) > MAX_REQUEST_BYTES:
            raise ValueError("request exceeds size limit")

        request = parse_request(line)
        result = run(Path(argv[0]), Path(argv[1]), request)
        emit(result=result)
        return 0
    except Exception as error:
        emit(error=str(error)[:2048])
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
