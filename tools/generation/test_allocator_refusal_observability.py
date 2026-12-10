from __future__ import annotations

import importlib.util
import os
from pathlib import Path
import shutil
import sys
import tempfile
from types import ModuleType
from unittest import mock

REPO = next(parent for parent in Path(__file__).resolve().parents
            if (parent / "native/generation/staged_zimage.py").is_file())
GENERATION = REPO / "native/generation"
sys.path.insert(0, str(GENERATION))
WORKER_PATH = Path(os.environ.get(
    "AETHERFLOW_TEST_IMAGE_WORKER_SOURCE", str(GENERATION / "image_worker.py"))).resolve()
spec = importlib.util.spec_from_file_location("candidate_image_worker_v3", WORKER_PATH)
assert spec and spec.loader
WORKER = importlib.util.module_from_spec(spec)
spec.loader.exec_module(WORKER)


def _sample(phase: str) -> dict:
    return {
        "phase": phase,
        "mps_current_bytes": 101,
        "mps_driver_bytes": 202,
        "host_available_bytes": 303,
        "memory_pressure_free_percent": 45.5,
        "text_parameter_count": 7,
        "retained_prompt_tensor_shapes": [[1, 8, 8]],
        "prompt": "do not retain",
        "path": "/private/model/root",
    }


def _valid_plan() -> dict:
    from transformer_block_cache import _refused
    return _refused(
        "remaining vae phase exceeds the fresh cap",
        cap_bytes=1010, required_bytes=2020, failed_phase="vae",
        completed_stage="text_encoder", text_stage_meta_tensor_count=7,
    )


def _fake_worker_run(stage):
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        models = root / "models"
        models.mkdir()
        output = root / "output"
        fake_staged = ModuleType("staged_zimage")
        fake_staged.run_staged_image = stage
        controller_plan = {
            "diagnostic_only": True, "product_admission_enabled": False,
            "stream_text_encoder": False, "cache_prefix_ceiling": 28,
            "release_unused_mps_cache_after_text": True,
            "prestart_mps_cap_bytes": 80, "activation_reserve_bytes": 4 * (1 << 30),
            "os_reserve_bytes": 3 * (1 << 30), "recommended_mps_bytes": 100,
            "minimum_memory_pressure_free_percent": 20, "selected_raw_estimate": {},
            "load_estimate": {}, "allocator_high_watermark_ratio": 0.90,
        }
        with (mock.patch.dict(os.environ),
              mock.patch.dict(sys.modules, {"staged_zimage": fake_staged}),
              mock.patch.object(WORKER, "memory_preflight", return_value={"accepted": True}),
              mock.patch.object(WORKER, "system_snapshot", return_value={}),
              mock.patch.object(WORKER, "prepare_controller_plan", return_value=controller_plan),
              mock.patch.object(WORKER, "mps_allocator_environment", return_value={}),
              mock.patch.object(WORKER, "_model_root", return_value=models),
              mock.patch.object(WORKER, "emit")):
            WORKER._cancelled.clear()
            try:
                WORKER.run(models, output, {
                    "version": 1, "kind": "image_generate",
                    "prompt": "secret prompt", "seed": 17, "width": 128, "height": 128,
                })
            finally:
                WORKER._cancelled.clear()
        assert not output.exists(), "failed fake staged request left an output directory"


def test_allocator_samples_are_allowlisted_and_range_checked() -> None:
    phase = "unused_mps_allocator_cache_release_before"
    good = _sample(phase)
    safe = WORKER._safe_allocator_memory_sample(good, phase)
    assert safe == {
        "mps_current_bytes": 101, "mps_driver_bytes": 202,
        "host_available_bytes": 303, "memory_pressure_free_percent": 45.5,
    }
    assert "prompt" not in safe and "path" not in safe
    assert WORKER._safe_allocator_memory_sample(good, "unexpected_phase") is None

    invalid_samples = []
    for field in ("mps_current_bytes", "mps_driver_bytes", "host_available_bytes"):
        for value in (None, True, -1, 1 << 63, 1.5, "303"):
            invalid = dict(good, **{field: value})
            invalid_samples.append(invalid)
    for pressure in (True, "45", -0.1, 100.1, float("nan"), float("inf"), -float("inf"),
                     10 ** 400, -(10 ** 400)):
        invalid_samples.append(dict(good, memory_pressure_free_percent=pressure))
    invalid_samples.append({key: value for key, value in good.items()
                            if key != "host_available_bytes"})
    assert all(WORKER._safe_allocator_memory_sample(value, phase) is None
               for value in invalid_samples)
    unavailable = dict(good, memory_pressure_free_percent=None)
    assert WORKER._safe_allocator_memory_sample(unavailable, phase)[
        "memory_pressure_free_percent"] is None

    plan = _valid_plan()
    assert WORKER._safe_cache_refusal_context(plan) == {
        "cap_bytes": 1010, "required_bytes": 2020,
        "failed_phase": "vae", "completed_stage": "text_encoder",
    }
    for invalid in (
        dict(plan, cap_bytes=True), dict(plan, cap_bytes=0),
        dict(plan, cap_bytes=1 << 63), dict(plan, required_bytes=1.5),
        dict(plan, required_bytes=1 << 63), dict(plan, failed_phase="prompt"),
        dict(plan, completed_stage="prompt"),
    ):
        assert WORKER._safe_cache_refusal_context(invalid) is None


