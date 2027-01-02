# AetherFlow MCP creative control

Latest integrated-local-agent continuation: [implementation and current qualification](INTEGRATED-LOCAL-CREATIVE-AGENT.md). Earlier results below retain their dated source hashes.

The optional `afs-mcp` executable exposes native scoped capabilities over local
stdio. Ordinary Studio startup enables no listener. The first real creative
benchmark used this Codex agent, actual MCP JSON-RPC, and a running Studio Session;
see the implementation report (internal report not distributed).
Codex desktop registration/reconnection itself has not been exercised.

## Artist messages to an active external assistant

Editing access and message delivery are distinct. An ordinary MCP connection
can already perform the native tools authorized by Studio, but that does not
mean the external client accepts unsolicited chat. The Creative Assistant's
External assistant route enables Send only after the connected client has
explicitly registered and actually polled the native artist-message inbox.
The draft remains unchanged if the route is unavailable.

A message-capable client must keep the **same** authorized live stdio process
open, call `aetherflow.assistantMessages` with `{"action":"register"}`, then
actively poll with `{"action":"poll"}`. The idle poll lease is 30 seconds.
A real accepted result includes the artist text, prompt ID, and exact project
session/composition/revision. Deduplicate that ID, use only the existing
authorized native tools for requested changes, and return an actual artist-facing
reply with `{"action":"reply","promptId":"<received ID>","text":"..."}`.
An accepted message may wait while native tools execute; no concurrent poll is
required during a native render. Before stopping, unregister on the same
connection. The owner can cancel a message or revoke its connection; a message
that has already started independent external work does not promise that work
has been stopped. The reference client only permits polling/cancelling an
already-running native preview while it is in flight. Once that job ends it
checks the actual mailbox again before any new edit, commit or reply.

A minimal local terminal client is provided in
`tools/external_assistant_client.py`. It verifies the signed macOS application,
uses its existing private connection file without printing the bearer, and
keeps one native MCP stdio child for registration, polling, and replies:

```sh
python3 tools/external_assistant_client.py \
  --app "/Applications/AetherFlow.app" \
  --connection "/private/authorized-connection/connection.json"
```

When the terminal reference client is included in a signed release, the same
inert script is at `Contents/Resources/Tools/external_assistant_client.py`.
Use the system Python interpreter explicitly for this terminal-only adapter.
Studio does not install a model or Python runtime. For example:

```sh
python3 "/Applications/AetherFlow.app/Contents/Resources/Tools/external_assistant_client.py" \
  --app "/Applications/AetherFlow.app" \
  --connection "/private/authorized-connection/connection.json"
```

Type a real reply in the terminal, or `/stop` to disconnect. The optional
`--json-lines` mode is for an explicitly started **local** client adapter: it
emits actual ready/prompt/replied/cancelled events and accepts reply, stop, or
explicit discovered native tool requests. A native tool request is not inferred
from artist text; the connecting client must decide what to do, inspect the
native result and obtain ordinary authorized commit evidence. Returned native
images are passed to the local client for review, not uploaded or silently
converted. No model, cloud endpoint, shell command, or provider is started by
this adapter.

This is a pull mailbox. An existing ChatGPT/Dot connection or terminal AI that
only supports request/response editing tools **does not automatically become a
message-capable assistant**. It must actively invoke the inbox tool from its
own persistent session or use a compatible local client adapter. A separately
started process does not share the registered assistant identity. No general
unsolicited push or automatic external-model invocation is implied.

### Optional built-in local model

The Model Connection panel can explicitly launch an owned local helper for an
installed Ollama model. This is distinct from a manually connected external
assistant and is not a cloud Dot or Codex session. It uses only the fixed
loopback Ollama endpoint, validates the selected installed model and its digest,
and requires a genuine synthetic tool-call handshake before registering.
An advertised image capability must separately pass synthetic recognition
before the helper registers a vision claim. A text-only connection cannot Send
a draft with attached images; remove the attachments or connect a verified
vision-capable assistant. Local automatic inspection is the default. An
experimental native creative harness is separate and requires explicit
authoring consent plus scoped native editing/commit permissions and actual
qualification. It must not be presented as successful authoring based solely on
model discovery or synthetic tool admission.

A registered vision client may use `registerWithVision` or
`registerWithHistoryAndVision`. The native inbox returns immutable, bounded
lossless image snapshots as actual MCP image content and structured attachment
bytes. No source file path is transferred. Attachment data is transient and
is cleared on reply, cancel and revoked/stale scope. Legacy registration
remains text-only. Selecting an image is not permission to send it until the
artist explicitly sends the message.

