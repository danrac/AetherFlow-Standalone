# Implemented schema-v1 contract

The original AFS-001 oracle is retained. The following describes the current 0.8 admission contract.

- UTF-8 JSON, `format=aetherflow.project`, `schemaVersion=1`, 1..32 compositions,
  up to 256 project assets. Unknown core fields, malformed types, duplicate struct fields,
  unknown required features and duplicate IDs are refused. Unknown values within
  namespaced root `extensions` are preserved semantically, not byte-for-byte.
- IDs use 1–128 ASCII letters/digits/period/underscore/hyphen. All document,
  asset, composition and layer IDs are globally unique. `layerOrder` is bottom-to-top and lists
  each layer exactly once. Creating IDs is the caller's responsibility in this
  slice; a UUID-generating authoring operation is deferred.
- Required feature names are composition.v1, solid.v1, linear-tracks.v1 and
  normal-over.v1, with eased-tracks.v1 for Smooth/Hold; project-items.v1,
  transform-2d.v1, color-effects.v1, composition-instances.v1 and media-sources.v1
  gate their corresponding additions. The requiredFeatures field is an admission list; presence of
  a feature name never bypasses validation of actual content.
- Rational times normalize numerator/positive denominator. Serialized integers
  are at most 2^53−1 in magnitude; checked construction refuses unrepresentable
  normalized results. fps and duration are positive. Frame n samples n/fps;
  rendering accepts [0,duration), while property evaluation holds endpoints
  before/after key ranges. Keys are strictly increasing, within [0,duration].
- Linear interpolation uses exact integer difference products before conversion
  to f64, then f32 image arithmetic. Position, anchor and scale vector tracks plus rotation and opacity scalar tracks
  are admitted. Negative positions are legal, negative alpha/opacity/size are not.
- Coordinates: top-left pixel-edge origin, +x right/+y down; solid coverage is
  [0,width)×[0,height) in local space, sampled at pixel centers. No antialiasing,
  filtering, parenting or motion blur. `visible=false` omits visual and audio instance output.
- Authored RGB: linear sRGB/D65, straight alpha, all channels in [0,1] for this
  SDR slice. Working RGBA: f32 premultiplied linear. Effective alpha is source
  alpha times opacity; premultiplied RGB uses that effective alpha. Source-over
  is source + destination×(1-sourceAlpha) on all four premultiplied channels.
- Output: RGBA8 straight PNG with sRGB relative-colorimetric declaration. RGB
  is unpremultiplied for alpha>0, otherwise zero; SDR-clamped then sRGB encoded
  by threshold 0.0031308 and the standard 12.92 / 1.055, 2.4-power branches.
  Quantize floor(255*x+0.5). Alpha is linear, never transfer encoded. No timestamp
  or other nondeterministic PNG metadata. Byte equality tested for pinned build.

Expected output, repeated on both image rows:

| Frame | Pixel 0 | Pixel 1 | Pixel 2 | Pixel 3 |
|---|---|---|---|---|
| 0 | 188,0,188,255 | 188,0,188,255 | 0,0,255,255 | 0,0,255,255 |
| 6 | 0,0,255,255 | 225,0,137,255 | 225,0,137,255 | 0,0,255,255 |
| 12 | 0,0,255,255 | 0,0,255,255 | 255,0,0,255 | 255,0,0,255 |
| 23 | 0,0,255,255 | 0,0,255,255 | 255,0,0,255 | 255,0,0,255 |

Frame 24 errors. Exact zero/one tests remain exact; raw nontrivial f32 comparisons
allow maximum absolute channel error 1e-6. AFS-002 exercises this tolerance on the observed Metal GPU; Windows is not run. See tests/correctness.rs and tools/verify_png.py for independent checks.

## 0.5 authoring and export additions

Schema 1 now admits track interpolation `linear`, `smooth`, and `hold`.
For normalized interval time u, Smooth uses u²(3−2u); Hold retains the earlier
value until the exact next key, then returns that key's value. Endpoint clamping
is unchanged. Position and opacity use the same scalar interpolation fraction.
Any non-linear track requires `eased-tracks.v1` in requiredFeatures; old readers
refuse this unknown required feature. No per-key Bézier tangents are implemented.

`compositionSettings` changes name/dimensions/fps/duration in an atomic command;
keys outside a shortened duration cause validation failure, without trimming.
`layerOrder` is an explicit complete bottom-to-top ordering, validated with the
same reference rules. Duplication is AddSolid plus LayerOrder in one batch.

PNG sequence export is independent of authored state: one immutable document,
inclusive first/last frame range, at most 3,600 frames, a new output directory,
source snapshot, and explicit completion/cancellation/failure manifest. Export
never updates the editor's save baseline. A killed process may leave an incomplete
running export. MP4 is a separate opaque/black-matted, lossy preview; its timing
and color checks do not replace the PNG contract.

## 0.7 sources, compositions and transforms

Assets carry id/name/type/size/colorLinear and optional path/duration. Supported
source types: solid, image, vector (SVG), mesh (OBJ), video and audio. Layers may
reference one asset or composition by `source`; their position, transform,
opacity, tracks, visibility and effects remain independent. Shared source edits
propagate to all instances. Cycles are refused, nesting is limited to 8 levels,
and each composition may expand to at most 4,096 layers. Each composition retains
0..256 layers and the document retains the 4,096-key total and 1 MiB JSON bounds.

`activeComposition` selects the working composition (default: first). Commands
that address layers operate in that composition. Activation increments revision
but adds no content-history entry and does not dirty a saved project. Undo keeps
the active composition when it still exists.

Forward transform: world = position + rotate(scale * (local - anchor)). Positive
rotation is clockwise in the downward-Y canvas. Scale components are positive,
in [0.000001,1000]; negative/zero scale is refused. Identity preserves the original
pixel oracle. Invert/grayscale/exposure are ordered, bypassable straight-linear
color effects; grayscale uses 0.2126/0.7152/0.0722, exposure multiplies by 2^stops
and clamps SDR. Effects are not animated yet.

Raster sources use nearest sampling and interpreted sRGB bytes; arbitrary ICC
profiles, EXIF orientation, HDR and animated GIF playback are not supported.
Preview sources are bounded to 1920x1080. SVG excludes external file references;
font discovery is not enabled (outline text before import). OBJ without objectTransform retains the original fixed-view preview. With
object-transform-3d.v1, normalized centered geometry receives XYZ scale, rotation
and translation, a fixed perspective camera and reciprocal-depth rasterization
into 512x512. Faces crossing the near plane are omitted. Separate objects still
composite as ordered 2D layers; materials, movable cameras and 3D tracks are absent. Native AVFoundation decodes video with orientation.
Optional layer-timing.v1 adds timing {start, inPoint, outPoint}, all rational seconds
in the parent composition. Visibility is [inPoint,outPoint), additionally clipped
before start. Source time = parent time - start; nested compositions recurse with
that local clock. Audio uses the same intervals and ancestor gain clocks.
0 <= inPoint < outPoint <= composition duration; abs(start) <= 86400 seconds.
Sliding shifts start and all property keys by the same exact rational delta;
trimming changes only in/out. Timed layer keys may lie outside the composition
within ±86400 seconds, preserving animation when sliding clips. Untimed keys retain
the original composition bounds. Exhausted sources are transparent/silent.
Time remapping is deferred.

