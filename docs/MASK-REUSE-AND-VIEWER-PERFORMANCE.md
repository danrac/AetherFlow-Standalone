# Mask reuse and viewer performance

Local 1.02.33 development follow-up, started 2026-12-05 and continued 2026-12-06. This follows [HD mask rendering](MASK-HD-PERFORMANCE.md). No version, dependency, public release, or installer change is implied.

## Retained implementation

- Vertical feather filtering processes four neighboring rows per invocation, reusing the exact clipped integer window sum. Horizontal filtering, byte rounding, page layout, precision and filter passes retain their existing semantics.
- A source-independent filtered-mask cache stores immutable 4× packed coverage after inversion, expansion and feathering, before opacity and ordered combination. Changing only mask opacity or mode can reuse this data. The current source pixels and current frame metadata are applied afterward.
- Keys contain the GPU context, destination dimensions, layer size/transform, exact path coordinates, inversion, expansion, feather, required radius and resolved page layout. Source pixels, time, IDs/names, opacity and combine mode are excluded. The separate final ordered-coverage cache continues to include opacity, mode, order and outer shape.
- Filtered pages have a 128 MiB data cap, 32-entry cap and separate 8 MiB key cap. A full HD page set is 33,177,600 bytes; a full 4K set is 132,710,400 bytes, so one full 4K entry fits. Multiple large masks can evict one another. Existing transient reservations remain attached to retained buffers.
- On a genuine transient-capacity miss, the allocator may evict this context's optional filtered masks outside both cache and budget locks, poll completion without blocking, check device health, and retry admission once. Oversized requests, overflow, poisoned locks and device errors do not trigger this retry. The 1 GiB transient cap is unchanged; queued work remains charged through its completion callback.
- Purge invalidates cache publication generations; cancellation is checked before publishing filtered data. Cache hits retain the Color-role and device-health admission checks.
- The first enabled mask uses a 256-entry (1 KiB) scalar opacity lookup table and skips reading the accumulator. Later masks retain the 65,536-entry (256 KiB) combination table. The first-mask rows were identical under the previous formula; the same f64-to-u8 rounding and ordered mask semantics are preserved. Per-pixel work remains native GPU code.

A row-event initialization experiment passed its pixel checks but did not pass the completed-frame performance gate. It was reverted. Default workgroup initialization and the existing explicit clear path remain in production; the broader TinySkia regression fixture is retained.

## Native kernel measurements

Apple M4, 32 GiB unified memory, Metal. Measurements below use release code and keep dispatch, completed resident GPU work and full-image readback distinct. Readback is useful for validation, but Studio's shared-device display normally retains GPU textures instead of copying the full image to the CPU.

| Scope | Dispatch | Additional completion wait | Readback | Combined |
| --- | ---: | ---: | ---: | ---: |
| HD changing opacity, six frames, cache + compact first LUT | 5.03 ms | 4.45 ms | 7.17 ms | 16.65 ms |
| 4K changing opacity, six frames, cache + compact first LUT | 18.03 ms | 18.69 ms | 27.65 ms | 64.37 ms |

These final optimization checkpoints recorded six filtered-cache hits after one miss, with no instrumented CPU pixel path. Resident-completed time is dispatch plus completion wait, not dispatch alone: **9.48 ms HD and 36.72 ms 4K**. This workload fits a 41.67 ms GPU-completed budget, but it is not a measured application playback FPS result. Cold first samples including device/shader setup measured about 201 ms HD and 511 ms 4K including readback.

Fresh geometry/feather/expansion changes cannot use the filtered entries: the unchanged six-frame HD combined benchmark now measured **104.73 ms dispatch + 10.27 ms completion/readback = 115.00 ms**. That remains above a 24 fps fresh-frame budget. Its prior checkpoints were 130.86 ms after cache integration, 130.81 ms with vertical filtering only, and 143.03 ms in the preceding staged build. The pre-LUT opacity means were 11.52 ms resident/19.17 ms including readback at HD, and 51.4 ms resident/90.62 ms including readback at 4K. Cold/warm and resident/readback scopes must not be mixed.

Recorded transient admission peaks were 124,416,000 bytes for the HD opacity run and 468,664,320 bytes for 4K, below the 1 GiB cap. These are accounting metrics, not measured total Metal VRAM or whole-system memory. Retained filtered data is already charged in transient usage; metrics must not be added together as independent residency totals.

