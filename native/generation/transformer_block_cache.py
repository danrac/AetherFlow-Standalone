"""Conservative source-derived planning for an opt-in diagnostic block cache.

This planner never enables product admission. Runtime module inventory is
required so registered non-persistent buffers are included in the estimate.
"""
from __future__ import annotations

from collections.abc import Mapping
from typing import Any

CANONICAL_GROUP_COUNTS = {"noise_refiner": 2, "context_refiner": 2, "layers": 30}
MAX_DIAGNOSTIC_CACHE_PREFIX = 28
GIB = 1 << 30
MIN_ACTIVATION_RESERVE = 4 * GIB
MIN_OS_RESERVE = 3 * GIB
MIN_DRIVER_RESERVE = 1_320_484_864


def canonical_block_order(blocks: Mapping[str, Mapping]) -> tuple[str, ...]:
    expected = tuple(
        [f"noise_refiner.{i}" for i in range(2)]
        + [f"context_refiner.{i}" for i in range(2)]
        + [f"layers.{i}" for i in range(30)])
    if set(blocks) != set(expected) or len(blocks) != 34:
        raise ValueError("cache plan requires exact 2+2+30 transformer block inventory")
    return expected


def target_state_bytes(module) -> int:
    """Count unique registered parameter/buffer storage, including nonpersistent buffers."""
    seen: set[int] = set()
    total = 0
    for values in (module.named_parameters(remove_duplicate=False),
                   module.named_buffers(remove_duplicate=False)):
        for _name, value in values:
            if id(value) in seen:
                continue
            seen.add(id(value))
            total += int(value.numel()) * int(value.element_size())
    return total


def transformer_runtime_state_bytes(transformer) -> tuple[dict[str, int], int]:
    blocks = {}
    for group, count in CANONICAL_GROUP_COUNTS.items():
        sequence = getattr(transformer, group, None)
        if sequence is None or len(sequence) != count:
            raise ValueError(f"runtime transformer does not match {group} topology")
        for index, block in enumerate(sequence):
            blocks[f"{group}.{index}"] = target_state_bytes(block)
    block_roots = set(CANONICAL_GROUP_COUNTS)
    resident = 0
    seen = set()
    for name, value in list(transformer.named_parameters(remove_duplicate=False)) + list(
            transformer.named_buffers(remove_duplicate=False)):
        root = name.split(".", 1)[0]
        if root in block_roots or id(value) in seen:
            continue
        seen.add(id(value))
        resident += int(value.numel()) * int(value.element_size())
    return blocks, resident