Imported files are copied into a managed directory. Imports allow 64 GiB per streamed video/audio file and 512 MiB for other files; SVG/OBJ parsing allows 16 MiB. Media helper operations time out at 30 seconds.
Collect/export stage up to 4 GiB into owned Media files and use relative source
paths. Opening resolves paths against the project directory. Save As only makes
paths relative when sources lie below the destination; Collect is the portable
handoff operation. Import/Collect are synchronous in this prototype. Source files
can still change externally outside an export's frozen staged copies.

Audio preview uses native players; layer/ancestor opacity acts as gain and
visibility acts as mute. Movie export inserts audio at the requested frame range,
with per-frame gain ramps. This approximates smooth envelopes at frame resolution;
it does not promise sample-accurate editing or long-run hardware synchronization.
Media/nested preview and PNG export use CPU compositing. Metal handles inline and
shared solid sources including transformed coverage and these color effects.

Layer color labels are non-rendering metadata in the namespaced extension
`org.aetherflow.layer-labels`, mapping globally unique layer IDs to palette indices
0..7. They persist and undo through normal document transactions. A drag drops
into a front-to-back gap, correcting for removal of the moving layer, and commits
one LayerOrder command. Removing the final property key preserves its sampled
value as the base property in the same transaction.


### 0.9 alpha extension

Compact icon toolbar, grouped properties, floating workspace panels, an After Effects-style Project browser with persistent one-level folders, Item Viewer, serial render queue, rectangle/ellipse shapes and masks, and keyable XYZ OBJ transforms with shared opaque scene depth are implemented. New document features: `animated-3d.v1`, `shape-masks.v1`, `scene-3d.v1`. See PROTOTYPE.md for alpha bounds and usage. Validation: 76 Rust tests, format/lint/release build and 163 real Metal cases passed.

## 0.10.0 shape sources

Optional ProjectItem.shape stores validated rectangle/ellipse geometry on solid sources and requires project-shapes.v1. New instances copy the geometry into their independent shape layer and declare shape-masks.v1. Shape creation adds the source and its first layer in one validated, undoable document replacement. The existing color/bit-depth/rendering contract is unchanged.

## 0.11.0 blend and matte contract

blend-mattes.v1 admits normal/multiply/screen/overlay/add/subtract/difference/darken/lighten and an optional layer matte {layer, mode}. Modes are alpha, alpha-inverted, luma, luma-inverted. Sources must be in the same composition, cycles are refused, and each matte chain contains at most eight layers. Matte samples use post-effect/transform/opacity pixels, independent of source visibility; its normal layer output still honors visibility. Luma is 0.2126 R + 0.7152 G + 0.0722 B on premultiplied linear RGB. Inversion uses 1 minus coverage. Blend channels combine source-only and backdrop-only coverage with the overlap blend result. These additions route to CPU in both preview and export; unsupported GPU plans refuse explicitly. Nested folder parent metadata requires project-folders.v2. See PROTOTYPE.md for limitations.

## 0.15.0 parenting and work areas

Required feature `layer-parenting.v1` gates rendering metadata in `org.aetherflow.parenting`. Child IDs map to `{parent: ID or null, offset: [a,b,c,d,tx,ty]}`. World = parentWorld × offset × local, or offset × local when detached. Offsets preserve placement at bind time, including shear. Same-composition 2D only, finite invertible offsets, no cycles, maximum 32 layers per chain. Parent visibility/opacity/effects do not affect child transforms. CPU preview and export share this mapping; Metal plans explicitly refuse parenting. Unparented sampling preserves the original arithmetic/oracle.

Non-rendering `org.aetherflow.work-areas` maps composition IDs to inclusive [first,last] frames. GUI playback and export defaults use the clamped range; core explicit-frame renders still cover the full composition.

## 0.16.0 editable text sources

`live-text.v1` admits asset type `text` with a portable outlined SVG path and typed `org.aetherflow.text` metadata keyed by asset ID. Metadata stores content, font path/family/weight/style, size, spacing, alignment, fill RGBA, stroke width/RGBA. Finite size 1..512, bounded tracking/stroke, supported alignment/style and at most 16,384 UTF-8 bytes are validated. Empty content is permitted. Rasterization of stored outlines uses the existing vector contract; fonts are needed for edits, not playback/export. Text's material dimensions fit glyph stroke bounds and are limited to 1920×1080 in this alpha. Shared Font edits fork sources when necessary to preserve unselected instances and commit one atomic document replacement. No rich runs, animated glyphs, or font embedding is promised.

## 0.17.0 vector edge coverage

Shape and mask geometry now uses tiny-skia antialiased paths at twice the final composition width/height, followed by 2×2 area downsampling. Coverage multiplies premultiplied layer RGBA before blending. Enabled masks intersect coverage; inversion applies to mask coverage. Polygon fill is even-odd. This intentionally replaces center-point hard coverage for shape-masks.v1; unmasked solids retain their original oracle. The shape test compares output with an independent numerical circle-area integral. Mask buffers are per-layer and restricted to the visible transformed layer bounds, bounded by the composition pixel cap (roughly 18 MiB additional working masks at 1080p). Shape rendering continues on CPU.

## AFS-018 cubic paths and display preferences

`bezier-paths.v1` gates `Shape.kind = "bezier"`. Closed paths store triples of absolute local anchor, incoming control and outgoing control coordinates. At least three and at most 256 anchors are allowed. Geometry and enabled masks rasterize through antialiased cubic coverage; Pen commits validated document replacements. `org.aetherflow.display` stores non-rendering timeline timecode and composition viewer backgrounds. Text backing assets remain internal render/history resources but are excluded from the Project browser.

## AFS-019 viewport preview and timeline view state

The 2D viewport renderer clones the validated document, applies a preview-only root transform and rasterizes a bounded visible crop at screen density. It never mutates the session or changes export dimensions. UI detail results are tagged by session/revision/frame/viewport; the full-frame cache remains separate. Timeline start/zoom is view state; layer time, rational keys and work areas remain document data. Bézier draft undo/redo is separate from committed document history, whose restored geometry resynchronizes the edit overlay.

## AFS-020 path interaction

Closed cubic paths now admit 2–256 anchors (6–768 triple entries); malformed triples remain invalid. Primitive conversion produces cubic triples, with four cubic segments approximating an ellipse. Point selection and marquee are transient UI state; completed point/tangent drags and primitive conversion are validated atomic document replacements. Canvas drawing uses a child viewport clip distinct from tabs and toolbar.

## Scalar expressions v1 (local 0.38.0)

`scalar-expressions.v1` admits the optional `Layer.expressions` map, keyed by
positionX/positionY/scaleX/scaleY/rotation/opacity. Each entry has exactly
`version: 1`, `enabled: boolean`, and bounded ASCII `source`. Empty maps are omitted.
The expression command sets/removes one entry atomically. Enabled same-layer cycles
and invalid syntax are refused; runtime non-finite/out-of-range results use the
property's authored animation. Document/property limits still apply. Evaluation is
shared by CPU/GPU transform planning, with no Python or filesystem/network access.
[Expressions](docs/EXPRESSIONS.md) defines grammar, units, loop-time precision,
resource bounds, capability metadata, and the remaining cross-layer/text/3D gaps.

