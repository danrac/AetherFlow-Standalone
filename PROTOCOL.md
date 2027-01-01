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

### Native capability dispatch and live Studio tools (2026-12-11)

File → Scripts → **Native Application Tools…** opens the advanced native tool
console. Connect to the active composition to inspect it. Reversible edits,
composition creation, and generation of portable text assets require separate
host grants selected in the console. Permission changes close the previous
connection and invalidate its prepared state. No tool runs on project load,
graph reevaluation, scrubbing, or import. No external endpoint is enabled.

`capabilities::dispatch` defines a typed Invocation and host-created,
non-deserializable Grant. Its schemas are included in the registry's additive
`nativeDispatch` contract. Older registry entries remain partial metadata;
only the native dispatch subset is invocable through this interface.
Invocation v1 requires `sessionId`, `expectedRevision`, `capability`, and
`arguments`; unknown fields and stale sessions/revisions are rejected.

| Capability | Native arguments / behavior |
| --- | --- |
| composition.inspect | compositionId; dimensions and stable layer IDs/names |
| layer.inspect | compositionId, layerId; text metadata, source dimensions, shape and masks |
| layer.rename | compositionId, layerId, name; prepare a scoped rename |
| composition.create | id, name, width, height, fps, duration; prepare a new empty composition |
| composition.update | compositionId, patch; change only supplied name/dimensions/fps/duration |
| geometry.layerShape | compositionId, layerId, shape; primitive/polygon/cubic geometry or null to remove the local shape |
| geometry.maskShape | compositionId, layerId, maskId, shape; address an existing stable-ID mask; preserve tracks and validate topology |
| text.content | compositionId, layerId, content; preserve typography and fork only the target layer's text source |

All edits use the existing typed `session::Command` and atomic validation/history
path. The added serialized command operations are `createComposition`,
`updateComposition`, `renameLayer`, `setLayerShape`, `setMaskShape`, and
`setTextContent`. They never change active composition selection implicitly.
Old project schemas and existing commands are unchanged. `setTextContent` carries
host-prepared outline information; Rust verifies it against the captured content
and the original typography before using it. It does not admit arbitrary SVG
content as a native tool argument.

`capabilities::live::Host` is held by each Studio window and polled by its owner
thread. Internal workers receive a Client with bounded nonblocking requests, not
mutable Session access. There are at most eight clients, sixteen queued requests,
and eight requests drained per frame. Arguments are bounded to 64 KiB and queued
inspection results to 1 MiB. This bounds queue work by count; it is not a latency
or application-responsiveness qualification. Validation and text shaping still
have owner-thread costs.

Prepared edits retain an immutable validated scratch document. Each pending edit
has an opaque preview ID, original session/revision, and grant. Clients may read
that scratch composition/layer and request a composition/frame-bound GPU preview.
Live reads preserve the pending edit; preparing another edit, an invalid new edit,
discard, disconnection, cancellation, session replacement, or a revision change
invalidates the previous preview. There is one pending journal per connection.
Failed Extend operations are distinct from replacement: they keep the previous
valid journal and its preview identity unchanged.
The console renders off the UI thread using the existing strict GPU renderer and
native GPU display path, without CPU pixel fallback or file export. Results are
checked again against the exact live session/revision/preview before display.

**Approve & Apply** is a separate host-only path. Worker requests cannot carry
approval, commit, grants, paths, fonts, replacement documents, or raw Commands.
The host consumes the exact pending journal once, rechecks every accumulated
operation's authority and the live revision, and commits one labeled undo action.
**Extend current edit** / `Client::extend(previewId, invocation)` appends a
registered tool operation against the validated scratch state. Successful writes
rotate the preview ID and retire old render handles. Failed extensions preserve
the previous valid journal for recovery; they do not become part of it. Scratch
reads through Extend do not consume the 64-command journal limit or rotate its
identity. Ordinary Invoke / Prepare retains its replacement semantics.

Creation authority permits settings edits and inspection only for exact new
composition IDs already created in that private journal; it grants no rights to
other compositions. Every extension must leave a valid document. Coupled changes
that require an invalid intermediate state still need an atomic domain command
or a future batch-tool interface. Trusted callers retain the existing atomic
Command batch API.

Text outline creation additionally requires an existing canonical host asset
root. The console explicitly enables the project's Media folder; tool arguments
cannot choose a directory. Each grant allows at most eight text preparation
attempts, each outline at most 4 MiB, with the existing 16,384-byte text and
1920×1080 source bounds. Native text edits require a regular installed font file
at most 64 MiB. Files use fresh IDs and exclusive creation, and are retained for
history/save/redo, including after discard or failed later validation. Document
undo does not delete generated files. This asset mechanism is not an untrusted
Python sandbox. Typography changes, composition duplication/remapping, broader
path/effect commands, agent execution and MCP remain later milestones.

See the [native-agent audit](docs/NATIVE-AGENTS-AUDIT.md) and
[progress record](docs/NATIVE-AGENTS-PROGRESS.md) for test scope and remaining work.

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


