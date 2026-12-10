"""Fail-closed helpers for private text-stream/cache diagnostics.

These helpers do not enable product image-generation admission. They select a
preflight route, preserve a process's original allocator cap, and build a
runtime-only cache plan at the text-to-transformer boundary.
"""
from __future__ import annotations

from collections.abc import Mapping
import math

from transformer_block_cache import (completed_text_stage_tensor_count,
                                     normalize_stream_estimate,
                                     select_cache_prefix)

TEXT_MODES = ("auto", "resident", "streamed")


def _resident_fits(estimate: Mapping) -> bool:
    return (estimate.get("estimate_fits_current_configured_budget") is True
            and estimate.get("estimate_fits_mps_fraction") is True
            and estimate.get("estimate_fits_current_system_available") is True)


def _dual_fits(estimate: Mapping) -> bool:
    return (estimate.get("mode") == "streamed_text_and_transformer"
            and estimate.get("accepted") is True
            and estimate.get("estimate_fits_mps_fraction") is True
            and estimate.get("estimate_fits_current_system_available") is True)


def select_text_mode(requested: str, resident_estimate: Mapping,
                     dual_estimate: Mapping) -> dict:
    """Resolve a text route from reviewed estimates; explicit modes fail closed."""
    if requested not in TEXT_MODES:
        raise ValueError("text mode must be auto, resident, or streamed")
    resident = _resident_fits(resident_estimate)
    dual = _dual_fits(dual_estimate)
    if requested == "resident":
        selected = "resident" if resident else None
    elif requested == "streamed":
        selected = "streamed" if dual else None
    else:
        selected = "resident" if resident else ("streamed" if dual else None)
    if selected is None:
        raise MemoryError(f"requested diagnostic text mode {requested!r} does not fit preflight")
    raw = resident_estimate if selected == "resident" else dual_estimate
    return {
        "requested_mode": requested,
        "selected_mode": selected,
        "stream_text_encoder": selected == "streamed",
        "selected_estimate": normalize_stream_estimate(raw),
        "resident_estimate_fits": resident,
        "dual_estimate_fits": dual,
        "product_admission_enabled": False,
    }


def prepare_controller_plan(*, requested_mode: str, cache_prefix_ceiling: int,
                            preflight: Mapping, fresh_system: Mapping,
                            os_reserve_bytes: int, min_pressure_free_percent: int,
                            release_unused_mps_cache_after_text: bool = False,
                            max_mps_fraction: float = 0.95) -> dict:
    """Choose one reviewed preflight route and freeze a non-widening child plan."""
    if type(cache_prefix_ceiling) is not int or not 0 <= cache_prefix_ceiling <= 28:
        raise ValueError("diagnostic cache prefix ceiling must be an integer from 0 through 28")
    if type(release_unused_mps_cache_after_text) is not bool:
        raise ValueError("unused MPS allocator-cache release must be an exact boolean")
    if release_unused_mps_cache_after_text and cache_prefix_ceiling == 0:
        raise ValueError("allocator-cache release requires a nonzero diagnostic cache ceiling")
    if not isinstance(preflight, Mapping) or not isinstance(fresh_system, Mapping):
        raise ValueError("controller requires complete preflight and fresh system mappings")
    mps = preflight.get("mps")
    if not isinstance(mps, Mapping) or mps.get("built") is not True or mps.get("available") is not True:
        raise MemoryError("MPS is unavailable for the diagnostic worker")
    free_percent = fresh_system.get("memory_pressure_free_percent")
    if (type(min_pressure_free_percent) is not int or min_pressure_free_percent <= 0
            or type(free_percent) not in (int, float)
            or free_percent < min_pressure_free_percent):
        raise MemoryError("fresh system memory-pressure sample is missing or below the preserved limit")
    available = fresh_system.get("available_bytes")
    if type(available) is not int or available <= 0:
        raise MemoryError("fresh system-available sample is invalid")
    selected = select_text_mode(
        requested_mode,
        preflight.get("streamed_component_estimate_only", {}),
        preflight.get("streamed_text_and_transformer_estimate", {}),
    )
    normalized = selected["selected_estimate"]
    recommended = mps.get("recommended")
    cap = bounded_allocator_cap(
        recommended_mps_bytes=recommended, fresh_available_bytes=available,
        os_reserve_bytes=os_reserve_bytes, max_fraction=max_mps_fraction)
    required_mps = normalized["max_estimated_mps_bytes"]
    required_system = normalized["max_estimated_system_available_bytes"]
    if required_mps > cap["bytes"] or required_system > available:
        raise MemoryError("selected diagnostic text route does not fit the fresh hard cap and OS reserve")
    if selected["selected_mode"] == "streamed":
        runtime_text_projection = preflight["streamed_text_and_transformer_estimate"].get(
            "text_load_projection")
        if not isinstance(runtime_text_projection, Mapping):
            raise ValueError("dual-stream mode lacks its reviewed text transfer projection")
    else:
        runtime_text_projection = None
    return {
        "diagnostic_only": True,
        "product_admission_enabled": False,
        "requested_text_mode": requested_mode,
        "selected_text_mode": selected["selected_mode"],
        "stream_text_encoder": selected["stream_text_encoder"],
        "cache_prefix_ceiling": cache_prefix_ceiling,
        "release_unused_mps_cache_after_text": release_unused_mps_cache_after_text,
        "selected_raw_estimate": (preflight["streamed_text_and_transformer_estimate"]
            if selected["stream_text_encoder"] else preflight["streamed_component_estimate_only"]),
        "selected_normalized_estimate": normalized,
        "load_estimate": preflight["model_loading_estimate"],
        "text_projection": runtime_text_projection,
        "activation_reserve_bytes": preflight["estimated_activation_reserve_bytes"],
        "os_reserve_bytes": os_reserve_bytes,
        "recommended_mps_bytes": recommended,
        "prestart_mps_cap_bytes": cap["bytes"],
        "allocator_high_watermark_ratio": cap["ratio"],
        "prestart_cap_provenance": cap,
        "preflight_required_mps_bytes": required_mps,
        "preflight_required_system_bytes": required_system,
        "minimum_memory_pressure_free_percent": min_pressure_free_percent,
        "fresh_system_snapshot": dict(fresh_system),
        "ordinary_preflight_accepted": preflight.get("accepted"),
    }


