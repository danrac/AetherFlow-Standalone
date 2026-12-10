#!/usr/bin/env python3
"""Run the curated native GPU migration test inventory.

This is separate from the historical `validate_gpu.py` AFS-002 examples. Each
gate is discovered before execution and must select at least one ignored native
test. The report records the exact filter, selected/executed counts, source
snapshot, host metadata, and per-gate logs.
"""

from __future__ import annotations

import argparse
import datetime as dt
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import signal
import shutil
import subprocess
import sys


ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "out" / "gpu-migration"
NATIVE_HELPER: dict[str, str] | None = None
EXCLUDED = {".git", ".tooling", "target", "out", "__pycache__"}

# Each filter is deliberately narrow and names one migration subsystem. The
# runner probes with --list, refuses empty selections, then executes exactly
# the discovered ignored/native tests for that subsystem.
GATES = [
    ("color-effects", "gpu_filter_oracles", ""),
    ("point-effects", "point_effects", "native_point_effects"),
    ("levels-hue-saturation", "levels_worker", "levels_and_hue_saturation_"),
    ("gradient", "gradient_controls", "gradient_controls_preserve_"),
    ("fill", "fill_effect", "fill_gpu_"),
    ("channel-mixer", "channel_mixer_effect", "channel_mixer_schema_"),
    ("sharpen", "sharpen_effect", "sharpen_"),
    ("gaussian-blur", "gaussian_blur_effect", "gaussian_blur_"),
    ("fast-box-blur", "fast_box_blur_effect", "fast_box_blur_"),
    ("fractal-noise", "fractal_noise_effect", "fractal_noise_"),
    ("turbulence-noise", "turbulence_noise_controls", "turbulence_controls_preserve_"),
    ("turbulence-transform", "turbulence_transform_controls", "turbulence_transform_preserves_"),
    ("voronoi", "voronoi_transform_controls", "voronoi_defaults_transform_"),
    ("editable-curves", "curves_editable", "editable_curves_gpu_"),
    ("glow", "glow_threshold_softness", "external_glow_softness_"),
    ("spatial-effect-render", "spatial_effect_render", ""),
    ("analysis", "lib", "gpu_analysis::tests::native_gpu_analysis_"),
    ("analysis-mask", "lib", "gpu_analysis::tests::native_gpu_prior_mask_"),
    ("roto-refinement", "lib", "gpu_roto_refine::tests::native_gpu_refinement_"),
    ("roto-matte", "lib", "gpu_roto_matte::tests::native_roto_"),
    ("tracking", "lib", "gpu_tracking::tests::native_gpu_point_tracking_"),
    ("source-media", "lib", "gpu_media::tests::native_"),
    # PDF GPU import tests live in flat_pdf_gpu_tests, not gpu_media::tests.
    # Keep them explicit so Quartz-backed import parity and its known red cases
    # cannot silently fall out of the curated inventory.
    ("pdf-production", "lib", "media::flat_pdf_gpu_tests::native_pdf_"),
    ("output-packing", "lib", "gpu_output::tests::native_gpu_output_"),
    ("histogram", "lib", "gpu_histogram::tests::native_gpu_histogram_"),
    ("environment", "lib", "gpu_environment::tests::native_gpu_environment_"),
    ("material-maps", "lib", "gpu_material_maps::tests::native_material_map_"),
    ("texture-maps", "lib", "gpu_texture_map::tests::resident_texture_maps_"),
    ("graph-ops", "lib", "gpu_graph_ops::tests::resident_composite_and_mattes_"),
    ("display", "lib", "gpu_display::tests::"),
    ("mask-stack", "lib", "gpu_mask_stack::tests::ordered_stack_"),
    ("mask-controls", "lib", "gpu_mask_stack::tests::maximum_mask_controls_"),
    ("mesh-textures", "lib", "gpu_mesh_textures::tests::native_gpu_mesh_texture_"),
    ("mesh-data-refusal", "lib", "gpu_mesh_textures::tests::native_gpu_rejects_nonfinite_"),
    ("particle-cdf", "lib", "gpu_particle_cdf::tests::native_cdf_"),
    ("particle-pixels", "lib", "gpu_particle_pixels::tests::native_"),
    ("svg", "lib", "gpu_svg::tests::outlined_svg_"),
    ("camera-scale-space", "lib", "gpu_sift::tests::native_gpu_vlfeat_scale_space_"),
    ("camera-localizer", "lib", "gpu_vl_sift::tests::native_vlfeat_localizer_"),
    ("camera-descriptor", "lib", "gpu_vl_sift_features::tests::native_vlfeat_orientation_"),
    ("camera-fast-exp", "lib", "gpu_vl_sift_features::tests::native_fast_exp_"),
    ("camera-pair64-division", "lib", "gpu_vl_sift_features::tests::native_pair64_"),
    ("camera-residual-division", "lib", "gpu_vl_sift_features::tests::native_vlfeat_residual_division_"),
    ("camera-cascade", "lib", "gpu_vl_sift_cascade::tests::native_gpu_cascade_"),
    ("camera-openmvg-interop", "lib", "camera_solve::gpu_bridge::tests::native_gpu_regions_"),
    ("vector-coverage", "gpu_vector_coverage", "gpu_vector_"),
    ("resident-raster-render", "gpu_raster_render", "gpu_"),
    ("resident-workflow", "workflows", "workflow_image_branch_"),
    ("resident-node-graph", "node_graph", ""),
    ("resident-scene", "gpu_scene_resident", ""),
    ("resident-scene-native", "lib", "scene3d::tests::native_"),
    # Render native gates live in several nested modules; this prefix covers
    # matte, layer-subset, and renderer native cases.
    ("resident-render-native", "lib", "render::"),
    ("resident-node-graph-scene-source", "lib", "node_graph::reduced_gpu_target_tests::native_scene_object_input_"),
    ("particle-precomp-bake", "lib", "particle_emitter::tests::native_precomp_bake_"),
    ("particle-raw-file", "lib", "particle_emitter::tests::native_raw_image_emitters_"),

    ("particle-appearance", "particle_appearance", "appearance_samples_match_"),
    ("production-export", "gpu_export_boundary", "production_sequence_export_"),
    ("studio-authored-text", "bin:aetherflow-studio", "authored_outlined_text_survives_"),
    # Cancellation propagation has ordinary unit tests rather than ignored
    # native tests; run these explicitly without --ignored.
    ("render-cancellation-inheritance", "lib", "inherits_cancellation", False),
    ("render-cancellation-parity", "lib", "render::cancellation_tests::cancelable_cpu_render_matches_uncancelled_pixels", False),
]


