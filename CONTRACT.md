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
