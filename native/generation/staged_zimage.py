"""Private 128px staged Z-Image inference candidate; never imported by production."""
from __future__ import annotations

import hashlib
import json
import math
import numbers
import os
import pathlib
import shutil
import tempfile
import time
import traceback
from lazy_safetensors import (DeviceSafeTensorMap, PrefixNormalizedTensorMap,
                              evict_module_to_meta)
from staged_components import OrderedComponentStages, evict_component
from staged_transformer_blocks import StreamedZImageTransformer
from staged_text_encoder import StreamedQwen3TextEncoder
from transformer_block_cache import (completed_text_stage_tensor_count,
                                      make_live_cache_pressure_checker,
                                      rope_cache_bytes, transformer_runtime_state_bytes)
from diagnostic_stream_controller import assert_module_all_meta, runtime_cache_plan
from verified_inventory import VerifiedModelInventory
from zimage_guard import memory_pressure_free_percent, validate_runtime_mps_limit


SUPPORTED_COMPONENTS = {
    "scheduler": ("diffusers", "FlowMatchEulerDiscreteScheduler"),
    "text_encoder": ("transformers", "Qwen3Model"),
    "tokenizer": ("transformers", "Qwen2Tokenizer"),
    "transformer": ("diffusers", "ZImageTransformer2DModel"),
    "vae": ("diffusers", "AutoencoderKL"),
}
MAX_METADATA_FILE_BYTES = 64 * 1024 * 1024
MAX_METADATA_TOTAL_BYTES = 128 * 1024 * 1024


def make_stream_event_adapter(record_event):
    """Adapt stream callbacks into unambiguous diagnostic event records.

    Stream events have an event name plus optional detail fields. Cache
    pressure checks also use a detail named ``phase``; that value is stored as
    ``checkpoint`` so it cannot overwrite or collide with the event name.
    """
    def emit(event_name, **details):
        if not isinstance(event_name, str) or not event_name:
            raise ValueError("stream event name must be a nonempty string")
        payload = dict(details)
        has_checkpoint_phase = "phase" in payload
        checkpoint = payload.pop("phase", None)
        if has_checkpoint_phase and "checkpoint" in payload:
            raise ValueError("stream event has ambiguous phase/checkpoint details")
        if "seconds" in payload:
            raise ValueError("stream event details cannot override diagnostic seconds")
        record = {"phase": event_name, "seconds": time.perf_counter()}
        if has_checkpoint_phase:
            if not isinstance(checkpoint, str) or not checkpoint:
                raise ValueError("stream checkpoint phase must be a nonempty string")
            record["checkpoint"] = checkpoint
        record.update(payload)
        record_event(record)
    return emit


class MpsScheduleMetadataAdapter:
    """Run only Diffusers' bounded timestep metadata setup outside the tensor guard.

    FlowMatchEulerDiscreteScheduler builds its numeric schedule from NumPy
    scalars, but ``torch.from_numpy`` briefly creates CPU schedule tensors
    before transferring them to the requested execution device. This adapter
    admits only that fixed-size metadata call. Denoising and every sample,
    latent, activation, and model operation remain under the strict MPS guard.
    """
    def __init__(self, scheduler, torch, expected_steps=9):
        self._scheduler = scheduler
        self._torch = torch
        self._expected_steps = expected_steps

    def __getattr__(self, name):
        return getattr(self._scheduler, name)

    @property
    def sigma_min(self):
        return self._scheduler.sigma_min

    @sigma_min.setter
    def sigma_min(self, value):
        # The pinned ZImagePipeline sets exactly this control scalar before
        # preparing its schedule. Forward only that known write; other writes
        # must not silently become proxy-local shadow state.
        if isinstance(value, bool) or not isinstance(value, numbers.Real) or value != 0.0:
            raise ValueError("only the pinned pipeline sigma_min=0.0 write is supported")
        self._scheduler.sigma_min = 0.0

    @staticmethod
    def _validate_numeric_sequence(values, name, expected_steps):
        if values is None:
            return
        if isinstance(values, (str, bytes, numbers.Number)) or not isinstance(values, (list, tuple)):
            raise ValueError(f"{name} must be a bounded numeric list, not a tensor or scalar")
        if len(values) != expected_steps:
            raise ValueError(f"{name} must contain exactly {expected_steps} values")
        for value in values:
            if (isinstance(value, bool) or not isinstance(value, numbers.Real)
                    or not math.isfinite(value) or abs(value) > 1_000_000):
                raise ValueError(f"{name} values must be finite bounded real scalars")

    def set_timesteps(self, num_inference_steps=None, device=None, sigmas=None,
                      mu=None, timesteps=None):
        if type(num_inference_steps) is not int or num_inference_steps != self._expected_steps:
            raise ValueError(f"diagnostic schedule requires exactly {self._expected_steps} steps")
        target = self._torch.device(device) if device is not None else None
        if target is None or target.type != "mps":
            raise ValueError("diagnostic schedule target must be MPS")
        if sigmas is not None and timesteps is not None:
            raise ValueError("provide either sigmas or timesteps, not both")
        self._validate_numeric_sequence(sigmas, "sigmas", self._expected_steps)
        self._validate_numeric_sequence(timesteps, "timesteps", self._expected_steps)
        if (mu is not None and (isinstance(mu, bool) or not isinstance(mu, numbers.Real)
                                or not math.isfinite(mu) or abs(mu) > 1_000_000)):
            raise ValueError("mu must be a finite bounded real scalar")

        # The pinned upstream implementation performs NumPy/scalar schedule
        # construction and materializes its small vectors before moving them
        # to MPS. Keep this exception lexically limited to that API call.
        with self._torch._C._DisableTorchDispatch():
            result = self._scheduler.set_timesteps(
                num_inference_steps=num_inference_steps, device=target,
                sigmas=sigmas, mu=mu, timesteps=timesteps)

        expected = (("timesteps", self._scheduler.timesteps, self._expected_steps),
                    ("sigmas", self._scheduler.sigmas, self._expected_steps + 1))
        for name, value, length in expected:
            if (not isinstance(value, self._torch.Tensor)
                    or value.device.type != "mps"
                    or value.dtype != self._torch.float32
                    or tuple(value.shape) != (length,)
                    or not bool(self._torch.isfinite(value).all().item())):
                raise RuntimeError(f"scheduler {name} must be finite float32 MPS metadata of length {length}")
        return result