## Preview routes and fixtures

Timeline rendering follows its worker snapshot at the playhead. A selected Composition Input uses the actual temporary Viewer route from `node_canvas::preview_output`, `workflows::build`, and the Node Canvas render adapter. Both ultimately use native GPU preview rendering, but have different viewer/cache scope. The Workflow Output thumbnail is a third route and is outside this comparison.

No suitable saved production project was identified from recent-project metadata. Existing recovery fixtures were not adopted. The owned synthetic review projects contain a named, fixed-topology animated mask with Path, Opacity, Feather and Expansion, followed by native Directional Blur and Drop Shadow. HD is 1920×1080; 4K is 3840×2160 with `gpu-large-canvas.v1`. Both run 36 frames at 24 fps; key interval samples are frames 0, 12 and 24.

The matrix checks HD Full, 4K Half and 4K Full through Timeline and selected Composition Input, verifies native effect dispatches and zero CPU-worker/pixel counters, and compares matching images at 2e-6 tolerance. Small mask-only images also compare against the independent CPU oracle; the native-only effects are checked by separate analytical GPU oracles and route parity. CPU effects are not substituted into the production renderer.

The matrix warms device/shader paths outside measurements, purges resource caches per route, and labels timed samples cache-cold/shaders-warm. Warm GPU-resource revisits are separate from the native viewer's visited-frame texture cache. Debug-profile runs establish functionality only; final performance must use `--release`.

## Release workflow matrix

The pre-scheduling-fix release run passed image comparisons for both routes at frames 0, 12 and 24, using warmed shaders and cold resource caches. Completed resident rendering excludes the separate CPU readback below; these are worker measurements, not screen-presentation FPS.

| Workload | Timeline completed, fresh samples | Selected comp completed, fresh samples | Warm resource revisit, Timeline / comp |
| --- | ---: | ---: | ---: |
| HD Full | 59.04–110.83 ms | 56.73–113.19 ms | 11.49 / 11.78 ms |
| 4K Half | 55.14–110.79 ms | 56.30–111.57 ms | 10.87 / 11.77 ms |
| 4K Full | 205.12–399.82 ms | 205.96–403.95 ms | 44.69 / 49.51 ms |

Separate fresh-sample readbacks were about 7–9 ms at HD, 6–7 ms at 4K Half, and 36–45 ms at 4K Full. The fixture animates geometry, feather and expansion together and also runs native Directional Blur and Drop Shadow. It is substantially heavier than the opacity-only kernel case. A warm GPU-resource revisit is a new render and is distinct from presenting a previously cached display texture.

## Validation and first local acceptance

The compact first-mask lookup table passed exhaustive native byte comparisons: 1,572,864 first-mask output bytes across all six modes and four opacities, and 1,179,648 later-mask bytes across all six modes and three opacities. The independent CPU algebra proof, filtered-cache lifetime/quota/cancellation tests, expanded TinySkia oracle, analytical Blur/Shadow cases, Studio mask controls and preview adapters also passed: 61 focused checks, with zero failures. These checks are recorded in the focused receipt; some CPU tests overlap the full suite and must not be added to its count as unique tests.

Before the scheduling follow-up below, `RUST_TEST_THREADS=2 python3 tools/validate.py` passed formatting, strict all-target Clippy, release build, reference render/refusal/repeat checks and 1,417 tests, with zero failures and 519 ignored across 81 groups. `python3 tools/validate_gpu.py` passed 164 correctness cases and a 60.008-second, 6,597-frame soak with zero device errors. Both reports identified the same 1,240-file inventory: `a703db0cfd8d6894c7be1d8e3e7526c5a15cc93935a7d316e75070b42555abea`.

The separate Mask Reuse local app has source-tree SHA-256 `48948c115fb3667e5ae548fb0c8cd86c562249534de395e58919ba2c266cc8fc` and executable SHA-256 `df80a5a200684e91fe27184b02d13da6de1e0baae85fdb1fd4042f479ccc6dd6`. Strict deep ad-hoc signature verification passed. It includes the verified Frame helper; optional Roto/Camera helpers and caption installation payload are not included in this mask-specific bundle. Its immutable validation receipt is `out/local-test/mask-reuse-validation-20261206.json`; live results are separate in `out/local-test/mask-reuse-live-20261206.json`.