For a current accepted vision-capable message, `aetherflow.compareReference`
can compare one actual completed full-frame or Full-mode independent native ROI sample from that same
adapter with one explicitly attached reference image. It verifies the
current owner session, revision, active composition and scratch provenance;
select a rectangle in the returned image's actual pixel coordinates. The
two actual presentation crops use a disclosed uniform centered fit, not a
stretch or inferred camera match. A native ROI uses its original composition
pixel origin and authorized full composition extent for the reference fit,
without performing a hidden full-frame render. It is not commit evidence. The independent
`composition.inspect` option `visionCandidates` takes a frame, original
composition pixel rectangle and up to sixteen known layer IDs to return
projected native selection-cage candidates and resolved native light metadata.
Neither operation identifies per-pixel objects, occlusion, reflections or
light causality. Native qualification of these new routes remains a release
gate.

The automatic harness discovers exact native capabilities or individual
operation schemas, supplies live session/revision/owned scratch IDs, and keeps
native validation, exact render and diagnostics as the authority for commit.
Save is possible only after commit/discard, with native `saveAuthorized` and
an owner-selected target; a model cannot choose a filesystem path. The external
connector retains its complete explicitly approved native capability surface.

## Build and launch

Use the existing pinned toolchain and dependencies:

```sh
sh tools/cargo.sh build --offline --locked --release --bin afs-mcp --bin aetherflow-studio
```

Choose one explicit mode:

```sh
# Independent immutable document, inspection and GPU previews only:
target/release/afs-mcp --headless-read-only /absolute/project.afp
# Independent blank document; ONLY new compositions may be authored:
target/release/afs-mcp --headless-create /canonical/parent/NEW-directory
# Actual Studio owner, using its operator-authorized connection:
target/release/afs-mcp --live /private/scratch/connection.json
```

In Studio, Preferences → External Assistants is the interactive way to grant
local access. The compact page shows connection status and a concise scope;
Change permissions reveals the exact controls. Connect is explicit. Closing
Preferences or the Assistant Review does not disconnect a background connection.

An owner who wants to authorize once can select Auto-connect this project on
launch before Connect. Optionally select Reopen this saved project on launch.
The exact canonical saved project and document identity determine remembered
project-wide authority; an explicitly composition-scoped legacy connection
still matches only its authorized composition. A different project, failed open,
dirty/migrated open or unavailable saved project never receives authority. Remembered access permits the explicitly
selected active-composition edit, bounded commits, text/fonts and private generated
inbox, and the native project-read scope. New composition creation, exact import
files and folder organization remain session-only permissions. A private
application-profile policy remembers these choices, not credentials or project
content. Each launch has a fresh private endpoint and fresh bearer. Disconnect
retires the current endpoint; Revoke removes both current access and remembered
authorization.

A local client may use the stable profile-bound launcher instead of obtaining a
new connection path manually:

```sh
afs-mcp --live-paired-status
afs-mcp --live-paired
printf '%s' '{"action":"context"}' | afs-mcp --live-paired-request
```

This locator only discovers the existing authorized native owner; it cannot start
Studio or extend access. A retained `--live-paired` MCP process can reconnect
to a fresh endpoint for the same remembered policy; refresh `aetherflow.session`
before any new edit/render request. Revoked or changed permissions require
explicit new connection. Headless generated publication also accepts
`--publish-paired-generated-image <uuid> <displayFilename> <png|jpg|jpeg>`.
Optional explicit operator flag `--allow-workflow <stable-existing-workflow-id>` (up to eight distinct IDs) authorizes editing a native graph already consumed by the exact active composition. Requires `--allow-edit-active`. Actual bound layer/material ownership, supported node types, and already approved read dependencies are checked; shared graphs or unrelated composition owners are refused. This per-connection grant is not retained in project files or remembered auto-connect policy. A normal active-composition grant does not automatically adopt arbitrary artist graphs. Native graph inspection exposes only the explicitly authorized additional graphs.

The connection and generated inbox paths may be copied from Advanced; tokens
are never displayed or saved in a project. Artist review shows the draft and
Approve/Discard actions rather than raw technical consoles.

An owner may instead **explicitly authorize the exact saved active composition
when launching Studio**. Use one canonical project path, its actual active
composition ID, and a new private scratch directory directly under the canonical
local temporary directory. Choose only the permissions the owner approved:

