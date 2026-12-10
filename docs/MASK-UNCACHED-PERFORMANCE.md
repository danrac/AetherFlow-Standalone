# Uncached mask performance

Local 1.02.33 development work, 2026-12-06–07. This continues [mask reuse and viewer performance](MASK-REUSE-AND-VIEWER-PERFORMANCE.md). It is unpublished source work; the version, dependencies, released binaries and installer have not changed.

## Target and scope

The target is a freshly evaluated animated mask within the 41.67 ms frame budget for 24 fps at HD and 4K. Cached playback, GPU dispatch time, completed resident rendering and completed rendering including readback are separate measurements. A passing renderer benchmark does not establish smooth native-window playback.

The existing filtered-mask cache helps opacity-only animation. Geometry, feather and expansion changes invalidate that coverage and are the focus here. No CPU pixel fallback, lower precision, lower supersampling quality or raised GPU memory cap is introduced.

## Retained local implementation

- The mask raster writes packed u8 coverage directly, removing the high-resolution RGBA32F temporary texture and separate packing pass. The generic color raster remains separate. A 1x1 dummy output and four-byte sink are reserved explicitly; production source textures are not aliased as writable outputs.
- A packed-only raster entry point skips large workgroup event-array initialization when a block has no local edges. Shared state is initialized explicitly; any local event, including coincident opposite edges, selects the full winding path. The generic pipeline retains its default initialization.
- Small-radius box blur uses exact clipped windows and the existing rounded u8 result after each pass. Vertical radii through 16 use the direct route. Horizontal radii through 4 use it at all supported sizes; radii through 12 also use it for packed extents at most 2,073,600 pixels. Larger requests retain the prefix route.
- Conservative nonzero-coverage bounds restrict filter output dispatches when the aligned region is at most 75% of the full domain. Morphology and each blur pass expand support as needed. Empty support remains empty; unknown or inverted coverage uses the full domain. Destination pages remain full-sized and are explicitly cleared before cropped writes. Prefix construction remains full-domain. These bounds are disposable rendering metadata, not project serialization.
- Prefix page construction and scans share one command encoder/submission. Per-page passes, cancellation, resource lifetimes, rounded u8 math and the final completion wait are preserved. The measured partial-workflow differences versus region filtering alone were mixed; this is not a universal speedup claim.
- Optional local playback traces distinguish GUI-selected frame transitions from UI observations and expected 24 fps slots. Enable with an absolute `AFS_PLAYBACK_TRACE_DIR` at launch. They record route, target, quality, cache state, frame selections and errors, with bounded samples and a best-effort asynchronous JSON writer. No network reporting occurs. The disabled path avoids constructing a trace specification every update. These measurements are not physical display scanout measurements.

Relevant code: `src/gpu_vector_rows.rs`, `src/shaders/vector_row_events.wgsl`, `src/gpu_mask_pages.rs`, `src/gpu_mask_box_direct.rs`, `src/gpu_mask_stack.rs`, the `vector_mask_box`, `vector_mask_box_direct` and `vector_mask_morph` shaders, plus `src/bin/studio_support/playback_metrics.rs` and its Timeline/Node hooks.

## Renderer benchmarks (2026-12-06)

Apple M4, 32 GiB unified memory, Metal, optimized release binaries with pinned offline dependencies. The current task baseline production-source digest is `54162933f68dec05fd2b7b3e8344e8b28118af2df9f9d86bfbbfef1e97d3a43b`.

The raw mask benchmark changes geometry and filter inputs over six frames, with a mask covering approximately 97% of the canvas and no effects. The workflow matrix uses a smaller approximately 24%-area mask plus native Directional Blur and Drop Shadow, through both Timeline and Composition Input render routes. They measure different workloads. HD output is 1920x1080; 4K output is 3840x2160, with the existing four-times mask coverage dimensions. Earlier threshold microbenchmarks using a 480x270 frame are not HD-output measurements.

Before region filtering, the quiet raw-mask candidate averaged:

| Output | Dispatch call | Additional completion wait | Readback | Completed, including readback |
| --- | ---: | ---: | ---: | ---: |
| HD | 56.34 ms | 4.42 ms | 6.94 ms | 67.71 ms |
| 4K | 214.84 ms | 20.01 ms | 30.08 ms | 264.93 ms |

The dispatch call includes internal synchronizations; it is not a pure GPU timestamp. Measured peak transient reservations were approximately 283.7 MB HD and 603.6 MB 4K, below the existing 1 GiB cap. All seven mask lookups missed, and CPU pixel-operation counters remained zero. This candidate does not meet 24 fps on fresh frames.

Earlier measurements were taken with several owned test apps still rendering and are preserved separately. They are not strict quiet-load comparisons. The original baseline HD six-frame mean was 117.59 ms; later candidate values must retain their workload and load qualifications rather than imply an exact matched speedup from that number.

