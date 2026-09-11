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
