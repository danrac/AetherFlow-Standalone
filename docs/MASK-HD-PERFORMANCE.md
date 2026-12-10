# HD mask rendering follow-up

Local 1.02.33 development, 2026-12-05. This follows [Persistent masks and animation](MASK-ANIMATION.md). No version, dependency, release, or published binary changes are implied. The subsequent [mask reuse and viewer follow-up](MASK-REUSE-AND-VIEWER-PERFORMANCE.md) records newer local work; the hashes below remain evidence for this earlier build.

## Retained changes

- `src/gpu_mask_stack.rs`: omit rasterizing the layer-bounds clip only when finite axis-aligned bounds provably cover the entire output. Partial, rotated, sheared, and explicit outer-shape clips retain their prior raster path.
- `src/shaders/vector_row_events.wgsl`: rows with no local edge crossings reuse their constant winding/parity across the block. Rows containing edges retain the original event scan, including coincident edges whose signed deltas cancel. Shared barriers and coverage rounding remain intact.
- `src/shaders/vector_mask_box.wgsl`: horizontal feather filtering reuses a sliding integer window across four adjacent output bytes. Clipping, sample counts, integer rounding, and vertical filtering are preserved.
- `src/bin/studio_support/alpha.rs` and `src/bin/studio.rs`: selected mask outlines and canvas hit testing sample animated path geometry at the current time, matching the path editor handles. Static and scalar-only masks retain their base-shape fast path.

These changes do not remove synchronization, loosen transient-allocation accounting, reduce mask quality/resolution, or introduce CPU pixel processing. The prior wait-removal experiment remains reverted.

## Comparable native measurements

Apple M4, 32 GiB unified memory, macOS 26.5.2, Metal. Release build; one 1920×1080 mask with changing path, opacity, feather, and expansion. Each row is the mean of six distinct rational sample times after cold setup. Every result is completed and read back. Other test-app playback was paused. The native benchmark asserts that production rendering/readback did not enter instrumented CPU pixel paths.

| Snapshot | Dispatch mean | Completion/readback mean | Combined |
| --- | ---: | ---: | ---: |
| Before this follow-up | 268.46 ms | 11.29 ms | 279.75 ms |
| Proven full-domain bounds skip | 186.55 ms | 10.74 ms | 197.29 ms |
| Plus flat-row coverage | 151.36 ms | 10.63 ms | 161.99 ms |
| Plus horizontal feather reuse | 131.83 ms | 11.20 ms | 143.03 ms |

The final combined mean is about **48.9% lower** than the starting measurement. This is a bounded fresh-frame wall-time comparison, not measured artist playback FPS, a 4K benchmark, or proof of real-time uncached playback. At 24 fps the frame budget is 41.67 ms, so substantial fresh-frame work remains. Cached frames and cold shader/device setup must not be substituted for this comparison.

A separate GPU timestamp profile identifies horizontal/vertical box-filter passes at about 52.8 ms combined for the all-property variant, versus about 73.3 ms in the earlier profile. Prefix building remains about 9.05 ms and morphology about 13.38 ms in the final profile. Profiling changes timing overhead; the unprofiled six-frame table is the primary wall-time comparison.

## Validation and local review

`RUST_TEST_THREADS=2 python3 tools/validate.py` passed: **1,414 tests, zero failures, 507 ignored**, across 80 result groups, plus formatting, strict all-target Clippy, release build, render/refusal and repeatability checks. `python3 tools/validate_gpu.py` passed **164 correctness cases and 6,519 soak frames**, with zero device errors. Both gates recorded the same 1,237-file inventory, SHA-256 `a5283c2f984d29735d5ccd087bb4687644efb6742a5091ba8bb0da4106678fe9`. This final documentation-only results update follows that inventory; application sources remain identical to the staged receipt.

Focused Studio checks passed: 29 mask tests, including the current-time outline regression; its direct filter also passed individually. Six serial release `native_gpu_` integration cases passed for rational time, full-domain bounds/fallback, nested clocks, hidden matte sources, node contributions and motion blur. Nine serial native mask unit cases passed, covering exact-byte rolling blur at radii 1/2/31/1000, odd dimensions/page seams, clipping/rotation/shear, crop edges, cache invalidation, tile/ROI behavior, cancellation accounting and maximum controls. The new row-event TinySkia alpha oracle and two existing native vector cases also passed during this task; their logs retain the individual commands/snapshot scope. Two old instrumentation expectations were updated to count the deliberately removed bounds pass; their unchanged pixel oracles passed after the counter corrections.

The preflight on the previous Mask Animation binary completed native canvas path dragging/key creation, Timeline key retiming, save, and Undo/Redo. Saved project readback verified the exact rational key times and unchanged IDs. These checks are recorded separately from acceptance of the new binary.

## Scope and evidence

The fresh app is `out/local-test/AetherFlow Studio GPU Mask Hd Opt 20261205 Test.app`, with the unique marked profile `profile-gpu-mask-hd-opt-20261205`. Strict deep ad-hoc signature verification passed. It is open on the disposable live project, paused at frame 30. Frame sandbox helper verified; optional Roto/Camera helpers and caption installation payload are not included in this mask-specific build. Existing apps, user projects, and earlier receipts were preserved.

Production-source snapshot SHA-256: `9379faf5a8677fd1e24de67593fdf3020668124f30f8e615d785c8080e5ab6df`. Staged executable SHA-256: `68a161d70efff80a69a13ee01c08691b32a67ed40f3d44db30f9c244a456f71e`.

- Build manifest: `out/local-test/mask-hd-opt-20261205.json`.
- Immutable attached validation: `out/local-test/mask-hd-opt-validation-20261205.json`.
- Separate native acceptance: `out/local-test/mask-hd-opt-live-20261205.json`.
- Evidence and fixtures: `out/local-test/mask-hd-opt-review-20261205/`.
- Open `Launch HD Mask Review.command` in that directory for the clean example. `Launch HD Mask Live.command` opens the version containing the native edits. Neither creates a DMG or installs over the existing app.

On this exact binary, native checks passed for scrubbing, selection of the evaluated contour, dragging a canvas point to create a key at frame 25, dragging that key to frame 30 in the Timeline, and native save/readback. Undo restored key time 25/24 s; Redo restored 5/4 s. Whole-document readback proved those snapshots differed only in that key time; 24-coordinate path keys and mask IDs remained intact. Playback advanced within the 0–95 range with the 96-frame cache shown, and pause/scrub returned to frame 30. No Preview failed message appeared in sampled screenshots. This is a cached playback smoke check, not an FPS measurement or frame-by-frame flicker qualification.

Desktop control initially lost its continuation and later reported `noWindowsAvailable` while the app remained running. After verifying the saved project, only the owned test process was sampled and SIGTERM-restarted, then the native checks resumed successfully. The resulting expected unclean-shutdown alert came from that deliberate restart; no application crash was observed. The control service cleared the pre-restart temporary screenshots, so eight post-restart screenshots and the saved Retimed/Undo/Redo projects are preserved as durable evidence. The tool interaction record contains the earlier canvas observations.

Animated masks remain limited to 2D layers with fixed cubic topology for path keys. This task does not add 3D mask animation, Windows acceptance, or release/distribution acceptance. The 1 GiB transient reservation budget remains an admission estimate, not measured total device residency.
