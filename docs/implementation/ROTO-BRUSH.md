# Roto Brush implementation checklist

Standalone checkout verified; read root AGENTS, README, CONTRACT, docs/ARCHITECTURE. Baseline 0.30 has 216 standard tests, five native tests and Metal validation; see out/prototype/*-0300.log. Existing user work remains uncommitted. No CEP changes.

Integration map:
- src/document.rs / session.rs / editor.rs: feature-gated namespaced document data, immutable snapshots, Replace commands with grouped undo.
- src/media.rs and native/Movie.swift: oriented decoded source RGB, rational requested time and actual PTS; square-pixel analysis only initially. Imported/project-owned file assets use ordinary asset paths.
- src/bin/studio_support/tracking_ui.rs and chroma_ui.rs: source viewer navigation, revision-tagged worker handoff, independent overlays and inspector controls.
- src/render.rs / effects.rs: premultiplied linear-light rendering, source raster before geometry/effects; matte must attach before source transformations. GPU fallback gates in gpu.rs.
- src/export.rs / storage.rs / workspace.rs: snapshot export/preflight, relative file resolution, collection of project assets. Frozen matte assets must join these paths.
- src/chroma.rs: reusable finishing semantics; segmentation and image-conditioned refinement remain separate.
- tools/package_alpha.py: app plus native helpers/notices. No existing model runtime; use a pinned isolated Python backend, package as a private child worker, no network server or project scripts.

Execution:
- [x] SAM 2.1 tiny/small comparison; selected small exact source/weights/license audit; real MPS+CPU-fallback and CPU inference. Runtime redistribution caveat in native/roto/RUNTIME.md.
- [x] Native brush view, persistent strokes and prompt conversion; one-frame layer result.
- [x] Bounded temporal spans, correction invalidation, cancellable/stale-safe jobs.
- [x] Classical image-conditioned trimap refinement and explicit unknown-region strokes.
- [x] Frozen segmentation/base alpha assets, hashes, preflight, save/collect/reopen and deterministic render.
- [x] Real fixtures, quality/performance, bundled runtime/offline model import, UI and packaging validation. See docs/ROTO-VALIDATION.md for measured failures and NOT RUN gates.

Do not mark segmentation logits as alpha, claim detailed hair recovery, or claim Windows/CUDA validation without measurements. Start with a single small verified model and bounded spans; all authored prompts replay on reconstructed predictor state after corrections.