```sh
# Example owner launch (replace paths and exact native ID):
aetherflow-studio /absolute/project.afp --authorize-local-mcp \
  --composition comp-001 \
  --connection-root /private/tmp/aetherflow-mcp-example-unique \
  --allow-edit-active --allow-task-commit --allow-text-fonts --allow-generated-inbox
# No GUI pairing or floating tools panel is needed for the explicit command. Wait for connection.json.
afs-mcp --live-status /private/tmp/aetherflow-mcp-example-unique/connection.json
printf '%s' '{"action":"context"}' | afs-mcp --live-request /private/tmp/aetherflow-mcp-example-unique/connection.json
```

All scope flags are individually opt-in; omission is read-only, and
`--allow-create-compositions` is separate. The generated inbox is private to this
session and requires active edit plus bounded task commits. Import arbitrary
paths is not granted. The native open must actually succeed, match the active
composition, and retain an unchanged saved project identity before the listener
starts. No grant starts after an invalid or failed open. The prior
`AETHERFLOW_MCP_SCRATCH` / `AETHERFLOW_MCP_EDIT_ACTIVE` environment route is
retired because it implicitly granted creation/text/commit authority.

`--live-request` reads exactly one bounded typed native request from stdin and
returns the native structured result or error; it uses the same authenticated
owner queue, authorization, revision, journal, preview, and commit checks as
MCP stdio. It is not a generic shell/file operation. Use authenticated Context
to obtain current session/revision and granted asset IDs. The private connection
file contains a bearer credential; do not print its content or include it in a
project, log or delivery. An ordinary file open cannot authorize a connection.

A full-resolution PNG that exceeds the existing inline image allowance may be
requested explicitly with the authenticated native `renderArtifact` request.
It uses the same actual Preview renderer, exact divisor, revision check,
cancellation and preview allowance, not a separate export or quality downgrade.
For fast look development, MCP `aetherflow.render` with explicit `intent:"interactive"` (ordinary inline PNG2MiB guard), or headless `renderInteractiveArtifact` (bounded artifact transport), accepts `divisor: 2` or `4` only. It renders the already-qualified native Auto projected raster with authored Preview pass settings and returns actual extent and `previewQuality: interactive-native-reduced`, `commitEvidence: false`. If the scene is incompatible, it refuses with `UNSUPPORTED_INTERACTIVE_PREVIEW`; it never silently falls back to full-raster boxes. It does not satisfy exact render evidence before commit. Use ordinary `renderArtifact` once on the accepted latest scratch and native diagnostics before committing. The regular Preview, RAM and Final routes do not change.

The existing 2 MiB inline preview limit is unchanged. A local artifact may use
up to 16 MiB of actual PNG bytes and 8,388,608 pixels, in individually hashed
512 KiB chunks within the existing bounded loopback response. No host file path
or folder grant is added. For a local operator command, redirect verified binary
stdout to an explicitly chosen private scratch file; stderr reports the exact
revision, resolution, byte count and SHA-256:

```sh
printf '%s' '{"action":"renderArtifact","session":1,"revision":0,"preview":0,"composition":"comp-001","frame":0,"divisor":1}' |
  afs-mcp --live-render-png /private/scratch/connection.json > /private/scratch/full-preview.png
```

Use `--live-paired-render-png` without an endpoint argument for an active remembered
connection. Replace IDs/revision using the current authenticated status. A failed or stale
request writes no PNG bytes to stdout. The shell operator selects the output
path; the native host never receives it.


The optional operator environment `AETHERFLOW_MCP_REFERENCES=/canonical/library`
loads an artist-maintained `references.json` at connection creation. Each entry
requires approval, rights, provenance, and an exact digest for attached files.
This is host configuration, never a tool argument; a remembered or explicit
CLI authorization does not inherit this separate reference-library permission. Likewise Studio accepts
`AETHERFLOW_MCP_PROTECTED=/absolute/protection.json`, a bounded array such as:

```json
[{"compositionId":"comp-001","layerId":"brand-mark","property":"layer"}]
```

Supported protection properties: layer, sourceText, typography, position,
transform, tracks, effects, masks. Values are captured by Rust from the actual
Session. Protection enforces authored values; it does not prove unchanged visible
pixels, ancestor transforms, occlusion, or an entire brand system.

## Codex connection configuration

Example `config.toml` entry (replace paths yourself):

```toml
[mcp_servers.aetherflow]
command = "/absolute/checkout/target/release/afs-mcp"
args = ["--live", "/private/scratch/connection.json"]
```

