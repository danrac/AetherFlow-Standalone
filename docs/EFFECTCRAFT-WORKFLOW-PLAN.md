# EffectCraft workflow follow-up

Status checked against the unpublished local AetherFlow 1.02.33 implementation on 2026-12-05. This is a scoped continuation plan, not a claim of feature parity or a release announcement.

## Reference and reuse boundary

EffectCraft was rechecked at `0702e31545ece58f74b74884307e1ea3ba93ce17` on its `main` branch. Its [mask commands](https://github.com/storytold/effectcraft/blob/0702e31545ece58f74b74884307e1ea3ba93ce17/crates/engine/src/cmd/mask.rs) and [viewer tools](https://github.com/storytold/effectcraft/blob/0702e31545ece58f74b74884307e1ea3ba93ce17/crates/ui-egui/src/panels/viewer/shapes.rs) are behavioral references. This follow-up implements controls using AetherFlow's document/session and point editor. It imports no EffectCraft source, dependencies, assets, or runtime.

## Current baseline

| Area | Local implementation | Evidence and scope |
| --- | --- | --- |
| Reveal exact effect property | Double-click an effect parameter label to reveal the matching Timeline instance and row | `workspace.rs::effect_reveal_index_by_identity` and `double_click_effect_parameter_reveals_exact_duplicate_effect_lane`; a UI reveal does not add a key |
| Fit Selected Keys | Frames the active track's selected keys, or all keys when no keys are selected | `graph_tangents.rs` and authoring tests; changes view state |
| Speed graph | Scalar signed rate and vector speed magnitude; select and move keys in time | `graph_speed.rs` numeric regressions; value and weighted-handle editing remain in Value mode |
| Mask reveal and selection | M reveals selected layers' Masks groups and scrolls into view; mask labels select paths independently of disclosure arrows | `ux.rs`, `workspace.rs`, `pen.rs`; native live acceptance in `out/local-test/mask-shape-review-20261205/live-acceptance-20261205.json` |
| Path drawing and editing | Rectangle/ellipse drawing, conversion to cubic paths, vertex/tangent edits, point insertion/removal, additive marquee point selection | `alpha.rs`, `pen.rs`, `point_editor.rs`; live ellipse creation/conversion/edit/undo and existing-mask edit/undo passed on the previous staged snapshot |
| Mask stack actions | Duplicate and remove are implemented and validated in their recorded scope | Right-click actions in both panels use `alpha.rs::edit_mask_stack`; copy selects its new path and removal remaps or clears a selected target |

The earlier live acceptance also exercised Full-resolution 4K preview during two native window-size changes without the prior GPU surface error. This is stability evidence, not a sustained playback-rate measurement. Its exact app and source hashes are in the acceptance receipt.

## Property-field layout continuation (local 2026-12-08, unpublished)

The property-panel reference was rechecked at EffectCraft commit
[`454b3b3a22fa9a0ea896d0be5e998668bc0da45e`](https://github.com/storytold/effectcraft/blob/454b3b3a22fa9a0ea896d0be5e998668bc0da45e/crates/ui-egui/src/panels/properties.rs).
Its row structure is the reference: animation affordances, a left-aligned label,
and grouped values in a consistent column. This pass uses AetherFlow's existing
widgets and commands; it imports no EffectCraft source, assets, or dependencies.

The shared row uses a 22-point height, 4-point gaps, and a responsive value column.
Layer transforms and connected-node transforms share that column. Existing
animation controls occupy a reserved left gutter; unsupported controls remain
absent. Inspector numeric effect rows use the leading gutter too. Timeline effect
key-lane geometry retains its separate layout path. UV/XYZ groups use bounded
field widths so their controls remain inside narrow inspectors. Narrow inspectors
can elide long 2D or 3D values; hover or click reveals the full value. This pass
does not introduce a multi-line vector layout. The legacy composition-graph
effect controls now use a bounded vertical group; a focused 1200-point
interaction test checks that numeric and color-group key controls remain visible
and write through on the composition clock. That synthetic check does not
establish native desktop acceptance.

Resting numeric values use subdued accent text and quiet hover chrome. Focused
fields retain a visible white border and invalid input retains its red outline.
Long display values are clipped/ellipsized inside their own field and expose the
exact value in a tooltip; click-to-type still selects the full stored value.
Scrubbing, Tab/Shift-Tab, expressions, percentage display, stored units, property
identities and undo behavior use the existing interaction paths.

The review artifacts are under
`out/local-test/property-fields-effectcraft-20261208-review/`. They are **offscreen
Metal renders of actual AetherFlow widgets**, using the same fixture and UI style
for before/after, not live Mac screenshots or generated mockups. The pre-change
build uses the exact saved `icons.rs`, `workspace.rs` and `workflows_ui.rs` copies
in an isolated source overlay; active source is never restored to capture it.
The explicit capture tests and source/geometry receipts distinguish visual review
from interaction tests and full validation. This is a local source continuation;
the earlier packaged 1.02.33 candidates predate these property-field changes.

## Compact Transform Inspector (local 2026-12-07)

The properties layout was separately checked against EffectCraft
[`properties.rs` at `661bb73e74921de2e194295e6326c29a74e66487`](https://github.com/storytold/effectcraft/blob/661bb73e74921de2e194295e6326c29a74e66487/crates/ui-egui/src/panels/properties.rs).
Its compact property rows and grouped numeric values are design references;
AetherFlow retains its own controls, document commands and rendering. No
EffectCraft source, assets or dependencies were imported.

The local layer Inspector now groups **Anchor Point, Position, Scale, Rotation,
and Opacity** in that order, with paired XY or XYZ values on each row. The 2D
Size and Color controls live in a separate, initially collapsed
**Geometry / Appearance** group. Scale and Opacity continue to display percentages;
underlying stored units and property identities do not change. Existing
expressions remain attached to their fields. Empty expression helper rows remain
hidden by the existing expression controls.

Key affordances target existing tracks: scalar/combined values use the existing
previous/toggle/next behavior; split XY/XYZ values have per-axis toggles. There
is no new group-toggle or 3D-anchor animation contract. Timeline key buttons
retain their previous 22-by-22 sizing; compact sizing is local to this Inspector.

Focused synthetic egui checks on macOS / Apple M4, 2026-12-07, passed:

- `compact_transform_rows_stay_inside_narrow_inspector_and_keep_order`: actual
  Number response/hit rectangles and row order at 260, 360 and 720 pixels for
  both 2D and 3D controls.
- `reordered_inspector_numbers_keep_forward_and_reverse_tab_focus`: Tab and
  Shift-Tab through the reorganized Inspector fields.
- `inspector_parameter_edits_commit_automatically_and_undo_as_one_group`:
  automatic commit and grouped Undo retained.

Commands used `sh tools/cargo.sh test --offline --locked --bin aetherflow-studio
<test-name>`; pinned formatting passed. These are source/UI-harness checks,
not native desktop acceptance or evidence for an older running app. Evidence
and task-only diffs are under `/private/tmp/afs-properties-layout-20261207`;
final bundle validation is recorded separately. The separate selected node-layer controls now use the same compact grouping,
retaining Start Frame and source write-through. Three focused checks passed for
connected-row editing, authored-row editing with Undo, and narrow node-Inspector
bounds (`connected_comp_row_inspector_edits_source_through_numeric_field`,
`selecting_non_bridge_bound_composition_row_edits_layer_and_undoes`, and
`narrow_node_inspector_keeps_transform_controls_inside_panel`). These are also
synthetic interaction checks, not native desktop acceptance.

## Current continuation

Persistent mask identity/naming and 2D Path, Opacity, Feather and Expansion animation are implemented and included in the local Mask Animation test app. See [Persistent masks and animation](MASK-ANIMATION.md) for the schema, current validation, local launcher and partial native acceptance. Names and tracks follow their masks through reorder, duplication, save and undo. The first legacy reorder materializes names before moving contours, preserving the labels the user saw.

## Remaining implementation boundaries

1. Animated masks on 3D layers remain explicitly unsupported; the scene source-plane path needs to preserve and evaluate those tracks first.
2. Path keys retain fixed cubic topology. Point insertion/deletion requires removing Path animation while keeping the current contour.
3. Fresh full-HD mask frames with feather/expansion still exceed a real-time frame budget. The [HD optimization follow-up](MASK-HD-PERFORMANCE.md) records retained GPU improvements and current Timeline/canvas acceptance. The earlier intermediate-wait removal remains reverted; automated checks do not replace live acceptance.

The validation and build records below are history for the earlier mask-stack snapshot, not the current animation binary.

## Validation for this follow-up

The five new mask-action tests passed, covering exact field cloning, adjacent insertion and selection, removal remapping/clearing, Undo/Redo, dirty unrelated shape drafts, session/revision refusal, the 32-mask limit, and the Properties context-menu event route. Existing Timeline row selection and M-reveal regressions also passed.

`RUST_TEST_THREADS=2 python3 tools/validate.py` passed: 1,382 tests, zero failures, 496 ignored, across 79 result groups; formatting, strict all-target Clippy, release build, and render/refusal/repeatability checks passed. The repository-pinned formatter corrected an initial formatting-only failure before this successful run. The 1,233-file inventory at validation was `c906cf9b428e41cae345c0a19f2a3c448d59560dbb304314828b3cf42a020021`; this final documentation-only status update follows that inventory.

`python3 tools/validate_gpu.py` passed on Apple M4/Metal: 164 correctness cases and a 6,256-frame soak with no device errors. Its source inventory matches the offline run. These baseline checks do not exercise every ignored native test or establish full application GPU coverage.

A side-by-side app was staged with `tools/build_local_test.py --skip-build --gpu-test-id effectcraft-mask-stack-20261205` and an explicit source-matched validation receipt. Production-source SHA-256 `dc336865f36898b09bc34ea2fb9c2fe6b04a43c2586620f29c5867bb5f6ff40c` matches the staged receipt; strict deep ad-hoc signature verification passed.

Native macOS acceptance passed for the Timeline right-click menu, adjacent duplication with the new copy selected, path-handle exposure, Undo restoration, and expanded Properties controls within panel bounds. The Timeline synthetic popup harness was inconclusive, so the native menu/duplicate check is the acceptance evidence for that route. Removal was verified through automated data/history/refusal tests; its native invocation was not exercised. Sustained 4K playback rate and Windows remain unverified.

Build and validation receipts: `out/local-test/effectcraft-mask-stack-20261205.json`, `out/local-test/effectcraft-mask-stack-validation-20261205.json`. Native acceptance: `out/local-test/effectcraft-mask-stack-live-20261205.json`. Screenshots and copied validation reports/logs: `out/local-test/effectcraft-mask-stack-review-20261205/`.

The app remains local and version-unchanged. The earlier live acceptance and build are separate snapshots, not evidence for this exact binary.

## Creation and effect catalog (local 2026-12-08, unpublished)

The [EffectCraft creation guide](https://github.com/storytold/effectcraft/blob/main/docs/user/guides/make-a-composition.md)
and [compositor architecture](https://github.com/storytold/effectcraft/blob/main/docs/architecture.md)
guided this pass. New Composition opens a draft with a name, format preset,
dimensions, frame rate, and duration. Confirming creates and opens an empty
composition. New Solid opens a draft with name, dimensions, a Match Comp Size
action, and color. The solid is created centered at the authored size.
Adjustment Layer is a distinct timeline layer. It processes the composited
2D stack below its position using GPU image effects. Opacity mixes the affected
image with the original. Layers above it composite afterward. This first pass
covers full-frame, normal-blend adjustments in the timeline compositor.
Adjustment masks and adjustment layers as graph sources are outside this pass.

### Effects comparison

Compared the 308 distinct IDs in the public
[EffectCraft effect catalog](https://github.com/storytold/effectcraft/blob/main/docs/effects.md)
with the first-party package manifests under `examples/plugins/`. At the start
of the comparison, the local count was 29 unique IDs after deduplicating packages that share an identity and
excluding example packages. Of these, 27 describe GPU image or particle
processing and two describe analysis workers.

The initial comparison found 15 display-name matches after ignoring case and punctuation:
3D Camera Tracker, Curves, Directional Blur, Drop Shadow, Exposure, Glow,
Gradient Ramp, Hue/Saturation, Invert, Levels, Luma Key, Roughen Edges, Tint,
Turbulent Displace, and Unmult. These names are candidates for a control and
output comparison. The comparison establishes inventory overlap.

| Order | EffectCraft entries | AetherFlow implementation work |
| --- | --- | --- |
| 1 | Fill, Channel Mixer, Sharpen | Add GPU effects with animatable controls, explicit alpha handling, and preview/export pixel tests. |
| 2 | Gaussian Blur, Fast Box Blur | Compare the current Blur kernel, edge handling, axes, and controls before deciding which behaviors warrant separate effects. |
| 3 | Fractal Noise, Edge Tile Repeat, Screen Color Key | Compare with Turbulence Noise, Repeat Tile, and Chroma Key respectively. Port missing controls only after confirming meaningful behavior differences. |
| 4 | Set Matte, Displacement Map | Reuse existing matte and displacement infrastructure. Define source-layer selection, dependency cycles, and GPU texture lifetimes for these effect variants. |
| 5 | Posterize Time, Echo | Define timeline-aware sampling and bounded frame caching. Test scrubbing, nested compositions, and export. |

The [effect coverage checklist](EFFECTCRAFT-EFFECT-COVERAGE.md) tracks the
current mapping and remaining behavior gaps. Prioritize by workflow
requirements and behavioral comparison. Each new effect needs native GPU preview
and export checks, parameter animation coverage, and a measured playback cost at
HD and 4K before calling it production-ready.

## Fill, Channel Mixer, and Sharpen (local 2026-12-08, unpublished)

These three first-party WGSL effects are available from Effects search and as
effect nodes. They use shared property and keyframe rows. Use the EffectCraft
[catalog](https://github.com/storytold/effectcraft/blob/main/docs/effects.md)
and [Sharpen behavior](https://github.com/storytold/effectcraft/blob/main/crates/effects/src/misc.rs)
as references.

- **Fill** recolors the incoming alpha silhouette. It has an animatable color
  swatch, Invert, horizontal and vertical feather, and opacity. The incoming
  alpha includes the layer's evaluated masks. Per-mask selection and the
  All Masks switch are absent. This implementation uses a separable box feather
  limited to 128 pixels per axis. Timing below covers zero feather.
- **Channel Mixer** exposes all 12 signed percentage coefficients and constants
  across red, green, and blue output groups, with a Monochrome switch. Identity
  uses a 100% diagonal. Monochrome uses the red output row for all RGB channels.
- **Sharpen** exposes Sharpen Amount, default 0, with a 0–4000 numeric range. It
  applies a separable sigma-one Gaussian unsharp filter in straight RGB and
  preserves input alpha. It uses AetherFlow's scrub-and-type numeric field.

The independent Metal tests in `tests/fill_effect.rs`,
`tests/channel_mixer_effect.rs`, and `tests/sharpen_effect.rs` passed. The M4
benchmark uses GPU-resident 16-bpc SDR input, seven warm samples per resolution,
and fences each run. Median warm submission plus completion in milliseconds
was 2.87 / 11.58 for Fill, 5.71 / 17.87 for Channel Mixer, and 6.98 / 21.15 for
Sharpen at HD / 4K respectively. Benchmark scope excludes source upload, final
readback, compositing, and monitor presentation. The complete receipt is
`out/local-test/fill-mixer-sharpen-review/final-native-effect-benchmark.json`.

## Fractal Noise and blur effects (local 2026-12-09, unpublished)

Fractal Noise is a separate effect in Generate and the Node Editor. Existing
Turbulence Noise project IDs and controls remain available. Fractal Noise
supports nine fractal styles, four interpolation modes, tone and overflow,
uniform or independent axis scaling, octave controls, seed, Evolution and
Cycle Evolution, plus output opacity and blend controls. Evolution defaults
to zero and is driven by keyframes or expressions. Shipped layer effects use
the existing GPU layer-local geometry, including the evaluated mask alpha.
The effect node uses its incoming image coordinates.

The [EffectCraft Fractal Noise implementation](https://github.com/storytold/effectcraft/blob/main/crates/effects/src/noise3.rs)
is the behavior reference. AetherFlow uses its own lattice hash and supports
seven output blend choices in this pass. Its offset controls are numeric,
and the generated pattern is not expected to be pixel-identical to EffectCraft.

Gaussian Blur and Fast Box Blur are also enrolled in this checkout. Both have
axis and edge controls, and Fast Box Blur adds iterations. The initial blur
range is 0–50 px. Fast Box Blur supports four iterations and interpolates
adjacent box widths per pass, which can differ from the reference at fractional
radii. Both operate within the incoming texture bounds. Focused Metal tests passed for the blur edge and axis controls and for
Fractal Noise's static, seeded and periodic behavior. At 4K, median warm
GPU submission and completion took 22.66 ms for Gaussian Blur, 30.60 ms for
Fast Box Blur, and 30.00 ms for Fractal Noise. The sample settings and timing
boundaries are in `out/local-test/effectcraft-blur-fractal-benchmark.json`.
Live playback acceptance remains pending.

## Color, channel and stylize expansion (local 2026-12-09, unpublished)

Twenty-eight native GPU effect packages were added in this pass.

- Color and channel: Arithmetic, Black & White, Brightness & Contrast, Color
  Balance, Color Balance (HLS), Gamma/Pedestal/Gain, Minimax, Photo Filter,
  Remove Color Matting, Shift Channels, Solid Composite, Tritone, Vibrance.
- Stylize and generate: Channel Threshold, Color Emboss, Emboss, Find Edges,
  Noise, Posterize, RGB Threshold, Scatter, Strobe Light, Threshold, Vignette.
- Transitions: Linear Wipe, Radial Wipe, Venetian Blinds.
- Blur and sharpen: Unsharp Mask.

The independent Metal checks in `tests/point_effects.rs` passed sampled pixel,
alpha, partial-wipe, and scheduling cases. The checks confirm GPU residency
inside the effect invocations and read the results back afterward for pixel
comparison. Render comparisons cover specific parameter combinations. A
separate Posterize regression in `tests/spatial_effect_render.rs` produced
the same pixels through the Timeline and connected Node Editor render paths.

At 1920 × 1080 the 28 additions took 3.06–6.50 ms median for warm
submission and completion. At 3840 × 2160 they took 10.43–26.83 ms.
Unsharp Mask used two passes (20.34 ms at 4K at a 2 px radius), and Minimax
used four (26.83 ms at 4K at a 4 px radius). Each
benchmark used a single effect on GPU-resident 16-bpc SDR input on an
Apple M4, with upload, final readback, compositing and monitor presentation
outside the timed window. These timings do not measure live playback.
The individual timing receipts are in `out/local-test/effectcraft-*-benchmark.json`.

The [EffectCraft coverage checklist](EFFECTCRAFT-EFFECT-COVERAGE.md) tracks all
308 reference entries. Start with remaining single-image effects that fit the
current package ABI. Effects that sample an arbitrary second layer need a
persisted layer binding, validation against cycles, and GPU input wiring in both
Timeline and Node Editor rendering. The existing second sampled texture in the
ABI is reserved for the original image at the start of the current effect
(e.g. Unsharp Mask), as wired in `src/gpu_effects.rs`. Temporal effects such
as Echo need bounded frame requests and cache invalidation. Audio and
expression-only controls need their respective application paths.

## Radial blur and color tools (local 2026-12-09, unpublished)

Added Radial Blur, Kaleidoscope, Leave Color, Channel Offset, and Video
Limiter. All five use the native GPU effect package path. Radial Blur and
Kaleidoscope resolve their centers in layer coordinates when geometry
is available. They clamp sampling to the incoming texture extent. Radial
Blur offers 8- and 16-sample modes and seeded jitter. Video Limiter works
on linear RGB, with options for luma, chroma, and combined limiting.

The known-pixel Metal test covers clamped zoom sampling, angular
reflection, RGB desaturation, phase overflow, and the 109% HDR limit.
Leave Color also passed the full and proxy Timeline render checks. At the
measured settings, single-effect median warm completion was 5.60–6.87 ms
at HD and 15.01–18.16 ms at 4K on the Apple M4. The timing excludes upload,
readback and viewer presentation. See
`out/local-test/effectcraft-catalog-33-benchmark.json`.
Live playback and exact EffectCraft parity remain open.

## Additional transitions, matte and noise tools (local 2026-12-09, unpublished)

The next twelve additions are Block Dissolve, Grid Wipe, Iris Wipe, Line Sweep,
Mosaic, Simple Choker, Multi-Tone Tint, Convolution Kernel, Channel Combiner,
Noise Alpha, Median, and Dust & Scratches. The current Channel Combiner
supports conversions and channel routing on its input. A source-layer
selector needs a persisted second input in the effect host.

The Metal fixtures cover transition endpoints, a 50% Line Sweep, exact
small-block averaging, fractional choking, color spread, sampled channel
routing and speckle removal. Median and Dust & Scratches use a separable
kernel with a 4 px radius cap. Larger Mosaic tiles use stratified sampling.
Simple Choker uses square morphology within the incoming extent.

The first eight effects took 12.32–19.36 ms median warm GPU completion
at 4K on Apple M4 under the benchmark settings. The benchmark uses one
effect at a time and excludes uploads, final readbacks, and viewer
presentation. Results are in `out/local-test/effectcraft-catalog-41-benchmark.json`.

Noise HLS and Noise HLS Auto add hue, lightness, and saturation grain.
Metal tests verified that manual noise stays still, Auto responds to time,
and Auto speed zero holds the same pattern. The two effects measured
18.02 and 22.39 ms median at 4K. Scale Wipe, Radial Scale Wipe, and Light Wipe
measured 16.51, 15.22, and 13.57 ms. Channel Combiner, Noise Alpha, Median,
and Dust & Scratches measured 17.52–26.30 ms at 4K. The receipts are
`out/local-test/effectcraft-catalog-{45,47,50}-benchmark.json`.

Mirror, HDR Compander, HDR Highlight Compression, and Out-of-Range Display
extend the distortion and color tools. The HDR utilities operate on
linear-light image values. Use 32-bpc HDR when the chain needs to keep
negative or overbright samples. Benchmark results are in
`out/local-test/effectcraft-catalog-54-benchmark.json`.

Offset, Polar Coordinates, Twirl, Spherize, Bulge, Lens Distortion, and
Scaled Tiles use the layer-local GPU coordinates. Offset wraps bilinear
taps across the seam. Ripple also uses layer coordinates and defaults
to a stationary pattern. Checkerboard, Grid, Circle, 4-Color Gradient,
Ellipse, Beam, and Light Sweep add GPU shape and light generation.
Known-pixel and residency tests are in `tests/point_effects.rs`. The
Timeline fixture in `tests/spatial_effect_render.rs` verifies that
Checkerboard follows a translated layer and that Line Sweep agrees in
full and proxy renders. See the coverage checklist for control ranges
and differences from the reference.

Light Sweep completed at 15.54 ms median warm 4K on M4. Matte Choker's
single-iteration path dropped from 35.33 to 27.93 ms after removing three
inactive passes. Its two-iteration mode still runs both stages. The test
asserts the pass count and exact output for an identity matte at each
setting. Light Sweep's additive and cutout checks and Matte Choker's
alpha checks are in `tests/point_effects.rs`.

Broadcast Colors, Change Color, Change to Color, Levels (Individual
Controls), and inline OCIO CDL Transform measured 14.15–21.33 ms at 4K.
Optics Compensation, Tile Grid, and Magnify measured 14.04–16.29 ms.
These are single-effect resident GPU benchmarks with final readback and
viewer presentation excluded, as recorded in
`out/local-test/effectcraft-catalog-{69,70-final,75,78}-benchmark.json`.

Corner Pin supports numeric corner coordinates and perspective mapping on
convex quads. Transform supports stack-order affine warps, skew, and
opacity. Both operate in the layer's existing bounds. The Transform
regression checks one-pixel movement through the Timeline's full and proxy
renders and through a connected comp-space effect node. Live viewer
acceptance remains open.

Fast Radial Blur, Pulsed Ripple, Slant, and Reduce Interlace Flicker
measured 14.87–18.91 ms at 4K on M4 in the same resident benchmark.
The focused Metal checks cover three radial modes, ripple arrival time,
Slant's premultiplied fill, and vertical flicker reduction without
cross-column bleed. Bilateral and Smart Blur preserve edges with bounded
sampling grids. Channel Blur preserves separate RGB and alpha weights,
and Cross Blur combines the horizontal and vertical results with the
chosen transfer mode. Rotation falloff in Twirl (Legacy) is linear.
See the individual coverage rows for radius and sampling limits.

Directional Smear, Split Warp, and Dual Split Warp use numeric endpoints.
They preserve the incoming extent. Color Neutralizer uses independent
correction swatches for shadows, midtones, and highlights. Shadow/Highlight
has manual tonal mapping. Automatic analysis and spatial or temporal
controls are still open.

The integer-axis sampling path reduced Channel Blur from 44.91 to 35.13 ms
and Cross Blur from 37.56 to 29.00 ms at 4K. For each effect the warm 4K
output hash matched the pre-optimization result. Results are in
`out/local-test/effectcraft-catalog-{89,94}-benchmark.json`.

Flexible Bend and Two-Point Bend support distance-based profiles and
circular-arc warping respectively. Lens Flare, Cell Pattern, Light Rays,
and Radial Light Burst add procedural light and texture controls. The Metal
fixtures cover seeded cell repeat, light transfer, and ray strength.

Dual Lens Warp, the Mandelbrot/Julia Fractal generator, and Woven Threads
measured 11.45–15.73 ms warm at 4K on M4 with the recorded settings.
Fractal uses bounded FP32 iterations, so deep zoom and high-quality
oversampling still need a separate implementation. Perspective Pin adds
bilinear/projective blending and reverse mapping to the numeric pin
workflow. It works within the incoming image extent.

#### Effects that sample a second layer

Set Matte, Compound Arithmetic, Compound Blur, Displacement Map, and
Color Link require a source-layer selector and a resident secondary image
on the GPU. Existing Matte and Composite nodes can already evaluate two
branches and provide a starting point for graph traversal. The current
single-image effect ABI's immutable input is the input to that effect
before its internal passes. Preserve that contract for existing packages.
A second-input contract needs explicit package capability admission and a
distinct texture binding. Save Timeline references with stable layer IDs
and graph references with typed connections. Evaluate both in the same
render target and time domain, reject dependency cycles that cross
effects and track mattes, and include both frame identities in cache
keys. Validate missing and disabled sources, transformed sources at full
and proxy resolutions, delete/undo, and GPU residency before calling the
first two-input effect supported.

Eyedropper Fill samples the configured point once on the GPU and fills
from that texel on the device. The Timeline check covers a translated
layer at full and proxy resolution. Polygon and star Radio Waves can
be timed with frequency, expansion, and stroke fade. Wave Warp defaults
to zero speed and supports phase keyframes and pinning. Colorama handles
input-channel phase, custom palette swatches, and color matching within
a single layer. Selective Color exposes nine CMYK groups. Camera Lens
Blur adds aperture shape and highlight controls, with depth-map inputs
still pending. The per-effect performance receipts are in
`out/local-test/effectcraft-catalog-{104,106,108,110}-benchmark.json`.

The December 9 signed Catalog 139 test app includes 139 effects added
over the course of this work. The catalog tracks 153 name matches and 15
related workflows against 308 reference entries. Name coverage does not
establish parameter or rendering parity.

- Source Composite blends the immutable original input of a contiguous GPU
  stack. A native regression verified Timeline and Node Editor results at full
  and half resolution. Other layers cannot be selected as its source yet.
- Color Key, Key Cleaner, Refine Soft Matte, Refine Hard Matte, and Line
  Removal cover spatial keying and repair. Temporal cleanup and neighbor-frame
  repair still require time-aware effect inputs.
- Auto Levels, Auto Contrast, Auto Color and Equalize use GPU histogram bins
  and transfer tables from the current effect-stack input. The focused Metal
  checks verify expected pixels, zero effect readback, and fresh histogram
  state when chained. Temporal smoothing and scene detection remain open.
- Median (Legacy) uses a fixed 3 × 3 selection network at its default radius.
  In the resident 4K benchmark it improved from 52.52 ms to 29.21 ms while
  preserving the exact output hash. The radius 2–3 full-window path still
  uses the more expensive sort.
- The Matte Layer node can apply a separate Image branch to an individual
  Layer contribution and return that contribution to its original Timeline
  Stack slot. The native regression covers full and half resolution and
  rejects using a Layer contribution on the matte-image socket.

The single-effect timings exclude image upload, final readback, and viewer
presentation. Receipts are under
`out/local-test/effectcraft-catalog-{115,117,119,123,134,137,139}-benchmark.json`.

### Catalog 141 performance follow-up

The initial signed Catalog 141 app included Warp and Gaussian Blur (Legacy).
The follow-up uses shared scanlines for Gaussian radii through 24 pixels and
retains the direct GPU algorithm for larger radii. Warp computes the inverse
map with an analytic Jacobian. Its floating-point iteration changes the
pixel hash, so compare independent reference samples instead of using exact
hash equality for that effect.

In the first before/after resident single-effect run on Apple M4, Gaussian
Blur (Legacy), radius 8 and both axes, went from 250.63 ms to 157.13 ms at 4K
and retained identical HD and 4K output hashes. Warp, Wave style with bend
35 and horizontal distortion 8, went from 208.06 ms to 198.15 ms. The runs
overlapped regression work, so these are provisional comparisons. They
exclude decode, final readback, and viewer presentation. Neither meets a
41.67 ms frame budget at 4K in this measurement.

### Catalog 144 panorama effects

VR Rotate Sphere, VR Sharpen and VR Chromatic Aberrations work on full
equirectangular frames in monoscopic, over/under and side-by-side layouts.
Each eye is sampled independently, with longitude wrapping and pole
reflection. Rotation supports tilt, pan, roll and their inverse. The
sharpen pass uses a bounded seam-aware kernel, and chromatic aberration
supports independent RGB shifts and an angular distance falloff. Partial
fields of view and alternate projections remain open.

The focused Metal cases check a quarter-turn and its inverse across a
stereo seam, a known sharpen result next to that seam, and channel-isolated
aberration. These are resident single-effect checks at small dimensions,
with separate HD and 4K benchmark receipts.

### Cartoon and Brush Strokes

Cartoon adds Fill, Edges, and Fill & Edges render modes. Its fixed-footprint
bilateral detail filter and edge width, softness, and opacity controls run
on the GPU. Brush Strokes adds art-directed angle, size, length, density,
randomness, blend, a seed, and four paint surfaces. Its sampling is bounded
to twelve taps per output pixel. Neither pass uses a CPU effect worker.

### Remaining catalog work by host requirement

| Host requirement | Effects it unlocks | Acceptance |
| --- | --- | --- |
| Explicit second source | Stack-positioned Set Matte, Difference Matte, Compound Blur, Compound Arithmetic, Displacement Map, Color Link | Save stable Timeline references and typed graph connections; validate cycles and independent frame identities; compare full and proxy on GPU. |
| Neighboring frames | Echo, Posterize Time, Temporal Blend, Time Difference, temporal cleanup | Resolve rational frame times, bound look-back and lifetime, include time samples in cache identity, and preserve cancellation. |
| Layer masks and geometry | Stroke, Scribble, Write-on, Puppet, Mesh Warp, Reshape | Reuse authored paths and meshes with keyframeable controls, preview overlays, and shared render paths. |
| Waveform samples | Audio Waveform, Audio Spectrum, higher-level audio effects | Supply deterministic time-aligned, channel-selected samples and verify framing and sample-window behavior. |
| Color configuration and LUT assets | OCIO display, look, file and color-space transforms | Validate configurations and supported transforms, cache GPU LUTs by content, provide independent color oracles. |
| Native particle and 3D scene features | Shatter, Particle Playground, Card Dance, Surface Fibers | Reuse scene/particle facilities where possible, verify synchronization, repeatability and memory budgets on real scenes. |

Catalog names and related workflows are counted in [the coverage checklist](EFFECTCRAFT-EFFECT-COVERAGE.md).

### Perspective effects

Bevel Alpha shades the existing alpha contour, while Bevel Edges shades
a border defined by the layer's own rectangle. Both preserve alpha. Radial
Shadow projects the source away from a layer-local light point, with
tint, source influence, softness, and shadow-only output. Shadow content
is clipped by the render target. Extent expansion and exact softness
parity remain open.

### Two-input Difference Matte

Difference Matte is available in the composition graph under Compositing.
Connect the original Image or Layer contribution to its first port and an
Image branch to Reference Image. The result can replace the primary layer's
contribution in Timeline Stack while the rest of the comp remains in its
usual order. The Inspector has Final Output, Source Only, and Matte Only
views, plus Matching Tolerance and Matching Softness.

Matching considers the largest straight RGB or alpha difference. Matching
pixels become transparent in Final Output. Matte Only shows the computed
weight in the source alpha. The production dispatch uses both resident
inputs and compares them in the shared target extent and at the same time.
Project saves preserve both connections and controls. This node does not
yet provide a Timeline effect-stack layer selector, a separate size policy,
or blur before comparison.

### Panorama filters and 4K timings

VR Blur uses a bounded, separable seam- and pole-aware kernel. VR De-Noise
supports a bilateral filter for random noise and a neighborhood median for
salt-and-pepper noise. VR Glow adds highlight threshold, tint and saturation
with an angular neighborhood. Each uses independent mono or stereo eyes.
The Metal fixtures check wrap through the equator and poles, speckle
suppression, glow across the seam and isolation between eyes.

The later Catalog 144 resident benchmark measured 4K Gaussian Blur (Legacy)
at 29.46 ms and Warp at 15.46 ms using the same settings and hashes as the
optimized run. These replace the earlier contended timings as the better
indication of steady-state performance. The resident 4K results for newer
effects were 13.12 ms for Cartoon, 16.32 ms for Brush Strokes, 16.40 ms
for Bevel Alpha, 20.92 ms for Bevel Edges and 22.05 ms for Radial Shadow.
Those timings do not include full-composition playback.

### Gradient Wipe node

Gradient Wipe has separate Source and Gradient Image ports. Completion,
softness and inversion use the luminance from that separate image on the
GPU, including when the primary value is a Timeline layer contribution.
Both operands use the graph's negotiated extent. The full and half
resolution fixture exercises a hard endpoint at 0% and 100% and partial
coverage from a guide with transparent and mid-gray regions.

This is a graph operation with saved controls. Per-node completion
keyframes, independent placement modes, and a Timeline Effects entry
with a layer selector remain open.

### Add Grain and Remove Grain

Add Grain includes six grain looks, seed, size, tonal ranges, monochrome
and optional animation. The default pattern is fixed across the timeline.
Remove Grain runs one bounded spatial pass with per-channel strength,
chroma suppression and a removed-detail view. The Metal cases check
a repeatable animated seed, preserved alpha, a constant-field identity,
and reduced amplitude of an isolated luminance speckle.

Matching grain from a second image, temporal noise analysis and the
reference app's film-stock and preview controls remain open.

### Color Grading

Color Grading combines white balance, exposure, contrast and tonal ranges
with creative saturation, vibrance, film fade and shadow/highlight tint.
The effect ships as one resident GPU pass. The focused test covers neutral
defaults, the linear gain at one stop of exposure, preserved alpha, and
linear-luma desaturation. Custom LUTs, HSL secondary, curves, color wheels
and vignette are outside this first grading pass.

### Basic 3D

Basic 3D adds a perspective transform in the layer's effect stack, with
Swivel, Tilt, Distance to Image, Specular Highlight and a wireframe view.
The ray/plane intersection works in layer-local coordinates. The focused
Metal fixture checks the identity, an edge-on refusal to sample, and the
inverse sample coordinates when the plane moves back one focal length.
The composition extent still clips the result.

### Displacement Map node

Displacement Map accepts an independent Image branch and retains the
primary Layer contribution when connected to Timeline Stack. Choose a
channel for each axis, enter signed maximum offsets, and optionally wrap
the source pixels at the composition edge. The renderer scales offsets
per axis for proxy resolution. Native validation covers full and half
resolution with an independent map, the Off channel, wrap on/off and
invalid channel refusal. This version uses the graph's shared extent.
Timeline effect-source selection, separate map placement and output
extent expansion remain open.

### Surface Spotlight and Page Curl

Surface Spotlight adds a point-directed cone with local origin/aim,
height, cone angle, edge softness, tint and Light Only output. The
reference effect's optional gel image is still pending. Page Curl adds
a cylindrical fold, front/underside views, corner presets, lighting and
paper tint. The fold operates inside the composition extent. Independent
back-page images and exact corner placement remain open.

### Posterize Time node

Posterize Time evaluates its input at the start of each frame-rate bucket.
It keeps the processed pixels resident and forwards them with the current
playhead time so downstream effects can still change within a held frame.
Rational bucket selection uses milliframe-rate precision. Nested sampled
branches keep separate caches, with retained caller textures counted
against the graph's GPU memory budget. A fixed frame rate is currently
saved with the node. Timeline stack placement and frame-rate keyframes
remain open.

### Time Difference

Time Difference compares a branch with itself or a second Image branch
at a signed composition-frame offset. The node clamps requests to the
composition frame range, processes both frames on the GPU and exposes
absolute or signed contrast plus alpha output modes. It reuses the
temporal frame fetch introduced by Posterize Time. Time offsets are in
whole composition frames. Timeline effect-stack integration and fractional
second offsets remain open.

### Echo and Temporal Blend

Echo samples up to eight additional frames at a signed interval and exposes
starting intensity, decay and seven combination modes. Temporal Blend averages
the current frame and up to eight frames on each side, normalizing at the
composition edges. Both run as graph nodes, including on layer contributions.
They stream samples into a GPU accumulator at 32-bit precision and quantize at
the final output. Requests outside the composition are omitted. Full and Half
resolution checks cover a moving solid, Echo's weighting, and Temporal Blend's
frame average and boundary normalization. Effect-stack placement, animated
parameters and a native motion blur toggle remain open.

A native graph benchmark on the M4 used a full-frame solid and synchronized
each result with Metal. The first Echo result included device and pipeline
initialization (6,000 ms). Warm medians over 11 distinct frames were 6.39 ms
for Echo and 21.73 ms for Temporal Blend at 1920×1080, and 24.97 ms for Echo
and 80.96 ms for Temporal Blend at 3840×2160. The first UHD results after initialization
took 24.88 ms and 77.23 ms respectively. The benchmark used one echo and
Temporal Blend's default seven samples. Readback verification took place
outside the timer. These measurements exclude interactive presentation and
do not establish 24 fps for the default 4K blend.

### Timewarp

Timewarp samples its input at a constant percentage speed or holds an
explicit source frame. Whole Frames uses the earlier source frame and Frame
Mix linearly interpolates adjacent premultiplied GPU frames. Sampling is
clamped to the composition endpoints, and downstream nodes retain current
playhead time. Native Full and Half regression fixtures check both methods.
Pixel Motion estimation, reverse with a configurable origin, animated speed,
and Timeline effect placement remain open.

### GPU channel nodes

Blend has crossfade, color, tint, darken and lighten for two resident
inputs. Compound Arithmetic adds 15 operators across RGB, ARGB and alpha,
with clipping, wrapping or range scaling and a blend back to the original.
Calculations extracts a channel, optionally layers a second extraction with
opacity and nine blend modes, and can preserve the primary layer's alpha.
These nodes preserve the primary Layer contribution when routed into
Timeline Stack. Inputs use the shared composition extent. Independent input
fitting, the remaining Calculations blend modes and direct Timeline
effect-stack placement remain open.

### Spherical noise, gradients and glitch

VR Fractal Noise samples a deterministic 3D noise field on an equirectangular
sphere and leaves it still until Evolution Speed is set or Evolution is
animated. VR Color Gradients blends up to eight color points over the sphere.
VR Digital Glitch adds seeded angular band shifts, color split, scanlines and
noise, with optional local targeting. The packages offer mono, over-under
and side-by-side inputs and use independent eye sampling. Partial spherical
projections and the reference's advanced evolution sub-controls remain open.

The Metal package harness measured warm submission plus completion medians
of 6.74 / 19.66 ms (Fractal Noise), 7.73 / 22.41 ms (Color Gradients), and
8.30 / 23.53 ms (Digital Glitch) at 1920×1080 / 3840×2160. Receipts are in
`out/gpu/effectcraft-vr-{fractal,gradients,glitch}-20261209.json`. This is
single-package processing, excluding presentation, source upload and final
readback.

### Palette Map, Glass Relief and Plastic Shading

Palette Map samples a line segment on the input and uses an image channel
to index the palette. It includes a bounded smoothing kernel, adjustable
phase and repeated color loops. Glass Relief refracts the source using its
local height-field normal. Plastic Shading adds colored diffuse, specular
and ambient shading with deterministic dust. Both use local channel
selection and preserve source alpha. Their external reference images,
scene-light integration and advanced shading models remain open.

Native checks used a known palette ramp and an independently calculated
lighting fixture. Warm Metal submission-plus-completion medians at
1920×1080 / 3840×2160 were 10.24 / 19.67 ms for Palette Map, 6.34 / 27.47 ms
for Glass Relief, and 6.63 / 16.45 ms for Plastic Shading. The receipt is
`out/gpu/effectcraft-relief-palette-20261209.json`. The benchmark excludes
transfer, interactive presentation and readback.

### Rainfall and Snowfall

The weather effects sample a bounded spatial neighborhood for each of three
depth layers. They derive motion from composition time, so scrubbing and
rendering a frame out of order reproduce the same seeded result. Controls
include density, size and variation, speed, wind, wiggle, depth, color and
compositing over the original or transparency. The density controls the
number of cells in the field. Exact particle counts, physical collision and
refraction of a separate input remain open.

Warm Metal submission-plus-completion medians at 1920×1080 / 3840×2160
were 7.92 / 20.76 ms for Rainfall and 7.61 / 20.87 ms for Snowfall. The
package-only receipt is `out/gpu/effectcraft-weather-20261209.json`.

### 3D Glasses

The Node Editor combines separate left and right Image branches into one
frame. It offers side-by-side, over-under, interlaced, five anaglyph modes
and Difference. The inspector switches eye order and adjusts convergence
and vertical alignment in authored pixels. The renderer scales alignment
offsets for proxy output. Native Full and Half checks verify packing,
eye order and Difference. A native full-resolution test checks scanline
interlace. Separate layer fitting, percent units and direct Timeline
effect placement remain open.

### Pixel Scatter and Ball Grid

Pixel Scatter gathers source colors into a bounded neighborhood of tiles.
Scatter, independent left/right skew, seeded phase and Composite/Add
controls define placement and overlaps. Its default is the original image.
Ball Grid samples source colors at grid cell centers and draws antialiased
discs with signed sphere shading. It has configurable spacing, size, seeded
scatter and Z rotation. Depth displacement and other axes are still open.
Native median submission plus completion times were 3.87 / 18.26 ms for
Pixel Scatter and 5.53 / 20.23 ms for Ball Grid at 1920×1080 / 3840×2160,
excluding upload, readback and display.

### VR projections

VR Plane to Sphere places a perspective image on part of a full
equirectangular panorama. Rotation, horizontal field of view, feather and
stereo disparity control its placement. VR Sphere to Plane extracts a
perspective view from an equirectangular frame, with independent
perspective and rotation controls. Mono and packed stereo share the
existing output dimensions. Cubemap and alternate projection formats
remain open. The production package harness measured warm HD / 4K medians
of 2.55 / 9.49 ms and 3.78 / 18.03 ms, respectively, excluding transfers
and interactive display. Receipt `out/gpu/effectcraft-vr-projections-20261209.json`.

### VR Converter, Compound Blur and Vector Blur

VR Converter handles equirectangular, one 3:2 cube atlas, perspective, and
fisheye in both directions. The cube atlas orders +X, −X, +Y, −Y, +Z, −Z from
left to right and top to bottom. Tests verify six independent face colors
and the circular fisheye boundary. Equirectangular-to-cube warm completion
medians were 6.24 ms at HD and 19.66 ms at 4K. Other cube conventions,
partial equirectangular frames and custom output sizing remain open.

Compound Blur modulates two resident separable passes from an optional
luminance guide. Vector Blur derives a sampling direction from the guide
channel or its spatial gradient. Both default to their primary input as
the guide, support preview scaling, and preserve layer provenance. The
128 px control ranges and fixed GPU tap budgets limit processing cost.
Independent input fitting, complete smoothing and direct layer effect
placement remain open.

### Water Ripples and Wave World

Water Ripples derives its time-sampled waves from a seed. It can refract
the source and add light highlights while preserving the source alpha.
Wave World emits an opaque or transparent-dry-area height map from two
analytic point producers. It has damping, speed, pre-roll, edge reflections
and a 2D contour preview. A separate ground layer and 3D wireframe are
outside this implementation. Warm Metal package medians at HD / 4K were
8.12 / 22.64 ms for Water Ripples and 4.86 / 17.65 ms for Wave World.

### Bubbles and Starfield

Bubbles uses a seeded spatial layout with rise and wobble. It draws
liquid or metal reflections, supports five shading styles, and can
refract the source or render on transparency. Starfield samples source
colors across four perspective depth bands and offers explicit scatter,
speed, phase, spacing and size controls. Warm Metal package medians at
HD / 4K were 7.25 / 24.29 ms for Bubbles and 4.50 / 17.27 ms for
Starfield, outside source transfer and interactive presentation.

### Surface Fibers and Card Wipe

Surface Fibers grows tapered strands from seeded roots on nontransparent
source pixels. An early rejection checks the maximum reach of each strand
before computing hashes. The optimized HD and 4K benchmark image hashes
matched the earlier shader exactly. At 4K, warm completion fell from
42.71 ms to 37.07 ms. HD measured 15.91 ms in the combined run compared
with 13.87 ms in the earlier standalone run.

Card Wipe rotates rectangular tiles to transparency with an adjustable
perspective, duration, axis and seeded or directional ordering. Tests
verified exact endpoints, untouched pixels, reverse tile order and the
width of a partly rotated card. Warm completion measured 3.97 ms at HD
and 17.12 ms at 4K on the M4. The timings exclude transfers and live
viewer presentation. See `out/gpu/effectcraft-card-fibers-20261209.json`.

### Cylinder Wrap, Sphere Wrap and Bezier Warp

Cylinder Wrap and Sphere Wrap inverse-map the source onto finite shaded
surfaces. They support XYZ rotation, inside/outside rendering and
premultiplied alpha. The cylinder is uncapped, and rotation order is
fixed. Native checks cover separate sides, alpha compositing, and the
different silhouettes of the two geometries. Warm HD / 4K completion
medians were 3.69 / 18.38 ms and 3.21 / 15.19 ms, respectively.

Bezier Warp uses four cubic boundaries controlled by four vertices and
eight tangents. A bounded inverse solve samples premultiplied source
pixels on the GPU. A ramp fixture verifies the default identity and a
sample under the exact cubic edge. Folded patches and on-canvas point
editing are outside this implementation. Warm HD / 4K completion
medians were 5.46 / 17.13 ms with both top tangents shifted.
See `out/gpu/effectcraft-surfaces-bezier-20261209.json`. These
measurements exclude transfers and live viewer presentation.

### Organic Displacement

Organic Displacement creates a height field from a source channel, applies
a bounded two-axis softening pass, and uses its slope to shade and refract
the source. A resident Metal fixture verifies the cutout threshold,
preservation of source alpha and the fully clear endpoint. Warm dispatch
and completion measured 7.60 ms at HD and 22.90 ms at 4K, excluding
transfers and viewer presentation. See
`out/gpu/effectcraft-organic-displacement-20261209.json`.

### Detail-preserving Upscale and Color Profile Converter

Detail-preserving Upscale magnifies within the current effect bounds.
It has cubic reconstruction with a local anti-ringing clamp, bilinear
or cubic alpha, and optional separable denoise. The default 100% is
identity. The measured 200% case with denoise off used one GPU pass,
with warm HD / 4K medians of 4.26 / 16.92 ms. A native fixture checks
pixel positions and premultiplied alpha. Output resizing is open.

Color Profile Converter maps built-in D65 gamuts with independently
selectable transfer curves. The matrices follow the
[W3C CSS Color 4 conversion reference](https://www.w3.org/TR/css-color-4/#color-conversion-code).
Tests check linear sRGB red in Display P3, the reverse round trip, neutral
gray, sRGB decoding, and alpha. The benchmark transforms linear sRGB to
encoded Display P3 with 4.74 / 15.50 ms warm HD / 4K completion. This
is a pixel effect and leaves the project's working-space metadata alone.
ICC files, ACES and OCIO configuration are open.

### Texturize

Texturize accepts a primary image or live timeline layer contribution and
an optional independent texture image in the composition graph. It uses
the texture's luminance gradient to shade the primary image. The source
alpha is preserved and bypass is exact if the guide is disconnected or
contrast is zero. A native fixture verifies the expected pixel value on a
texture boundary, the unconnected case and invalid settings rejection.
HD / 4K warm completion for the two-source graph measured
5.63 / 21.15 ms on the M4, excluding final readback
and interactive presentation. Direct Timeline effect placement, placement
modes and the reference Gaussian filter remain open.

### Screen Key and Environment Map

Screen Key extracts a matte from the dominant channel of a chosen screen
color. It supports source and matte views, threshold diagnostics, despill,
and optional preblur and matte edge controls. The basic case skips the
two spatial passes. Warm HD / 4K completion for the two-pass basic case
was 4.93 / 18.63 ms. Native tests cover green suppression, partial alpha,
foreground preservation, diagnostic mode and source bypass.

Environment Map reflects an independent full-composition environment
image, falling back to the primary input for self-reflection when the
second input is empty. Spherical, mirror-ball and vertical-cross mapping
are supported. The GPU samples a local height gradient, preserves primary
alpha and offers horizontal pan and bilinear filtering. Native checks
cover reflected color, pan and out-of-range mapping validation. The
two-source warm HD / 4K completion medians were 6.55 /
22.33 ms. No transfer or live viewer time is included.

### Timecode and Numbers

Timecode draws a compact seven-segment burn-in on the GPU. Select
non-drop timecode or frame numbers and set the frame rate and starting
frame explicitly. Text and box colors are independent, and the overlay
can render over source pixels or transparency. Metal median for the
tested HD / 4K configuration was 7.42 / 21.42 ms. Native checks verify the
advancing frame digits, starting-frame offset, and compositing.

Numbers uses the same style for a keyframeable signed decimal value, with
leading zeros, tracking, and optional seeded random updates at an explicit
rate. A native fixture checks the decimal, negative sign and transparent
output. Warm HD / 4K completion measured 5.66 /
18.00 ms. Neither measurement includes interactive viewer time.

### Write-on

Write-on keeps the animated Brush Position history through layer and graph
evaluation. It packs at most 64 scalar coordinate samples and rasterizes
a continuous stroke on the GPU. Stroke Length zero retains the full
history. Positive lengths paint only the recent part of the movement.
The M4 resident benchmark uses 64 points along a moving brush with warm
HD / 4K completion medians of 6.08 / 14.72 ms. A native fixture checks
stroke endpoints, accumulated history, transparent background and a
recent-only stroke. Viewer brush handles and per-dab size/opacity history
remain open.

### Paint Beads

Paint Beads draws a shaded cluster of up to 32 seeded hemispheres. Brush
position, radius, lighting and wobble are exposed, and the result can be
a transparent overlay. Native checks cover brush position, exact static
output with zero wobble, repeatable motion and pass-through at zero
density. Warm Metal dispatch and completion were 10.17 ms at HD
and 25.69 ms at 4K, excluding presentation. See
`out/gpu/effectcraft-paint-beads-20261209.json`.

### Color Link

Color Link reduces an optional guide image to an alpha-weighted mean on
the GPU. Normal, Multiply and Screen mix that color over the primary
input while retaining primary alpha. The primary image is used for
self-sampling when the guide is disconnected. Native tests check the
three blend modes, bypass, alpha and the exact reduction/output extents.
Warm completion for the two-source HD / 4K graph measured 12.90 /
29.69 ms on the M4. No pixel or reduction buffer is read back by the node.
