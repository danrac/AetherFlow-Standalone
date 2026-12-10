from __future__ import annotations

import importlib.util
from pathlib import Path
from unittest import mock

CANDIDATE_ROOT = Path(__file__).resolve().parents[2]
CANDIDATE_SOURCE = CANDIDATE_ROOT / "native/generation"
REPO_ROOT = next(parent for parent in Path(__file__).resolve().parents
                 if (parent / "native/generation/staged_zimage.py").is_file())
PRODUCER_SOURCE = REPO_ROOT / "native/generation"
import sys
sys.path.insert(0, str(PRODUCER_SOURCE))
SPEC = importlib.util.spec_from_file_location(
    "candidate_image_worker", CANDIDATE_SOURCE / "image_worker.py")
WORKER = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(WORKER)


def test_progress_sink_maps_producer_events_and_caps_messages() -> None:
    staged = (PRODUCER_SOURCE / "staged_zimage.py").read_text(encoding="utf-8")
    for phase in ("text_encode_complete", "transformer_inference_complete",
                  "vae_decode_pack_codec_complete"):
        assert f'event("{phase}"' in staged
    assert 'event(f"{name}_load_start")' in staged
    assert 'event("denoise_step", step=index + 1' in staged

    sink = WORKER._bounded_event_sink()
    with mock.patch.object(WORKER, "emit") as emit:
        for phase in ("metadata_snapshot_started", "pipeline_constructed",
                      "text_encoder_load_start", "text_encode_complete",
                      "transformer_load_start"):
            sink({"phase": phase, "prompt": "must not escape"})
        sink({"phase": "denoise_step", "step": 1})
        sink({"phase": "denoise_step", "step": 1})  # duplicate ignored
        sink({"phase": "denoise_step", "step": True})  # bool is not an integer step
        sink({"phase": "denoise_step", "step": 3})  # out of order ignored
        for step in range(2, 10):
            sink({"phase": "denoise_step", "step": step, "latent_shape": [1, 16, 16, 16]})
        for phase in ("transformer_inference_complete", "vae_load_start",
                      "vae_decode_pack_codec_complete", "image_saved",
                      "image_saved"):
            sink({"phase": phase})
        messages = [call.kwargs["progress"] for call in emit.call_args_list]
    assert len(messages) == 18
    assert messages[0] == "Preparing GPU model"
    assert messages[5] == "Generating on MPS (step 1/9)"
    assert messages[-1] == "Verifying generated image"
    assert all("must not escape" not in message for message in messages)


def test_cache_refusal_context_contains_only_valid_bounded_scalars() -> None:
    record = {
        "phase": "transformer_cache_runtime_plan",
        "plan": {
            "cache_admissible": False, "diagnostic_only": True,
            "image_generation_admission_enabled": False, "cap_bytes": 123456,
            "required_bytes": 234567, "failed_phase": "vae",
            "completed_stage": "text_encoder", "refusals": ["private detail"],
            "prompt": "secret", "path": "/private/path",
        },
    }
    sink = WORKER._bounded_event_sink()
    sink(record)
    context = sink.refusal_context()
    assert context == {"cap_bytes": 123456, "required_bytes": 234567,
                       "failed_phase": "vae", "completed_stage": "text_encoder"}
    assert "private detail" not in WORKER._format_cache_refusal(context)
    assert "secret" not in WORKER._format_cache_refusal(context)
    assert "cap_bytes=123456" in WORKER._format_cache_refusal(context)
    assert "required_bytes=234567" in WORKER._format_cache_refusal(context)
    invalid = dict(record["plan"], cap_bytes=True)
    assert WORKER._safe_cache_refusal_context(invalid) is None
    invalid = dict(record["plan"], failed_phase="prompt")
    assert WORKER._safe_cache_refusal_context(invalid) is None
