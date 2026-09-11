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
1..256 layers and the document retains the 4,096-key total and 1 MiB JSON bounds.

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

Imported files are copied into a managed directory. Imports allow 512 MiB per
file; SVG/OBJ parsing allows 16 MiB. Media helper operations time out at 30 seconds.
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