def source_inventory() -> dict[str, str]:
    files = {}
    # Prune generated trees before walking them. Filtering after rglob still
    # traverses target/out/.tooling and can dominate every per-gate inventory.
    paths = []
    for directory, dirnames, filenames in os.walk(ROOT, topdown=True, followlinks=False):
        current = Path(directory)
        dirnames[:] = sorted(
            name for name in dirnames
            if name not in EXCLUDED and not (current / name).is_symlink()
        )
        for name in sorted(filenames):
            path = current / name
            relative = path.relative_to(ROOT)
            if EXCLUDED.intersection(relative.parts) or not path.is_file():
                continue
            paths.append(path)
    for path in sorted(paths):
        try:
            files[str(path.relative_to(ROOT))] = hashlib.sha256(path.read_bytes()).hexdigest()
        except OSError:
            continue
    return files


def machine_metadata() -> dict[str, str | None]:
    metadata: dict[str, str | None] = {
        "system": platform.system(),
        "release": platform.release(),
        "machine": platform.machine(),
        "processor": platform.processor() or None,
        "gpu": None,
    }
    if platform.system() == "Darwin":
        for command in (["/usr/sbin/sysctl", "-n", "hw.model"],):
            try:
                result = subprocess.run(command, capture_output=True, text=True, timeout=5)
                if result.returncode == 0:
                    metadata["machine_model"] = result.stdout.strip()
            except (OSError, subprocess.TimeoutExpired):
                pass
        try:
            result = subprocess.run(
                ["/usr/sbin/system_profiler", "SPDisplaysDataType"],
                capture_output=True,
                text=True,
                timeout=15,
            )
            if result.returncode == 0:
                names = re.findall(r"Chipset Model:\s*(.+)", result.stdout)
                metadata["gpu"] = ", ".join(name.strip() for name in names) or None
        except (OSError, subprocess.TimeoutExpired):
            pass
    return metadata


class FatalValidationError(RuntimeError):
    """A run-wide integrity failure that must stop even in keep-going mode."""


class ProcessTimeout(RuntimeError):
    def __init__(self, argv: list[str], timeout_seconds: int, stdout: str, stderr: str):
        super().__init__(f"command timed out after {timeout_seconds}s: {argv!r}")
        self.stdout = stdout
        self.stderr = stderr