The quiet pre-region workflow matrix measured Timeline cold completed frames 0/12/24 at 83.91/115.92/89.06 ms for HD Full; 45.37/67.01/87.72 ms for 4K Half; and 180.37/253.82/332.30 ms for 4K Full. The Node route was also exercised by that matrix. The matched post-region matrix passed: HD Full Timeline frames 0/12/24 completed in 41.39/62.61/63.78 ms; 4K Half in 28.10/41.11/49.19 ms; 4K Full in 105.75/142.35/164.10 ms. Composition Input 4K Full improved from 183.61/255.27/336.53 to 109.78/148.43/169.64 ms. These include readback. The 4K Full midpoint fell about 44%, and the end-key case about 51%, but fresh Full frames remain above 41.67 ms.

The post-region raw near-full-canvas case averaged 61.72 ms HD and 230.13 ms 4K, including readback (dispatch 49.73/182.05 ms). It retains the full-domain dispatch route because the mask covers approximately 97% of the canvas; these numbers describe the overall candidate and must not be attributed to cropped output work. Later batching results, if retained, have separate evidence.

## Validation and native acceptance

Pre-region focused checks passed the packed TinySkia parity/source-integrity test, generic/packed raster edge cases, direct blur independent CPU byte oracle, routing boundaries and seven playback-metric tests. Source-integrity checks verify that rasterization leaves the source image unchanged. The raster oracle includes curves, rotation, holes, coincident edges, fill rules and page/tile tails.

Region-filtering tests compare cropped and full dispatch with independent CPU u8 morphology and clipped, rounded box-filter references. They cover three horizontal/vertical rounds through production direct routing, an explicit prefix fallback, page seams, partial tails, canvas corners, empty/unknown/full/inverted support, maximum production blur radius 1000, maximum morphology offset 2000 and cancellation. Initial native validation caught a 32/48-byte binding-size mismatch; the failed log is retained and the corrected two-test native ROI suite passed, including direct/prefix routes and the maximum-radius cases. Final retained regressions and performance checks remain separate.

A broad earlier native test filter selected unrelated tests concurrently. A shared-budget q53 test failed under contention and passed when isolated. A UHD Turbulence test failed in its CPU-reference preparation before GPU/mask execution; it is separate from mask acceptance and is not a GPU pass. These outcomes are retained in the evidence, not counted as successful mask checks.

The retained region-filtering and prefix-batching revision passed `RUST_TEST_THREADS=2 python3 tools/validate.py`: formatting, strict Clippy, 1,433 tests passed, zero failed, 527 ignored across 81 groups, release build, reference render, refusal and repeatability. `python3 tools/validate_gpu.py` passed 164 Metal correctness cases and 6,482 soak frames over 60.005 seconds, with zero device errors. Both reports use the same 1,245-file inventory SHA-256 `1a80eca32cb703bbd638261366004264179bd4c1264ea6725769be2bdfc050b4`. The code-tree digest is `4ac1d36a03ca602bf27ded067c6853b1d5528123cf169ef8f6743f5ad1d473c7`. These are December 6 automated results, not a rerun or proof of native playback on December 7. Only documentation/evidence changed during the live acceptance task.

The final raw near-full-canvas means, including completion and readback, are **61.99 ms HD and 222.46 ms 4K**. The smaller-mask workflow with Directional Blur and Drop Shadow completed Timeline frames 0/12/24 in **43.25/60.70/56.92 ms HD Full**, **28.57/40.24/48.37 ms 4K Half**, and **110.32/149.07/167.67 ms 4K Full**. Composition Input 4K Full completed in **113.08/150.99/173.38 ms**. These final prefix-batching numbers remain above the 41.67 ms budget on the heavy Full-resolution cases and must not be substituted for native-window FPS.

## Local candidate and review fixtures

A preserved pre-region candidate is `out/local-test/AetherFlow Studio GPU Mask Uncached Candidate 20261206 Test.app`, with source digest `343479bf4fce4158bd4a90ec00441ae8012095ad1ec06f9bc975582799af2a7d` and signed executable digest `cd64e7f1c14c92b3bb013d7eff797e047d396113de86d5bec316fa66f8bfda2a`. Its receipt explicitly records focused-only validation. It is not the final region-filtering build.

Synthetic rectangular and curved HD/4K projects under `out/review/mask-uncached-20261206` animate all 36 frames at 24 fps, with final geometry/opacity/feather/expansion keys at frame 35. Review copies and launchers are in the candidate review directory; inspect each serialized effect stack rather than inferring a mask-only workload from a filename. The original fixture held its final 12 frames; the new continuous version prevents that hold from masking fresh-frame cost. No production assets are modified.

Desktop inspection timed out on December 6; that historical failure remains in the earlier receipts. All five previously suspended owned test-app processes were subsequently verified exited. External profile startup also waited for removable-volume permission; the December 7 checks used an internal, isolated profile and the same signed executable. No OS security, sleep or lock preferences were changed. The earlier inspection failures are superseded only for the four live routes recorded below.

## Final test app and live playback (2026-12-07)

