# Particle system design

> **Implementation status (updated 2026-10-05):** This document mixes original design
> intent with later implementation details. The source now has a usable,
> bounded particle effect path, including seeded point/field/image/precomp/curve
> emission, sprite sources, appearance variation, and project-associated bake
> and freeze for supported layer effects. It is not a full Particular-equivalent
> system: graph-node bake references, bound graph emitters, full 3D/camera
> integration, and some advanced force/appearance controls remain unsupported.
> Particle System v2 Continuous Rate now has a bounded Hold/Linear Timeline
> track; animated-rate bake integration is not established. The Oct 5 CPU/GPU
> validation passed, but this source snapshot has no current-source live UI
> acceptance. Details and exact evidence are in the
> [implementation audit](IMPLEMENTATION-AUDIT-2026-10-03.md#3d-animation-paths-and-effects).

**Status:** Deterministic point/box simulation v1/v2, analytic-state bake and
freeze, host-resolved image/precomp appearance sprites, same-composition Curve
and Image emitters, fixed/source-time precomp emission, and direct-image
one-particle-per-eligible-pixel bursts are implemented. Static appearance
variation and normalized over-life size, opacity, and RGB multiplier curves
are implemented for the layer renderer and unbound point/box graph effects.
Bound graph emitters and graph-node bake references remain unsupported. Forces,
3D camera/depth integration, precomp literal-pixel bursts, and animated
appearance curves remain planned.

## Current state

Older projects without a particle-system marker retain the legacy evaluator
and defaults: count 80, size 3 px, speed 40 px/s, and seed 1. The opt-in system
uses numeric parameters for simulation and typed optional sprite/bake fields
in the strict project schema. Layer effects and the supported external worker
share deterministic birth IDs and rendering semantics.

The existing effect now has a separate opt-in **Particle System** mode stored
in numeric params as `particle_system_version: 1`. Older documents with no
marker retain the original evaluator and defaults. V1 supports a point or 2D
box emitter, continuous particles-per-second emission over a half-open seconds
range or an exact-count burst at a seconds value, fixed lifetime, constant XY
velocity, seed, and antialiased white round sprites. Coordinates and velocity
use canvas pixels and pixels per second. The effect replaces its incoming
image with the generated transparent particle image; in legacy mode the input
alpha mask continues to shape the old particles. Layer effects and graph
effect nodes use the same evaluator. The external persistent worker implements
the same opt-in parameters and deterministic SplitMix-derived birth sampling.

V2 snapshots simulation-driving tracks at birth and preserves stable IDs
across seeks. The original design-stage limitation below predates the bounded
Timeline rate-key authoring follow-up described at the end of this document.
The sidecar stores compact analytic birth state, not rendered
frames; it is versioned, SHA-256 checked, cancellable, written atomically, and
managed during Collect/Save As. V1 baking rejects animated simulation drivers;
v2 bakes use its documented birth-snapshot semantics. Layer effects expose
Bake, Freeze/Use Baked, Re-bake, and Clear.

Appearance supports a round dot, a host-resolved image sprite, or a
host-rendered precomposition sprite. Precomp playback provides fixed, seeded
random per-particle, sequential per-birth, and age-relative loop/hold modes.
The host renders unique selected source frames into a bounded atlas. It checks
dependency cycles and frame/pixel limits before dispatch; workers receive
pixels, not project paths. Frozen positions retain particle identity for
sprite selection. Graph-node bake references remain unsupported and are
rejected. The current renderer rejects excessive raster work instead of
silently omitting particles.

This remains a bounded 2D system, not full particle-system parity. A 2D box
does not claim volume emission. Curve placement is now an opt-in layer-only
emitter bound to a same-composition path layer. It samples the existing cubic
path by arc length in composition space, resolves animated source/parent
transforms at each birth, and supports Even or Seeded Random placement over a
normalized interval plus tangent-aligned initial speed. The worker receives
only host-resolved positions and must advertise `particle-position-input.v1`.
The static Image emitter binds a same-composition image layer and samples its
raw alpha-weighted pixel centers at birth. It also supports a direct-image
only, burst-only mode that emits exactly one particle at each pixel whose alpha
is greater than the authored threshold (inclusive threshold range 0..1).
Threshold 1 therefore creates an empty burst. The host counts eligible pixels
before allocating states and rejects more than 100,000; it never truncates.
Per-pixel emission is not yet supported for precomposition sources. Both modes
apply source-layer and parent transforms at that birth time; source visibility
does not affect sampling. The source layer's effects, opacity, and matte do not
participate. The host checks dimensions and file budgets, decodes and
fingerprints the file, then sends only resolved particle positions to a worker.
Image and precomp emitter bindings
are layer-effect-only; graph-node bindings remain rejected. A precomp emitter
renders its source composition at a fixed frame or maps each birth
through the source layer's canonical time mapping. Out-of-range times and
fully transparent frames omit only those births, without renumbering IDs;
frames do not loop implicitly. Frames are grouped by exact rational time and
bounded to 64 unique frames and 32 million source pixels per request. Source
dependency fingerprints include nested compositions, graph extensions,
referenced media content, and source/parent transforms. The binding currently
applies to layer effects only; graph-node emitters remain rejected. Fingerprint
work is bounded to 128 MiB per referenced media file and 512 MiB total per
dependency closure; larger sources currently fail with an explicit diagnostic.
The UI
labels rate and burst timing in seconds because the effect image API carries
rational time but not integer frame-rate metadata.

To open a visual example, use
[`examples/particle-system-v1-demo.aetherflow.json`](../examples/particle-system-v1-demo.aetherflow.json).
Its reference render is
[`examples/particle-system-v1-demo.aetherflow.png`](../examples/particle-system-v1-demo.aetherflow.png).
Regenerate both with
`bash tools/cargo.sh run --example generate_particle_system_demo`.

Layer effects and graph effect nodes both use the shared `Effect` type and
invoke the same live evaluator. Unbound point/box particles can use static
appearance and over-life curves in either route. Source-bound image, precomp,
and Curve emitters still require a layer context and are rejected on graph
nodes; graph-node bake references are also explicitly unsupported. Particle
settings are available in shared effect properties, including workflow
authoring. Over-life channels use the shared curve editing interaction with
multiplier identity at 1. The separate Rendering controls and time-animated
over-life keys remain future work.
The editor exposes static size, rotation, and linear RGB variation plus
normalized-age size, opacity, and linear RGB multiplier curves. Over-life
curves have 2–10 ordered finite points with endpoints at age 0 and 1; identity
is value 1, RGB/size curve output is bounded through 16, and opacity is 0–1.
This version stores static keys only; keys are not yet independently animated
over composition time. The explicit worker capability carries a versioned
six-float resolved sample; without these optional fields the historical pixel
path remains unchanged.

Relevant current code: [`src/effects.rs`](../src/effects.rs),
[`src/document.rs`](../src/document.rs), [`src/node_graph.rs`](../src/node_graph.rs),
[`src/plugin_api.rs`](../src/plugin_api.rs), and the current external reference
worker at `examples/plugins/external-builtin-particles/`.

## Shared model and units

The eventual target presents five editor sections in the same order
everywhere: **Emitter**, **Particle**, **Motion**, **Appearance over Life**, and
**Rendering**. A particle effect has one canonical configuration and live
evaluator shared by the timeline and node interfaces. Preserve the existing
legacy evaluator and defaults; do not silently reinterpret old `particles`
documents. The implemented v1/v2 parameters use the existing numeric map with
explicit opt-in, while sprite and bake references use strict typed fields and
feature markers.

Use these units consistently in the implemented slice and future extensions:

| Value | Unit |
| --- | --- |
| 2D position and size | Composition canvas pixels |
| 3D position and size | The existing scene's world units |
| Rotation | Degrees |
| Speed | Units per second |
| Lifetime | Seconds |
| Continuous rate | Particles per second |
| Burst time | Composition seconds in v1; integer frame requires a timebase-aware API |

Composition time is authoritative. Emission and age calculations must use the
composition timebase and stable birth ordinals, not repeated floating-point
addition or the order in which frames were requested.

## Emission and deterministic identity

Emission timing is independent of emitter geometry. Support continuous
emission with an explicit particles-per-second rate and composition-time start
and end, plus bursts with an exact count at an exact composition frame. Use a
visible integer seed. Derive each birth ID from the seed, emitter identity,
emission event, and particle ordinal. Derive each random property from that
birth ID and a stable property channel. Adding a property or evaluating frames
in a different order must not change existing random values.

Emitter geometry is a separate choice:

- **Point** emits at a position.
- **Box** emits within authored bounds. A volume uses XYZ center, size, and
  orientation; a 2D box uses composition-space bounds.
- **Image** samples eligible alpha-bearing pixels from an explicitly chosen
  image or precomp frame at the particle's birth time, weighted by alpha. The
  source time is explicit and deterministic.
- **Curve** references existing authored 2D shape or mask geometry through a
  stable layer/shape binding; it does not embed a second path editor. The
  current project shape model includes Bezier geometry, but current shape
  rendering treats it as a closed shape. Reuse it for curve emission only
  after auditing open/closed contour and animation semantics; add no claim of
  3D curve support until a real shared 3D geometry API is identified.

Curve emission uses arc length, not raw Bezier parameter `t`, so uneven
segments do not cluster particles. The implemented first slice supports a
same-composition path-layer binding, Even or seeded-random placement over a
normalized start/end range, and tangent-aligned initial speed added to XY
velocity. It measures transformed cubic controls in composition space and
samples animated source and parent transforms at each birth. Source geometry,
transform ancestry, animation tracks, and Curve settings contribute to the
bake binding fingerprint. Missing or degenerate paths return a visible
render/bake error; they never silently fall back to point emission. Curve
source visibility does not affect sampling. Curve bindings are currently
layer-effect-only; graph-node bindings are rejected. Lateral width/jitter,
orientation, shape/mask adapters beyond canonical path items, and a particle
following a curve after birth remain future features.

The implemented Image emitter supports alpha-weighted source sampling and an
explicit one-particle-per-eligible-pixel burst for direct images. The latter
counts eligible source pixels and rejects counts above its visible 100,000
particle budget before creating particle states; there is no silent cap.
Precomposition emitters currently support alpha-weighted sampling only.

## Proposed birth-time appearance variation (not implemented)

Add size, rotation, and color variation as one separately versioned appearance
feature. Absence of the feature and default-valued controls must preserve the
current output pixels exactly. Sample each property from an independent,
fixed-tag deterministic channel keyed by the stable particle birth ID; adding
or reordering appearance controls must not change emission placement or other
property samples. V2 samples and stores these values with the birth snapshot,
and bake serialization must preserve them rather than reevaluating current
effect parameters during playback.

Size is a bounded multiplier around the existing sprite-size parameter, with
nonnegative finite endpoints and a hard maximum that participates in the
existing raster-work preflight. Rotation is measured in degrees. It rotates
image/precomposition sprites around their center, with the sampling bounds
expanded to include the rotated rectangle before rasterization; round particle
dots are rotationally invariant. Color endpoints are linear RGB multipliers
applied to the existing dot/sprite color. Preserve the original sprite alpha
and premultiplied-alpha contract; this initial feature does not vary opacity.
For HDR renders, follow the existing HDR channel policy and avoid clamping
linear RGB values prematurely.

The external worker must implement the same sampled values through a versioned
capability and bounded request fields. If an enabled worker lacks that
capability, return a clear unsupported-worker error rather than silently
dropping variation or falling back to a different renderer. Add tests for
default pixel identity, independent RNG channels, stable out-of-order seeks,
size and raster-budget limits, rotated non-square sprite bounds, linear tint
with preserved alpha, host/worker parity, and baked/live parity before exposing
the controls. Lifetime and speed variation remain separate future work because
they affect live-particle intervals and lifetime-envelope/bake semantics.

Every emitter mode must expose its sampling frame/time policy. No mode should
depend on whichever source frame happened to be rendered most recently.

## Particle values and motion

Each birth may receive seeded variation for size, color, rotation, lifetime,
and speed. Keep this birth-time variation distinct from animated values over
the particle's life. Over-life controls are explicit normalized-age curves,
with independent curves for size, opacity, color, and any later-supported
properties. Define endpoints and interpolation behavior in the schema and
reference evaluator before adding UI.

The first motion model is 2D canvas-space motion. A 3D volume or 3D path is
supported only when particles use the application's real shared camera,
depth, and scene-unit integration. Do not present XYZ emission in an isolated
2D effect as a 3D particle system. Forces, turbulence, collision, and
inter-particle behavior are later features that need their own bounded,
deterministic design.

## Rendering and source references

Emitter sampling and sprite choice are independent. Rendering supports:

- built-in geometric sprites;
- a host-resolved image sprite;
- a host-resolved precomp sprite.

Precomp sprites require explicit source FPS and frame range, and one of four
per-particle playback modes: fixed frame; seeded random frame chosen once at
birth; sequential frame chosen from birth ordinal; or an age-relative animated
clip with explicit loop or hold behavior. Do not add hidden time remapping.
Detect precomp-reference cycles before evaluation and report the cycle rather
than recursing or returning a partial frame.

Documents store typed asset/composition bindings, never arbitrary worker file
paths. The host resolves the binding, checks revisions and cycles, decodes the
required pixels, and passes bounded pixel data to a worker if one is used. A
particle worker must not receive general filesystem or network permissions.
Color, alpha, and precision follow the existing renderer's declared image
contract; sprite blending must preserve premultiplied alpha and HDR behavior
where the input path supports it.

## Simulation bake, freeze, and cache invalidation

Simulation state caching is distinct from final rendered-frame caching. A
project-managed bake sidecar stores versioned particle state and enough
checkpoints for deterministic seeking over the selected work area or a custom
range. Keep this data out of the main project JSON. Reference it with a
portable project-relative path, checksum, format version, and source identity.
Save As stages and validates sidecars referenced by the current document and
rebases those references, including matching Undo/Redo snapshots, only after
the project save succeeds. This metadata rebase does not collect unrelated
media or distinct historical bakes that are absent from the current document.
The current **Clear** action removes the document's bake reference; it does not
delete the orphaned cache file. Safe ownership-aware orphan cleanup remains
unfinished. The broader cache-collection and cleanup behavior below remains a
design requirement, not a claim about the current implementation.

Expose **Bake Simulation** with progress and cancellation, **Freeze / Use
Baked**, **Re-bake**, and **Clear**. Freeze explicitly selects a compatible
bake. If a simulation-driving value changes, keep the old bake intact, mark it
stale, and offer Re-bake; never silently mix old state with live settings.
Live evaluation may be chosen explicitly. A missing, corrupt, or incompatible
bake must show a visible state and an actionable live/re-bake choice, not
pretend that the frozen result is available. Write a bake atomically with a
checksum and bounded disk budget; cancellation or write failure leaves the
previous valid bake untouched.

The simulation cache key includes the particle algorithm/version, seed,
emission and motion settings, life curves, composition timebase, bake range,
and fingerprints/revisions of every source that influences emission or
particle state. Camera and color changes should invalidate final frame renders
but may reuse particle state when the selected simulation model proves they do
not affect motion or emission. Keep the dependency split explicit rather than
using one broad cache key for simulation and rendering.

The normal preview/RAM/disk frame cache still renders the selected particle
state at requested frames; a simulation bake is not a movie/render cache and
does not imply that cached pixels are available.

## Compatibility and schema decisions

The current `Effect` schema remains strict. The implemented system uses an
explicit `particle_system_version` marker while retaining legacy `particles`
documents unchanged; `particle-sprites.v1` and `particle-bake.v1` feature
markers make older-reader behavior explicit. Unknown fields and unsupported
bake bindings are rejected rather than silently ignored. Further schema
expansion requires deterministic migration fixtures.

Changes use the existing validated document-command and undo workflow. Undo
must restore the prior particle settings and bake reference. Bake file creation
and replacement are transactional with project metadata, so undo, cancellation,
or failed writes cannot strand an unowned partial cache.

## Staged implementation and acceptance

Each stage adds an independent reference implementation and adversarial
fixtures before UI exposure. All tests include out-of-order seeks, repeated
time requests, project save/reload, host/reference parity, alpha/HDR behavior
where applicable, memory limits, cancellation, and a labeled rendered review
fixture.

1. **Deterministic emission and live 2D core — implemented.** Event-time/count
   math, stable birth IDs and random channels, point/box geometry, v2
   birth-time snapshots, bounded seeking, analytic-state bakes, and legacy
   migration behavior have tests. Continued acceptance includes exact
   boundaries, backward seeks, seeded repeatability, range clipping, and caps.
2. **Appearance sprites and bounded emitters — image/precomp appearance sprites,
   Curve emission, static Image emission, and precomp emission implemented.**
   Typed host bindings, image and precomp appearance sprites, source revisions,
   frame-mode selection, and cycle rejection are implemented. Curve emission
   is implemented for same-composition path layers. The static Image emitter
   samples a same-composition file-backed image layer's raw alpha, applies
   source/parent transforms at birth, and records content-aware bake binding.
   Precomp emission supports fixed-frame and source-time-at-birth sampling,
   bounded grouped rendering, and content-aware graph/media fingerprints.
   Direct-image one-particle-per-eligible-pixel burst sampling is implemented;
   precomp literal-pixel sampling remains unsupported. Acceptance covers
   uneven Bezier arc length, transforms, animated
   path births, deterministic placement, image-source mutation, bake binding
   invalidation, and worker position transport. Continue testing source edits,
   cancellation, Save As/relocation, and rendered UI fixtures.
3. **Actual 3D integration.** XYZ volumes and oriented emitters through the
   shared camera/depth renderer. Test camera projection, depth ordering,
   scene units, and deterministic frame order. Do not claim this stage from a
   2D projection approximation.
4. **Motion and life curves — partial.** Static normalized-age size, opacity,
   and RGB multiplier curves are implemented and included in bake fingerprints.
   Add the supported force model, time-animated curve keys, and any future
   checkpoint format. The current sidecar supports bounded analytic-state bakes, cancellation, stale-state UX,
   atomic replacement, and project relocation for layer effects. Test live/baked parity, seek using
   checkpoints, invalidation matrix, missing/corrupt/version-mismatched
   caches, interrupted writes, project relocation, and ownership-safe clear.
5. **Resource and artist review.** Profile realistic particle counts and
   long ranges; validate preview/render cancellation and budget reporting;
   test shared timeline/node controls, undo/migration, and labeled output
   fixtures. Add presets only after serialization and performance limits are
   stable.

No stage promises parity with third-party systems such as Particular. User
expectations, performance, and supported forces must be documented from
measured features, not product comparisons.

## Open decisions

- A timebase-aware frame-valued emission UI; the current controls use seconds.
- Bake-time integration semantics for animated continuous emission rate. The
  Timeline can author the bounded v2 rate track, but this design document does
  not claim that baking integrates that animated rate.
- Literal one-particle-per-eligible-pixel emission from precomposition sources
  (direct image layers are implemented with exact preflight counts and an
  explicit threshold).
- Curve bindings from graph nodes or external path/mask sources, and curve
  lateral spread/orientation.
- Time-animated over-life curves and whether their authored keys are sampled
  at particle birth or evaluated continuously at render time.
- Which force model belongs in the initial live simulator, and how
  deterministic integration steps map to rational composition time.
- Future checkpoint frequency/format for non-analytic motion, and whether
  particle bake ownership should extend to graph-node effects.
- Which actual renderer API provides shared camera projection and depth for
  particles, and whether that path is CPU/GPU equivalent.

The implemented bounded system is not a general 3D particle simulator and
does not promise third-party feature parity.

## Timeline rate-key follow-up — 2026-10-05

Particle System v2 Continuous mode supports a positive 0.001–1000
particles-per-second Rate track in the Timeline. Hold and Linear interpolation
are supported; start/end times and burst timing remain static. The earlier
design-stage statement that animated emission rate was rejected is historical
for Timeline authoring. This update does not assert animated-rate bake
integration semantics.