def as_text(value: str | bytes | None) -> str:
    if isinstance(value, bytes):
        return value.decode("utf-8", errors="replace")
    return value or ""


def run_process(argv: list[str], timeout_seconds: int = 3_600) -> subprocess.CompletedProcess[str]:
    """Run one bounded validation command and clean up its process group on timeout."""
    process = subprocess.Popen(
        argv,
        cwd=ROOT,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        start_new_session=(os.name != "nt"),
    )
    try:
        stdout, stderr = process.communicate(timeout=timeout_seconds)
    except subprocess.TimeoutExpired:
        if os.name == "nt":
            process.terminate()
        else:
            os.killpg(process.pid, signal.SIGTERM)
        try:
            stdout, stderr = process.communicate(timeout=5)
        except subprocess.TimeoutExpired as term_timeout:
            if os.name == "nt":
                process.kill()
            else:
                os.killpg(process.pid, signal.SIGKILL)
            try:
                stdout, stderr = process.communicate(timeout=5)
            except subprocess.TimeoutExpired as kill_timeout:
                # Preserve all output captured by Popen even if a detached child
                # unexpectedly keeps a pipe open after the process group is killed.
                stdout = as_text(kill_timeout.stdout or term_timeout.stdout)
                stderr = as_text(kill_timeout.stderr or term_timeout.stderr)
                process.kill()
                try:
                    process.wait(timeout=1)
                except subprocess.TimeoutExpired:
                    pass
        except KeyboardInterrupt:
            if os.name == "nt":
                process.kill()
            else:
                os.killpg(process.pid, signal.SIGKILL)
            try:
                process.communicate(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill()
            raise
        raise ProcessTimeout(argv, timeout_seconds, as_text(stdout), as_text(stderr))
    except KeyboardInterrupt:
        if os.name == "nt":
            process.kill()
        else:
            os.killpg(process.pid, signal.SIGKILL)
        try:
            process.communicate(timeout=5)
        except subprocess.TimeoutExpired:
            process.kill()
        raise
    return subprocess.CompletedProcess(argv, process.returncode, stdout, stderr)


def file_sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def build_native_helper() -> dict[str, str]:
    """Build one helper for this immutable source snapshot and compiler cache."""
    output_dir = OUT / "native-helper"
    module_cache = OUT / "swift-module-cache"
    output_dir.mkdir(parents=True, exist_ok=True)
    module_cache.mkdir(parents=True, exist_ok=True)
    helper = output_dir / "afs-movie"
    swiftc = Path("/usr/bin/swiftc")
    sources = [ROOT / "native/Movie.swift", ROOT / "native/VectorArtwork.swift"]
    argv = [str(swiftc), "-O", "-parse-as-library", "-target", "arm64-apple-macos13.0",
            "-module-cache-path", str(module_cache), *(str(path) for path in sources), "-o", str(helper)]
    result = run_process(argv)
    (OUT / "native-helper.stdout.log").write_text(result.stdout)
    (OUT / "native-helper.stderr.log").write_text(result.stderr)
    if result.returncode != 0 or not helper.is_file():
        raise RuntimeError(f"native helper build failed: exit={result.returncode}")
    return {
        "path": str(helper.resolve()),
        "sha256": file_sha256(helper),
        "argv": argv,
        "source_sha256": {str(path.relative_to(ROOT)): file_sha256(path) for path in sources},
        "module_cache": str(module_cache.resolve()),
        "stdout_sha256": hashlib.sha256(result.stdout.encode()).hexdigest(),
        "stderr_sha256": hashlib.sha256(result.stderr.encode()).hexdigest(),
    }


def test_binary_identity(
    target: str, cargo_output: str, manifest_path: Path | None = None
) -> dict[str, str] | None:
    """Identify the exact test executable emitted by this Cargo invocation.

    Never infer provenance from target-directory filenames or mtimes: Cargo can
    leave a newer executable for a different snapshot or profile beside the
    binary that actually ran.
    """
    manifest = (manifest_path or (ROOT / "Cargo.toml")).resolve()
    if target == "lib":
        expected_name = "aetherflow_headless"
        expected_kind = "lib"
    elif target.startswith("bin:"):
        expected_name = target.split(":", 1)[1]
        expected_kind = "bin"
    else:
        expected_name = target
        expected_kind = "test"

    matches: dict[Path, dict[str, str]] = {}
    for line in cargo_output.splitlines():
        try:
            event = json.loads(line)
        except json.JSONDecodeError:
            continue
        if event.get("reason") != "compiler-artifact":
            continue
        if Path(event.get("manifest_path", "")).resolve() != manifest:
            continue
        target_info = event.get("target", {})
        profile = event.get("profile", {})
        if target_info.get("name") != expected_name:
            continue
        if expected_kind not in target_info.get("kind", []) or not profile.get("test"):
            continue
        executable_value = event.get("executable")
        if not executable_value:
            continue
        executable = Path(executable_value).resolve()
        if not executable.is_file() or not os.access(executable, os.X_OK):
            continue
        matches[executable] = {
            "path": str(executable),
            "sha256": file_sha256(executable),
            "manifest_path": str(manifest),
            "target": expected_name,
            "profile_test": "true",
        }
    if len(matches) != 1:
        return None
    return next(iter(matches.values()))


def listed_test_names(output: str) -> list[str]:
    return [
        line.split(": test", 1)[0].strip()
        for line in output.splitlines()
        if line.strip().endswith(": test")
    ]


def run_gate(
    name: str,
    target: str,
    filter_text: str,
    report: dict,
    *,
    ignored_only: bool = True,
    release: bool = False,
) -> None:
    os.environ.setdefault("CARGO_HOME", str(ROOT / ".tooling" / "cargo"))
    os.environ.setdefault("RUSTUP_HOME", str(ROOT / ".tooling" / "rustup"))
    os.environ["CARGO_TARGET_DIR"] = str(ROOT / "target")
    os.environ.setdefault("CARGO_INCREMENTAL", "0")
    cargo = ROOT / ".tooling" / "rustup" / "toolchains" / "1.95.0-aarch64-apple-darwin" / "bin" / "cargo"
    base = [str(cargo), "test"]
    if release:
        base.append("--release")
    base.extend(["--offline", "--locked", "--message-format=json"])
    if target == "lib":
        base.append("--lib")
    elif target.startswith("bin:"):
        base.extend(["--bin", target.split(":", 1)[1]])
    else:
        base.extend(["--test", target])
    if filter_text:
        base.append(filter_text)
    test_args = ["--ignored"] if ignored_only else []
    list_argv = base + ["--", *test_args, "--list"]
    try:
        listing = run_process(list_argv)
    except ProcessTimeout as exc:
        OUT.mkdir(parents=True, exist_ok=True)
        (OUT / f"{name}.list.stdout.log").write_text(exc.stdout)
        (OUT / f"{name}.list.stderr.log").write_text(exc.stderr)
        raise
    OUT.mkdir(parents=True, exist_ok=True)
    (OUT / f"{name}.list.stdout.log").write_text(listing.stdout)
    (OUT / f"{name}.list.stderr.log").write_text(listing.stderr)
    listed_tests = listed_test_names(listing.stdout)
    ignored_tests: list[str] = []
    ignored_listing: subprocess.CompletedProcess[str] | None = None
    if not ignored_only:
        ignored_listing = run_process(base + ["--", "--ignored", "--list"])
        if ignored_listing.returncode != 0:
            raise RuntimeError(f"{name}: ignored-test discovery exited {ignored_listing.returncode}")
        ignored_tests = listed_test_names(ignored_listing.stdout)
    selected = [test for test in listed_tests if test not in set(ignored_tests)]
    gate = {
        "target": target,
        "filter": filter_text,
        "ignored_only": ignored_only,
        "discovery_argv": list_argv,
        "selected_count": len(selected),
        "selected_tests": selected,
        "listed_count_including_ignored": len(listed_tests),
        "excluded_ignored_tests": ignored_tests,
        "discovery_exit_code": listing.returncode,
        "discovery_stdout_sha256": hashlib.sha256(listing.stdout.encode()).hexdigest(),
        "discovery_stderr_sha256": hashlib.sha256(listing.stderr.encode()).hexdigest(),
    }
    report["gates"][name] = gate
    if listing.returncode != 0:
        raise RuntimeError(f"{name}: test discovery exited {listing.returncode}")
    if not selected:
        raise RuntimeError(f"{name}: filter selected zero tests")
    listing_binary = test_binary_identity(target, listing.stdout)
    if listing_binary is None:
        raise RuntimeError(f"{name}: Cargo listing did not emit one exact test artifact")

    started = dt.datetime.now(dt.timezone.utc).isoformat()
    execution_dir = OUT / "executables" / name
    execution_dir.mkdir(parents=True, exist_ok=True)
    copied_binary = execution_dir / "aetherflow_headless-test"
    copied_helper = execution_dir / "afs-movie"
    shutil.copy2(listing_binary["path"], copied_binary)
    helper_identity = NATIVE_HELPER
    if helper_identity is None:
        helper_identity = build_native_helper()
    shutil.copy2(helper_identity["path"], copied_helper)
    if file_sha256(copied_binary) != listing_binary["sha256"]:
        raise RuntimeError(f"{name}: copied test executable hash differs from Cargo artifact")
    if file_sha256(copied_helper) != helper_identity["sha256"]:
        raise RuntimeError(f"{name}: copied helper hash differs from verified helper")
    execution_argv = [str(copied_binary), *([filter_text] if filter_text else []),
                      *test_args, "--test-threads=1", "--show-output"]
    gate["execution_argv"] = execution_argv
    gate["execution_binary_path"] = str(copied_binary.resolve())
    gate["execution_binary_sha256"] = file_sha256(copied_binary)
    gate["native_helper"] = {
        "path": str(copied_helper.resolve()),
        "sha256": file_sha256(copied_helper),
        "source_sha256": helper_identity["source_sha256"],
    }
    previous_helper = os.environ.get("AFS_MOVIE_HELPER")
    os.environ["AFS_MOVIE_HELPER"] = str(copied_helper.resolve())
    try:
        executed = run_process(execution_argv)
    except ProcessTimeout as exc:
        (OUT / f"{name}.stdout.log").write_text(exc.stdout)
        (OUT / f"{name}.stderr.log").write_text(exc.stderr)
        gate.update(
            exit_code=None,
            timeout_error=str(exc),
            stdout_sha256=hashlib.sha256(exc.stdout.encode()).hexdigest(),
            stderr_sha256=hashlib.sha256(exc.stderr.encode()).hexdigest(),
        )
        raise
    finally:
        if previous_helper is None:
            os.environ.pop("AFS_MOVIE_HELPER", None)
        else:
            os.environ["AFS_MOVIE_HELPER"] = previous_helper
    (OUT / f"{name}.stdout.log").write_text(executed.stdout)
    (OUT / f"{name}.stderr.log").write_text(executed.stderr)
    summary = re.findall(
        r"(\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out",
        executed.stdout + "\n" + executed.stderr,
    )
    if len(summary) != 1:
        raise RuntimeError(f"{name}: could not parse one Cargo test summary")
    passed, failed, ignored, measured, filtered = map(int, summary[0])
    actually_executed = passed + failed
    completed_names = re.findall(
        r"^test (.+) \.\.\. (?:ok|FAILED)$", executed.stdout, re.MULTILINE
    )
    gate.update(
        started_utc=started,
        exit_code=executed.returncode,
        passed=passed,
        failed=failed,
        ignored=ignored,
        measured=measured,
        filtered_out=filtered,
        executed_count=actually_executed,
        completed_test_names=completed_names,
        binary_identity=listing_binary,
        stdout_sha256=hashlib.sha256(executed.stdout.encode()).hexdigest(),
        stderr_sha256=hashlib.sha256(executed.stderr.encode()).hexdigest(),
    )
    names_match = sorted(completed_names) == sorted(selected)
    if (
        executed.returncode != 0
        or failed
        or actually_executed != len(selected)
        or len(completed_names) != actually_executed
        or not names_match
    ):
        raise RuntimeError(
            f"{name}: expected {len(selected)} executions, observed {actually_executed}; "
            f"exit={executed.returncode}, failed={failed}, completed names match={names_match}"
        )


def configure_rust_toolchain_environment() -> None:
    toolchain_bin = ROOT / ".tooling" / "rustup" / "toolchains" / "1.95.0-aarch64-apple-darwin" / "bin"
    os.environ["CARGO_HOME"] = str(ROOT / ".tooling" / "cargo")
    os.environ["RUSTUP_HOME"] = str(ROOT / ".tooling" / "rustup")
    os.environ["CARGO_TARGET_DIR"] = str(ROOT / "target")
    os.environ["CARGO_INCREMENTAL"] = "0"
    os.environ["RUSTC"] = str(toolchain_bin / "rustc")
    os.environ["PATH"] = str(toolchain_bin) + os.pathsep + os.environ.get("PATH", "")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--release",
        action="store_true",
        help="compile selected native gates with Cargo's optimized release profile",
    )
    parser.add_argument(
        "--keep-going",
        action="store_true",
        help="continue to later gates after a gate failure; integrity/build failures still abort",
    )
    args = parser.parse_args(argv)
    configure_rust_toolchain_environment()
    os.chdir(ROOT)
    OUT.mkdir(parents=True, exist_ok=True)
    inventory = source_inventory()
    source_digest = hashlib.sha256(json.dumps(inventory, sort_keys=True).encode()).hexdigest()
    report = {
        "task": "GPU migration native acceptance",
        "status": "running",
        "keep_going": args.keep_going,
        "cargo_profile": "release" if args.release else "dev",
        "started_utc": dt.datetime.now(dt.timezone.utc).isoformat(),
        "host": machine_metadata(),
        "runner": "tools/validate_gpu_migration.py",
        "scope_note": (
            "Curated ignored native Rust migration tests only; this does not replace "
            "the historical tools/validate_gpu.py example suite or establish complete app-route coverage."
        ),
        "source_sha256": source_digest,
        "source_files": inventory,
        "gates": {},
    }
    error = None
    try:
        global NATIVE_HELPER
        NATIVE_HELPER = build_native_helper()
        report["native_helper"] = NATIVE_HELPER
        for gate_spec in GATES:
            name, target, filter_text = gate_spec[:3]
            ignored_only = gate_spec[3] if len(gate_spec) == 4 else True
            current = source_inventory()
            current_digest = hashlib.sha256(json.dumps(current, sort_keys=True).encode()).hexdigest()
            if current_digest != source_digest:
                raise FatalValidationError(
                    f"source tree changed before {name}; refusing a mixed-snapshot run"
                )
            try:
                run_gate(
                    name, target, filter_text, report,
                    ignored_only=ignored_only, release=args.release,
                )
                if report["gates"][name].get("binary_identity") is None:
                    raise RuntimeError(f"{name}: could not identify the Cargo test executable")
                report["gates"][name]["status"] = "pass"
            except Exception as gate_exc:
                gate = report["gates"].setdefault(name, {
                    "target": target,
                    "filter": filter_text,
                    "ignored_only": ignored_only,
                })
                gate.update(status="fail", error=str(gate_exc))
                # Integrity drift is run-wide: never run another test against a
                # source tree different from the manifest captured at startup.
                after_gate = source_inventory()
                after_digest = hashlib.sha256(
                    json.dumps(after_gate, sort_keys=True).encode()
                ).hexdigest()
                if after_digest != source_digest:
                    raise FatalValidationError(
                        f"source tree changed during {name}; refusing further gates"
                    ) from gate_exc
                if not args.keep_going:
                    raise
            else:
                after_gate = source_inventory()
                after_digest = hashlib.sha256(
                    json.dumps(after_gate, sort_keys=True).encode()
                ).hexdigest()
                if after_digest != source_digest:
                    raise FatalValidationError(
                        f"source tree changed during {name}; refusing further gates"
                    )
        failed = [
            name for name, gate in report["gates"].items()
            if gate.get("status") != "pass"
        ]
        report["failed_gates"] = failed
        report["status"] = "fail" if failed else "pass"
        if failed:
            error = f"gate failures: {', '.join(failed)}"
            report["error"] = error
    except Exception as exc:  # preserve exact per-gate evidence on failure
        error = str(exc)
        report.update(status="fail", error=error)
    finally:
        end_inventory = source_inventory()
        report["finished_source_sha256"] = hashlib.sha256(
            json.dumps(end_inventory, sort_keys=True).encode()
        ).hexdigest()
        if report["finished_source_sha256"] != source_digest:
            report["status"] = "fail"
            report["error"] = report.get("error") or "source tree changed during validation"
            error = report["error"]
        report["evidence_sha256"] = {
            str(path.relative_to(OUT)): file_sha256(path)
            for path in sorted(OUT.rglob("*"))
            if path.is_file() and path.name != "migration-validation-report.json"
        }
        report["finished_utc"] = dt.datetime.now(dt.timezone.utc).isoformat()
        (OUT / "migration-validation-report.json").write_text(
            json.dumps(report, indent=2) + "\n"
        )
    print(json.dumps({"status": report["status"], "error": error}, indent=2))
    return 0 if report["status"] == "pass" else 1


if __name__ == "__main__":
    raise SystemExit(main())