### Native agent orchestration (development)

`agents::Run` uses the same live capability Client/Host and retained scratch
journal. The reasoning provider receives discovered schemas and scoped
observations; Rust constructs Invocation session/revision fields and validates
every action. Only a registered `call` or `finish` action is admitted. `finish`
with pending edits stops at host approval; it cannot commit. Agent execution has
bounded steps, error recoveries, context/output bytes and elapsed time. Stop,
drop, stale session/revision and failure revoke its client. This introduces no
new external protocol or MCP listener. See `docs/NATIVE-AGENT-RUNTIME.md`.

## Native agent packages and reference nodes (development)

Agent manifests use `format: "aetherflow.agent"`, `schemaVersion: 1`, a bounded
ID/three-part version, model, tools, Rust permission flags, input/output types,
execution limits, `approval: "always"` and `validation: "latestScratch"`.
Markdown behavior is stored in `INSTRUCTIONS.md`; portable import/export bundles
contain `{manifest, instructions}`. They cannot supply executable code or grants.
A package allowlist narrows both native discovery and invocation. The host alone
constructs object scopes and approves transactions.

Workflow `agent` and `resource_ref` kinds require `agent-nodes.v1`. Optional Agent
settings persist only `{package, prompt, requireEdit}`. Typed CompositionRef,
LayerRef and AssetRef edges carry validated IDs; completed Agent Text/Data outputs
are scoped to their exact live session/revision. These outputs and all execution
state are transient, never loaded as executable work from a project or package.
Only an explicit host Run action may start the native Qwen runtime. Reference
resolution, preview/render, graph reevaluation and undo/redo never start or replay
an agent. The existing Host consumes approval exactly once. See
[Agent Manager and nodes](docs/AGENT-MANAGER-AND-NODES.md) for current supported
connections, text-only provider limits and separate acceptance evidence.

## Adaptive lower-third preparation (development)

Native capabilities now expose `composition.duplicate`, `text.bounds` and
`production.lowerThird`; discovery includes their input/output schemas and
permission, precondition, side-effect, error and undo metadata. Duplication
uses stable fresh layer IDs and remaps supported internal ownership links.
Unknown ownership references are rejected. `text.bounds` reads portable outline
geometry at a scoped composition/frame, with explicit mask/effect exclusions.

`production.lowerThird` accepts `{binding, variations}` with exactly three
name/title pairs. The binding selects composition, two text roles, one plate,
explicit mask references and a fully revealed reference frame. It requires
separate host-scoped production, composition-creation and text-asset permissions.
It proposes twelve granular commands in one private scratch journal. Font size,
graphic height and authored transforms/animation stay unchanged. Unsupported
layouts or impossible canvas/padding/overlap constraints return structured errors.
Text preparation is bounded to eighteen attempts for a production grant; ordinary
text grants retain eight. The journal remains limited to 64 commands and permits
one successful production batch. Text outline file writes require separate
approval and are retained for redo rather than document-undoable.

Prepared results expose all three composition IDs and actual name/title labels.
The runtime must inspect every resulting composition in the latest scratch
generation before finish. Only explicit host approval commits; one approval is
consumed once and yields one undo operation. Native previews can select each
variation. Agent outputs return all three live revision-tagged references. Graph
reevaluation cannot start a run or replay its edits. This slice performs geometry
validation; model-driven visual validation is still unqualified. See
[adaptive lower-thirds](docs/ADAPTIVE-LOWER-THIRDS.md) for limits and acceptance.

Production discovery narrows resource-reference fields to actual granted live
templates, editable text/background layers and mask owner/ID pairs. Its
`resourceScope` records the origin session/revision. These are selection schemas,
not copies of authoritative project state; invocation independently revalidates
IDs, ownership and revision. Internal Qwen chat uses a transient `af_finish`
control function when Rust permits completion. It returns Finish only and is
not an application capability or an approval/commit command.

### Local production vision controls (development)

`production.review` takes an empty object and produces a bounded asynchronous
native frame-review request. The runtime returns structured per-composition local
vision critiques and native mask measurements with exact preview/frame provenance.
`production.correctMasks` takes `compositionId` and appends one native validated
right-edge text-mask correction to an existing production journal. It cannot
modify the template or take model-supplied geometry. The vision-enabled manifest
validation is `latestScratchVision`; host approval requires fresh completed review
evidence and no unresolved native mask clipping. Models cannot record approval
evidence or commit. Mutation invalidates evidence. See
[local vision review](docs/LOCAL-VISION-REVIEW.md) for limits and CPU/readback scope.


Host-scoped story preparation can admit an exact resource budget of up to 128
commands for a new-composition-only authoring grant. Ordinary grants retain the
64-command limit; model/tool JSON cannot change this resource admission. This
does not authorize additional operations, sources, existing-composition edits or
commits. Discovery reports the current grant budget. Native validation and the
one-preview/explicit-approval/one-Undo contract remain unchanged.