## Native primitives v1 (local 0.39.0)

`native-primitives.v1` admits optional `ProjectItem.primitive` metadata on a mesh
item with no external path. The versioned source stores cube/sphere/cylinder kind
and bounded segments (8–64). Geometry is generated as indexed triangles, with a
bounded disposable cache; authored parameters persist in project saves. The
`addPrimitive` command creates an item and spatial instance as one transaction.
Existing imported meshes are unchanged. See `docs/NATIVE-PRIMITIVES.md` for mesh
units, scene boundaries, rendering limits and acceptance evidence.

## Multiple cameras v1 (local 0.42.0)

`multiple-cameras.v1` permits up to 32 camera layers per composition; without it,
the existing single-camera limit remains. Active camera evaluation remains the
first visible, time-active camera in the composition's layer collection. Selecting
a render camera is a normal undoable visibility edit: it enables that camera and
disables the others, preserving trims and every existing key. `activateCamera`
accepts a stable camera layer ID or null for the implicit default view.
`cameraFromView` accepts a validated editor Navigation pose and creates a new,
static, active camera without replacing an existing layer. Old readers refuse the
new required feature instead of silently reading a multi-camera project incorrectly.

## Live text extrusion v1 (local 0.43.0)

`text-extrusion.v1` admits optional Layer.extrusion with version 1, finite depth
0.1–1000 source pixels and linear side_color RGB. Sources remain text items with
portable outlines. Enabling extrusion uses spatial 3D; disabling the layer's 3D
switch retains settings. Nonzero text stroke, masks and spatial effects are
explicitly unsupported on extruded text. Geometry is disposable; authored text,
settings, source references and keys remain authoritative. See LIVE-TEXT3D.md.

## 3D sample coverage v1 (local 0.44.0)

Composition.sceneSamples is optional and defaults to 1 (omitted when saving).
Value 4 requires scene-antialias.v1 and evaluates a deterministic 2×2 grid with
per-sample depth/shading and premultiplied linear resolve. Only native scene groups
use this override; composition.coverage remains the established 2D contract.
The sceneSamples command is validated, undoable and shared with scripts.

### Smooth primitives
Optional material `smooth` (false by default) requires `smooth-primitives.v1` and a native primitive source. Analytic normals are transformed by the full mesh affine cofactor, then perspective interpolated. This changes lighting, not mesh coverage/topology. Invalid material commands are atomic.

### Imported mesh normals
`Surface.imported_normals` defaults false and requires imported mesh geometry plus `mesh-normals.v1`. OBJ corner-normal references survive fan triangulation; incomplete triangles remain flat. Cofactor-transformed normals share CPU/GPU perspective interpolation. No UV/MTL support is implied.

### Mesh base images
`Surface.texture` is null/omitted or a stable image-item ID, gated by `mesh-textures.v1`. Imported mesh UVs are required on all triangles. Perspective-correct clamp/bilinear sampling uses premultiplied linear color, then modulates material base RGB and layer alpha. Textured groups use the existing CPU renderer; no GPU texture acceleration is claimed.

### GPU texture evaluation (0.48)
No serialization change. Textured mesh groups are GPU eligible within the 4,194,304-texel atlas and existing device/scene limits. Same source decode, perspective UVs and premultiplied filtering as CPU; zero-alpha fragments do not take depth. CPU fallback preserves document semantics.

### Texture mapping
Optional per-material `mapping` defaults to clamp, scale [1,1], offset [0,0]; nondefault requires `texture-mapping.v1`. Address is clamp/repeat/mirror; finite scale ±64 and offset ±1024. UV scale then offset, bilinear index addressing on CPU/GPU. No mapping animation or mip filtering implied.

## Native primitive image coordinates

`primitive-textures.v1` additionally gates image-material assignment to native
cube/sphere/cylinder sources. Coordinates are deterministic per triangle corner,
regenerated from primitive version 1 without a generated OBJ asset. Cubes project
each face to a complete UV square. Spheres use longitude/latitude with local pole
UVs and split longitude seams; cylinders use longitude/height and planar cap UVs.
U increases from +X toward +Z; V increases from bottom to top on curved bodies.
Each cap maps X/Z to the full square. Existing address/scale/offset and linear
premultiplied bilinear filtering apply unchanged. No UV editor or mipmapping is
implied. Old readers reject the feature instead of silently dropping textures.

## Mesh texture mip filtering

Surface `filter` accepts bilinear (default, omitted when default) or trilinear.
Nondefault filtering requires texture-mips.v1. Premultiplied linear area-weighted
mip reductions support odd dimensions; per-sample perspective derivatives in
source pixels select adjacent levels. Trilinear interpolation occurs before
unpremultiplication. Existing source/decode limits and total 4M GPU atlas bound
include all levels. CPU/GPU share the generated levels and time-independent
filter semantics. This is isotropic, not anisotropic filtering.

## Directional fill light

`fill-light.v1` gates optional `Light.fill` with intensity [0,100], linear RGB
color [0,1]^3 and a finite nonzero surface-to-light world direction, each
component within ±1e6. Missing/null preserves old lighting. A present fill adds
one conventional diffuse/specular term without repeating ambient/emission.
It is shared per composition through the existing Material transaction, with
normal revision checking and undo. This is not an animated light-layer object
and introduces no shadow/environment behavior.

## Animated key-light rotation binding

Light.controller is an optional same-composition unparented 3D null layer ID,
gated by light-controller.v1. Its evaluated objectRotation XYZ rotates the
authored key direction at composition time. Position/scale do not affect it.
Inactive/hidden controllers suppress key intensity, preserving ambient/fill.
Missing or incompatible references reject validation; normal removal pruning
clears the binding. AddLightController creates a native null/item and binding
atomically, or reuses an existing binding. This does not add arbitrary scene
lights or keyable color/intensity. Non-rendering nulls are ignored by CPU/GPU
mesh geometry and cannot occlude objects.

## Native scene lights

`scene-lights.v1` gates kind=light / Layer.light consistency and up to eight unparented 3D light layers per composition. See docs/SCENE-LIGHTS.md for parameters, world-space/rational-time conventions, native animation channels, legacy-light transition, bounded caster rules and GPU/CPU limits. Missing or invalid light state is rejected atomically.

### Modifier keyframe editing (0.80)

Editor command properties may address a modifier scalar as `modifier/<stable-id>/<parameter>`.
`Property`, `Track`, and `RemoveTrack` resolve this address against the target layer's
existing modifier and commit atomically through the normal revision/undo system.
Missing modifiers and out-of-range values reject the complete transaction. Serialized
tracks remain in `Layer.modifiers[].tracks` under their local scalar names; editor
projection addresses are not document tracks. Modifier weighted interpolation uses the
existing evaluator and requires `weighted-tangents.v1`; handle components must be finite
and within [0,1]. Keys use composition rational time and existing modifier delay rules.

### Spatial modifiers (0.81)

`layer-modifiers-3d.v1` admits modifier stacks on native 3D visual layers and
optional `z`, `rotationX`, `rotationY` controls/tracks. Absent values are zero;
the existing `rotation` is Z rotation. Legacy 2D stacks need no migration.
World-space post-transforms retain exact composed 4×4 similarity matrices through
scene preparation, including normal preparation and selection cages. Expansion
uses disposable instance IDs and copies material bindings. Authored layers,
source items and project files remain unexpanded. Existing modifiers, keyframe
validation, bounds and excluded matte/Roto/camera/light contracts remain in force.