For a standalone scratch task use `args = ["--headless-create",
"/canonical/parent/NEW-directory"]`. Each fresh launch needs a new output directory.
No configuration is installed by this implementation. Consult the
[Codex connection documentation](https://developers.openai.com/codex/mcp)
for the host's current setup/reconnect procedure.

## Minimal handshake and discovery

The server implements [MCP 2025-11-25 stdio](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports):
UTF-8 JSON-RPC, one message per line, logs only on stderr.

```json
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"creative-agent","version":"1"}}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","id":2,"method":"tools/list"}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"aetherflow.session","arguments":{}}}
{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"aetherflow.capabilities","arguments":{}}}
```

Use the actual sessionId/revision/composition IDs in subsequent calls:

```json
{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"composition.inspect","arguments":{"sessionId":1,"expectedRevision":0,"arguments":{"compositionId":"comp-001"}}}}
```

| Tool family | Behavior |
| --- | --- |
| session / capabilities | Actual authorized context, assets, selection/playhead when live, revision, remaining budgets, protected criteria, native contracts |
| composition.* / layer.inspect / text.bounds | Native inspection and scoped settings, creation, duplication where authorized |
| creative.edit | Editable text/shapes, properties/tracks, duplication/order/parenting, stacks, supported 3D, align/stagger; compose primitives freely |
| effects.inspect | Native catalog/defaults/ranges/runtime registration; GPU readiness still requires actual rendering |
| creative.operations | Discover registered operation kinds and retrieve selected authoritative schemas; selection never expands grants |
| fonts.inspect | Host-selected font IDs; models cannot choose font paths |
| design.library / referenceImage | Local principles, editorial and opt-in reference-driven 3D practice. Artist-approved metadata and digest-verified PNG/JPEG MCP images |
| design.diagnostics | Sampled 2D bounds/safe areas, missing assets/fonts, timing/document checks; optional declared alignment/spacing/overlap tests |
| aetherflow.render / renderJob | Async native GPU frames/contact sheets, poll/cancel, actual PNG content and revision/frame provenance |
| aetherflow.export | Exact native GPU PNG sequence under host-selected output root; poll/cancel using renderJob |
| aetherflow.transaction | Exact scratch commit/discard, pinned save, connection-owned latest undo/redo, authorized composition activation/playhead |

All available tools are grant-filtered. Every native call requires current
sessionId/expectedRevision and nested `arguments`. Prepared edits return a previewId;
pass it consistently for scratch inspection/render/diagnostics/commit. Mutation
invalidates previous render/diagnostic evidence. Autonomous creative commits require
a render and error-free native diagnostics of the latest scratch. Warnings allow
intentional offscreen motion and unconventional layout. Subjective quality still
requires visual judgment. text.bounds is **xywh**; diagnostic source AABBs are **xyxy**.

## Safety, budgets, and implementation boundary

Studio remains the only live Session owner. Loopback IPC uses an ephemeral port,
0600 fresh endpoint file, host-created credential, session identity checks and a
bounded worker pool. It is a private typed transport behind MCP, not public HTTP.
Owner-thread polling serializes commands; workers render immutable snapshots.
Stale revisions/results are rejected before/after rendering. IPC timeout/drop
cancels queued/ongoing work; a commit already admitted by the owner cannot be
retroactively uncommitted by cancellation. Reconnect to inspect uncertain results.

Native scratch journals hold at most64 commands. Each grant permits64 preview
requests,600 sequence frames,64 editable-text creation/replacement attempts;
render calls sample1..8 frames, diagnostics1..16 frames. One MCP render job is
active at a time, with a120-second watchdog. Input is128KiB, native arguments64KiB,
response32MiB, and individual preview PNGs2MiB. Reduced previews use native GPU
resampling. Sequence export forces PNG8 on an immutable copy and never overwrites
existing output directories. Whole-project save/sequence staging additionally requires
read authorization for all current compositions and assets; partial-scope callers
can still render authorized frames. Frame counts are bounded; export byte/free-disk
reservation is not implemented. I/O errors can leave partial new output. Save is pinned to a new host-authorized project path
with subsequent external-change detection. Outline resources are retained for
undo/redo. Asset/font files are not an operating-system sandbox.

No MCP tool executes shell/Python, arbitrary processes, networks, raw document
replacement, permission escalation or arbitrary filesystem writes. Headless bridge
and trusted live Python proposals remain available through their existing boundaries.
Windows live IPC currently fails closed until native private-ACL enrollment is
implemented/tested; native Windows/GPU acceptance is unverified.


### Optional reference-driven 3D practice

`design.library` additionally supports `kind: "reference3d"` in this source candidate.
Query relevant design/geometry/material/lighting/review decisions; limit 1–8. It is
professional practice data, not an execution plan, task route, artist approval, or
permission grant. Native planning models get a small optional discovery pointer
when their host grants this capability; external clients discover the typed kind
through normal MCP tool discovery. Intentionally restricted workbench scopes remain
restricted. See [the model-neutral creative harness](REFERENCE-DRIVEN-3D-CREATIVE-HARNESS.md).

Complex native effect/material schemas remain partial: Rust validation is
canonical. Transport lifecycle tools currently live in the adapter rather than the
native authoring registry. Native GPU contact sheets and approved-ID media imports are implemented and exercised. General glyph selectors, comprehensive graph schemas and successful autonomous local creative qualification remain gaps; see the matrix/report.

## Additional host enrollment and native review

Use `creative.edit` with `kind: "transform3d"` to replace one existing native
3D layer's base XYZ position, rotation and scale together. This counts as one
journal command and leaves its parent, anchor and animation tracks unchanged.
Values use the existing native property units and bounds.

Use `placeOnSupport3d` to find the nearest collision-free position for a
static native cube on another cube. Provide the moving and support layer
IDs, `keepClearXZ` world-axis intervals, and a clearance margin. Native
renderer geometry supplies the bounds; no model-provided dimensions are
used. This prepares one editable placement and fails without changing the
pending proposal if no fit exists. It does not guarantee screen-space
clearance; separately review the camera frames you care about.

For an isolated, new-compositions-only job that needs more than the ordinary
64-command journal, the operator may launch `afs-mcp --headless-create-large-journal <NEW-directory>`.
This explicitly admits at most 128 commands in the same private proposal.
Revision checks, exact-preview approval, and a single Undo still apply;
model tool calls cannot opt in or increase that cap. This option does not
change the permissions or limits of existing live Studio connections.

The explicit owner launch scope `--allow-edit-active` only authorizes the actual
saved active composition. `AETHERFLOW_MCP_PROTECTED` remains authoritative even
when editing is enabled.

For independent construction with existing media, `AETHERFLOW_MCP_ASSETS` may point
to a host-authored JSON array of canonical absolute source-file paths. Headless-create
imports those files once through the existing native importer before exposing tools.
It admits at most16 files,64MiB each and256MiB total; models cannot change the manifest,
choose paths, overwrite sources or execute helper commands themselves. Supported
formats and platform dependencies are those of the existing importer. Inspect the
session asset catalog and use `creative.edit` operation `instance` with a source ID.
Already-readable composition IDs may also be instanced; native reference/cycle
validation applies. Live connection setup exposes at most128 unassigned project
assets in addition to sources referenced by readable compositions.

`design.review` accepts2..6 exact scratch frame samples, a bounded focus statement
and native preview divisor. External callers receive actual PNG images plus frame
hashes and revision provenance. Internal `agents::Run` sends the same snapshots to
its enrolled vision provider and records advisory findings. Generic review does not
invent a template/reference or certify continuous motion. Native diagnostics remain
separate from subjective critique. The existing specialized production review
continues unchanged.


## Operator asset enrollment and temporal inspection

For headless scratch creation only, the optional host environment
`AETHERFLOW_MCP_ASSETS=/absolute/assets.json` admits a JSON array of canonical
absolute files through existing native media import. Limits:16 files,64MiB each,
256MiB total. Models receive asset IDs and may instantiate authorized assets or
composition IDs through creative.edit instance. No tool accepts an unrestricted
import path. Studio exposes existing authorized project asset IDs.

A render request may add `contactSheetColumns` (1..4 and no more than sample count).
The native GPU compositor assembles up to8 exact sampled frames into one actual
PNG, limited to2073600 sheet pixels. Increase divisor when needed. Metadata retains
source revision, preview, exact cell frames/bounds and hashes; empty cells remain
transparent. Source sampling and sheet composite timing are separate. Individual
frames or sheets do not establish continuous temporal analysis. design.review
returns native generic sampled images and deterministic evidence to external
agents; internal Run routes the same snapshot through its enrolled local vision
provider, whose critique remains advisory.


For reproducible footage renders, record the native helper inventory too. The
existing media path selects a sibling `afs-movie` AVFoundation helper when present,
otherwise FFmpeg raw-plane codec decoding. Both use native GPU conversion, but
sampled pixels are not necessarily identical across decoders. The current release
benchmark reproduced reviewed mixed pixels with the same helper inventory, and
repeated its native-helper result exactly; cross-decoder parity is unverified.

### Active fonts on macOS

New Studio/creative sessions can discover file-backed fonts that macOS reports
as active (including fonts activated by Adobe Fonts), in addition to the old
font-folder IDs. The Studio font picker includes those faces on refresh.
`fonts.inspect` returns authorized IDs; the assistant cannot supply a font path.
The creative catalog preserves existing IDs and stays bounded at 256 files.
Use `fonts.inspect` at the start of a new session after changing activated fonts.
Font files are read in place, not copied, embedded, installed, or uploaded.
Editable fonts need to remain active on the machine that retypesets the project.

### Resuming a saved conversation

A new authorized live assistant can register with `aetherflow.assistantMessages` action `registerWithHistory` if it can consume conversation history as context. Registering does not grant access to prior messages. In Creative Assistant choose the saved conversation and explicitly tick **Include recent conversation** before sending a new message. Its accepted poll may include `conversationHistory`, up to six completed User/Assistant text pairs (16 KiB), selected conversation only. It is context, not additional commands; never replay an old edit or assume old permissions. Older clients can still register normally and receive only the new prompt. A new connection must be registered and paired independently; a previous pending message is not transferred. The local reference terminal client displays the approved context and exposes it in JSON-lines prompt events; it does not automatically invoke any model.

**Delivery status:** A message marked accepted has reached the connected client through its poll request. It does not prove a model has read it, started a turn, or been woken. The reference terminal adapter only receives and displays messages; it cannot wake a separate assistant conversation automatically. A message-capable assistant must actively handle the new prompt and return a reply.

### Native volumetric density authoring

Density 3D (`density3d`) is the native camera-ray-marched 3D density field,
not a texture or a flattened image. Inspect `effects.inspect` for its exact
numeric parameter names, defaults, ranges, and discrete controls. On a native
transparent full-composition 2D solid, use `creative.edit` with
`layerEffect`, stable `effectId`, `effectKind:"density3d"`, and a numeric
`params` subset. `source_shape:3` selects genuine procedural fog;
`depth_clip:1` opts into the native opaque scene depth where supported.
Existing animation is preserved; changes to animated parameters and
baked-state flags require native Studio ownership.

For an editable graph instead, use `creative.edit` with a scoped
`workflowEdit` and these actions:

```json
{"kind":"workflowEdit","edit":{"workflowId":"fog-graph","createName":"Native Fog","actions":[
 {"action":"addNode","nodeId":"density","nodeKind":"volume_field","position":[0,0]},
 {"action":"configure","nodeId":"density","effectParameters":{"source_shape":3,"depth_clip":0,"source":0.75,"steps":48,"time_scale":0.03}},
 {"action":"addNode","nodeId":"render","nodeKind":"volume_render","position":[240,0]},
 {"action":"connect","fromNode":"density","fromPort":"Volume","toNode":"render","toInput":"Volume"},
 {"action":"createOutput","nodeId":"render"}
]}}
```

This publishes one real live native Volume layer in the authorized current
composition; repeat edits to `density` update the same layer and source.
Inspect the actual `nativeVolumeOutput` in Workflow Context. Use
`detachOutput` to retain the last actual authored layer as ordinary native
effects without continued graph ownership. Disconnecting/removing an active
published field without detaching is refused. Do not connect volumetric output
to a Material numeric/Height input. The existing Image Viewer preview and
same-composition native layer publication are separate paths. Ordinary exact
native render, diagnostics, commit, save, and Undo remain required.


### Native local HDRI research generation

An authorized whole-project authoring connection with its private generated-media
inbox exposes aetherflow.generateHdri and aetherflow.hdriJob. Read-only and
limited connections do not gain model execution. Session context reports local
model readiness. Start with current sessionId, expectedRevision, compositionId,
and a semantic lighting prompt (up to 4096 bytes). The native worker runs off
the owner thread; no caller paths, provider URLs, downloads or automatic project
mutation. Poll or cancel with the returned jobId and current session/revision.
A ready result contains an opaque generatedImageId, verified EXR digest, and
local MPS provider. Explicitly importGeneratedImages with that ID; the ordinary
native import creates an editable image asset in the authorized project and
one Undo. Bind that asset via the environment render settings. Changing the
origin project/revision or revoking the connection cancels pending work.
The research HDRI is 256×128 scene-linear, bounded semantic vocabulary; it
is not a photoreal production panorama or an implicit sky backdrop.