def bounded_allocator_cap(*, recommended_mps_bytes: int, fresh_available_bytes: int,
                           os_reserve_bytes: int, max_fraction: float,
                           prestart_cap_bytes: int | None = None) -> dict:
    """Compute a fresh cap no larger than the cap fixed before worker startup."""
    if (type(recommended_mps_bytes) is not int or recommended_mps_bytes <= 0
            or type(fresh_available_bytes) is not int or fresh_available_bytes <= 0
            or type(os_reserve_bytes) is not int or os_reserve_bytes <= 0
            or type(max_fraction) not in (int, float)
            or not 0 < float(max_fraction) <= 0.95):
        raise ValueError("invalid allocator cap inputs")
    if prestart_cap_bytes is not None and (
            type(prestart_cap_bytes) is not int or prestart_cap_bytes <= 0):
        raise ValueError("pre-start allocator cap must be a positive integer")
    current_cap = min(int(recommended_mps_bytes * float(max_fraction)),
                      fresh_available_bytes - os_reserve_bytes)
    if current_cap <= 0:
        raise MemoryError("fresh available memory does not leave the preserved OS reserve")
    cap = min(current_cap, prestart_cap_bytes) if prestart_cap_bytes is not None else current_cap
    raw_ratio = cap / recommended_mps_bytes
    ratio = math.floor(raw_ratio * 1_000_000) / 1_000_000
    cap = min(cap, int(recommended_mps_bytes * ratio))
    if cap <= 0 or ratio <= 0:
        raise MemoryError("rounded allocator cap is below the usable MPS limit")
    return {
        "bytes": cap,
        "ratio": ratio,
        "prestart_cap_bytes": prestart_cap_bytes,
        "fresh_unclamped_cap_bytes": current_cap,
        "cap_was_clamped": prestart_cap_bytes is not None and cap < current_cap,
    }


def assert_module_all_meta(module, label: str = "inactive component") -> int:
    """Require all registered state to be on meta before changing stage plans."""
    bad = []
    count = 0
    for name, value in (list(module.named_parameters(remove_duplicate=False))
                        + list(module.named_buffers(remove_duplicate=False))):
        count += 1
        if getattr(value.device, "type", None) != "meta":
            bad.append((name, str(value.device)))
    if bad:
        raise RuntimeError(f"{label} is not fully evicted: {bad[:4]}")
    return count


