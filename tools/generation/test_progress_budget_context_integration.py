from __future__ import annotations

import importlib
import importlib.util
import os
from pathlib import Path
import sys
import tempfile
from types import ModuleType
from unittest import mock


def _repo_root() -> Path:
    return next(parent for parent in Path(__file__).resolve().parents
                if (parent / "native/generation/staged_zimage.py").is_file())


REPO = _repo_root()
GENERATION_SOURCE = REPO / "native/generation"
sys.path.insert(0, str(GENERATION_SOURCE))

worker_path = Path(os.environ.get(
    "AETHERFLOW_TEST_IMAGE_WORKER_SOURCE",
    str(GENERATION_SOURCE / "image_worker.py"),
)).resolve()
spec = importlib.util.spec_from_file_location("candidate_image_worker_under_test", worker_path)
assert spec and spec.loader
WORKER = importlib.util.module_from_spec(spec)
spec.loader.exec_module(WORKER)


def _controller_plan() -> dict:
    # Minimal plan accepted by the real worker ABI validator. No model/runtime is loaded.
    return {
        "diagnostic_only": True,
        "product_admission_enabled": False,
        "stream_text_encoder": False,
        "cache_prefix_ceiling": 28,
        "release_unused_mps_cache_after_text": True,
        "prestart_mps_cap_bytes": 80,
        "activation_reserve_bytes": 4 * (1 << 30),
        "os_reserve_bytes": 3 * (1 << 30),
        "recommended_mps_bytes": 100,
        "minimum_memory_pressure_free_percent": 20,
        "selected_raw_estimate": {},
        "load_estimate": {},
        "allocator_high_watermark_ratio": 0.90,
    }


def _run_with_fake_stage(stage):
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        models = root / "models"
        models.mkdir()
        output = root / "output"
        fake_staged = ModuleType("staged_zimage")
        fake_staged.run_staged_image = stage
        plan = _controller_plan()
        with (mock.patch.dict(os.environ),
              mock.patch.dict(sys.modules, {"staged_zimage": fake_staged}),
              mock.patch.object(WORKER, "memory_preflight", return_value={"accepted": True}),
              mock.patch.object(WORKER, "system_snapshot", return_value={}),
              mock.patch.object(WORKER, "prepare_controller_plan", return_value=plan),
              mock.patch.object(WORKER, "mps_allocator_environment", return_value={}),
              mock.patch.object(WORKER, "_model_root", return_value=models),
              mock.patch.object(WORKER, "emit")):
            WORKER._cancelled.clear()
            try:
                WORKER.run(models, output, {
                    "version": 1, "kind": "image_generate",
                    "prompt": "private prompt sentinel", "seed": 17,
                    "width": 128, "height": 128,
                })
            finally:
                WORKER._cancelled.clear()
        assert not output.exists()


def test_public_run_error_reports_only_real_refusal_scalars() -> None:
    cache = importlib.import_module("transformer_block_cache")
    observed = {}

    def fake_stage(_model_root, _output_dir, _prompt, _seed, _width, _height, **options):
        # Use the production refusal constructor so the event schema is not invented.
        plan = cache._refused(
            "remaining vae phase exceeds the fresh cap",
            cap_bytes=101,
            required_bytes=202,
            failed_phase="vae",
            completed_stage="text_encoder",
            text_stage_meta_tensor_count=7,
        )
        event_sink = options["event_sink"]
        assert callable(event_sink)
        observed["sink"] = event_sink
        event_sink({
            "phase": "transformer_cache_runtime_plan",
            "plan": plan,
            "prompt": "must not escape",
            "path": "/private/model/path",
        })
        raise MemoryError("runtime transformer cache plan refused: "
                          + "; ".join(plan["refusals"]))

    try:
        _run_with_fake_stage(fake_stage)
    except MemoryError as error:
        message = str(error)
    else:
        raise AssertionError("worker.run did not propagate the cache refusal")

    assert message == (
        "runtime transformer cache plan refused: fresh phase exceeds the preserved cap "
        "(failed_phase=vae, completed_stage=text_encoder, cap_bytes=101, required_bytes=202)"
    )
    assert "private prompt sentinel" not in message
    assert "/private/model/path" not in message
    assert "text_stage_meta_tensor_count" not in message
    assert observed["sink"].refusal_context() == {
        "cap_bytes": 101,
        "required_bytes": 202,
        "failed_phase": "vae",
        "completed_stage": "text_encoder",
    }


def test_cancel_interrupted_error_is_not_rewritten() -> None:
    def fake_stage(_model_root, _output_dir, _prompt, _seed, _width, _height, **_options):
        raise InterruptedError("cancelled during transformer denoising")

    try:
        _run_with_fake_stage(fake_stage)
    except InterruptedError as error:
        assert str(error) == "cancelled during transformer denoising"
    else:
        raise AssertionError("worker.run did not propagate cancellation unchanged")
