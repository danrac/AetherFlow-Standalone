# AetherFlow 0.31 — original Roto Brush handoff

For the current 0.32 layer-effect / Item Viewer workflow, see [release notes](releases/v0.32.0.md) and [artist guide](ROTO-BRUSH.md). This document retains the original 0.31 implementation evidence.

The standalone application now has a real offline single-subject Roto Brush workflow. Window → Roto Brush opens the dockable source panel. Select a footage layer, Add to selected layer, paint foreground/background, propagate a bounded span, refine Unknown/known regions, inspect alpha, then Freeze. Saved frozen mattes drive the ordinary viewer/export pipeline without inference.

## Deliverables

- `out/prototype/AetherFlow Alpha 0.31.0.app`: Apple Silicon local alpha with bundled SAM 2.1 small and private runtime. Open the app, then its `Contents/Resources/Examples/Roto Brush/Roto Brush.aetherflow` demo. The package includes artist instructions and provenance.
- Parent directory `AetherFlow-Alpha-0.31.0-mac-arm64.zip`: relocatable app archive.
- Parent directory `afs-0310-alpha-source-and-evidence.zip`: integrated source, fixtures/generator, tests, documentation and selected evidence. Large transient rasters and developer environments are excluded.
- `docs/ROTO-BRUSH.md`: artist guide; `native/roto/RUNTIME.md`: coordinates/time, model, refinement, offline installation, platform/dependency notes; `docs/ROTO-VALIDATION.md`: exact tests and measured limits; `out/prototype/manifest.json`: source/executable/evidence hashes.

## Changed integration areas

`src/roto.rs` owns versioned authored strokes/settings, source/time/backend identity, durable segmentation and linear 16-bit alpha assets, finishing, Freeze and strict export validation. `src/roto_runtime.rs` owns immutable jobs, cancellation, bounded worker communication, verified model import and stale-result rejection. `native/roto/worker.py` runs actual video segmentation and image-conditioned closed-form alpha refinement. `src/bin/studio_support/roto_ui.rs` integrates native brush gestures, overlays, inspection and undoable edits into existing docking/focus. Document, renderer, export, storage and cache hooks preserve saved results through ordinary application operations.

The native UI check caught a fast-drag issue: batched input could keep only an endpoint. Ordered input capture now preserves the path and groups it as one undo. Both an egui regression and a native saved-project inspection verify this. Replacing source bindings or timing rejects incompatible mattes; retained orphan subjects reserve their layer IDs to prevent accidental reassociation.

## Validation

- `python3 tools/validate.py`: PASS, 223 tests, format, Clippy warnings denied, release builds and bridge checks.
- `python3 tools/validate_gpu.py`: PASS, 163 existing Metal cases and benchmark/soak. Roto finishing is CPU; these are not GPU-Roto claims.
- `sh tools/cargo.sh test --offline --locked --test roto`: PASS, five contract tests.
- `sh tools/cargo.sh test --offline --locked --bin aetherflow-studio roto_ui::tests`: PASS, two gesture/job/focus tests.
- `AETHERFLOW_ROTO_DEVELOPMENT_ROOT="$PWD" sh tools/cargo.sh test --offline --locked --test roto_native natural_subject -- --ignored --nocapture`: PASS with real packaged inference, final 47.51 s. Correction, propagation, refinement, Freeze, undo, purge, reopen, collect/move and out-of-order render.
- Offline-import corruption protection, extracted-runtime clean-environment inference, 48-frame memory/cancellation, and model-free frozen export: PASS; exact commands/results in validation notes.
- Native app exercise: source/alpha/composite, correction inference, eight-frame propagation, Freeze, save/reopen and full drag path PASS. `out/prototype/ui-0310.json` records executable identity and saved source-coordinate stroke vertices.

Apple M4: a three-frame 1080p MOV analysis measured 2.699 s worker time plus 0.831 s decode/preparation; warm 4K PNG input measured 2.102 s worker time. Both use 1024 model input and 512×288 refinement, not native 4K alpha. A 48-frame run measured 45.259 s, peak worker RSS 1.893 GB and Stop response 0.545 s. Favorable analytic soft-edge alpha MAE was 1.17e-6; a poorly constrained constant-transparency fixture failed at about 0.60 MAE. No real-footage ground-truth hair metric is claimed.

## Remaining limits

This is a bounded local alpha: 48-frame analysis spans, 96 stored frames per subject, 512-pixel maximum refinement dimension, square-pixel 2D source analysis, 512 MiB source fingerprint limit, and CPU matte finishing/render fallback. MPS uses explicitly labeled CPU fallback for unsupported operators. Matte subframes/motion blur are rejected. Windows/RTX, production-resolution hair/fur, long occlusion/crossing subjects, and captured ground-truth transparency tests are NOT RUN. The hard-transparency fixture remains a known quality failure.

The bundle is ad-hoc signed and locally verified, not notarized or published. Exact corresponding-source/relink materials for bundled LGPL native wheel libraries still need a public-distribution audit; notices and current dependency provenance are included. No release, push or unrelated repository change was made.