def snapshot_verified_metadata(inventory, relative_paths, cancelled=lambda: False):
    """Copy only small, already-open verified metadata files to private scratch."""
    scratch = tempfile.TemporaryDirectory(prefix="afs-zimage-metadata-")
    scratch_root = pathlib.Path(scratch.name)
    verified_files = []
    total = 0
    try:
        for relative in relative_paths:
            if cancelled():
                raise InterruptedError("cancelled while staging model metadata")
            verified = inventory.open_verified(relative, cancelled=cancelled)
            verified_files.append(verified)
            before = os.fstat(verified.fd)
            if before.st_size > MAX_METADATA_FILE_BYTES:
                raise ValueError(f"metadata file exceeds staging limit: {relative}")
            total += before.st_size
            if total > MAX_METADATA_TOTAL_BYTES:
                raise ValueError("model metadata exceeds aggregate staging limit")
            target = scratch_root.joinpath(*relative.split("/"))
            target.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
            digest = hashlib.sha256()
            output_fd = os.open(target, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
            try:
                offset = 0
                while offset < before.st_size:
                    if cancelled():
                        raise InterruptedError("cancelled while staging model metadata")
                    block = os.pread(verified.fd, min(1024 * 1024, before.st_size - offset), offset)
                    if not block:
                        raise ValueError(f"verified metadata was truncated: {relative}")
                    digest.update(block)
                    view = memoryview(block)
                    while view:
                        written = os.write(output_fd, view)
                        view = view[written:]
                    offset += len(block)
                os.fsync(output_fd)
                os.fchmod(output_fd, 0o400)
            finally:
                os.close(output_fd)
            verified.check_stable()
            if digest.hexdigest() != verified.sha256:
                raise ValueError(f"metadata snapshot hash mismatch: {relative}")
        return scratch, scratch_root, verified_files
    except BaseException:
        for verified in verified_files:
            verified.close()
        scratch.cleanup()
        raise


def validate_pipeline_index(model_root: pathlib.Path) -> dict:
    index = json.loads((model_root / "model_index.json").read_text())
    if index.get("_class_name") != "ZImagePipeline":
        raise ValueError("unsupported pipeline class")
    for name, expected in SUPPORTED_COMPONENTS.items():
        if tuple(index.get(name, ())) != expected:
            raise ValueError(f"unsupported {name} class declaration")
    return index


def _component_shards(model_root: pathlib.Path, name: str) -> list[pathlib.Path]:
    return sorted((model_root / name).glob("*.safetensors"))


def _prompt_tensor_inventory(value, torch) -> tuple[list[object], list[list[int]], int]:
    tensors = []
    def visit(item):
        if isinstance(item, torch.Tensor):
            tensors.append(item)
        elif isinstance(item, (tuple, list)):
            for child in item:
                visit(child)
        elif isinstance(item, dict):
            for child in item.values():
                visit(child)
    visit(value)
    shapes = []
    total = 0
    for tensor in tensors:
        shape = tuple(tensor.shape)
        if not shape or any(type(dim) is not int or dim <= 0 for dim in shape):
            raise RuntimeError("retained prompt tensor has an unknown or empty shape")
        if getattr(tensor.device, "type", None) != "mps":
            raise RuntimeError("retained prompt tensor is not on MPS")
        shapes.append(list(shape))
        total += int(tensor.numel()) * int(tensor.element_size())
    if not tensors or total <= 0:
        raise RuntimeError("retained prompt tensors are missing")
    return tensors, shapes, total


def _prompt_identity_signature(value, torch) -> tuple:
    tensors, _shapes, _total = _prompt_tensor_inventory(value, torch)
    return tuple((id(tensor), tuple(int(size) for size in tensor.shape),
                  str(tensor.dtype), str(tensor.device)) for tensor in tensors)


def _module_state_counts(module) -> tuple[int, int]:
    parameters = list(module.named_parameters(remove_duplicate=False))
    buffers = list(module.named_buffers(remove_duplicate=False))
    if not parameters and not buffers:
        raise RuntimeError("text encoder has no registered state to prove evicted")
    for kind, rows in (("parameter", parameters), ("buffer", buffers)):
        misplaced = [(name, str(value.device)) for name, value in rows
                     if getattr(value.device, "type", None) != "meta"]
        if misplaced:
            raise RuntimeError(f"text encoder {kind}s are not fully evicted: {misplaced[:4]}")
    return len(parameters), len(buffers)


def release_unused_mps_allocator_cache_after_text(
        *, torch, stages, text_module, prompt_value, prompt_tensor_bytes: int,
        cancelled, sample_memory, record_event) -> dict:
    """Release only PyTorch's unused MPS cache after proving the text boundary.

    This is a diagnostic-only opt-in. It never changes a budget or assumes
    that empty_cache returns memory to the system or driver.
    """
    if stages.index != 1 or stages.active is not None:
        raise RuntimeError("allocator release requires the completed text stage boundary")
    try:
        completed_count = completed_text_stage_tensor_count(
            stages=stages, text_module=text_module,
            actual_prompt_tensor_bytes=prompt_tensor_bytes)
    except (TypeError, ValueError, RuntimeError) as error:
        raise RuntimeError(f"allocator release stage proof failed: {error}") from error
    if stages.modules.get("text_encoder") is not text_module:
        raise RuntimeError("allocator release text module does not match the staged component")
    parameter_count, buffer_count = _module_state_counts(text_module)
    _, prompt_shapes, actual_prompt_bytes = _prompt_tensor_inventory(prompt_value, torch)
    if type(prompt_tensor_bytes) is not int or prompt_tensor_bytes != actual_prompt_bytes:
        raise RuntimeError("retained prompt tensor byte count does not match its live tensors")
    prompt_ids = tuple(id(tensor) for tensor in _prompt_tensor_inventory(prompt_value, torch)[0])
    if cancelled():
        raise InterruptedError("cancelled before unused MPS cache release")

    before = sample_memory()
    required_samples = ("mps_current_bytes", "mps_driver_bytes", "host_available_bytes",
                        "memory_pressure_free_percent")
    if not isinstance(before, dict) or any(key not in before for key in required_samples):
        raise RuntimeError("pre-release memory sample is incomplete")
    for key in required_samples[:3]:
        if type(before[key]) is not int or before[key] < 0:
            raise RuntimeError(f"pre-release memory sample is invalid: {key}")
    pressure = before["memory_pressure_free_percent"]
    if (pressure is not None and
            (type(pressure) not in (int, float) or not math.isfinite(pressure)
             or not 0 <= pressure <= 100)):
        raise RuntimeError("pre-release memory-pressure sample is invalid")
    record_event({"phase": "unused_mps_allocator_cache_release_before",
                  "text_stage_index": stages.index,
                  "active_stage": stages.active,
                  "text_parameter_count": parameter_count,
                  "text_buffer_count": buffer_count,
                  "retained_prompt_tensor_shapes": prompt_shapes,
                  "retained_prompt_tensor_bytes": actual_prompt_bytes,
                  **before})
    if cancelled():
        record_event({"phase": "unused_mps_allocator_cache_release_cancelled"})
        raise InterruptedError("cancelled before unused MPS cache release")
    try:
        torch.mps.empty_cache()
        after = sample_memory()
        if not isinstance(after, dict) or any(key not in after for key in required_samples):
            raise RuntimeError("post-release memory sample is incomplete")
        for key in required_samples[:3]:
            if type(after[key]) is not int or after[key] < 0:
                raise RuntimeError(f"post-release memory sample is invalid: {key}")
        pressure = after["memory_pressure_free_percent"]
        if (pressure is not None and
                (type(pressure) not in (int, float) or not math.isfinite(pressure)
                 or not 0 <= pressure <= 100)):
            raise RuntimeError("post-release memory-pressure sample is invalid")
        retained_after, prompt_shapes_after, actual_prompt_bytes_after = _prompt_tensor_inventory(
            prompt_value, torch)
        if (tuple(id(tensor) for tensor in retained_after) != prompt_ids
                or prompt_shapes_after != prompt_shapes
                or actual_prompt_bytes_after != actual_prompt_bytes):
            raise RuntimeError("retained prompt tensors changed across unused MPS cache release")
        parameter_count_after, buffer_count_after = _module_state_counts(text_module)
        if (parameter_count_after, buffer_count_after) != (parameter_count, buffer_count):
            raise RuntimeError("text encoder state changed across unused MPS cache release")
        if completed_text_stage_tensor_count(
                stages=stages, text_module=text_module,
                actual_prompt_tensor_bytes=actual_prompt_bytes_after) != completed_count:
            raise RuntimeError("completed text-stage proof changed across unused MPS cache release")
    except BaseException as error:
        record_event({"phase": "unused_mps_allocator_cache_release_failed",
                      "error_type": type(error).__name__,
                      "error": str(error)[:512]})
        raise
    record_event({"phase": "unused_mps_allocator_cache_release_after",
                  "text_stage_index": stages.index,
                  "active_stage": stages.active,
                  "text_parameter_count": parameter_count,
                  "text_buffer_count": buffer_count,
                  "retained_prompt_tensor_shapes": prompt_shapes,
                  "retained_prompt_tensor_bytes": actual_prompt_bytes,
                  **after})
    return after


def maybe_release_unused_mps_allocator_cache_after_text(
        *, enabled: bool, cache_prefix_ceiling: int, release_state: dict, **kwargs):
    """Apply the explicit one-shot opt-in, leaving the default path untouched."""
    if type(enabled) is not bool:
        raise ValueError("unused MPS cache release flag must be an exact boolean")
    if type(cache_prefix_ceiling) is not int or not 0 <= cache_prefix_ceiling <= 28:
        raise ValueError("diagnostic cache prefix ceiling is invalid")
    if not enabled:
        return None
    if cache_prefix_ceiling == 0:
        raise ValueError("unused MPS cache release requires an enabled cache-plan diagnostic")
    if type(release_state) is not dict or release_state.get("attempted") is not False:
        raise RuntimeError("unused MPS cache release may be attempted only once")
    release_state["attempted"] = True
    return release_unused_mps_allocator_cache_after_text(**kwargs)


def execute_staged_phases(stages, tensor_maps, encode, denoise, decode,
                          cancelled=lambda: False, before_load=lambda _name: None,
                          on_load=lambda _name: None,
                          on_release=lambda _name: None):
    """Run the real three-phase residency contract with injectable operations.

    This is also exercised with synthetic CPU modules, so ordering, retained
    tensors, and failure eviction can be verified without loading Z-Image.
    """
    outputs = {}
    try:
        for name, operation, retained_names in (
            ("text_encoder", encode, ()),
            ("transformer", denoise, ("text_encoder",)),
            ("vae", decode, ("transformer",)),
        ):
            if cancelled():
                raise InterruptedError(f"cancelled before {name} phase")
            before_load(name)
            stages.load(name, tensor_maps[name])
            on_load(name)
            result = operation(outputs)
            stages.check_retained(result, *(outputs[key] for key in retained_names))
            outputs[name] = result
            stages.release(name)
            on_release(name)
            if name == "transformer":
                # Text embeddings are no longer needed after denoising.
                outputs.pop("text_encoder", None)
            elif name == "vae":
                # The packed codec output is the only retained result now.
                outputs.pop("transformer", None)
    except BaseException:
        stages.abort()
        raise
    return outputs


def construct_meta_components(torch, init_empty_weights, constructors):
    """Construct the three allowlisted skeletons with checkpoint-matching BF16 params."""
    if tuple(constructors) != OrderedComponentStages.ORDER:
        raise ValueError("component constructors must use the fixed staged order")
    previous_dtype = torch.get_default_dtype()
    try:
        torch.set_default_dtype(torch.bfloat16)
        with init_empty_weights(include_buffers=True):
            modules = {name: constructors[name]() for name in OrderedComponentStages.ORDER}
    finally:
        torch.set_default_dtype(previous_dtype)
    for name, module in modules.items():
        module.eval()
        wrong = [(key, str(value.dtype), str(value.device))
                 for key, value in module.named_parameters()
                 if value.device.type != "meta" or value.dtype != torch.bfloat16]
        if wrong:
            raise RuntimeError(f"meta component parameters must match BF16 checkpoint: {name} {wrong[:4]}")
    return modules


def prepare_prompt_tensors(tokenizer, prompt: str, max_sequence_length: int, device):
    """Run chat-template/tokenizer CPU metadata work, then move IDs/mask to device."""
    import torch

    formatted = tokenizer.apply_chat_template(
        [{"role": "user", "content": prompt}], tokenize=False,
        add_generation_prompt=True, enable_thinking=True)
    tokens = tokenizer([formatted], padding="max_length", max_length=max_sequence_length,
                       truncation=True, return_tensors="pt")
    # Valid-token positions are bounded CPU tokenizer metadata. Transferring
    # these indices avoids MPS boolean indexing's dynamic nonzero operation.
    positions_cpu = [torch.nonzero(tokens.attention_mask[index], as_tuple=False).flatten()
                     for index in range(tokens.attention_mask.shape[0])]
    ids = tokens.input_ids.to(device)
    mask = tokens.attention_mask.to(device).bool()
    positions = [value.to(device) for value in positions_cpu]
    return ids, mask, positions


def encode_prompt_on_device(torch, text_encoder, tokenizer, prompt, device,
                            mps_mode, max_sequence_length=512):
    ids, mask, positions = prepare_prompt_tensors(tokenizer, prompt, max_sequence_length, device)
    with mps_mode(), torch.inference_mode():
        hidden = text_encoder(input_ids=ids, attention_mask=mask,
                              output_hidden_states=True).hidden_states[-2]
        embeddings = [hidden[index].index_select(0, positions[index])
                      for index in range(len(hidden))]
    return embeddings


def pack_rgb8_on_device(torch, image):
    """Match Diffusers' float32 PIL quantization without leaving the device."""
    if not torch.isfinite(image).all().item():
        raise RuntimeError("image packing refused non-finite tensor values")
    float_image = image.to(torch.float32)
    packed = float_image.clamp(0, 1).mul(255).round().to(torch.uint8)
    if packed.ndim != 4 or packed.shape[1] != 3:
        raise RuntimeError("expected batched NCHW RGB image for uint8 packing")
    return packed[0].permute(1, 2, 0).contiguous()


def _mps_only_dispatch(torch):
    scalar_control = {"aten._local_scalar_dense.default", "aten.is_nonzero.default"}

    def diagnostic_context(operator, where, operands):
        tensors = []
        def collect(value):
            if isinstance(value, torch.Tensor):
                if len(tensors) < 12:
                    tensors.append({"device": str(value.device), "dtype": str(value.dtype),
                                   "shape": [int(size) for size in value.shape[:8]],
                                   "rank": int(value.ndim)})
            elif isinstance(value, (tuple, list)):
                for item in value:
                    collect(item)
            elif isinstance(value, dict):
                for item in value.values():
                    collect(item)
        collect(operands)
        frames = []
        for frame in traceback.extract_stack(limit=96):
            frames.append({"file": pathlib.Path(frame.filename).name,
                           "function": frame.name, "line": frame.lineno})
        return {"operator": operator, "location": where,
                "tensor_operands": tensors, "stack": frames[-24:]}

    class RequireMpsTensorOps(torch.utils._python_dispatch.TorchDispatchMode):
        def _check(self, value, where, operator, operands):
            if isinstance(value, torch.Tensor) and value.device.type != "mps":
                error = RuntimeError(f"non-MPS tensor in {where}: {value.device}")
                error.diagnostic_context = diagnostic_context(operator, where, operands)
                raise error
            if isinstance(value, (tuple, list)):
                for item in value:
                    self._check(item, where, operator, operands)
            elif isinstance(value, dict):
                for item in value.values():
                    self._check(item, where, operator, operands)

        def __torch_dispatch__(self, func, types, args=(), kwargs=None):
            kwargs = kwargs or {}
            name = str(func)
            operands = (args, kwargs)
            if name in scalar_control:
                flat = []
                def collect(x):
                    if isinstance(x, torch.Tensor):
                        flat.append(x)
                    elif isinstance(x, (tuple, list)):
                        for y in x: collect(y)
                    elif isinstance(x, dict):
                        for y in x.values(): collect(y)
                collect(operands)
                if flat and all(t.device.type == "cpu" and t.numel() == 1 for t in flat):
                    return func(*args, **kwargs)
                if len(flat) == 1 and flat[0].device.type == "mps" and flat[0].numel() == 1:
                    # Permit only explicit scalar health/control reads. This
                    # does not copy image/latent tensors or run pixel math on CPU.
                    return func(*args, **kwargs)
            if "_to_copy" in name:
                self._check(args, f"{func} transfer input", name, operands)
                self._check(kwargs, f"{func} transfer input", name, operands)
                result = func(*args, **kwargs)
                self._check(result, f"{func} transfer output", name, (args, kwargs, result))
                return result
            self._check(args, f"{func} input", name, operands)
            self._check(kwargs, f"{func} input", name, operands)
            result = func(*args, **kwargs)
            self._check(result, f"{func} output", name, (args, kwargs, result))
            return result

    return RequireMpsTensorOps


def _mark_component_load_start(name: str, load_starts: dict, event) -> None:
    load_starts[name] = time.perf_counter()
    event(f"{name}_load_start")


def _record_diagnostic_event(events: list[dict], record: dict, event_sink=None) -> None:
    value = dict(record)
    if event_sink is not None:
        value["monotonic_ns"] = time.monotonic_ns()
    events.append(value)
    if event_sink is not None:
        event_sink(dict(value))


def run_staged_image(model_root: pathlib.Path, output_dir: pathlib.Path,
                     prompt: str, seed: int, width: int, height: int,
                     cancelled=lambda: False, event_sink=None,
                     stream_text_encoder: bool = False,
                     runtime_mps_limit_bytes: int | None = None,
                     runtime_activation_reserve_bytes: int = 0,
                     runtime_os_reserve_bytes: int = 0,
                     runtime_text_projection: dict | None = None,
                     cache_prefix_ceiling: int = 0,
                     cache_text_estimate: dict | None = None,
                     cache_load_estimate: dict | None = None,
                     cache_prestart_mps_cap_bytes: int | None = None,
                     cache_recommended_mps_bytes: int | None = None,
                     cache_min_pressure_free_percent: int | None = None,
                     release_unused_mps_cache_after_text: bool = False) -> dict:
    """Execute text, transformer and VAE phases with one component resident.

    CPU work is limited to config/tokenizer/safetensors reads and final PNG
    codec bytes. This function is not exercised against Z-Image weights until
    a separate measured memory admission permits that run.
    """
    if (type(width) is not int or type(height) is not int
            or not 128 <= width <= 1024 or not 128 <= height <= 1024
            or width % 16 or height % 16):
        raise ValueError("image dimensions must be multiples of 16 from 128 through 1024")
    if type(stream_text_encoder) is not bool:
        raise ValueError("text streaming selection must be an explicit boolean")
    if type(cache_prefix_ceiling) is not int or not 0 <= cache_prefix_ceiling <= 28:
        raise ValueError("diagnostic cache prefix ceiling must be an integer from 0 through 28")
    if type(release_unused_mps_cache_after_text) is not bool:
        raise ValueError("unused MPS allocator-cache release must be an exact boolean")
    if release_unused_mps_cache_after_text and cache_prefix_ceiling == 0:
        raise ValueError("allocator-cache release requires a nonzero diagnostic cache ceiling")
    if cache_prefix_ceiling and (
            not isinstance(cache_text_estimate, dict)
            or not isinstance(cache_load_estimate, dict)
            or type(cache_prestart_mps_cap_bytes) is not int
            or cache_prestart_mps_cap_bytes <= 0
            or type(cache_recommended_mps_bytes) is not int
            or cache_recommended_mps_bytes <= 0
            or type(cache_min_pressure_free_percent) is not int
            or cache_min_pressure_free_percent <= 0
            or type(runtime_activation_reserve_bytes) is not int
            or runtime_activation_reserve_bytes < 4 * (1 << 30)
            or type(runtime_os_reserve_bytes) is not int
            or runtime_os_reserve_bytes < 3 * (1 << 30)):
        raise ValueError("cache requires a frozen estimate, process cap, and preserved reserves")
    if (stream_text_encoder or cache_prefix_ceiling) and (
            type(runtime_mps_limit_bytes) is not int or runtime_mps_limit_bytes <= 0
            or type(runtime_activation_reserve_bytes) is not int
            or runtime_activation_reserve_bytes < 4 * (1 << 30)
            or type(runtime_os_reserve_bytes) is not int
            or runtime_os_reserve_bytes < 3 * (1 << 30)
            or (stream_text_encoder and not isinstance(runtime_text_projection, dict))):
        raise ValueError("streamed inference requires explicit memory limits and verified projections")
    if os.environ.get("PYTORCH_ENABLE_MPS_FALLBACK") != "0":
        raise RuntimeError("MPS fallback must be disabled before importing Torch")
    if not os.environ.get("PYTORCH_MPS_HIGH_WATERMARK_RATIO") or not os.environ.get("PYTORCH_MPS_LOW_WATERMARK_RATIO"):
        raise RuntimeError("MPS allocator watermarks must be set before importing Torch")
    root = model_root.resolve(strict=True)
    inventory = VerifiedModelInventory(root)
    metadata_temp = None
    metadata_files = []
    events = []

    def record_event(record):
        _record_diagnostic_event(events, record, event_sink)

    if event_sink is not None:
        record_event({"phase": "verified_inventory_created", "seconds": time.perf_counter()})
    metadata_paths = (
        "model_index.json", "scheduler/scheduler_config.json",
        "text_encoder/config.json", "text_encoder/generation_config.json",
        "tokenizer/tokenizer.json", "tokenizer/tokenizer_config.json",
        "tokenizer/vocab.json", "tokenizer/merges.txt",
        "transformer/config.json", "vae/config.json",
    )
    try:
        if event_sink is not None:
            record_event({"phase": "metadata_snapshot_started", "seconds": time.perf_counter()})
        metadata_temp, metadata_root, metadata_files = snapshot_verified_metadata(
            inventory, metadata_paths, cancelled
        )
        if event_sink is not None:
            record_event({"phase": "metadata_snapshot_complete", "seconds": time.perf_counter(),
                          "metadata_file_count": len(metadata_files),
                          "metadata_sha256": [
                              {"path": item.relative, "sha256": item.sha256}
                              for item in metadata_files]})
        validate_pipeline_index(metadata_root)
        import torch
        if not torch.backends.mps.is_built() or not torch.backends.mps.is_available():
            raise RuntimeError("MPS device is unavailable")
        from accelerate import init_empty_weights
        from diffusers import ZImagePipeline
        from diffusers.models.autoencoders import AutoencoderKL
        from diffusers.models.transformers import ZImageTransformer2DModel
        from diffusers.schedulers import FlowMatchEulerDiscreteScheduler
        from transformers import AutoConfig, AutoModel, AutoTokenizer

        device = torch.device("mps")
        high_ratio = float(os.environ["PYTORCH_MPS_HIGH_WATERMARK_RATIO"])
        if stream_text_encoder or cache_prefix_ceiling:
            recommended = int(torch.mps.recommended_max_memory())
            if recommended != cache_recommended_mps_bytes:
                raise RuntimeError("runtime MPS recommendation changed after parent preflight")
            validate_runtime_mps_limit(runtime_mps_limit_bytes, recommended, high_ratio)
        torch.mps.set_per_process_memory_fraction(high_ratio)
        modules = construct_meta_components(torch, init_empty_weights, {
            "text_encoder": lambda: AutoModel.from_config(
                AutoConfig.from_pretrained(metadata_root / "text_encoder", local_files_only=True)),
            "transformer": lambda: ZImageTransformer2DModel.from_config(
                ZImageTransformer2DModel.load_config(metadata_root / "transformer")),
            "vae": lambda: AutoencoderKL.from_config(AutoencoderKL.load_config(metadata_root / "vae")),
        })
        text, transformer, vae = (modules[name] for name in OrderedComponentStages.ORDER)

        class StagedPipeline(ZImagePipeline):
            @property
            def device(self):
                return device

            @property
            def _execution_device(self):
                return device

        scheduler = FlowMatchEulerDiscreteScheduler.from_pretrained(
            metadata_root / "scheduler", local_files_only=True)
        pipe = StagedPipeline(
            scheduler=MpsScheduleMetadataAdapter(scheduler, torch, expected_steps=9),
            vae=vae,
            text_encoder=text,
            tokenizer=AutoTokenizer.from_pretrained(metadata_root / "tokenizer", local_files_only=True),
            transformer=transformer,
        )
        for verified in metadata_files:
            verified.check_stable()
        if event_sink is not None:
            record_event({"phase": "pipeline_constructed", "seconds": time.perf_counter()})
        # The sink is a trusted diagnostics callback on this same inference
        # thread. It never receives tensors and must not call Torch/MPS.
        block_stream = StreamedZImageTransformer(
            transformer, device=str(device), cancelled=cancelled,
            on_event=make_stream_event_adapter(record_event),
        )
        text_stream = None
        if stream_text_encoder:
            def check_text_stream_pressure(phase, *, projected_target_bytes=0,
                                           transfer_source_bytes=0, transfer_target_bytes=0):
                if cancelled():
                    raise InterruptedError(f"cancelled during Qwen3 text stage: {phase}")
                values = (projected_target_bytes, transfer_source_bytes, transfer_target_bytes)
                if any(type(value) is not int or value < 0 for value in values):
                    raise RuntimeError(f"invalid Qwen3 runtime projection at {phase}")
                torch.mps.synchronize()
                driver = int(torch.mps.driver_allocated_memory())
                available = int(psutil.virtual_memory().available)
                projected_mps = (driver + projected_target_bytes + transfer_source_bytes
                                 + transfer_target_bytes + runtime_activation_reserve_bytes)
                projected_system_available = available - transfer_source_bytes
                if projected_mps > runtime_mps_limit_bytes:
                    raise RuntimeError(f"Qwen3 text MPS reserve exceeded at {phase}")
                if projected_system_available < runtime_os_reserve_bytes:
                    raise RuntimeError(f"Qwen3 text OS reserve exceeded at {phase}")
                record_event({"phase": "text_stream_memory_check",
                              "checkpoint": phase, "seconds": time.perf_counter(),
                              "mps_driver_bytes": driver,
                              "projected_target_bytes": projected_target_bytes,
                              "transfer_source_bytes": transfer_source_bytes,
                              "transfer_target_bytes": transfer_target_bytes,
                              "projected_mps_bytes": projected_mps,
                              "mps_limit_bytes": runtime_mps_limit_bytes,
                              "activation_reserve_bytes": runtime_activation_reserve_bytes,
                              "system_available_bytes": available,
                              "projected_system_available_bytes": projected_system_available,
                              "os_reserve_bytes": runtime_os_reserve_bytes})

            text_stream = StreamedQwen3TextEncoder(
                text, device=str(device), cancelled=cancelled,
                expected_layer_count=36, runtime_memory_check=check_text_stream_pressure,
                runtime_text_projection=runtime_text_projection,
                on_event=make_stream_event_adapter(record_event),
            )
        streamed = {"transformer": block_stream}
        if text_stream is not None:
            streamed["text_encoder"] = text_stream
        stages = OrderedComponentStages({"text_encoder": text, "transformer": transformer, "vae": vae},
                                       str(device), cancelled,
                                       streamed_components=streamed)
        import psutil
    except BaseException:
        for verified in metadata_files:
            verified.close()
        if metadata_temp is not None:
            metadata_temp.cleanup()
        inventory.close()
        raise
    process = psutil.Process()

    def event(name: str, **details):
        # These are the only MPS memory samples; this function is called from
        # the inference thread at synchronized phase boundaries.
        torch.mps.synchronize()
        record_event({"phase": name, "seconds": time.perf_counter(),
                      "rss_bytes": process.memory_info().rss,
                      "mps_current_bytes": torch.mps.current_allocated_memory(),
                      "mps_driver_bytes": torch.mps.driver_allocated_memory(),
                      "active_parameters": {key: sum(p.numel() * p.element_size()
                          for p in module.parameters() if p.device.type == "mps")
                          for key, module in stages.modules.items()}, **details})

    maps = {}
    owns_output_dir = False
    try:
        output_dir.mkdir(mode=0o700, parents=False, exist_ok=False)
        owns_output_dir = True
        for name in stages.ORDER:
            if cancelled():
                raise InterruptedError("cancelled before staged pipeline phase")
            raw = DeviceSafeTensorMap(_component_shards(root, name), device=str(device),
                                      inventory=inventory, cancelled=cancelled)
            try:
                maps[name] = (PrefixNormalizedTensorMap(raw, "model")
                              if name == "text_encoder" else raw)
            except BaseException:
                raw.close()
                raise

        def checkpoint_shards(check_stable: bool) -> list[dict]:
            found = {}
            for tensor_map in maps.values():
                raw = getattr(tensor_map, "_source", tensor_map)
                for verified in getattr(raw, "_verified", ()):
                    if check_stable:
                        verified.check_stable()
                    found[verified.relative] = verified.sha256
            return [{"path": name, "sha256": digest}
                    for name, digest in sorted(found.items())]

        if event_sink is not None:
            record_event({"phase": "checkpoint_shards_verified",
                          "seconds": time.perf_counter(),
                          "shards": checkpoint_shards(check_stable=False)})

        mps_mode = _mps_only_dispatch(torch)
        load_starts = {}
        prompt_tensor_bytes = 0
        prompt_value = None
        allocator_cache_release_state = {"attempted": False}

        def before_load(name):
            nonlocal block_stream
            if event_sink is None:
                load_starts[name] = time.perf_counter()
            else:
                _mark_component_load_start(name, load_starts, event)
            if name != "transformer":
                return
            if release_unused_mps_cache_after_text:
                def sample_allocator_memory():
                    torch.mps.synchronize()
                    return {
                        "mps_current_bytes": int(torch.mps.current_allocated_memory()),
                        "mps_driver_bytes": int(torch.mps.driver_allocated_memory()),
                        "host_available_bytes": int(psutil.virtual_memory().available),
                        "memory_pressure_free_percent": memory_pressure_free_percent(),
                    }
                maybe_release_unused_mps_allocator_cache_after_text(
                    enabled=release_unused_mps_cache_after_text,
                    cache_prefix_ceiling=cache_prefix_ceiling,
                    release_state=allocator_cache_release_state,
                    torch=torch, stages=stages, text_module=text,
                    prompt_value=prompt_value,
                    prompt_tensor_bytes=prompt_tensor_bytes,
                    cancelled=cancelled, sample_memory=sample_allocator_memory,
                    record_event=record_event,
                )
            if cache_prefix_ceiling == 0:
                return
            if prompt_tensor_bytes <= 0:
                raise RuntimeError("runtime transformer cache plan lacks retained prompt tensors")
            # This callback runs after text release and before transformer load.
            # All MPS sampling stays on this inference thread.
            assert_module_all_meta(text, "text encoder at transformer cache boundary")
            torch.mps.synchronize()
            driver_bytes = int(torch.mps.driver_allocated_memory())
            current_bytes = int(torch.mps.current_allocated_memory())
            available_bytes = int(psutil.virtual_memory().available)
            pressure_free = memory_pressure_free_percent()
            if (pressure_free is None
                    or pressure_free < cache_min_pressure_free_percent):
                raise MemoryError("system memory pressure is unavailable or below the preserved limit")
            block_bytes, resident_bytes = transformer_runtime_state_bytes(transformer)
            rope = getattr(transformer, "rope_embedder", None)
            rope_bytes_value = (0 if rope is None else
                                rope_cache_bytes(rope.axes_dims, rope.axes_lens))
            plan = runtime_cache_plan(
                stages=stages,
                text_module=text, text_estimate=cache_text_estimate,
                actual_prompt_tensor_bytes=prompt_tensor_bytes,
                load_estimate=cache_load_estimate,
                runtime_block_target_bytes=block_bytes,
                runtime_resident_target_bytes=resident_bytes,
                rope_bytes=rope_bytes_value,
                recommended_mps_bytes=cache_recommended_mps_bytes,
                fresh_available_bytes=available_bytes,
                activation_reserve_bytes=runtime_activation_reserve_bytes,
                os_reserve_bytes=runtime_os_reserve_bytes,
                driver_sample_bytes=max(driver_bytes, current_bytes),
                prestart_mps_cap_bytes=cache_prestart_mps_cap_bytes,
                cache_prefix_ceiling=cache_prefix_ceiling,
            )
            record_event({"phase": "transformer_cache_runtime_plan",
                          "seconds": time.perf_counter(),
                          "mps_current_bytes": current_bytes,
                          "mps_driver_bytes": driver_bytes,
                          "host_available_bytes": available_bytes,
                          "memory_pressure_free_percent": pressure_free,
                          "plan": plan})
            if plan.get("cache_admissible") is not True:
                raise MemoryError("runtime transformer cache plan refused: "
                                  + "; ".join(plan.get("refusals", [])))
            count = plan["selected_prefix_count"]
            pressure = (make_live_cache_pressure_checker(
                plan, min_pressure_free_percent=cache_min_pressure_free_percent)
                if count else None)
            block_stream = StreamedZImageTransformer(
                transformer, device=str(device), cancelled=cancelled,
                cache_prefix_count=count, cache_budget_plan=plan,
                cache_pressure_check=pressure,
                protected_prompt_signature=_prompt_identity_signature(prompt_value, torch),
                protected_prompt_state=lambda: _prompt_identity_signature(prompt_value, torch),
                on_event=make_stream_event_adapter(record_event),
            )
            stages.streamed_components["transformer"] = block_stream

        def on_load(name):
            event(f"{name}_loaded", load_seconds=time.perf_counter() - load_starts[name])

        def on_release(name):
            event(f"{name}_evicted")

        def encode(_outputs):
            nonlocal prompt_tensor_bytes, prompt_value
            phase_start = time.perf_counter()
            value = encode_prompt_on_device(torch, pipe.text_encoder, pipe.tokenizer,
                                            prompt, device, mps_mode, 512)
            def tensor_bytes(item):
                if isinstance(item, torch.Tensor):
                    return int(item.numel()) * int(item.element_size())
                if isinstance(item, (tuple, list)):
                    return sum(tensor_bytes(child) for child in item)
                if isinstance(item, dict):
                    return sum(tensor_bytes(child) for child in item.values())
                return 0
            prompt_tensor_bytes = tensor_bytes(value)
            prompt_value = value
            event("text_encode_complete", encode_seconds=time.perf_counter() - phase_start,
                  embedding_shapes=[list(t.shape) for t in value],
                  prompt_tensor_bytes=prompt_tensor_bytes)
            return value, []

        def denoise(outputs):
            embeds = outputs["text_encoder"][0]
            torch.mps.manual_seed(seed)
            count = 0
            def step_callback(_pipe, index, _timestep, callback_kwargs):
                nonlocal count
                if cancelled():
                    raise InterruptedError("cancelled during transformer denoising")
                latent = callback_kwargs.get("latents")
                stages.check_retained(latent, embeds)
                count += 1
                event("denoise_step", step=index + 1,
                      latent_shape=list(latent.shape) if latent is not None else None)
                return callback_kwargs
            phase_start = time.perf_counter()
            with mps_mode(), torch.inference_mode():
                latent = pipe(prompt=None, prompt_embeds=embeds, height=height, width=width,
                    num_inference_steps=9, guidance_scale=0.0, generator=None,
                    output_type="latent", callback_on_step_end=step_callback,
                    callback_on_step_end_tensor_inputs=["latents"]).images
            if count != 9:
                raise RuntimeError(f"expected 9 denoising steps, observed {count}")
            stages.check_retained(latent, embeds)
            event("transformer_inference_complete", inference_seconds=time.perf_counter() - phase_start,
                  latent_shape=list(latent.shape))
            return latent

        def decode(outputs):
            latents = outputs["transformer"]
            phase_start = time.perf_counter()
            with mps_mode(), torch.inference_mode():
                scaled = latents.to(pipe.vae.dtype) / pipe.vae.config.scaling_factor + pipe.vae.config.shift_factor
                decoded = pipe.vae.decode(scaled, return_dict=False)[0]
                image = pipe.image_processor.postprocess(decoded, output_type="pt")
                if not torch.isfinite(decoded).all().item():
                    raise RuntimeError("VAE produced non-finite decoded values")
                packed = pack_rgb8_on_device(torch, image)
            if packed.device.type != "mps" or tuple(packed.shape) != (height, width, 3):
                raise RuntimeError("final GPU-packed image has an unexpected shape/device")
            raw = packed.cpu().numpy().tobytes()
            from PIL import Image
            result = output_dir / "result.png"
            Image.frombytes("RGB", (width, height), raw).save(result, format="PNG")
            event("vae_decode_pack_codec_complete", decode_pack_codec_seconds=time.perf_counter() - phase_start,
                  output_bytes=result.stat().st_size)
            return {"path": str(result), "bytes": result.stat().st_size,
                    "shape": [height, width, 3], "device": "mps", "model_loaded": True}

        outputs = execute_staged_phases(stages, maps, encode, denoise, decode,
                                        cancelled, before_load, on_load, on_release)
        if event_sink is not None:
            for verified in metadata_files:
                verified.check_stable()
            shards = checkpoint_shards(check_stable=True)
            record_event({"phase": "source_inventory_stable_after_run",
                          "seconds": time.perf_counter(),
                          "metadata_sha256": [
                              {"path": item.relative, "sha256": item.sha256}
                              for item in metadata_files],
                          "shards": shards})
        del maps["text_encoder"], maps["transformer"], maps["vae"]
        owns_output_dir = False
        return {**outputs["vae"], "events": events}
    except BaseException:
        stages.abort()
        if owns_output_dir:
            shutil.rmtree(output_dir, ignore_errors=True)
        raise
    finally:
        for tensor_map in maps.values():
            close = getattr(tensor_map, "close", None)
            if close is not None:
                close()
        for verified in metadata_files:
            verified.close()
        if metadata_temp is not None:
            metadata_temp.cleanup()
        inventory.close()
        del maps
