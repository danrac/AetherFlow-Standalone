"""Pure source tests for the private V7 image-runtime package candidate."""
from __future__ import annotations

import importlib.util
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BUILDER = ROOT / "tools" / "generation" / "build_image_runtime.py"

spec = importlib.util.spec_from_file_location("build_image_runtime", BUILDER)
assert spec and spec.loader
builder = importlib.util.module_from_spec(spec)
spec.loader.exec_module(builder)


def test_source_pin_map_covers_v7_generation_closure() -> None:
    required = {
        "diagnostic_stream_controller.py", "generation_dispatcher.py",
        "hdri_worker.py", "image_worker.py", "lazy_safetensors.py",
        "panorama.py", "staged_components.py", "staged_text_encoder.py",
        "staged_transformer_blocks.py", "staged_zimage.py",
        "transformer_block_cache.py", "verified_inventory.py",
        "worker.py", "zimage_guard.py",
    }
    assert set(builder.EXPECTED_NATIVE_SHA256) == required
    assert all(len(value) == 64 for value in builder.EXPECTED_NATIVE_SHA256.values())


def test_image_manifest_stays_unaccepted_and_hdri_rule_is_source_pinned(tmp_path: Path) -> None:
    dispatcher = tmp_path / "dispatcher"
    worker = tmp_path / "worker"
    panorama = tmp_path / "panorama"
    executable = tmp_path / "executable"
    for path in (dispatcher, worker, panorama, executable):
        path.write_bytes(b"candidate fixture")

    for platform in ("darwin", "linux"):
        manifest = builder.package_manifest(
            dispatcher, worker, panorama, executable,
            platform_name=platform, adapter_sources={"image_worker.py": "0" * 64},
        )
        assert manifest["operations"]["image_generate"]["accepted"] is False
        assert manifest["operations"]["image_generate"]["gpu_required"] is True
        assert manifest["operations"]["hdri_generate"]["accepted"] is False


def test_pin_validator_rejects_missing_or_modified_source(tmp_path: Path) -> None:
    first_name, first_digest = next(iter(builder.EXPECTED_NATIVE_SHA256.items()))
    path = tmp_path / first_name
    path.write_bytes(b"not the pinned V7 source")
    try:
        builder.validate_v7_source_closure(tmp_path)
    except ValueError as error:
        assert first_name in str(error)
    else:
        raise AssertionError("source pin validator accepted an incomplete closure")
