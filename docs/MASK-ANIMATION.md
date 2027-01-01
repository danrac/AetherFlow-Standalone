# Persistent masks and animation

Local 1.02.33 development work, 2026-12-05. Implemented and staged as a side-by-side local test app. The HD optimization follow-up and current acceptance are tracked in [HD mask rendering](MASK-HD-PERFORMANCE.md); fresh-frame performance remains limited. The earlier EffectCraft Mask Stack app does not contain this update. No release or version change is implied.

## Supported design

Each mask can carry a saved ID and display name. IDs are unique within a layer; the layer ID and mask ID together address a mask. Opening an older static project does not assign IDs merely to display it. A naming or animation edit upgrades the required metadata within its normal undo transaction. Existing IDs are retained. New IDs are opaque authoring metadata and do not drive pixel sampling or randomness.

A mask's name and animation follow it when reordered. Duplication allocates a fresh ID and copies the source mask's property tracks to that ID. Removing a mask removes only its own tracks. Whole-layer duplication retains local mask IDs under the new layer ID.

The initial animated properties are Path, Opacity, Feather, and Expansion on 2D layers. Opacity is stored from 0 to 1 and shown from 0 to 100 percent. Feather is 0–500 source pixels; Expansion is −500 to 500 source pixels. Mode, inversion, and enabled state remain static.

Path keys contain the flattened coordinates of a closed cubic Bézier contour. All keys retain the base contour's number and order of anchors and handles. A primitive is converted before its first path key. Insertion and deletion of points are refused while path keys exist; remove path animation while keeping the current evaluated contour before changing topology. The Value Graph supports scalar mask properties. Path geometry uses canvas editing and a Timeline key lane rather than a scalar graph.

## Storage and evaluation

`mask-identities.v1` gates optional `Mask.id` and `Mask.name`. Absent fields remain omitted from legacy serialization. Names are bounded to 128 UTF-8 bytes without control characters. IDs use the existing ASCII identifier alphabet and 128-byte bound, with uniqueness enforced per layer. New authored IDs are allocated using time, process and counter components and collision checking; callers must treat the format as opaque.

`animated-masks.v1` gates addresses of the form `mask/<id>/<property>` in `Layer.tracks`. The properties are `opacity`, `feather`, `expansion`, and `path`. Existing rational times, interpolation admission, duplicate-property refusal, timing bounds, tangent validation, the global 16,384-key budget, and the project JSON limit apply. A path key contains 12–1,536 finite scalar coordinates in matching cubic topology and within ±1,000,000 source pixels. Older readers refuse the required features instead of silently discarding the data.

The common evaluator samples masks at exact composition time and honors a layer's `render_time` override. Nested sources supply their local composition clock. Production rendering sends the sampled mask geometry and controls through the existing native GPU mask stack. The CPU renderer remains an explicit reference/oracle path. Static masks retain the borrowed-data fast path. Coverage cache keys use evaluated geometry and controls, excluding IDs and names.

Animated masks on 3D layers are refused in this phase. Existing 3D source-plane preparation removes tracks other than opacity, so accepting mask tracks there would silently render their static values. Static 3D masks remain within their existing supported scope.

## Initial snapshot validation and review

On 2026-12-05, `RUST_TEST_THREADS=2 python3 tools/validate.py` passed: **1,412 tests, zero failures, 502 ignored**, across 80 result groups, plus format, strict all-target Clippy, release build, render/refusal and repeatability checks. Source inventory: 1,236 files, SHA-256 `969a2a730ffdcb01a770d626c29ee1986a17c0c798cd34aea053ccbf857e2f84`. This final documentation-only status update follows that inventory.

`python3 tools/validate_gpu.py` passed on Apple M4, 32 GiB unified memory, macOS 26.5.2 / Metal: 164 correctness cases and 6,607 soak frames, zero device errors. Its source inventory matches the offline gate. These gates do not exercise every ignored native test or prove full application acceptance.

The dedicated command `RUST_TEST_THREADS=1 sh tools/cargo.sh test --release --offline --locked --test mask_animation_render -- --ignored --nocapture --test-threads=1` passed all six native cases: rational-time parity, nested source clocks, hidden matte sources, node layer contributions, motion-blur sampling, and the HD timing/cache benchmark. Serial execution isolates process-global counters. Production GPU calls/readbacks did not enter instrumented CPU pixel paths. Three CPU reference integration cases also passed in the full suite.

