# Point tracking and Chroma Key implementation checklist

Verified checkout: `afs-001-headless`, standalone Rust/egui application. Existing working changes retained. No CEP edits, dependency upgrades, commits or publication.

## Integration map
- `src/document.rs`, `src/session.rs`, `src/editor.rs`: validated document, rational Time, stable layer/source IDs, atomic ReplaceDocument commands and undo.
- `src/media.rs`, `native/Movie.swift`: bounded decoded rasters, orientation-aware AVFoundation video decoding. Prerequisite: expose actual decoded PTS, requested time, analysis dimensions and source fingerprint.
- `src/evaluate.rs`, `src/parenting.rs`: layer timing (source = composition - start), local/world matrices and parent correction. Reverse/rate/remapping and non-square pixel metadata are absent: reject rather than guess.
- `src/bin/studio_support/alpha.rs`, `workspace.rs`, `docking.rs`, `menus.rs`: viewers, pointer transforms, panels, effect controls and native menus.
- `src/effects.rs`, `src/render.rs`, `src/gpu.rs`: ordered effects, premultiplied linear-sRGB f32 image contract; existing wgpu 30.0.1 Metal/DX12. Current file-media compositing is CPU; GPU image processing needs a coherent integration. Effect parameter animation is absent and needs a small shared extension.
- `src/bin/studio.rs`, `detail_preview.rs`: immutable session/revision-tagged background results, bounded queues, cancellation, stale rejection patterns.
- `src/export.rs`, `src/movie.rs`, `tests/`, `tools/validate.py`, `tools/validate_gpu.py`, `tools/package_alpha.py`: exports, synthetic validation, real Metal evidence, packaging.

## Sequence
- [x] Inspect integration points and existing policy; start baseline validation.
- [x] Typed versioned tracking data, source-frame identity, coordinate/time contract and synthetic engine tests.
- [x] One-point UI analysis/correction/bake with immutable jobs and target pose preservation.
- [x] Two-point similarity, protected anchors, invalid gaps, persistence and job regressions.
- [x] Animated native keyer, input sampling, diagnostic viewer, CPU reference and GPU integration.
- [x] Edge refinement/despill, alpha/color tests, benchmarks, examples, packaging and artist handoff.

Baseline algorithm decision: native Rust normalized mean-subtracted patch correlation, bounded search with subpixel refinement. No OpenCV dependency or copied implementation. The OpenCV 4.13 template-matching reference was checked for the normalized-correlation baseline; it is not the app's runtime. Existing wgpu 30.0.1 and its local API/shader conventions remain authoritative. Adobe references inform feature/search/attachment separation and artist matte-inspection workflow.

Coordinate contract: oriented source pixel-edge coordinates, origin top left, x right/y down; pixel centers at half coordinates. Store full source coordinates; decoded analysis proxy scales independently by actual raster width/height. Current assets have square-pixel dimensions and no pixel-aspect declaration. Support square-pixel footage only until metadata is available. Analysis uses decoded sRGB luminance, before layer transforms/effects. Source time uses exact rational subtraction; actual AVFoundation PTS is persisted separately from requested composition time. Current app supports offsets/trims only, not rate changes, reverse or time remapping.

Implementation and final contract: [artist/technical guide](../TRACKING-KEYER.md). Actual validation and exclusions are recorded in [validation report](../TRACKING-KEYER-VALIDATION.md). The initial inspection above describes the prerequisites before edits; AVFoundation now returns pixel-aspect metadata and rejects non-square pixels.