def with_prompt_retained_bytes(normalized_estimate: Mapping,
                               actual_prompt_tensor_bytes: int) -> dict:
    """Conservatively retain the larger of shape estimate and actual prompt bytes."""
    if type(actual_prompt_tensor_bytes) is not int or actual_prompt_tensor_bytes < 0:
        raise ValueError("actual prompt tensor byte count is invalid")
    result = dict(normalized_estimate)
    rows = [dict(row) for row in normalized_estimate.get("phase_estimates", ())]
    if len(rows) != 3 or tuple(row.get("component") for row in rows) != (
            "text_encoder", "transformer", "vae"):
        raise ValueError("normalized stream estimate does not contain the ordered three-stage contract")
    row = rows[1]
    prior = max(row["retained_prior_outputs_bytes"], actual_prompt_tensor_bytes)
    row["retained_prior_outputs_bytes"] = prior
    row["estimated_mps_bytes"] = (
        row["resident_weight_bytes"] + prior + row["block_weight_bytes"]
        + row["source_target_transfer_overlap_bytes"] + row["activation_reserve_bytes"]
        + row["sampled_driver_baseline_bytes"])
    row["estimated_system_available_bytes"] = row["estimated_mps_bytes"] + row["os_reserve_bytes"]
    rows[1] = row
    result["phase_estimates"] = rows
    result["max_estimated_mps_bytes"] = max(r["estimated_mps_bytes"] for r in rows)
    result["max_estimated_system_available_bytes"] = max(
        r["estimated_system_available_bytes"] for r in rows)
    result["runtime_prompt_tensor_bytes"] = actual_prompt_tensor_bytes
    result["retained_prompt_bytes_for_plan"] = prior
    return result


def runtime_cache_plan(*, stages, text_module, text_estimate: Mapping,
                       actual_prompt_tensor_bytes: int, load_estimate: Mapping,
                       runtime_block_target_bytes: Mapping[str, int],
                       runtime_resident_target_bytes: int, rope_bytes: int,
                       recommended_mps_bytes: int, fresh_available_bytes: int,
                       activation_reserve_bytes: int, os_reserve_bytes: int,
                       driver_sample_bytes: int, prestart_mps_cap_bytes: int,
                       cache_prefix_ceiling: int, max_mps_fraction: float = 0.95) -> dict:
    """Build a fresh plan immediately before transformer load, after text eviction."""
    if type(cache_prefix_ceiling) is not int or not 0 <= cache_prefix_ceiling <= 28:
        raise ValueError("diagnostic cache prefix ceiling must be an integer from 0 through 28")
    if type(prestart_mps_cap_bytes) is not int or prestart_mps_cap_bytes <= 0:
        raise ValueError("a fixed pre-start MPS cap is required")
    meta_count = completed_text_stage_tensor_count(
        stages=stages, text_module=text_module,
        actual_prompt_tensor_bytes=actual_prompt_tensor_bytes)
    normalized = with_prompt_retained_bytes(
        normalize_stream_estimate(text_estimate), actual_prompt_tensor_bytes)
    plan = select_cache_prefix(
        stream_estimate=normalized, load_estimate=load_estimate,
        runtime_block_target_bytes=runtime_block_target_bytes,
        runtime_resident_target_bytes=runtime_resident_target_bytes,
        rope_bytes=rope_bytes, recommended_mps_bytes=recommended_mps_bytes,
        fresh_available_bytes=fresh_available_bytes,
        activation_reserve_bytes=activation_reserve_bytes,
        os_reserve_bytes=os_reserve_bytes, driver_sample_bytes=driver_sample_bytes,
        max_mps_fraction=max_mps_fraction, max_prefix=cache_prefix_ceiling,
        prestart_mps_cap_bytes=prestart_mps_cap_bytes,
        stages=stages, text_module=text_module,
        actual_prompt_tensor_bytes=actual_prompt_tensor_bytes,
    )
    plan["text_state_meta_tensor_count"] = meta_count
    plan["text_mode"] = text_estimate.get("source_mode")
    plan["runtime_prompt_tensor_bytes"] = actual_prompt_tensor_bytes
    plan["prestart_mps_cap_bytes"] = prestart_mps_cap_bytes
    plan["cache_prefix_ceiling"] = cache_prefix_ceiling
    return plan


def stream_runtime_cap(*, reported_cap_bytes: int, recommended_mps_bytes: int,
                       fresh_available_bytes: int, os_reserve_bytes: int,
                       max_fraction: float = 0.95) -> dict:
    """Clamp a child's fresh runtime cap to the parent-fixed process ceiling."""
    return bounded_allocator_cap(
        recommended_mps_bytes=recommended_mps_bytes,
        fresh_available_bytes=fresh_available_bytes,
        os_reserve_bytes=os_reserve_bytes,
        max_fraction=max_fraction,
        prestart_cap_bytes=reported_cap_bytes,
    )