The accepted test bundle is `out/local-test/AetherFlow Studio GPU Mask Uncached Final 20261206 Test.app`, version 1.02.33, bundle ID `org.aetherflow.studio.gpumaskuncachedfinal20261206.localtest`. Signed executable SHA-256: `745f280ac9f9046c2f8591c372e898c60e6e58dc47cfe68ad247c5d7fed1547c`. The same executable and strict deep ad-hoc signature were checked for this live task; no rebuild, installer, publication, dependency or version change occurred. It includes 29 effect packages and the Frame helper; optional Roto/Camera helpers and caption-install payload are excluded from this mask-specific app.

Native UI checks opened both generated projects, ran Full-resolution playback in the Timeline and the selected Composition Input's Node viewer, observed frame/cache changes, paused each route, and saved separate native checkpoints. Each project is 36 frames at 24 fps (1.5 seconds), with animated cubic Path, Opacity, Feather and Expansion through frame 35. **Despite the temporary `ONLY-live-v2` filenames, the admitted JSON contains enabled Directional Blur (Amount 12) and Drop Shadow (Amount 60, Distance 18, Softness 7).** This is a mask-plus-effects workflow test, not the raw mask-only benchmark. An initial hand-reconstructed fixture had invalid workflow schema; those rejected copies were retained and replaced by byte-identical copies of the original generated projects before playback. The original admitted HD/4K project hashes are `9c876afdfb13d527653f3b5e3daa909cac25da55e0fe84367fc6443827d93c00` / `211cb2cca9c43966bdac9ae866e579fea738192b5614ac01721e0aa636e7f38e`.

| Full-resolution route | Cache at start | Observed fill to 36 frames | Cached GUI-selected transitions/s | Measured cached interval |
| --- | ---: | ---: | ---: | ---: |
| HD Timeline (Full refill after quality switch) | 0 | 6.33 s | 24.02 | 24.57 s |
| HD Node / Composition Input | 1 | 4.50 s | 23.99 | 66.87 s |
| 4K Timeline | 9 | 4.23 s | 24.01 | 25.37 s |
| 4K Node / Composition Input | 1 | 7.62 s | 23.99 | 22.14 s |

Fill is elapsed wall time until the first full-cache observation from the recorded start state, not standalone GPU render throughput. For refill runs, the warm rate counts transitions between the first and last cached texture selections after the cache is full. The separate initially warm HD Timeline run measured 23.97 GUI-selected transitions/s over the full 52.76-second playback interval. The Half setup run is retained but is not an HD/4K Full acceptance result.

Every route reached 36 cached frames and continued through loops; the observed UI had no Preview failed/device error. All six retained trace files (including Half setup and the separate HD Full refill) contain zero recorded errors and zero dropped telemetry samples/errors. Those are telemetry findings, **not a claim of zero physical display drops or exhaustive artifact-free playback**. The native observations are screenshots/AX checkpoints; the HD Node panel partly occluded the image, and no high-speed display recording was made. GUI-selected texture-frame transition rate measures application selection, not physical scanout.

The HD Full quality-switch trace retains the prior playback clock/cache count in its header. Its naive 109-second aggregate FPS and raw unmatched/stale counters are invalid for the new quality scope. The corrected analysis leaves raw data intact and uses observed cache-count and stable texture-selection windows. Some expected-clock counters also span Timeline stall/reset behavior; they are not used as physical dropped-frame counts. Cached-tail rates and fill intervals are reported separately. None of these fill measurements is a completely cold renderer/model/driver benchmark; 4K Timeline already had nine cached frames at playback start.

Evidence: immutable build/validation receipts `out/local-test/mask-uncached-final-20261206.json` and `mask-uncached-final-validation-20261206.json`; separate live receipt `out/local-test/mask-uncached-final-live-20261207.json`; raw traces, corrected analysis, scripts and native-saved checkpoints under `out/local-test/mask-uncached-live-review-20261207/`. An internal copy and readable report are kept at `/Users/danracusin/Documents/AetherFlow/diagnostics/mask-playback-live-20261207/`. Earlier failed/blocker receipts remain unchanged. The app was left paused on the 4K Node composition at Frame 30, Full, 36 cached frames; the Timeline's independent frame remains 32.

## Remaining performance acceptance

The parity, resource/cancellation gates, final staging and four requested native playback routes are complete for this binary. **Uncached HD/4K Full-resolution 24 fps is not complete.** The fresh renderer timings and observed cache fill remain slower than the 41.67 ms target; cached 24 fps does not close that gap. Longer compositions, production footage, arbitrary effect chains, Windows, physical scanout, and exhaustive transient-artifact review are not established by these synthetic checks.

The next optimization candidate is compact support-bounded mask storage, reducing full-domain page allocations, clears and prefix work for partial masks. It must preserve global clipping, rounded u8 math, the existing resource cap and a full-domain fallback for inverted/near-full masks. Require independent CPU/full-path byte parity and completed resident/readback benchmarks; a proposed first gate is halving resident time on the approximately 24%-area fixture with no more than 5% near-full regression. This larger change is not in the accepted test app. The trace scope-initialization defect is a separate instrumentation follow-up.
