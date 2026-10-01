# Private stdio protocol v1

`afs-bridge` owns one Session. It reads one UTF-8 JSON request per newline from
stdin and writes one JSON response per newline to stdout. There is no listening
port, daemon, GUI RPC endpoint, script auto-loading or Python dependency in the
editor. The child process has the caller's normal permissions; it is not a sandbox.

Envelope: `version: 1`, caller-provided `id`, and `op`. Optional operation fields:
`expectedRevision`, `commands`, `path`, `frame`, `compositionId`. Unknown envelope/command fields
are rejected. Lines over 1 MiB and incomplete final lines are discarded and the
process exits without executing that request. Rust serde/document validation is
the authoritative admission contract; [envelope schema](examples/protocol-schema.json)
describes the transport shape. [CONTRACT.md](CONTRACT.md) defines document values.

| Operation | Inputs | Result / behavior |
|---|---|---|
| query | none | revision, dirty, document |
| apply | expectedRevision, commands | atomic batch, one undo item; new revision |
| prepare | expectedRevision, commands | validate scratch state; keep one pending batch; no document mutation |
| commit | none | commit the pending batch if its revision still matches |
| cancel | none | discard the pending batch; no document change |
| undo / redo | expectedRevision | one history operation; monotonic new revision |
| open | expectedRevision, path | load a valid document through one undoable replacement |
| save | expectedRevision, path | validated serialization and atomic save; retain per-path external-change baseline |
| activate | expectedRevision, compositionId | select an existing composition; revision changes, no undo entry |
| render | frame, path | CPU-reference RGBA8 sRGB PNG at frame (default 0) |

Success: `{"version":1,"id":7,"ok":true,"result":{...}}`.
Failure: `{"version":1,"id":7,"ok":false,"error":{"code":"REVISION_CONFLICT","path":"expectedRevision","message":"..."}}`.
Malformed JSON may not have a recoverable id. No stack traces or protocol chatter
are written to stdout. The process ends on EOF; pending work is never committed
on disconnect. There is no cancellation claim for a save/render already executing.

Commands are the same serialized enum used by the GUI:

- `property`: layer id, property name and typed `value`; supports all five transform/opacity properties.
- `position`: layer id and `value: [x,y]` (base value).
- `opacity`: layer id and numeric `value` (base value).
- `track`: layer id and a complete typed `value` track with property, interpolation
  and keys. Tracks override base values; callers deliberately replace keys.
- `removeTrack`: layer id and `property`; position/anchor/scale/rotation/opacity.
- `name`, `color`, `size`, `visible`: layer id plus appropriately typed value.
- `addSolid`: a complete `value` Layer; `removeLayer`: layer id.
- `compositionSettings`: `name`, `width`, `height`, rational `fps` and `duration`;
  changes all composition settings atomically and refuses keys outside the new duration.
- `layerOrder`: complete `value: [layerId, ...]` in bottom-to-top order.
- `replaceDocument`: complete `document`, validated before later batch commands.

Example batch (assuming fresh revision 0):

```json
{"version":1,"id":1,"op":"prepare","expectedRevision":0,"commands":[{"op":"position","layer":"solid-red","value":[80,110]},{"op":"opacity","layer":"solid-red","value":0.8}]}
{"version":1,"id":2,"op":"cancel"}
```

The batch above changes nothing after cancellation. To commit it, prepare again
and send `{"version":1,"id":3,"op":"commit"}`. On the animated demo these base
values are overridden by its tracks; replace a track to change the animation.
The functioning [Python example](examples/build_animation.py) constructs its own
complete composition and tracks rather than relying on such implicit overrides.

Tested errors include malformed batches, stale revisions, observed external file
changes, commit after cancellation, and disconnect before a newline. Preparing a
new batch discards an earlier pending one before validation. A failed batch cannot
partially mutate the document. Undo restores the whole committed batch.

Version changes must be explicit. Unknown protocol versions fail; future schema
migrations are not silently applied. Project extensions preserve the document's
existing namespaced-data contract.

Version 0.5 adds Smooth/Hold through the same Track command. The document must
declare `eased-tracks.v1`; use a validated ReplaceDocument transaction to add that
feature with the track. The existing `linear` subset is unchanged. New commands
are additive protocol-1 operations; old binaries reject unknown commands/features.
Sequence export is available through the `afs sequence` CLI; the bridge's `render`
operation remains a single PNG and does not gain implicit background jobs.

Version 0.7 source/comp creation and source/effect edits use validated
ReplaceDocument transactions. Property/Track adds the transform feature gate when
needed; full replacement documents must declare their features. IDs and reference
graphs are validated before mutation. Paths in an `open` request resolve relative
to that project; direct ReplaceDocument callers should supply absolute media paths.
Activation invalidates any prepared batch through its changed revision.

## 0.8 layer timing and mesh transforms

