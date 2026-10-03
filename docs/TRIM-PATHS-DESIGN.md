# Trim Paths design

> **Implementation status (2026-10-03):** The bounded `path-strokes.v1`
> implementation is present: open-path strokes, animated Trim start/end/offset,
> and start/end taper are validated, evaluated, rendered, and covered by
> `tests/path_strokes.rs`. This document retains design history and constraints;
> it should not be read as saying the initial implementation is still pending.
> Multiple contours, animated path vertices, transform-aware subdivision, GPU
> parity, and native UI/release acceptance are not established. See the
> [implementation audit](IMPLEMENTATION-AUDIT-2026-10-03.md#3d-animation-paths-and-effects).

**Status:** Initial CPU implementation in progress. `path-strokes.v1` adds a
single versioned source path plus per-layer stroke/fill/trim/taper style; old
shape data stays on its legacy render path. Geometry, authoring, persistence,
and initial software-raster tests are implemented. Timeline channel listing
is wired to the ordinary keyframe workflow. Headless Pen tests cover opt-in
creation, shared-source conversion, undo/redo, and save/reopen; native UI
appearance and release validation remain.

## Implemented V1 contract

`ProjectItem.pathGeometry` stores one contour of cubic anchors and handles;
`Layer.pathStyle` stores per-instance appearance and animated numeric values.
Both require `path-strokes.v1`. The contour may be open or closed; multiple
contours and path-vertex animation are not supported. Existing projects are
not auto-converted. Explicit Pen-tool conversion creates a unique source so
other shared instances are not silently changed. New open paths default to no
fill and a 2 px round stroke; closed paths default to fill and no stroke.

Trim clips the stroke geometrically using the adaptive arc-length table and
leaves a closed fill untouched. Taper is a linear width profile along the
visible trimmed stroke; start/end lengths are percentages and their overlap is
scaled proportionally. Separate start/end tip widths are percentages of base
width. Rasterization is CPU-only, 4× supersampled, and currently uses
spatially binned local segment distances with max-coverage union semantics.
It rejects excess work with `LIMIT_EXCEEDED` rather than silently truncating.
The active caps are 4097 flattened vertices, 2,000,000 spatial-bin entries,
and 4,000,000 tested pixel/segment pairs. Under nonuniform/sheared transforms,
the arc table tolerance remains in local path coordinates; transform-aware
subdivision refinement is future work.

Current targeted results: `tests/path_strokes.rs` 10/10 and Studio
`pen::tests` 11/11 pass. Coverage includes track sampling/save-reopen/undo,
effect/opacity, ordinary 1080p rasterization, prompt complexity-limit
rejection, and authoring/conversion undo. Full project validation remains
pending. GPU parity and native UI appearance have not been verified.

## Pre-implementation audit (historical)

The following audit describes the legacy `Shape` workflow before
`path-strokes.v1`. That legacy shape model remains closed/fill-oriented; the
new opt-in path source is a separate versioned model.

`document::Shape` contains only a `kind` and point list. A Bezier shape is one
closed contour represented by triples of anchor, incoming handle, and outgoing
handle points. Validation requires at least two triples and a multiple of
three. Both `bezier::polygon` and `vector_coverage::path` connect the final
segment back to the first; `vector_coverage` closes the path and rasterizes its
fill. There is no open flag, contour list, generic line width, cap, or join in
the shape schema, and authored path control points have no keyframe track.
Generic shape coverage is fill/clipping; text's SVG stroke width is separate
and does not provide a reusable shape stroke renderer. Existing generic
numeric `Track`s can animate modifier parameters, but they do not animate
Bezier vertices.

The existing ordered `Layer.modifiers` stack is versioned, animated through
existing `Track`s, and expanded by `render::at_time_unquantized` before layer
rasterization. Its current kinds (`array`, `transform`, `drift`, `wiggle`)
produce instance transforms and opacity. It has no path-geometry operation.
Appending Trim Paths to that stack without defining where path geometry is
modified relative to local geometry, transforms, and instancing would leave
order ambiguous.

Existing shape rendering is CPU-side: `gpu::supports` rejects layers with
shapes or masks. The CPU renderer rasterizes shape/mask coverage via
`vector_coverage`; it does not tessellate generic stroke outlines. There is no
existing variable-width stroke path to reuse or claim CPU/GPU parity for.
Exports which use the shared renderer should consume the same generated
geometry; a separate UI-only stroke or alpha fade is not an implementation.

Current code: [`src/document.rs`](../src/document.rs),
[`src/bezier.rs`](../src/bezier.rs), [`src/vector_coverage.rs`](../src/vector_coverage.rs),
[`src/render.rs`](../src/render.rs), [`src/modifiers.rs`](../src/modifiers.rs),
[`src/evaluate.rs`](../src/evaluate.rs), and [`src/gpu.rs`](../src/gpu.rs).

## V1 feature boundary

Trim Paths is a nondestructive animated operation on a shape layer's authored
Bezier path. It measures path arc length and selects geometric path segments;
it does not crop the rendered image or fade pixels at the ends. The authored
path remains unchanged. Full-path defaults preserve current fill output
exactly, and layers without an explicitly enabled path stroke keep their
existing rendering.

Use **Start** and **End** percentages in `[0, 100]`, defaulting to `0` and
`100`, plus **Offset** in degrees, defaulting to `0`. Sample all three through
the existing keyframe evaluator at the exact composition `Time`. Percentage
distance is measured on an adaptively flattened cubic path with a documented
error tolerance and cumulative arc-length table, not the cubic parameter `t`
and not a fixed number of steps per segment. Offset shifts the measured window
by `Offset / 360` of total path length in authored traversal direction.

For a closed contour, `Start == End` is empty; a full `0..100` range is the
whole closed path; and a range with `Start > End` wraps through the seam.
Offset is modulo the contour length. A visible segment which crosses the
closed seam remains connected there; only its trim boundaries are endpoints.
For an open contour, `Start >= End` is empty, and offset shifts the interval
along the contour while clamping it to the path endpoints rather than wrapping.
Define and test exact endpoint inclusion so frame-boundary animation is stable.

V1 has one open or closed contour in its separate versioned path-geometry
source. Multiple contours require a later schema version and must define
whether trim traverses concatenated paths or applies per contour.

### Fill and stroke behavior

Trim Paths initially affects only the path's stroke. The original closed fill
remains the original closed fill for partial and empty stroke ranges; a partial
path is never implicitly closed into a wedge for filling. Any later “trim
fill” option must be explicit and separately specified. This keeps the
existing shape-fill contract independent from animated line drawing.

`PathStyleV1` explicitly stores base width, optional linear color, cap, join,
and miter limit. Legacy shapes without this feature retain their existing fill
output. The CPU rasterizer supports butt, round, and square caps; round,
bevel, and bounded-miter joins. Self-crossing taper branches combine by
maximum local coverage rather than allowing a narrow branch to erase a wider
one.

## Variable-width taper

Add independent **Start Length** and **End Length** percentages, each
measured over the visible trimmed stroke, plus independent **Start Tip Width**
and **End Tip Width** percentages of base stroke width. Both lengths default to zero, so the stroke is uniformly
wide and existing full-path output is unchanged. A nonzero taper interpolates
geometric width from the base width to `base_width * tip_width / 100` at its
respective visible endpoint. A simple linear profile is the first acceptance
target; add an ease/profile curve only after the tessellator and track schema
have independent reference tests. These values are independently keyframeable
through the existing composition-time track model.

Measure tapers on the visible segment after trimming. This makes an animated
End produce a pointed draw-on tip by default. If start/end taper ranges
overlap, scale their lengths proportionally so their sum is exactly the
visible arc length; both endpoint rules then meet deterministically. A zero
taper length means uniform width right up to that endpoint. A zero tip width
ends at a geometric point. A zero-length visible segment emits no stroke.
Closed, untrimmed paths have no endpoints and therefore no endpoint taper;
trimmed closed loops have two trim endpoints and taper there. Seam-crossing
trimmed loops keep the seam connected and apply taper only at the actual trim
boundaries.

Taper is an outline-width calculation, never an alpha gradient. Tessellate the
variable-width outline in local path geometry and then apply the established
layer transform/parent/instance rendering. Path modifier ordering must be
explicit: evaluate authored path animation, apply path modifiers in authored
stack order, construct the stroke outline, then apply layer transforms and
existing instance modifiers before rasterization. If the implementation
chooses a different order, it must document and test it with nonuniform scale
and animated transforms. Do not smuggle path operations into the current
transform-only instance evaluator without extending its semantics.

## Editing, animation, and compatibility

Expose Trim Paths and taper in the shared shape-layer Properties and timeline
keyframe workflow. The parameter channels are Start, End, Offset, Start
Length, End Length, and Tip Width. Use the existing `Track` sampling and
validated document command/undo path; do not create a second keyframe model.
The defaults are exactly full range, zero offset, zero taper, and disabled
stroke, preserving existing shape pixels. Editing creates ordinary
undoable document commands; undo restores both geometry settings and tracks.
Keyframe the Trim/Taper parameters with current tracks; path vertex animation
remains unsupported unless a path-geometry keyframe model is designed.

The legacy `Shape` schema remains strict and closed-only. `path-strokes.v1`
is the explicit opt-in schema for path geometry and per-layer stroke/trim
style; old documents are not silently migrated and keep their legacy render.
Readers that do not understand the feature must reject the required feature.

The arc-length utility may later serve Curve particle emitters, but Trim Paths
and particles remain distinct features, data models, and acceptance gates.
Share only tested geometry math; do not couple their schema or cache state.

## Remaining acceptance

1. Add direct persisted tests for path editing, undo, and keyframe sampling;
   verify the new path controls in native Studio.
2. Verify mask/roto, parenting and extended layer effects with path sources;
   keep old legacy-shape pixel parity.
3. Test empty/offscreen paths, closed-seam trim and taper, transforms, and
   raster work limits. Arc subdivision is measured in local coordinates and
   still needs transform-aware refinement under extreme scale/shear.
4. Run complete project validation, export parity, playback/scrubbing, and
   release review. GPU parity remains unsupported until a matching outline
   implementation passes dedicated pixel tests.

The pure geometry utility and versioned CPU renderer are now present. Remaining
work is to complete timeline exposure, verify shared layer-effect/opacity and
mask behavior, exercise ordinary 1080p and explicit complexity rejection,
verify undo and native Pen controls, and run the project validator before
calling V1 complete. GPU parity remains a separate acceptance gate.

## Open decisions

- Whether Trim Paths is a dedicated path-modifier stack or a typed geometry
  operation in the existing `Layer.modifiers` sequence. Existing modifiers
  are transform/instance expansion; ordering with path evaluation must be
  settled before serialization.
- Whether the initial modifier accepts only Bezier paths or also polygon,
  ellipse, and rectangle shapes through a deterministic conversion.
- Exact default stroke style and layer-color behavior for new opt-in strokes.
- Whether closed ranges with `Start > End` wrap, and whether a separate
  explicit full-loop value is needed if equal endpoints are ever used as a
  full-loop convenience. This proposal chooses equal as empty and `0..100` as
  full.
- The adaptive flattening tolerance, self-intersection policy, miter limit,
  and maximum tessellated outline vertices per path.
- Versioned schema/feature name and old-reader behavior for path strokes,
  taper controls, and open/multiple contours.
- When GPU support is warranted and the pixel tolerance expected for the
  geometric outline.