Native checks passed HD Timeline and selected-comp rendering, a 62.5% to 35% opacity edit at frame 12, its saved 0.5-second key, Undo/Redo, reopening and cached playback. Stable mask metadata and the other mask tracks were preserved. Undo comparison uses stable property identity because track-array order can change; opening also normalizes the solid to a Project source item. The 4K Timeline rendered at Full and Half, Full cached playback advanced, and the selected-comp Half preview played and cached all 36 frames. These observations do not establish measured playback FPS or absence of intermittent single-frame artifacts.

## Live 4K scheduling failure and follow-up

The first local app did **not** pass the complete native route-switch check. Switching the selected 4K comp preview from Half to Full and scrubbing to frame 24 rendered the visible node frame but also reported a hidden Timeline error: a 70,533,120-byte prefix allocation was refused with 1,003,653,120 of the 1,073,741,824 transient bytes already reserved. Timeline cache count was zero. The failure state, native diagnostics and screenshots are preserved alongside the review fixtures.

Code inspection found that the implicit Timeline scheduler still requests its current frame and warm-ahead frames while the smart Composition viewer displays the Node graph. Its worker is independent from the selected-comp preview worker. This creates legitimate transient-budget contention; the observed refusal alone is not evidence of a reservation leak. Sequential adapter parity tests did not cover this interaction.

The follow-up suppresses implicit hidden Timeline rendering on the Node route, cancels superseded demand and preserves completed in-scope cached frames. The reverse handoff must also cancel pending Node work and clear its request key when leaving that view, while retaining completed Node cache and selection. Otherwise an old detached Node render can race newly resumed Timeline work, or fail to retry the same frame on return. Explicit Timeline playback/cache requests remain user intent. Real-worker regression, fresh combined validation, a new local build and repeated native acceptance are required before marking that follow-up complete. The 1 GiB cap, GPU-only pixel processing and exact mask math remain unchanged.

## Continued Full-resolution playback failure

The separate Mask Priority build passed the handoff regression and both full validators: 1,422 tests passed, zero failed, 520 ignored across 81 groups; Metal passed 164 correctness cases and 6,495 frames over 60 seconds with zero device errors. CPU and GPU reports matched inventory `542445be58f9f1a05dcb2c2d53341e06bc81b543d60e5fb41bd324b8ab135829` (1,240 files). Its source-tree hash is `3ce8565607bf2926dfa4b60b033932311a722187ee8a17b8ce8e4690345a4b5f`; executable hash is `5238255fc8502542929e66f0cf15366144843e6375ea0348691c3ba570118309`.

Native presentation confirmed Timeline Full playback, Node Half playback with 36 cached frames, and the previously failing Node Half-to-Full frame-24 switch without a hidden Timeline budget error. Continued Node Full playback, however, produced a separate refusal: a 132,710,400-byte morphology destination was requested with 1,014,624,948 of 1,073,741,824 transient bytes reserved. The display later reached 36 cached frames, but the error remained in status. This build is therefore partial live acceptance, recorded in `out/local-test/mask-priority-live-20261206.json`.

A cached display texture holds logical texture leases, not transient mask pages; the persistent mask caches retain at most their separate 128 MiB and 64 MiB data limits. Code inspection instead confirmed that dropping a canceled Node receiver permits a replacement thread to start before the old GPU renderer has returned from its cancellation checkpoint. A single stored pending receiver does not imply a single live GPU job.

The correction validated below adds cancellation-aware shared admission on preview worker threads and allows valid same-scene playback frames to finish. The acceptance target is a complete 36-frame Full-resolution UHD sequence with no GPU resource refusal and a measured maximum of one admitted live preview renderer. UI threads must stay nonblocking, obsolete requests must still cancel, and pixel math and budget limits must remain unchanged. Fresh validation, a separately identified local app and native playback acceptance are required before completion.

All existing apps, earlier receipts and user work are preserved. Full 3D mask animation, topology changes during path animation, Windows validation, public distribution and exhaustive artist acceptance remain outside this follow-up. Heavy fresh HD/4K frames remain above a 24 fps budget.

## Completed playback correction and final local build