## Local workflow, effect keys, and 3D parenting (2026-10-04)

Workflow timeline refresh fingerprints referenced composition dependencies within
bounded traversal and size limits, so edits to those compositions invalidate the
bridge output. The fingerprint does not cover bytes or changed content of external
assets referenced by a composition; callers still need to manage those changes.

The standard effect inspector can add or remove a key at the current composition
time for the effect's bounded numeric `amount` and supported numeric parameters.
Chroma and Luma expose their specialized numeric controls through their own key
controls; the Roto Brush effect's `amount` is keyable as well. Roto brush/analysis
controls and Camera controls are outside these effect-key authoring paths.
Particle-system v2 exposes current-time keys for `emitter_x`, `emitter_y`,
`emitter_width`, `emitter_height`, `velocity_x`, `velocity_y`, `lifetime`, `seed`,
and `sprite_size`. Emission scheduling controls, enum controls, and legacy v1
particle controls remain static. Existing per-effect schema and animation
validation remain authoritative.

`scene-3d-translation-parenting.v1` gates legacy same-composition parent links
for 3D visual child layers. A child inherits translation from a same-composition
3D visual or null parent; camera and light layers are excluded. Under this legacy
feature alone, rotation and scale are not inherited.

`scene-3d-affine-parenting.v1` adds full affine parenting for the same eligible
3D visual layers and parents. The child world transform is parent world × bind
offset × child local transform, so parent translation, rotation, and scale are
inherited. Assigning a parent computes an offset that preserves the child's
current world pose. The new feature accepts 16-value affine offsets; legacy
3-value translation offsets remain readable with translation-only semantics
when only the legacy feature is declared. This does not replace the separate 2D
affine `layer-parenting.v1` contract.

## Persistent mask metadata and animation (local development, 2026-12-05)

`mask-identities.v1` gates optional mask IDs/names; IDs are unique within their
layer, and absent legacy fields remain omitted. Naming/stack/animation edits
assign missing IDs atomically. Duplication allocates a new ID and remaps copied
tracks; deletion prunes the deleted mask's tracks. Whole-layer copies retain
local mask IDs under their new layer ID.

`animated-masks.v1` permits `mask/<id>/opacity`, `feather`, `expansion`, and `path`
in existing `Layer.tracks`. Existing rational time, interpolation, tangent and
key budgets apply. Scalar values retain the static mask bounds. Path values are
finite flattened cubic coordinates with topology matching the base mask; point
insertion/deletion is refused until Path animation is removed. IDs/names are not
render inputs. A common evaluator supplies sampled geometry and controls to the
native GPU mask stack and CPU reference oracle, with a borrowed static fast path
and existing nested-source/render-time clocks. 3D mask animation is explicitly
refused because current scene source-plane preparation strips those tracks;
static 3D masks retain their prior scope. See `docs/MASK-ANIMATION.md` for the
complete schema, authoring behavior, and validation status. No release or version
change is implied.

### Shape edge feather

A native 2D solid-backed layer with editable shape geometry may store
`edgeFeather` from 0 to 500 composition pixels. Zero preserves existing
hard-edge rendering and is omitted from serialization. A nonzero value
requires `shape-edge-feather.v1`. Studio exposes the static value as
**Edge Feather** in Properties. The resident GPU mask filter softens the
outline, independently of the regular ordered layer masks. It does not
replace the shape with an image, blur the underlying composition, or admit
a CPU pixel fallback. The control does not apply to 3D layers, imported
artwork, or stroke/fill path assets.

## Dedicated Shape items (initial local source increment)

The required feature `shape-contents.v1` admits a ProjectItem of type
`shape`, using the native version-1 cubic `pathGeometry`, no file path,
primitive or legacy `shape` field. Instances continue to use the ordinary
project-source Layer contract with `pathStyle` for fill and stroke. The source
is authoritative; an optional `pathGeometry.geometryModifiers` array is an
ordered list of at most 16 objects:

```json
[
  {
    "id": "geometry-transform",
    "enabled": true,
    "operator": {
      "kind": "transform",
      "anchor": [0, 0],
      "offset": [0, 0],
      "scale": [2, 1],
      "rotation": 0
    }
  },
  {
    "id": "geometry-trim",
    "enabled": true,
    "operator": {"kind": "trim", "start": 0, "end": 50, "offset": 0}
  }
]
```

IDs are unique within the shape item. The Transform operator uses source-local
pixels, XY scale multipliers, and clockwise canvas degrees. Trim Start and End
are percentages of the incoming centerline length; Offset is degrees. Geometry
is evaluated top-to-bottom; disabled operators and identity operations do not
change source geometry. Partial trim can open the contour; an explicitly
enabled fill closes it with a straight chord but the stroke remains open.
Equal trim boundaries or an empty open interval produce no geometry. The
legacy fixed stroke Trim/Taper controls retain their own established semantics.
Only dedicated Shape items may carry these geometry modifiers. Existing
solid-backed path items do not auto-convert, and an empty optional modifier
list is omitted from serialization. Native 2D only in this increment; direct
3D promotion of a dedicated Shape item is refused rather than silently
ignoring its operators. For UI, exact scope and acceptance evidence see
[Shape Contents](docs/SHAPE-CONTENTS.md).

## Per-key temporal interpolation

The optional `incoming_mode` and `outgoing_mode` fields on a key's existing
`tangents` record require `per-key-interpolation.v1`; layer/modifier tangent
records retain their `weighted-tangents.v1` requirement. Fields are omitted
when unset. A segment without a left outgoing or right incoming override
evaluates the legacy `Track.interpolation` exactly (including its original
linear, smoothstep, hold and weighted paths). Each explicit side admits
`linear` or `bezier`; only the outgoing side admits `hold`. An outgoing
Hold owns its segment and returns the left key value until the next exact
rational key time. In mixed non-hold segments, Linear contributes controls
[1/3, 1/3], Smooth inherited from a track contributes [1/3, 0], and Bézier
uses its stored normalized time/value handles. The evaluator inverts cubic
time as before; all handle weights stay finite and within [0,1]. Vector
axes currently share the same easing fraction; spatial paths, per-component
easing, and value overshoot are not part of this version.

Selected-key ease edits are one validated atomic document replacement,
retaining key values, times, identities, and unrelated side settings. Discrete
effect properties and the integrated continuous particle rate retain their
track-wide interpolation contract and reject per-key modes. The native
renderer continues to consume the shared scalar evaluator, without a new
CPU pixel path. The Graph Editor exposes Value mode only, not Speed mode.

## Source color interpretation (source-color.v1)

An explicit source interpretation is stored in the versioned
`org.aetherflow.source-color` extension by project source item identity.
Unspecified items preserve legacy behavior. Supported source settings are
documented in `docs/SOURCE-COLOR-INTERPRETATION.md`. Managed Color consumers
convert straight source components to the fixed linear-sRGB working space
before premultiply and filtering; numeric data map consumers bypass the
profile. Source metadata and transform identity must participate in cache
invalidation and unsupported embedded profiles must report refusal, not silently
convert as another profile. Monitor/view transforms, selectable working spaces,
and additional output encoding/profile support are separate features.