Core/UI regressions cover legacy serialization, first-key base-value lookup for all four properties, atomic identity/feature upgrade, name/ID/track round trips, duplication, reorder, deletion, undo/redo, stale targets, dirty drafts, fixed topology, path edits at the playhead, malformed input and budgets, scalar graph units, path graph exclusion, and inline Timeline key creation. The focused Studio mask suite passed 28 tests; the library mask filter passed 28 with 17 native cases ignored. A graph-fit regression was updated to expect percentage display, preserving its no-document-edit checks.

The production GPU exporter opened the review fixture and exported frames 0, 12, 24 and 48. Native UI checks on the staged executable verified launch, contour handles, the expanded mask controls, rename/save with unchanged IDs and tracks, full-field selection, and a 55% edit saved as a 0.55 key without losing the other keys. Native Timeline gestures, path dragging/key creation, and scrub/playback acceptance were not completed; they are not implied by the automated checks. A ScreenCaptureKit error recovered; later frame-field/navigation automation was inconclusive.

## Initial performance boundary

These are the initial snapshot measurements, superseded for the latest source by [HD mask rendering](MASK-HD-PERFORMANCE.md). The bounded 1920×1080 benchmark uses one mask with changing Path, Opacity, Feather and Expansion and explicitly completes/readbacks every result. Final changing-frame means across six unique times were **268.46 ms dispatch and 11.29 ms completion/readback** (about 279.75 ms combined). Repeating the already-cached animated frame measured 1.13 ms dispatch plus 21.93 ms readback in that run. The latter is cache reuse, not fresh animation throughput. These are benchmark wall times, not an artist playback FPS measurement or isolated GPU kernel timings.

The cache-miss path performs repeated synchronous morphology/prefix/blur stages. An experiment removing intermediate waits measured about 688 ms completed time and was reverted; it is not in this build. A safe optimization must retain pixel parity, cancellation, device-error reporting and bounded in-flight allocation accounting. The 1 GiB transient reservation limit is an admission estimate, not a total device-residency measurement. Fresh-frame mask performance remains open; this build is for functional review, not a claim of smooth uncached HD/4K animation.

## Initial local test app and evidence

The version-unchanged app is `out/local-test/AetherFlow Studio GPU Mask Animation 20261205 Test.app`, with an isolated `profile-gpu-mask-animation-20261205`. Strict deep ad-hoc signing verification passed. Frame sandbox helper verified; optional Roto/Camera helpers and caption installation payload are not included in this mask-specific build.

Production-source SHA-256: `0f17c9d7272f865b86073ba00d19b29fdea6e3e8f2c1d44cc625dc72572dfe28`. Staged executable SHA-256: `41c50fbb0984b82f7afbdaf26b801fd878ab27f60c014e4a19c5cfe28df00655`.

- Build receipt: `out/local-test/mask-animation-20261205.json`.
- Immutable attached validation: `out/local-test/mask-animation-validation-20261205.json`.
- Separate native acceptance: `out/local-test/mask-animation-live-20261205.json`.
- Fixtures, exported GPU frames, screenshots and copied logs: `out/local-test/mask-animation-review-20261205/`.
- Open `Launch Mask Animation Review.command` in that directory for the clean HD, 24 fps, 96-frame four-property example. `Mask Animation Live.afp` preserves the native UI edits. `Legacy Mask Review.afp` preserves the older static format for review.

All artifacts and changes are local. Windows, public distribution, full 3D mask animation, and broader artist acceptance remain unverified or unsupported as described above.

### Independent X / Y mask feather

Mask Feather remains linked by default. In the mask inspector, enable **Separate Feather X/Y** to reuse the current X value as the initial Y value; both axes then have independent values and keyframes. The existing Feather track controls X when unlinked. The Timeline F/Shift-F reveal shows both axes on unlinked masks. Relinking restores the legacy scalar behavior; remove any Y animation first, so no authored keys are silently lost. Feather distances are composition-space horizontal/vertical pixel distances rather than per-vertex values. The GPU retains its existing three-box filtering method and its bounded page allocation; direct reduced previews scale the new independent axes to their target extent. This is not variable per-point path feather.

Filtered masks retain authored composition-pixel distances while scrubbing and parked. A high-density idle viewport is not a new sampling domain for mask Feather or Expansion: the renderer samples the authored frame in that view, and Studio avoids a redundant parked detail overlay. Direct reduced-resolution layer previews convert both linked and unlinked feather axes (and scalar expansion) to their actual reduced raster spacing. A mixed 3D scene with authored-pixel mask filters uses the existing compatibility full-render route rather than silently resizing the feather. This preserves the geometry and alpha effect; it does not introduce a viewport-only blur.
