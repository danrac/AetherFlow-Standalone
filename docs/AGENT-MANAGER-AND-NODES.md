# Agent Manager and native Agent node

This Phase 4 development slice uses the native live-session Qwen runtime. It adds
no inference service, cloud dependency, training step, alternate project owner,
or automatic project mutation. Qualification and remaining work are recorded in
NATIVE-AGENTS-PROGRESS.md (internal report not distributed). The existing local provider supports host-selected enrolled Qwen2.5-Coder7B and, for creative packages, Qwen3-Coder30B. General native design.review can use the enrolled LLaVA provider. Actual7B autonomous creative trials have failed safely; Windows inference and reliable local creative quality remain unqualified. See the [integrated creative continuation](INTEGRATED-LOCAL-CREATIVE-AGENT.md).

## Create and reuse an agent

Open **Scripts → Agent Manager**, or **Agent Manager…** in an Agent node's
Inspector. Eight starter roles are provided, including Project Manager, Template
Production Artist and Localization Assistant. Their defaults permit inspection
only. Role names are instruction templates, not claims of completed production
workflows or specialized model support.

Use New or Duplicate, edit the name, ID, version, description, role and Markdown
instructions, then select tools and their corresponding Rust permissions. Set
turn/recovery/time limits and declared input/output types. Apply the definition
to make it selectable for this application session. The model selector lists supported existing local models; availability checks establish enrollment, not successful inference or quality. Approval is always required for edits; validation
requires inspection of the latest scratch state. These are mandatory constraints,
not instruction text that an imported package can override.

Choose an existing dedicated **library folder** to load saved versions. Save
writes `<id>@<version>/manifest.json` and `INSTRUCTIONS.md`. Existing versions are
immutable on disk: increment the version to save changed contents. Select the
library folder again after restarting; the chosen folder is session-local and
is not written to normal user preferences. Imported/exported JSON bundles contain
both the manifest and Markdown, and are data only. Import does not execute or
register Python code. Apply and Save are separate explicit controls. Deleting a
saved version requires the Manager's deletion confirmation; project nodes pinned
to that missing version then require another selection. Current runs retain their
captured instructions, limits and grants when definitions are edited.

Packages use schema 1, bounded files/instructions, simple IDs and numeric
three-part versions. Unknown fields, unsupported models, unknown tools, missing
permissions, attempts to disable approval/validation, symlinked package files and
invalid library contents are rejected. Libraries and imports are limited to 64
loaded packages. No package may specify an interpreter, arbitrary tool executable,
filesystem path or network permission.

## Optional integrated creative package

Import `examples/agents/creative-designer.json` through Agent Manager, then Apply it for this session. It is experimental and is not installed or selected by default. The creative permission authorizes native edits across the entire connected composition; use a scratch composition when existing content must remain untouched. Text preparation requires the separate per-run asset-write approval described below. Human approval remains mandatory.

The package uses progressive `creative.operations` schema discovery, editable native primitives, bounded dependent batches, planning, actual advisory `design.review` and deterministic diagnostics. Its96-step/20-minute budget is creative-only; existing report packages keep their original limits. Cancellation remains available throughout. The30B option requires a conservative24GiB available-memory admission floor and has not completed an actual creative benchmark here. The7B option has actual failed qualification evidence; neither option is promoted as a proven creative designer.

Operator-authored `AETHERFLOW_MCP_PROTECTED` constraints apply to integrated package grants as well as external connections. Models cannot add or remove those constraints. See the continuation record for measured results and the remaining capability matrix.

## Connect references and run

In the Node Library's **Agents** group, add a **Resource Reference** and **Agent**.
Bind the Resource Reference to an existing composition, then connect its
**CompositionRef** output to the Agent's CompositionRef input. This reference is
independent of the composition currently open in the timeline.

A second Resource Reference may select a layer in that same composition. Connect
its LayerRef to narrow writable layers to that layer. Without LayerRef, the
connected composition's layers are eligible for the package's declared editing
permissions. Initial composition inspection includes container/layer-name
metadata; this is composition read scope, not a claim of layer-only read privacy.
A reference bound to an asset exposes AssetRef. Asset references supply identity;
asset manipulation/inference capabilities beyond the existing native registry are
not invented by this node.

A completed Agent can supply CompositionRef, LayerRef, AssetRef, Text or Data to
another Agent, subject to actual available references and declared package types.
Structured results include revision-tagged references and the model's report.
Only authoritative tool observations and validated live IDs supply returned
resource references. Model prose cannot invent an authoritative object. The
primary CompositionRef remains the connected composition; newly created/touched
composition references are also available in structured Data. Connected Data is
limited to 4 KiB; it remains untrusted context, not additional authority.