def test_memory_records_do_not_change_bounded_progress_messages() -> None:
    sink = WORKER._bounded_event_sink()
    with mock.patch.object(WORKER, "emit") as emit:
        sink(_sample("unused_mps_allocator_cache_release_before"))
        sink(_sample("unused_mps_allocator_cache_release_after"))
        sink({"phase": "transformer_cache_runtime_plan", "plan": _valid_plan()})
        for phase in ("metadata_snapshot_started", "pipeline_constructed",
                      "text_encoder_load_start", "text_encode_complete",
                      "transformer_load_start"):
            sink({"phase": phase})
        for step in range(1, 10):
            sink({"phase": "denoise_step", "step": step})
        for phase in ("transformer_inference_complete", "vae_load_start",
                      "vae_decode_pack_codec_complete", "image_saved"):
            sink({"phase": phase})
        messages = [call.kwargs["progress"] for call in emit.call_args_list]
    assert messages == [
        "Preparing GPU model", "Preparing GPU pipeline", "Loading text encoder on MPS",
        "Prompt encoded on MPS", "Loading transformer on MPS",
        *[f"Generating on MPS (step {step}/9)" for step in range(1, 10)],
        "Transformer inference complete", "Loading VAE on MPS",
        "Verifying generated image", "Verifying generated image",
    ]
    assert len(messages) == 18


def test_public_refusal_reports_only_valid_before_after_samples_and_cleans_output() -> None:
    observed = {}

    def fake_stage(_model_root, output_dir, _prompt, _seed, _width, _height, **options):
        output_dir.mkdir()
        try:
            sink = options["event_sink"]
            observed["sink"] = sink
            sink(_sample("unused_mps_allocator_cache_release_before"))
            sink(_sample("unused_mps_allocator_cache_release_after"))
            plan = _valid_plan()
            sink({
                "phase": "transformer_cache_runtime_plan", "plan": plan,
                "prompt": "secret field", "model_path": "/secret/path",
                "tensor": ["must", "not", "escape"],
            })
            raise MemoryError("runtime transformer cache plan refused: "
                              + "; ".join(plan["refusals"]))
        except BaseException:
            # Match staged_zimage's ownership cleanup on a failed run.
            shutil.rmtree(output_dir, ignore_errors=True)
            raise

    try:
        _fake_worker_run(fake_stage)
    except MemoryError as error:
        message = str(error)
    else:
        raise AssertionError("worker.run did not propagate the cache refusal")

    assert "cap_bytes=1010" in message and "required_bytes=2020" in message
    assert "failed_phase=vae" in message and "completed_stage=text_encoder" in message
    assert "unused_mps_cache_release_before[mps_current_bytes=101" in message
    assert "unused_mps_cache_release_after[mps_current_bytes=101" in message
    assert "memory_pressure_free_percent=45.500" in message
    assert "secret prompt" not in message and "secret field" not in message
    assert "/secret/path" not in message and "private/model/root" not in message
    assert "must not escape" not in message and "retained_prompt_tensor_shapes" not in message
    context = observed["sink"].refusal_context()
    assert context["allocator_cache_release"]["before"]["mps_driver_bytes"] == 202
    assert context["allocator_cache_release"]["after"]["host_available_bytes"] == 303


def test_malformed_or_incomplete_samples_are_omitted_without_changing_refusal() -> None:
    for field, value in (("mps_driver_bytes", float("nan")),
                         ("memory_pressure_free_percent", 10 ** 400)):
        malformed = _sample("unused_mps_allocator_cache_release_before")
        malformed[field] = value
        sink = WORKER._bounded_event_sink()
        sink(malformed)
        sink(_sample("unused_mps_allocator_cache_release_after"))
        sink({"phase": "transformer_cache_runtime_plan", "plan": _valid_plan()})
        context = sink.refusal_context()
        assert "allocator_cache_release" not in context
        message = WORKER._format_cache_refusal(context)
        assert message == (
            "runtime transformer cache plan refused: fresh phase exceeds the preserved cap "
            "(failed_phase=vae, completed_stage=text_encoder, cap_bytes=1010, required_bytes=2020)"
        )
        assert "unused_mps_cache_release" not in message

    incomplete = WORKER._bounded_event_sink()
    before = _sample("unused_mps_allocator_cache_release_before")
    del before["host_available_bytes"]
    incomplete(before)
    incomplete({"phase": "transformer_cache_runtime_plan", "plan": _valid_plan()})
    assert "allocator_cache_release" not in incomplete.refusal_context()


def test_cancellation_and_unrelated_error_text_are_not_rewritten() -> None:
    def interrupted(_model_root, _output_dir, _prompt, _seed, _width, _height, **_options):
        raise InterruptedError("cancelled during transformer denoising")

    try:
        _fake_worker_run(interrupted)
    except InterruptedError as error:
        assert str(error) == "cancelled during transformer denoising"
    else:
        raise AssertionError("worker.run swallowed cancellation")

    sink = WORKER._bounded_event_sink()
    sink({"phase": "transformer_cache_runtime_plan", "plan": _valid_plan()})
    assert "secret prompt" not in WORKER._format_cache_refusal(sink.refusal_context())