Timeline and Node preview workers now share cancellation-aware admission. The UI never waits for admission; worker threads wait with cancellation checks every 10 ms. A permit stays held until the actual renderer and display conversion return, including canceled jobs whose receiver was dropped. Valid same-scene playback frames finish and enter the cache instead of being canceled on each wall-clock frame change. Quality, display extent, document/session revision, graph scope and route changes still cancel or discard obsolete work. No GPU budget, pixel math, precision, dependency or version change was made.

The focused native 4K regression passed the complete 36-frame Node Full sequence, measured a maximum of one admitted live preview renderer, and finished with zero active renderers. It also passed Timeline-to-Node cancellation, reverse route exit and Timeline resumption. This exercises the real worker/Node UI scheduling order in a headless eframe test; it does not establish window texture presentation by itself.

On 2026-12-06, `RUST_TEST_THREADS=2 python3 tools/validate.py` passed formatting, strict all-target Clippy, the release build and repeat-render checks, with **1,423 tests passed, zero failed, 520 ignored across 81 groups**. `python3 tools/validate_gpu.py` passed **164 correctness cases and 6,437 frames over 60.006942 seconds, with zero device errors**. Both reports matched the 1,240-file inventory `f4677871cc1367153e194b17af035604d17f00e7170e5bbb77d7c606dfe8627d`. The first CPU attempt found test-only diagnostic accessors exposed in the normal build; that Clippy failure is preserved, the accessors were scoped to tests, and the final validators ran afterward. Kernel parity/performance checkpoints above are preserved evidence from the unchanged kernel snapshot, not new GUI FPS measurements.

The new side-by-side app is `out/local-test/AetherFlow Studio GPU Mask Playback 20261206 Test.app`, bundle `org.aetherflow.studio.gpumaskplayback20261206.localtest`. Its source-tree SHA-256 is `54162933f68dec05fd2b7b3e8344e8b28118af2df9f9d86bfbbfef1e97d3a43b`; executable SHA-256 is `4d0018d8ebd9a0666911da6cdd5c25ac231a5b160fa63347530a8eb14903fe3c`. Strict deep ad-hoc signature verification passed. The Frame helper is verified; optional Roto/Camera helpers and caption-install payload are not included in this mask-specific app. No DMG, public release, version change or publication was made.

Native macOS checks on that exact app passed the previously failing 4K Half-to-Full frame-24 switch and continued Full Node playback through all 36 cached frames without the observed resource refusal. Full Timeline playback, Half Node playback, reverse Timeline handoff/resumption and return to the retained Full Node cache also passed. At HD, the inline named mask controls, opacity key entry, Undo/Redo, canvas contour drag, save/reopen and Timeline/selected-comp playback passed. The final selected HD comp cached all 36 frames.

Saved-project comparisons confirm the 35% opacity key at 0.5 seconds, a 24-component fixed-topology path key at the same time, unchanged mask identity/base metadata, and unchanged unrelated tracks. Undo restores the baseline after sorting tracks by property identity; Redo equals the edited document exactly. Reopening visibly restores the edited contour and 35% value at frame 12. Playback screenshots/AX snapshots can represent different instants and are not presented-FPS measurements or a proof that no intermittent single-frame artifact exists.

Immutable build validation is `out/local-test/mask-playback-validation-20261206.json`; separate exact-binary native acceptance is `out/local-test/mask-playback-live-20261206.json`. Review projects, launchers, saved edit/Undo/Redo snapshots, logs and native screenshots are under `out/local-test/mask-playback-review-20261206`. Use `Launch HD Mask Workflow.command` or `Launch 4K Mask Workflow.command` there to open untouched review fixtures in this isolated test build. The app is left open and paused on the edited HD Live fixture. Earlier failed apps/receipts remain historical evidence.

Documentation closure was written after the captured validation inventory; no production source changed afterward. The staged code-tree digest is rechecked separately. This completes the bounded mask optimization/playback follow-up and its targeted live smoke checks. Heavy fresh HD/4K geometry/filter animation still exceeds a 24 fps budget; 3D mask animation, changing path topology, Windows execution and exhaustive production/release acceptance remain unverified or unsupported as stated above.


The subsequent [uncached mask performance](MASK-UNCACHED-PERFORMANCE.md) work targets the heavy fresh-frame limit above. Its validation and local apps have separate provenance; the accepted Mask Playback evidence here remains historical for its own source and executable.