### Color finishing v1

Fixed linear-sRGB working space; composition soft proof and project/queue output
profiles are independent. See [Color finishing](docs/COLOR-FINISHING.md) for
actual supported transforms, formats, tags, fallback and refusal contracts.

### Shared Shape Contents animation and viewport bounds
Native source geometry modifiers have stable per-operator scalar Track/Key
addresses and use the owning composition's local time (including nested comp
local clock and explicit render sample time), not layer media start offsets.
All instances in that composition sample the same source geometry, while their
layer placement, timing and paint remain independent. Keys are added/edited
through native Shape Contents controls and displayed in shared source timeline
lanes, where single keys can be navigated, retimed without overwriting another
key, or removed. Linear keys use the existing evaluator; graph/clipboard
multi-selection remains scoped to layer/effect keys in this increment.
Animation requires shape-contents-animation.v1. Legacy projects without keys
retain the previous schema/default. Original cubic point data remains unchanged
by keying, operator reorder or bypass.
Selection and hit/resize bounds use evaluated cubic tight bounds and the actual
stroke outline with cap/join and stroke trim. Taper is conservatively bounded
by its full-width stroke. Empty shape paint has no rectangular fallback.
New Shape instances use the visible bounds center; for a drawn Pen shape,
compensate its placement so the stroke stays where drawn. Existing pivots are
never silently recentered when geometry animates. Center Anchor explicitly
preserves placement for static transforms; it refuses animated/expression
transform changes rather than silently changing authored motion.

### Material Attributes transmission
The shared shader, authored layer shader and editable Material node show the
actual existing Surface.transmission scalar (0 opaque–1 full transmission).
Explicit region assignments resolve their shared surface. A positive authored
transmission edit enrolls the same transmission, legacy background refraction
and colored transparent-shadow feature flags as direct object material editing.
Render Engine Preview/Final optical pass switches are independent and are not
silently enabled; closed native zero-metallic dielectric geometry can use
traced refraction, while other eligible surfaces retain background transmission.
Material transmission is not compositing alpha or an opacity map.

### Instance Shape Contents and aligned timeline animation
A dedicated Shape layer may carry a versioned optional instance modifier stack
within native PathStyle (shape-instance-modifiers.v1). None inherits the
shared source stack, including previously authored source keys. A local override
owns its operators/keys, but source cubic points retain the same Project item
identity. Layer Properties/Shape Editor and Timeline default to independent
instance edits; the first actual edit copies inherited modifiers into a local
override, visibly labelled. Project item Properties is the explicit shared
source edit route; Use shared modifiers removes the local override in one
Undoable edit. Existing source geometry and source-level keys do not migrate.
Duplicating a layer copies its local modifier data, not its source points.
The effective stack is evaluated at the owning composition sample time for
rendered geometry, bounds, stroke, and particle-curve birth evaluation.
Shape Contents Timeline exposes modifier hierarchy, actual numeric parameter
fields and key toggles with their own aligned time lanes; no second keys-only
section. New authored keys expand/reveal the affected layer and pan to the
current frame if outside the viewport, retaining the timeline zoom. Individual
keys can be selected, dragged to another frame, deleted by normal Timeline
Delete or context menu, and edited at the playhead; same-time collision is
refused. Native layer/effect graph/clipboard multi-key paths remain distinct.

### Occlusion masks — owning layer foreground blockers