def rope_cache_bytes(axes_dims, axes_lens) -> int:
    dims, lengths = tuple(axes_dims), tuple(axes_lens)
    if dims != (32, 48, 48) or lengths != (1536, 512, 512):
        raise ValueError("unsupported pinned Z-Image RoPE profile")
    # initialize_zimage_rope_cache stores one complex64 table per axis, with
    # half as many rotary pairs as the axis dimension.
    return sum(length * (dimension // 2) * 8
               for dimension, length in zip(dims, lengths))


def completed_text_stage_tensor_count(*, stages, text_module,
                                      actual_prompt_tensor_bytes: int) -> int:
    """Prove the cache plan is being made at the completed text boundary."""
    from staged_components import OrderedComponentStages

    if not isinstance(stages, OrderedComponentStages):
        raise ValueError("post-text planning requires the active ordered stage controller")
    if (tuple(stages.ORDER) != ("text_encoder", "transformer", "vae")
            or stages.index != 1 or stages.active is not None or stages.finished):
        raise ValueError("post-text planning requires stage index 1 with no active component")
    if stages.modules.get("text_encoder") is not text_module:
        raise ValueError("post-text planning module does not match the staged text encoder")
    if type(actual_prompt_tensor_bytes) is not int or actual_prompt_tensor_bytes <= 0:
        raise ValueError("post-text planning requires a positive retained text output")
    values = (list(text_module.named_parameters())
              + list(text_module.named_buffers()))
    misplaced = [(name, str(value.device)) for name, value in values
                 if getattr(getattr(value, "device", None), "type", None) != "meta"]
    if misplaced:
        raise ValueError(f"post-text planning requires all text tensors meta: {misplaced[:4]}")
    return len(values)


def select_cache_prefix(*, stream_estimate: Mapping, load_estimate: Mapping,
                        runtime_block_target_bytes: Mapping[str, int],
                        runtime_resident_target_bytes: int, rope_bytes: int,
                        recommended_mps_bytes: int, fresh_available_bytes: int,
                        activation_reserve_bytes: int, os_reserve_bytes: int,
                        driver_sample_bytes: int, max_mps_fraction: float = 0.95,
                        max_prefix: int = MAX_DIAGNOSTIC_CACHE_PREFIX,
                        prestart_mps_cap_bytes: int | None = None,
                        stages=None, text_module=None,
                        actual_prompt_tensor_bytes: int | None = None) -> dict:
    """Select the largest fitting canonical prefix, or explicitly refuse.

    The returned plan is diagnostic-only. It requires a runtime module-byte
    inventory; header-only estimates cannot authorize cache residency.
    """
    if type(max_prefix) is not int or not 0 <= max_prefix <= MAX_DIAGNOSTIC_CACHE_PREFIX:
        raise ValueError("diagnostic cache prefix cap must be an integer from 0 through 28")
    if (type(activation_reserve_bytes) is not int
            or activation_reserve_bytes < MIN_ACTIVATION_RESERVE
            or type(os_reserve_bytes) is not int or os_reserve_bytes < MIN_OS_RESERVE):
        raise ValueError("cache planner cannot reduce activation or OS reserves")
    if not 0 < max_mps_fraction <= 0.95:
        raise ValueError("cache planner cannot exceed the preserved 0.95 MPS fraction")
    if recommended_mps_bytes <= 0 or fresh_available_bytes <= os_reserve_bytes:
        return _refused("fresh memory measurements do not leave an admissible cap")
    if (prestart_mps_cap_bytes is not None
            and (type(prestart_mps_cap_bytes) is not int or prestart_mps_cap_bytes <= 0)):
        return _refused("pre-start MPS cap is invalid")
    base = stream_estimate.get("phase_estimates")
    if not isinstance(base, list):
        return _refused("baseline staged estimate is missing phase details")
    phases = {row.get("component"): row for row in base}
    if not {"text_encoder", "transformer", "vae"}.issubset(phases):
        return _refused("baseline estimate does not cover all three stages")
    post_text_count = None
    if stages is not None or text_module is not None or actual_prompt_tensor_bytes is not None:
        try:
            post_text_count = completed_text_stage_tensor_count(
                stages=stages, text_module=text_module,
                actual_prompt_tensor_bytes=actual_prompt_tensor_bytes)
        except (TypeError, ValueError, AttributeError) as error:
            return _refused(f"invalid completed text-stage proof: {error}")
    groups = load_estimate.get("transformer_streaming_groups", {})
    header_blocks = groups.get("blocks", {})
    order = canonical_block_order(header_blocks)
    if set(runtime_block_target_bytes) != set(order):
        return _refused("runtime block parameter/buffer inventory is incomplete")
    if any(type(value) is not int or value < 0 for value in runtime_block_target_bytes.values()):
        return _refused("runtime block byte inventory is invalid")
    if type(runtime_resident_target_bytes) is not int or runtime_resident_target_bytes < 0:
        return _refused("runtime resident parameter/buffer inventory is invalid")
    if type(rope_bytes) is not int or rope_bytes < 0:
        return _refused("runtime RoPE byte inventory is invalid")

    cap = min(int(recommended_mps_bytes * max_mps_fraction),
              int(fresh_available_bytes - os_reserve_bytes))
    if prestart_mps_cap_bytes is not None:
        cap = min(cap, prestart_mps_cap_bytes)
    driver = max(MIN_DRIVER_RESERVE, int(driver_sample_bytes))
    def refresh_driver_peak(phase):
        previous = max(MIN_DRIVER_RESERVE,
                       int(phase.get("sampled_driver_baseline_bytes", MIN_DRIVER_RESERVE)))
        return int(phase["estimated_mps_bytes"]) + max(0, driver - previous)

    vae_peak = refresh_driver_peak(phases["vae"])
    if post_text_count is None:
        text_peak = refresh_driver_peak(phases["text_encoder"])
        if max(text_peak, vae_peak) > cap:
            failed = "text_encoder" if text_peak > cap else "vae"
            return _refused(f"minimum {failed} phase exceeds the fresh cap; no transformer cache can help",
                            cap_bytes=cap, required_bytes=max(text_peak, vae_peak),
                            failed_phase=failed)
    elif vae_peak > cap:
        return _refused("remaining vae phase exceeds the fresh cap",
                        cap_bytes=cap, required_bytes=vae_peak, failed_phase="vae",
                        completed_stage="text_encoder",
                        text_stage_meta_tensor_count=post_text_count)

    transformer_phase = phases["transformer"]
    embedding = int(transformer_phase["retained_prior_outputs_bytes"])
    transfer_overlap = int(transformer_phase["source_target_transfer_overlap_bytes"])
    activation = int(activation_reserve_bytes)
    resident_header = int(groups.get("resident", {}).get("target_bf16_bytes", 0))
    resident = max(resident_header, runtime_resident_target_bytes)
    largest_active = max(runtime_block_target_bytes.values())
    prefix_count = 0
    peak = (resident + embedding + largest_active + rope_bytes + transfer_overlap
            + activation + driver)
    if peak > cap:
        return _refused("one-block transformer phase exceeds the fresh cap",
                        cap_bytes=cap, required_bytes=peak,
                        failed_phase="transformer",
                        **({"completed_stage": "text_encoder",
                            "text_stage_meta_tensor_count": post_text_count,
                            "actual_prompt_tensor_bytes": actual_prompt_tensor_bytes}
                           if post_text_count is not None else {}))
    for count in range(1, max_prefix + 1):
        current = order[:count]
        cached_targets = sum(max(int(header_blocks[name]["target_bf16_bytes"]),
                                 runtime_block_target_bytes[name]) for name in current)
        # Loading a cached block also needs one active target and the largest
        # source/target conversion overlap. Use the maximum across all blocks,
        # including members of the retained prefix.
        active = largest_active
        candidate_peak = (resident + embedding + cached_targets + active + rope_bytes
                          + transfer_overlap + activation + driver)
        if candidate_peak > cap:
            break
        prefix_count = count
        peak = candidate_peak
    selected = list(order[:prefix_count])
    cache_source_bytes = sum(int(header_blocks[name]["source_bytes"]) for name in selected)
    resident_source = int(groups.get("resident", {}).get("source_bytes", 0))
    source_per_pass = resident_source + sum(
        int(row["source_bytes"]) for row in header_blocks.values())
    uncached_source = sum(int(header_blocks[name]["source_bytes"])
                          for name in order[prefix_count:])
    step_count = 9
    candidate_reads = resident_source + cache_source_bytes + uncached_source * step_count
    result = {
        "cache_admissible": True,
        "selected_prefix_count": prefix_count,
        "selected_prefix": selected,
        "diagnostic_only": True,
        "image_generation_admission_enabled": False,
        "header_only_estimate": False,
        "runtime_registered_parameter_and_buffer_inventory_required": True,
        "runtime_block_target_bytes": dict(runtime_block_target_bytes),
        "runtime_resident_target_bytes": runtime_resident_target_bytes,
        "rope_cache_bytes": rope_bytes,
        "fresh_cap_bytes": cap,
        "prestart_mps_cap_bytes": prestart_mps_cap_bytes,
        "mps_peak_estimate_bytes": peak,
        "headroom_bytes": cap - peak,
        "activation_reserve_bytes": activation,
        "os_reserve_bytes": os_reserve_bytes,
        "driver_reserve_bytes": driver,
        "recommended_mps_bytes": int(recommended_mps_bytes),
        "maximum_source_tensor_bytes": max(
            int(row.get("largest_source_tensor_bytes", 0))
            for row in header_blocks.values()),
        "largest_transfer_overlap_bytes": transfer_overlap,
        "max_fraction": max_mps_fraction,
        "cache_target_bytes": sum(max(int(header_blocks[name]["target_bf16_bytes"]),
                                       runtime_block_target_bytes[name]) for name in selected),
        "cache_source_bytes_loaded_once": cache_source_bytes,
        "uncached_source_bytes_per_pass": uncached_source,
        "baseline_transformer_source_bytes_per_pass": source_per_pass,
        "baseline_nine_pass_transformer_source_bytes": source_per_pass * step_count,
        "candidate_nine_pass_transformer_source_bytes": candidate_reads,
        "estimated_logical_transformer_source_bytes_saved": source_per_pass * step_count - candidate_reads,
        "estimated_materializations_over_nine_passes": prefix_count + len(order[prefix_count:]) * step_count,
        "cache_hits_over_nine_passes": prefix_count * step_count,
        "refusals": [],
    }
    if post_text_count is not None:
        result["completed_stage"] = "text_encoder"
        result["text_stage_meta_tensor_count"] = post_text_count
        result["actual_prompt_tensor_bytes"] = actual_prompt_tensor_bytes
    return result


def live_cache_pressure_snapshot(*, plan: Mapping, current_allocated_bytes: int,
                                 driver_allocated_bytes: int,
                                 host_available_bytes: int,
                                 upcoming_target_bytes: int = 0,
                                 upcoming_source_bytes: int = 0) -> dict:
    """Fail-closed boundary check using current main-thread memory samples.

    Current driver allocation already includes the resident state and any
    retained cache, so only the next target, one-tensor transfer overlap, and
    reserved activation headroom are added. Host availability is checked
    separately against the preserved OS reserve and one source tensor.
    """
    values = (current_allocated_bytes, driver_allocated_bytes,
              host_available_bytes, upcoming_target_bytes, upcoming_source_bytes)
    if any(type(value) is not int or value < 0 for value in values):
        return {"admissible": False, "reason": "invalid live memory sample"}
    if plan.get("cache_admissible") is not True:
        return {"admissible": False, "reason": "cache plan is not admissible"}
    activation = int(plan["activation_reserve_bytes"])
    os_reserve = int(plan["os_reserve_bytes"])
    cap = min(int(int(plan["recommended_mps_bytes"]) * float(plan["max_fraction"])),
              int(plan["fresh_cap_bytes"]))
    prestart_cap = plan.get("prestart_mps_cap_bytes")
    if prestart_cap is not None:
        if type(prestart_cap) is not int or prestart_cap <= 0:
            return {"admissible": False, "reason": "invalid pre-start MPS cap"}
        cap = min(cap, prestart_cap)
    live_driver = max(current_allocated_bytes, driver_allocated_bytes)
    projected_mps = (live_driver + upcoming_target_bytes
                     + int(plan["largest_transfer_overlap_bytes"]) + activation)
    projected_host = host_available_bytes - upcoming_source_bytes
    admitted = projected_mps <= cap and projected_host >= os_reserve
    reasons = []
    if projected_mps > cap:
        reasons.append("live MPS projection exceeds the original hard cap")
    if projected_host < os_reserve:
        reasons.append("live host availability would breach the OS reserve")
    return {
        "admissible": admitted,
        "reason": "; ".join(reasons) if reasons else None,
        "mps_cap_bytes": cap,
        "live_driver_bytes": live_driver,
        "upcoming_target_bytes": upcoming_target_bytes,
        "transfer_overlap_bytes": int(plan["largest_transfer_overlap_bytes"]),
        "activation_reserve_bytes": activation,
        "projected_mps_bytes": projected_mps,
        "host_available_bytes": host_available_bytes,
        "upcoming_source_bytes": upcoming_source_bytes,
        "os_reserve_bytes": os_reserve,
        "projected_host_bytes": projected_host,
    }


def make_live_cache_pressure_checker(plan: Mapping, *, min_pressure_free_percent: int):
    """Sample MPS and host pressure synchronously at each cache boundary."""
    import psutil
    import torch
    from zimage_guard import memory_pressure_free_percent

    if type(min_pressure_free_percent) is not int or min_pressure_free_percent <= 0:
        raise ValueError("cache pressure threshold must be a positive integer")
    if not torch.backends.mps.is_built() or not torch.backends.mps.is_available():
        raise RuntimeError("live cache requires an available MPS device")

    def check(*, phase: str, upcoming_target_bytes: int,
              upcoming_source_bytes: int) -> dict:
        # This callback is invoked only on the inference/main thread. Do not
        # move these MPS queries to a background sampler. Cache hits do not
        # materialize weights, so the OS pressure command runs only at loads.
        pressure = None
        if phase != "cached_forward":
            pressure = memory_pressure_free_percent()
            if pressure is None or pressure < min_pressure_free_percent:
                return {"admissible": False,
                        "reason": "fresh system pressure is unavailable or below the preserved limit",
                        "memory_pressure_free_percent": pressure,
                        "minimum_memory_pressure_free_percent": min_pressure_free_percent}
        snapshot = live_cache_pressure_snapshot(
            plan=plan,
            current_allocated_bytes=int(torch.mps.current_allocated_memory()),
            driver_allocated_bytes=int(torch.mps.driver_allocated_memory()),
            host_available_bytes=int(psutil.virtual_memory().available),
            upcoming_target_bytes=upcoming_target_bytes,
            upcoming_source_bytes=upcoming_source_bytes,
        )
        snapshot["memory_pressure_free_percent"] = pressure
        snapshot["minimum_memory_pressure_free_percent"] = min_pressure_free_percent
        return snapshot
    return check


def _refused(reason: str, **details) -> dict:
    return {"cache_admissible": False, "selected_prefix_count": 0,
            "selected_prefix": [], "diagnostic_only": True,
            "image_generation_admission_enabled": False,
            "runtime_registered_parameter_and_buffer_inventory_required": True,
            "refusals": [reason], **details}


STREAM_COMPONENTS = ("text_encoder", "transformer", "vae")


def normalize_stream_estimate(stream_estimate: Mapping[str, Any]) -> dict[str, Any]:
    """Normalize two reviewed stream-budget schemas for cache planning.

    Every counted term is retained. A sub-floor driver sample is raised to the
    established reserve and derived totals are recomputed; the original sample
    remains recorded. Unknown modes, stages, topology, missing terms, and
    inconsistent totals are rejected rather than defaulted.
    """
    if not isinstance(stream_estimate, Mapping):
        raise ValueError("stream estimate must be a mapping")
    mode = stream_estimate.get("mode")
    if mode == "experimental_streamed_transformer_one_block_at_a_time":
        rows = stream_estimate.get("phase_estimates")
        block_field = "block_weight_bytes"
        if stream_estimate.get("block_count") != 34:
            raise ValueError("resident-text estimate does not have the pinned 2+2+30 topology")
        dual = False
    elif mode == "streamed_text_and_transformer":
        rows = stream_estimate.get("phases")
        block_field = "active_block_bytes"
        if (stream_estimate.get("text_layer_count") != 36
                or stream_estimate.get("transformer_block_count") != 34):
            raise ValueError("dual-stream estimate does not have the pinned 36+2+2+30 topology")
        dual = True
    else:
        raise ValueError("unknown streamed component budget mode")
    if not isinstance(rows, list) or len(rows) != len(STREAM_COMPONENTS):
        raise ValueError("stream estimate must contain exactly three ordered phases")

    if "accepted" in stream_estimate and type(stream_estimate["accepted"]) is not bool:
        raise ValueError("stream estimate has an invalid acceptance flag")
    normalized = []
    raw_mps_peaks = []
    raw_system_peaks = []
    raw_drivers = set()
    activations = set()
    os_reserves = set()
    required_common = ("resident_weight_bytes", "retained_prior_outputs_bytes",
                       "source_target_transfer_overlap_bytes",
                       "activation_reserve_bytes", "sampled_driver_baseline_bytes",
                       "os_reserve_bytes", "estimated_mps_bytes",
                       "estimated_system_available_bytes")
    for expected_component, row in zip(STREAM_COMPONENTS, rows):
        if not isinstance(row, Mapping) or row.get("component") != expected_component:
            raise ValueError("stream estimate phases are missing, reordered, or unknown")
        values = {}
        for field in (*required_common, block_field):
            value = row.get(field)
            if type(value) is not int or value < 0:
                raise ValueError(f"stream phase {expected_component} has invalid {field}")
            values[field] = value
        activation = values["activation_reserve_bytes"]
        os_reserve = values["os_reserve_bytes"]
        raw_driver = values["sampled_driver_baseline_bytes"]
        if activation < MIN_ACTIVATION_RESERVE or os_reserve < MIN_OS_RESERVE:
            raise ValueError("stream estimate weakens the preserved activation or OS reserve")
        raw_mps = (values["resident_weight_bytes"]
                   + values["retained_prior_outputs_bytes"]
                   + values[block_field]
                   + values["source_target_transfer_overlap_bytes"]
                   + activation + raw_driver)
        if values["estimated_mps_bytes"] != raw_mps:
            raise ValueError(f"stream phase {expected_component} has contradictory MPS total")
        if values["estimated_system_available_bytes"] != raw_mps + os_reserve:
            raise ValueError(f"stream phase {expected_component} has contradictory system total")
        raw_mps_peaks.append(raw_mps)
        raw_system_peaks.append(raw_mps + os_reserve)
        raw_drivers.add(raw_driver)
        activations.add(activation)
        os_reserves.add(os_reserve)
        effective_driver = max(MIN_DRIVER_RESERVE, raw_driver)
        normalized_mps = raw_mps + (effective_driver - raw_driver)
        normalized.append({
            "component": expected_component,
            "resident_weight_bytes": values["resident_weight_bytes"],
            "retained_prior_outputs_bytes": values["retained_prior_outputs_bytes"],
            "block_weight_bytes": values[block_field],
            "source_target_transfer_overlap_bytes": values["source_target_transfer_overlap_bytes"],
            "activation_reserve_bytes": activation,
            "sampled_driver_baseline_bytes": effective_driver,
            "source_sampled_driver_baseline_bytes": raw_driver,
            "os_reserve_bytes": os_reserve,
            "estimated_mps_bytes": normalized_mps,
            "estimated_system_available_bytes": normalized_mps + os_reserve,
        })
    if len(raw_drivers) != 1 or len(activations) != 1 or len(os_reserves) != 1:
        raise ValueError("stream phases disagree on shared driver or reserve inputs")
    aggregate_fields = (("estimated_mps_required_bytes",
                         "estimated_system_available_required_bytes") if dual else
                        ("max_estimated_mps_bytes",
                         "max_estimated_system_available_bytes"))
    expected_aggregates = (max(raw_mps_peaks), max(raw_system_peaks))
    for field, expected in zip(aggregate_fields, expected_aggregates):
        value = stream_estimate.get(field)
        if type(value) is not int or value != expected:
            raise ValueError(f"stream estimate has contradictory aggregate {field}")
    normalized_mps = [row["estimated_mps_bytes"] for row in normalized]
    normalized_system = [row["estimated_system_available_bytes"] for row in normalized]
    return {
        "mode": "normalized_stream_estimate",
        "source_mode": mode,
        "source_schema": "dual_phases" if dual else "phase_estimates",
        "source_estimate_accepted": stream_estimate.get("accepted"),
        "source_aggregate_mps_bytes": max(raw_mps_peaks),
        "source_aggregate_system_available_bytes": max(raw_system_peaks),
        "phase_estimates": normalized,
        "max_estimated_mps_bytes": max(normalized_mps),
        "max_estimated_system_available_bytes": max(normalized_system),
        "driver_floor_applied": next(iter(raw_drivers)) < MIN_DRIVER_RESERVE,
        "topology": {"text_layers": 36 if dual else None,
                     "transformer_blocks": 34},
    }