Image/Video sources can use the optional Image design-reference socket at the
type level, but the current text-only provider explicitly refuses execution with
that socket connected. It does not silently claim to inspect pixels. The separate design.review tool uses actual native scratch frames and the existing advisory vision provider; direct connected-image interpretation remains unsupported.
A separate Project Reference is deferred until project-wide inspection and
permission capabilities exist. Existing composition/image nodes retain their
ports; the new reference node avoids changing their established image semantics.

Choose an agent version, enter the task and click **Run Agent**. Graph changes
must have been accepted before this intent is dispatched. Tasks that must change
state can require a prepared edit; inspection-only packages are refused for such
tasks. Text-content tools additionally require explicit per-run approval for
portable text-asset writes in the project's Media directory. Those files are
retained for undo history and are separately controlled from project transactions.

The Inspector shows progress and cancellation. **Review / preview / execution
log…** opens existing Native Application Tools controls for scratch inspection,
native GPU preview, discard and approval. Approving the exact journal commits one
labeled undo operation. Nothing commits merely because Qwen reports success.
Completed structured output is available downstream only after a read-only finish
or host-approved commit. Up to eight bounded node logs are retained in memory;
the active console also exposes the current run's structured trace. Logs are not
persistently written automatically.

## Reevaluation and ownership rules

- `agents::nodes::resolve` only reads references and already completed outputs.
  Its signature has no mutable Session, Host, Reasoner or execution handle. It
  cannot start a model, prepare a command, commit, resume or retry a task.
- Only the explicit Run click calls the live host's start path, after graph edits
  commit. At most one console/node run or pending proposal is active. The existing
  Runtime provider lease also prevents concurrent native-agent Qwen requests.
- Workflows save package selection, prompt and validation settings, never a run
  token, permission grant, prepared transaction, completion flag or result cache.
  Import, duplication, project load and undo/redo therefore cannot resurrect runs.
- Outputs carry the actual Session ID and exact revision. Any project revision
  change invalidates them. Pending runs similarly stop on revision/session
  conflicts, including graph edits or layout changes. There is no automatic rebase
  or rerun; press Run again explicitly. Restarted/reopened projects have no cached
  results. A downstream task captures its input references at its explicit start.
- Pixel-graph construction refuses Agent/reference nodes; typed reference ports
  cannot be connected as image/layer ports. Render, preview, frame scrubbing and
  graph cache misses cannot enter the agent execution path. Agent outputs are
  currently consumed as references/data by other Agent nodes, not implicitly
  materialized into image branches.
- All editing uses the existing native dispatch, scoped grants, retained scratch
  journal and host approval. A package's tool allowlist is checked in invocation
  as well as discovery, independently of Markdown and model output.

## Compatibility and acceptance

New Agent/Resource Reference nodes add the required feature `agent-nodes.v1` to
schema-v1 projects. Existing projects omit the optional agent-settings field and
retain their serialized node structure. Older readers must refuse the new
required feature rather than misinterpret executable nodes. No existing project
or preferences are migrated on startup.

Default tests cover package/import/library validation, scopes/allowlists,
reference types and cycles, atomic approval/undo, repeated reference evaluation,
stale/session-mismatched outputs, and Manager/node repaint safety. An explicitly
ignored qualification uses the actual installed local Qwen with package-derived
grants and connected references, verifies scratch inspection and no live changes
before approval, commits once, repeats graph reads and undoes. Source/GPU gates,
real inference and native desktop mouse acceptance are recorded separately.

## Optional validated brief reports

Current packages may select `reportContract: "designBriefV1"`; absent fields retain
legacy summary/proposal behavior. Old binaries reject this new optional field.
Agent Manager exposes **Validated design-brief report (read only)**. Such packages
must enable only composition/layer inspection and text bounds with all write
permissions off. Turn off **Require a prepared edit** for these nodes.

Rust requires a separate bounded report object in the finish action; asking for
JSON inside a summary is insufficient. Completed Data outputs expose
`structuredReport` alongside the readable `report` string and scoped references.
Cancellation, failure and stale revisions cannot publish/currently reuse such
outputs. Reading Data during graph reevaluation cannot execute an agent.

The experimental interpreter 1.2.0 adds a shared output vocabulary without model
training. Older interpreter versions remain importable. Production packages keep
their existing edit/approval/vision path; do not apply the read-only brief contract
to a mutating production package. See [design context agents and exact validation
boundaries](DESIGN-CONTEXT-AGENTS.md#validated-reports--completed-integration-and-qualification).
Schema validation certifies structure and limits, not correctness of model advice.