A normal 2D visual layer mask can be marked Occlusion in Mask Properties or its
Timeline mask row. Existing path, opacity, feather axes, expansion and
independent mask keyframes are preserved. The previous ordinary mask mode is
saved in the version-gated mode value and restored when the role is toggled
off. No extra matte source, duplicated mask stack or destructive relink.
Ordinary enabled masks retain their original relative order and first-mask
semantics. Occlusion blockers are evaluated afterward in their relative order:
if the ordinary alpha is A (or 1 if no ordinary mask is enabled), output mask
alpha is A times the product of (1 minus each blocker's coverage×opacity).
The new first-occlusion native combine starts from opaque rather than selecting
the blocker. This role is scoped to the owning 2D visual layer; draw and animate
on the tracked replacement, not the source footage. Existing track mattes
and unrelated layer rendering are unchanged. It does not constrain feature
matching or claim tracking exclusion. Native tracker analysis remains a
separate source-coordinate contract.

### Value Graph scalar curves
The optional Compare Curves view shows numeric channels on a common time ruler with independent ordinate scales; clicking a strip focuses that channel for editing. Explicit Separate Dimensions splits compatible combined position or scale tracks without changing temporal samples. The value-overshoot.v1 feature permits signed normalized value weights [-2,3] only on scalar position/rotation channels, with [0,1] time weights and valid property control points. Other properties retain their bounded legacy weights. Existing documents are unchanged unless edited.

### Detached shader preview context
Shader swatches render the authored resolved native material on a fixed native preview sphere. Direct mapped materials and ordinary image-backed workflow map branches use an independent one-composition scratch document with exact referenced source items, relevant source color/precision settings, and reachable image graph nodes. The artist composition/item limits do not consume preview slots. Composition-backed graph branches retain the prior native context when capacity permits, and otherwise report that dependency limitation without fabricating a preview. Scene rendering and source projects are unchanged.

### Independent dedicated Shape layers
Artist timeline insertion and duplication of dedicated Shape items create independent item copies with effective modifier stacks, rejecting the project item cap atomically. Older source references retain their saved appearance; ordinary layer Fill, path topology/points, stroke and geometry modifier edits fork the selected source if another layer or workflow Object uses it. Explicit Project Item/graph sources remain separately editable; legacy source stacks remain readable. Pen editing shows actual authored open/closed contours before non-destructive modifiers, without a false closing edge on open paths.

### Secondary visibility of native 3D planes
An ordinary converted 3D plain solid or directly file-backed fully opaque still-image plane can participate in the existing secondary reflection/refraction world-space scene. Direct stills with alpha-capable storage are admitted only by cached proof of every opaque alpha sample. Unlit plane hits return actual source radiance without artificial shading; the resident atlas reuses the same sampled source. This does not broaden shadow casting or claim secondary visibility of transparent images, videos, composited/masked/effected/nested source planes. All participating objects must remain in one contiguous scene group.

### Reusable adaptive authored-camera display previews
Ordinary adaptive 3D timeline scrubbing/transport can retain the GPU display
texture of a completed Quarter Proxy or Half Refine frame, only for the same
session, exact document revision, frame, effective stage, divisor and physical
display extent. The authored composition camera is required (no editor or
piloted view). This is display-only reuse, not an authored RAM-preview frame,
linear source for scopes, final output, or a persistent disk cache. Existing
authored-frame semantics and cache indicators stay unchanged. Both tiers share
the configured logical-byte and entry ceilings; adaptive retention is capped
at one quarter of that budget and is evicted first for authored work. Explicit
RAM fill, non-adaptive view, revision, purge and editor-view transitions
discard adaptive entries. A cache hit is a current foreground frame, retiring
obsolete work; settling still requires the correct higher-quality stage.
A display-extent mismatch cannot reuse another size. It does not detect
out-of-app in-place media edits beyond the existing project's source/relink
invalidation contract.

Native regression: `native_adaptive_authored_timeline_reuses_exact_stage_display_frames`
uses 24 distinct animated 3D frames, production native preview worker and real
egui GPU texture registration/rebinding. Compare cold vs identical repeated
timeline frame visits, event-to-native-texture-commit p50/p95 (not physical
input-to-screen/swapchain latency); count worker calls separately and assert
cached display bytes against independent fresh worker output. Verify stage,
extent, revision and session identities, shared budget/eviction, stale Half
after renewed movement, parked Full against late Quarter, editor exclusion,
quality and purge generation. No final renderer changes or GPU readback added
in production. The Profiler separates authored vs adaptive display memory and
playback trace identifies adaptive cache selections.

### Correct world-space interpolation and retained static GPU raster spans
The native scene shader reconstructs world position with the same reciprocal
weights used by its numerator, independently of compensated raster depth and
UV interpolation. Exact near-clipped planar samples stay coplanar, preventing
false self-reflection and self-shadow hits. The corrected scene is allowed
to differ in lit 3D pixels from the defective prior renderer.

On the existing bounded resident GPU world packet path, qualified exact
static projected raster source ranges may retain their GPU input records
between camera-only requests. Their immutable face-template tokens, range
layout, physical extent, absolute shared material/light table bytes and
resident buffer generation must match. Dynamic CPU-prepared gaps, header
and relocated ray pointers are uploaded; the native projection dispatch
rewrites camera-dependent coordinates and bounds. Miss, resize, material or
source change, reordering and purge fully refresh the relevant input.
No new ray/geometry limits or final quality changes. Native mixed-gap A/B,
dense camera/object/animation cold and warm parity, and actual floor/alpha
regressions qualify the exact retention; no claim of a universal frame rate.

### Compact exact CPU raster plan
The scene preparer may retain authored-order immutable static face-template
blocks by reference instead of copying them into an expanded temporary
triangle vector. Dynamic CPU records retain owned gaps. The compact plan
preserves complete logical order, signed scalar bits, the exact existing
global material/light first-use/absolute-pointer relocation, and native
packet/tile fallback semantics. Cached static blocks relocate records only
once from the current table mapping; inconsistent/discontiguous spans are
refused. Native mixed static/dynamic bitwise packet and actual GPU
warm/cold alpha/optical/floor regressions pass. The retained GPU static
span feature keeps its prior exact admissions. This is a CPU preparation
optimization; no authored data, final quality, polygon caps, or shading
behavior changes.

### Bounded adaptive camera motion lane

A captured editor/Pilot Camera drag uses a single native foreground Quarter
worker at a time. Camera pose changes within that one gesture update the
latest demand without canceling an already admitted render. Its completed
texture may be committed at the exact pose actually rendered, including
an intermediate pose; that pose remains identified separately from the
current interactive geometry overlay. A next worker is admitted only
when the previous result is consumed, and uses the newest available pose
(no backlog of pointer samples). Foreground request generations are
monotonic; duplicate/older results cannot overwrite newer committed poses.
The motion worker domain is only the captured gesture, exact session,
document revision, time/frame, camera identity, authored quality cap,
effective quality and display extent. Release/cancel/new gesture,
route/view/time/quality/revision/session changes restore exact scope
cancellation, and parking requires the exact latest pose before Half/Full
refinement. No camera-motion result enters either authored or adaptive
timeline playback caches, and partial poses never become scopes input.
Document camera edits still commit once on gesture release.

The Profiler separately records actual camera-motion GPU texture commits,
with request generation, exact-latest versus intermediate status, capture
time and request-to-texture-commit latency. This is not physical pointer
to display/swapchain latency. The deterministic native UI test
`pilot_orbit_continuous_pointer_samples_do_not_starve_preview_worker`
injects real egui viewport input at virtual 60/120Hz with simulated 21ms
and 90ms worker latency. It checks bounded worker admission, continuous
monotonic presentation, duplicate/late rejection, exact release,
Half/Full and one Undo. The ignored native GPU test
`native_pilot_orbit_continuous_motion_presents_gpu_frames` uses actual
native worker + egui texture commits during timed viewport pointer events
at target 60/120Hz, optional dense acceptance fixture and JSON receipt.


### Always-adaptive interactive 3D preview

Eligible interactive Timeline 3D preview is always adaptive. The
Composition viewer offers only Full/Half/Quarter parked resolution; the
removed Auto/Manual preference is not read or serialized, including old
saved false values. Camera gestures therefore use the already qualified
Quarter motion lane, then refine to the selected parked resolution
(default Full) at authored render budgets. Node/Item viewers, ordinary
static 2D, explicit RAM transport and Final rendering retain their
existing quality paths. Compatibility scenes retain their established
full-raster fallback. No change to authored document settings, cache
identity rules, or final output. Native control coverage loads legacy
false preferences, asserts absence of obsolete mode controls, tests
Quarter→Half→Full and selected Half/Quarter parked ceilings, and verifies
explicit RAM quality and static 2D composition behavior independently.

Layout preview uses a separate fixed Half-resolution motion policy, bounded
by the selected parked quality (Quarter remains Quarter). Shaded retains
its Quarter motion policy; the parked refinement stages and authored
render settings are unchanged. Proxy and refinement remain distinct even
when their image dimensions coincide because sampling budgets differ.

### Experimental Layout motion LOD candidate (not yet qualified)
The explicit per-session Motion LOD preview switch defaults off and applies
only during active Layout interaction. Original source bounds and transforms
remain authoritative; native MoGraph and ordinary draws can share an immutable
on-demand reduced source. A single bounded async job performs conservative
attribute-aware meshoptimizer v1.0 simplification, topology/UV seam/extreme
checks, independent fourteen-view geometric witness comparison, and direct
texture alpha proof. Unavailable, unsuitable or failed candidates use original.
The parked/Shaded/optical/final paths retain original source geometry and
material coordinates. No authored project change, widened instance admission
or cache-serialized mesh. Native acceptance and held-out visual/performance
tests remain required before distribution.

### Scoped Creative native light settings
The existing `light` creation operation returns a native light layer (host ID;
discover with composition.inspect). Use `lightSettings` with `layer` and a
nonempty `settings` object to patch only supplied authored base controls
atomically. Current light kind, other fields, transform and animation tracks
remain intact. Point/Directional/Spot/Area cast native opaque geometric shadows;
Ambient cannot. Point/Spot admit distance; Spot alone admits coneAngle and
coneFeather. Area uses physical areaWidth and areaHeight, not softness or distance.
Point/Spot shadow spread is in world pixels, Directional 0–15 degrees. Bias and
shadowSamples obey existing native validation. Color is linear RGB; intensity is
a multiplier. Inspect `lightSettings` for all current values (including omitted
storage defaults) and applicable editableFields. Composition/layer inspection
reports Preview/Final Direct Lights/Direct Shadows read-only. This scoped
operation does not edit renderer-wide passes or increase permissions, and existing
tracks override their base values. All edits use existing Session LightSettings
and the same owner-controlled scratch review/apply, Undo, and project format
as the artist UI; legacy low-level full settings commands remain unchanged.

### Scoped native render passes and mapped surfaces
Creative `renderSettings` partially updates the granted composition's authored
Preview and/or Final render engine controls using the same native validator.
Omit unchanged controls (explicit null and empty patches are invalid); no
antialias, viewport, queue, global lighting or unrelated comp changes. Discover
the typed field ranges and sample choices; request composition.inspect with
includeRenderSettings:true for actual current values including elided defaults.
Adaptive interactive preview may independently cap authored samples, while
Final remains independently controlled. Real scene reflections, geometry AO,
diffuse GI depth, finite-aperture lens and denoise are existing bounded native
passes, not newly implemented algorithms.

`mappedTextMaterial` creates a fresh, uniquely named metallicRoughness material
using a granted existing still-image asset ID and binds it atomically to the
Front/Back/Side/Bevel or all regions of an existing extruded native text layer.
Native planar/dominant-axis UV geometry, mapping and filter controls apply.
Existing materials, other face assignments, geometry and layers remain intact;
no shared-material overwrites, arbitrary graph, displacement or model-selected
paths. Inspect textRegionMaterials for actual bound IDs and authored surface.
The named material library is project-scoped but this operation creates a
fresh entry and assigns it only within the explicitly authored composition.

`surfaceSettings` patches the authored physical surface on a direct unshared
native 3D mesh instance; omit unchanged fields. Existing composition lighting
table is preserved exactly, including absent legacy light entries. Existing
static data maps remain bound, only authorized already-present image IDs may
be bound/read, and live workflow map edits require a separate authorization.
Explicit texture selection is {kind:image,assetId:<existing image ID>} or
{kind:clear}. Native model/optics/texture/geometry validators and texture
source checks remain authoritative. Full current direct authored values appear
in layer.inspect.meshSurfaceSettings only for applicable layers. All three
operations use ordinary scoped scratch journal, existing render/diagnostics
approval checks, owner Apply/Undo and storage. No automatic effect enable,
global shared resource mutation, or publication authority.
Height source is similarly selected by heightSource {kind:image,assetId:<granted still ID>} or {kind:clear}; clearing resets displacement to zero. The signed renderer's existing world-Z refinement behavior and native -100..100 amount remain unchanged; nonzero requires an enabled PBR supported mesh and height image. No arbitrary tessellation, live modeled geometry or text-region displacement is admitted.

### Optional analytic text bevel profile shading
The legacy faceted bevel remains byte-compatible and default. Explicit `bevel.smooth` on an editable text extrusion enrolls `text-bevel-smooth.v1`, uses analytic cubic-profile tangents for primary shading normals at each actual strip corner, and retains hard contour corners, source geometry, face regions and triangle budget. Geometry, opacity, actual silhouettes and shadow intersection positions remain unchanged. It does not increase tessellation or resolve subpixel bevel coverage; independently authored curvature, width, material and lighting still determine visible highlights. Secondary opaque reflection-hit normals remain geometric.

### Certified planar geometric height displacement direction
The old world-Z displacement remains exact and default. Explicit unshared native opaque PBR imported mesh `surfaceSettings.displacementDirection:"surfaceNormal"` enrolls `planar-normal-displacement.v1`. Source must be consistently wound, coplanar, nondegenerate, <=4096 source faces with complete UVs and no UV discontinuity at shared positions; invalid or changed nonplanar source refuses. The actual transformed unit plane normal is used with the existing bounded refined height samples in every primary, shadow and secondary collection, before projection. Distance is the authored amount times the layer unit (independent of arbitrary object Z scale); no normal map impersonation. Closed cube, curved, procedural, text, shared and graph materials refuse this mode. Legacy WorldZ remains available, and clearing height resets direction. No general watertight displaced curved surface or adaptive tessellation claim.

### Opt-in composition SDR exposure and filmic highlight shoulder
The composition's Render Settings toneMapping (feature sdr-tone-mapping.v1) is separate from working/source color interpretation, ICC/output profile and renderer Preview/Final passes. Default exposure0/filmic off is exact legacy. Exposure is stored at hundredth-stop precision within ±10 EV. Optional neutral rational highlight shoulder preserves scaled low values up through .6, compressing maximum positive linear component via 1−0.16/(max−.2) above .6 with continuous value and slope, scaling the RGB channels together. It is not an ACES or OCIO transform. Shared native GPU shader function applies once at composition display or final SDR pack (PNG8/16, TIFF8/16 and the existing native sRGB PNG8 movie intermediates); it precedes the existing proof/target gamut and transfer. Straight alpha preserved and UI checker/background composited separately. Linear EXR32 and numeric maps bypass, even in a comp with toneMapping, and raw render, nested sampling, scopes (working before viewer/output) and Layout remain unchanged. Actual native MCP preview and each contact sheet cell use the same SDR look; no duplicate application on the finished sheet. Existing movie output is SDR 8-bit intermediates, not high-bit HDR mastering. No calibrated monitor EDR/ICC claim.

### Explicit high-precision SDR movie delivery
The two opt-in High Precision ProRes choices retain GPU-packed straight sRGB PNG16 intermediates, convert transfer and flatten non-alpha output in linear light via Metal into a normalized RGBA16 texture, and rearrange the unchanged 16-bit samples to native big-endian ARGB64 for AVFoundation. ProRes 422 targets 10-bit SDR; ProRes 4444 targets 12-bit color with alpha. Codec sample precision is subject to compression; the original four codec choices/defaults remain the legacy PNG8/BGRA8 route. Selecting a high precision format never changes the working space, the source document or tone/exposure, and is not an HDR output mode. High precision helper requires the explicit PNG16 intermediate manifest and actual 16-bit image samples; legacy helper path rejects mixed bit-depth inputs. Output profile tags and native audio mix remain verified.

### Wide gamut SDR movie delivery and tagged P3 input
Display P3 (D65) high precision ProRes 422/4444 is an independent selected gamut, not relabeling a 709 image. The GPU converts signed scene-linear 709 RGB directly to P3 and packs P3 PNG16; the native helper requires matching explicit intermediate metadata and 16-bit samples, retains the shared IEC sRGB transfer within these P3 primaries and writes native ARGB64 with P3 D65 primaries, sRGB transfer and explicit 709 YCbCr matrix. Legacy codecs refuse P3 output. Actual output metadata must survive final audio mixing. Tagged P3 D65/sRGB video input is now distinctly recognized (not generic other/709), decoded and transformed into signed scene-linear 709 in explicit 32-bit HDR working precision only; nonmatching P3 transfer/matrix combinations refuse, data/analysis transfers remain untouched. DCI-P3 and other tagged color spaces are not newly admitted. P3 SDR wide gamut is not HDR output, selectable scene working primaries or calibrated display EDR.

### Explicit native Main10 HDR movie delivery
Two separate standard Render Queue HEVC Main10 HDR choices require matching Rec.2020 PQ or HLG profile and **explicit 32-bit HDR working precision**. Existing SDR codec/profile choices and still defaults remain unchanged. HDR stages real signed scene-linear Rec.2020 float EXR32; ColorSync is disabled for the native CI RGBA32F import, which premultiplies alpha for linear black flatten. Dedicated Metal transfer and BT.2020 nonconstant-luminance 4:2:0 center-sited matrix pack actual P010 legal-range samples directly to AVFoundation native Main10. Native output decoder configuration and color tags are checked, not merely requested writer settings. PQ absolute reference white = 203 cd/m², signal ceiling 10000 cd/m². HLG uses the inverse of the existing source interpretation (203 cd/m² reference, assumed 1000 cd/m² display, system gamma 1.2). SDR exposure/filmic look does not affect HDR or raw EXR. Material negative Rec.2020 gamut radiance, PQ above 10000 nits or HLG beyond assumed scene/display domain explicitly refuse with no published movie, not invisible clipping. These are fixed reference assumptions and HDR signal output, **not calibrated HDR10 mastering metadata, dynamic HDR, or monitor EDR**. HDR is deliberately limited to standard Render Queue, not the separate locked approved-delivery workflow.

### Opt-in SDR target-gamut compression
A composition Color Management toggle and scoped native creative edit toneMapping.gamutCompression select an optional luminance-neutral-axis fit. It follows SDR exposure/filmic shoulder, converts into the chosen SDR target primaries, keeps in-gamut RGB exactly unchanged, and reduces chroma along a constant target linear-luminance direction when luminance lies in [0,1]. Unrepresentable SDR luminance maps to black/white; this is not a highlight rolloff replacement. sRGB/709 and P3 outputs use their respective target luminance coefficients. Display proof maps to intended gamut and then to the existing OS-tagged sRGB canvas; not calibrated P3/EDR presentation. Actual SDR display, native PNG/TIFF and selected SDR movie intermediate use the same policy. Raw EXR32, HDR Main10 delivery, working lighting, numeric/analysis data and Layout geometry are untouched. Default off and older project serialization remains exact; explicit feature marker required when active.

### Local cavity visibility (optional native material map)

`local-cavity-visibility.v1` explicitly interprets the existing Occlusion
numeric red-channel source as a local recess mask instead of a baked AO map.
White is open (1), black recessed (0); strength is 0–1. The default absence
preserves the legacy mapped AO product exactly. In this mode primary ambient
and diffuse environment visibility is the smaller of geometric AO visibility
and the strength-weighted cavity visibility; this conservative overlap rule
does not double-multiply two potentially overlapping occlusion estimates. It
is an artist approximation, not physically measured microgeometry visibility.
No added base pigment, direct shadow, opacity, displacement, reflection or
secondary/GI cavity transport is inferred. Existing true Height geometry,
normals, material and real shadow passes remain independent. Local Cavity uses
the existing Occlusion slot, not a second independent baked AO source.
Opaque metallic/roughness surfaces only, not transmission or SSS.

Shader/Properties expose explicit interpretation and strength on the map.
Workflow Material controls use the existing exact Occlusion socket; Texture
Maps Occlusion derives a local positive height neighborhood proxy (not measured
scene AO) and can feed it. Native Creative surfaceSettings accepts an explicit
authorized existing image via cavitySource and cavityStrength, including clear.
A previously baked map is not silently overwritten or reinterpreted by scoped
MCP; the artist can clear/convert it. The only existing graph admitted for
cavity-only scoped edits is the recognized isolated two-node private procedural
Height graph; that graph is not edited or replaced. Source resource authority,
native validation, Undo and save/reopen are unchanged.

### Spotlight barn doors (spot-barn-doors.v1)

An opt-in Spotlight-only light-local aperture. Four independent angular cuts
(Left −X, Right +X, Top −Y, Bottom +Y) are percentages of closure from the
outer circular cone edge toward the beam axis, in 0..100. A separate 0..15°
inward blade feather multiplies the existing cone feather. An open blade is
omitted; disabling the aperture preserves the authored values and keyframes
but exactly restores the existing circular cone. Angles follow the evaluated
light rotation, including roll, and are independent of object/camera scale.
All five numeric controls have normal scalar animation tracks. The enable
switch is authored, not animated. Non-Spot controls or malformed/out-of-range
values fail closed. Native direct lighting, secondary radiance, SSS and shadow
catchers share the same aperture; existing finite shadow segments and sample
spreads remain unchanged. This is an angular shutter model, not finite blade
geometry or a physical lens/gobo simulation. Scoped creative lightSettings
patches accept the six typed barnDoor fields; omitted settings are preserved.

### Native Light Linking (light-linking.v1)

Light Linking is an editable project-owned provider in the native Node Editor
(Materials category). Its Inspector selects one composition, actual scene-light
layer IDs (including Ambient), and actual receiving 3D layer IDs; it is not an
Image/Material port or a shared shader mutation. Each receiver belongs to at
most one group. A group with no selected lights receives no native scene-light
direct contribution; no group means all active scene lights. Environment
illumination and legacy composition-level key/fill are separate from native
light layers and remain unchanged. The group follows layer identity, not
material/asset identity or transient GPU slot numbers. A duplicated unassigned
layer starts unlinked. Mesh MoGraph draws share the generator owner's receiver
group; no per-copy authored layers are created. Moving/deleting a linked layer
or composition removes its membership atomically; hidden lights remain in the
authored list but contribute nothing while inactive. Deleting a provider
unassigns its receivers. Every action uses normal document Undo and reopening.

The GPU stores a bounded receiver mask and optional per-mask Ambient SH0
look-up; no extra rays or caster structures. Receiver masks affect direct surface
lighting, shadow-catcher direct contributions, homogeneous SSS incident
illumination, and each actual secondary surface's own reflected/refracted/GI
radiance. Occluders remain in world geometry even when they do not receive the
light they block. Light-linking never suppresses legitimate indirect radiance
from another independently illuminated surface. Native opaque/transparent,
text, map and geometry admission limits already enforced by the renderer still
apply. Effect-generated volumetric/particle lighting and arbitrary graph-created
geometry are not new receiver-linking tiers. Creative MCP lightLinkGroup
creates a fresh provider only with actual composition-scoped receiver/light
IDs; duplicate receiver membership is refused rather than silently reassigned.

### Rounded convex profile solid (rounded-convex-bevel.v1)
Opt-in, separate `roundedBevel` form with depth, physical shoulder width/radius,
outline cornerRadius, 2–6 shoulder segments and 2–4 cornerSegments. Preserves
legacy hard Bevel Profile exactly. The static unmodified closed Shape must
have 4–8 strictly convex straight edges; corner radius must exceed shoulder
radius by at least 10%, tangent offsets must fit each adjacent edge. Invalid,
degenerate, concave, overlapping, unsupported Fine relief requests refuse.
Actual indexed geometry has both quarter-round shoulders, rounded outline
arcs, shared side/cap vertices, continuous analytic indexed normals, correct
winding and bounded geometry; no smooth-shading-only substitute. Optional
metric UV follows arc-length shoulder and side distance at a common texel
pitch, back cap remains an explicit separate island.

Certified closed-normal Height and analytic object field admit this exact
native rounded topology separately from machined hard-chart validation.
Curved joins share welded indexed dyadic positions and normals; triplanar
Height uses the identical undeformed source corner normal field. The signed
displacement amplitude is at most 40% of the conservative transformed
minimum curvature radius (sample centered at 0.5, so actual maximum offset
20%); finite orthogonal scale ratio at most 2, true triangle fold checks.
Motion uses one dyadic refinement level; authored/Final bounded by 8,192
refined triangles per rounded solid (up to three levels) and existing global
scene/ray admission. No rounded Fine tier, arbitrary concave or imported
closed geometry. A distinct rounded modeling node and native inspector /
scoped creative profile form create the same editable geometry recipe.