Validated replaceDocument transactions admit optional timing and objectTransform
layer fields, gated by layer-timing.v1 and object-transform-3d.v1. See CONTRACT.md
for exact clocks and ranges. AddSolid keeps its existing JSON shape. Older readers
refuse these documents rather than silently dropping timing or 3D state.


### 0.9 alpha extension

Compact icon toolbar, grouped properties, floating workspace panels, Item Viewer, serial render queue, rectangle/ellipse shapes and masks, and keyable XYZ OBJ transforms with shared opaque scene depth are implemented. New document features: `animated-3d.v1`, `shape-masks.v1`, `scene-3d.v1`. See PROTOTYPE.md for alpha bounds and usage. Validation: 74 Rust tests, format/lint/release build and 163 real Metal cases passed.

## Live editor

File → Scripts now provides an explicit Python proposal/preview/apply workflow against the open Session. It is separate from this private headless bridge. See [Live scripting](docs/LIVE-SCRIPTING.md) for the input/output protocol, trust model, cancellation and installation limits.

The `expression` command sets/removes a versioned scalar layer expression. Inputs: `layer`, `property`, `value` (null to remove, otherwise `{version:1,enabled:boolean,source:string}`). See [Expressions](docs/EXPRESSIONS.md) for syntax, units, fallback and limits. It follows normal atomic batch and stale-revision rules.

`addPrimitive` takes `kind` (`cube`, `sphere`, `cylinder`) and creates a native
project source plus a spatial layer in the active composition. Use ordinary
query IDs and property commands for subsequent edits. It is atomic and undoable.

## Explicit camera authoring commands (0.42.0)

The open-editor Scripts proposal and the command bridge accept:

```json
{"op":"cameraFromView","view":{"target":[320,180,0],"yaw":25,"pitch":10,"distance":960}}
{"op":"activateCamera","layer":"stable-camera-layer-id"}
{"op":"activateCamera","layer":null}
```

The first creates a new camera and makes it active. Units are composition pixels
and degrees. The latter commands edit camera visibility only, leaving animation
and trims intact. Normal expected-revision, prepared edit, atomic batch and undo
rules apply. Introspection exposes `scene.camera.fromView` and
`scene.camera.activate`; full capability coverage is still incomplete.

## Text extrusion (0.43.0)

```json
{"op":"textExtrusion","layer":"text-layer-id","value":{"version":1,"depth":24,"side_color":[0.18,0.18,0.22]}}
{"op":"textExtrusion","layer":"text-layer-id","value":null}
```

The same command runs in live script transactions and the command bridge. Enabling
requires readable outlined text and supported geometry; failure applies nothing.
The `layer.textExtrusion` capability documents units and bounds.

## Native 3D antialiasing (0.44.0)

`{"op":"sceneSamples","samples":4}` enables four-sample coverage for the active
composition. Samples must be 1 or 4. `composition.sceneSamples` describes the
shared handler, units, resource implications and revision/undo rules.

`material` takes `layer`, `surface` and `light` through the normal expected-revision transaction. `layer.material` describes its schema, linear color/world-direction units and shared-light side effect. Smooth true requires native primitive geometry; false retains existing faceted behavior.

The `material` surface accepts optional `imported_normals` (false default). It requires an imported mesh source and persists as `mesh-normals.v1`. UI and scripts use the same atomic handler; this uses authored corner normals and does not generate missing normals.

The `material` command accepts optional `surface.texture`, an existing still-image project ID. Missing references or UVs reject assignment atomically. CPU textured evaluation is explicit in capability/inspector; null clears it. Base color multiplies the sampled RGB; image alpha multiplies layer alpha.

`material.surface.mapping` optionally supplies address (clamp/repeat/mirror), scale [U,V] and offset [U,V]. All fields are required when mapping is supplied; the entire field may be omitted for old defaults. Units are UV coordinates, scale precedes offset. Validated atomic edit, not a separate UI-owned state.

Native cube/sphere/cylinder layers accept the existing `material` command's
`surface.texture` image-item ID. The same validated handler adds the
`primitive-textures.v1` requirement and generates the version-one coordinates.
UI, scripts, undo and saved projects share this assignment; there is no separate
primitive texture command or duplicated media path.

`material.surface.filter`: optional `bilinear` or `trilinear`, default bilinear.
The existing Material transaction adds texture-mips.v1 for trilinear and
validates it on save/open. The live inspector and capability schema expose the
same parameter; no secondary material state or render-only settings are added.

The Material capability accepts optional `light.fill` (null or an object with
intensity, color and direction). It validates the same bounds/nonzero direction
as the key light, adds fill-light.v1 and commits with the material in one atomic
transaction. The live inspector uses this handler; no separate light state is
held by the UI or renderer.

`addLightController` takes no parameters and atomically creates a 3D null and
binds the key light, unless already bound. Inspect `Light.controller` for its
stable layer ID. Use the existing Track/Property commands for objectRotation
keys (Channels is only for separated 2D dimensions). Material.light.controller
can bind an unparented 3D null in the active composition or clear with null.
