# Native agent execution: first runtime slice

This development slice reuses Studio's live Session, native capability registry
and owner queue, retained scratch journals and host-only approvals. It does not
implement an Agent node, Agent Manager or adaptive lower thirds. Verification is
recorded in progress (internal report not distributed).

## Ownership and execution

`agents::Run<M: Reasoner>` is a bounded state machine owned by the native host.
It discovers the connection's granted schemas, obtains a scoped composition
summary, asks for one next action, then invokes the registered capability through
`capabilities::live::Client`. Rust supplies the session identity/base revision;
the model receives neither Session, Grant nor raw Commands. Initial context
failure stops before inference. Calls after preparation use Extend against the
exact pending scratch journal. Inspected names/text cannot expand permissions.

The formal action schema derives its call alternatives from native input
schemas. Finish is omitted while host edit/inspection requirements are unmet;
Rust independently enforces those requirements regardless of provider compliance.
A strict envelope, discovered capability name and argument object are required.
Normal native capability/domain validation remains authoritative for arguments.
Tool errors become structured observations within a recovery budget; provider,
connection and revision failures stop execution and revoke the connection.

A finish without edits completes a read-only run. With edits, a successful read
of the latest scratch preview is required before AwaitingApproval; every later
edit resets that evidence. The host can additionally require a prepared edit for
tasks that must change state. The console captures this explicit requirement at
Start. It is not inferred from English instructions, nor can model prose satisfy
it. This is inspection evidence, not a general semantic/design validator.

The host alone can inspect/preview and commit the exact journal as one labeled
undo action. Closing the native console, Discard / Stop, permission changes and
reconnecting cancel the run. The console distinguishes host preparation status
from the model's untrusted report. Native GPU previews are available to a human;
this text-only model receives no images or automatic visual-validation result.

## Existing inference provider and actual model protocol

`agents::qwen::LocalQwen` launches enrolled `agent_qwen.py` through the existing
`language::Job` transport. Script bytes must match the built application; launch
preparation runs off the UI thread. The adapter reuses
`storyboard_prompt.request_plan`'s verified local model-store checks, temporary
loopback-only Ollama server, cloud-disabled environment and network-denying macOS
sandbox. No inference server implementation, cloud dependency or model download
is added. Storyboard callers retain their default `/api/generate` schema request;
native agents use its explicit `/api/chat` tools/messages mode.

The installed Qwen2.5-Coder 7B template returned strict function JSON in chat
content rather than populating `message.tool_calls`. The adapter accepts either
one native tool call or a whole content object containing exactly `name` and
`arguments`, optionally enclosed in one exact `tool_call` / `tool_request` wrapper
observed from this template. Unrecognized or malformed function markup is refused
rather than mistaken for a completion report. There is no JSON-prefix extraction
or partial-response execution.
Malformed JSON, appended commentary and multiple proposals are refused. Unknown
function names remain untrusted capability names for Rust to reject. Discovered
native IDs are mapped to temporary function aliases, and actual calls/results
are represented as assistant/tool messages. Runtime validation feedback becomes
a user correction. Plain text completion is normalized to Finish and still must
pass Rust's edit/inspection guards. Transport provenance is logged in receipts.

Earlier root-union/schema-envelope experiments exposed unsupported grammar
repetition bounds, trailing commentary and repeated operations. They are retained
as failed diagnostics; they do not qualify the final provider. The final profile
uses actual tool-result conversation roles instead of treating a prompt-shaped
schema response as proof that an operation happened.

For agents, the Ollama server inherits the Rust-supervised worker process group.
Dropping Job kills that group, including its server; the storyboard provider's
default separate-session lifecycle remains unchanged. The provider still checks
manifest digest syntax, blob sizes and canonical paths. Full weight hashes belong
to explicit qualification, not every-turn UI work. Python is trusted application
transport here, not a generated-code sandbox. No model-produced code is executed.

## Resources, budgets and cancellation

One native-agent Qwen lease prevents simultaneous runs through this adapter. It
is not the Runtime Manager scheduler: other model providers and rendering do not
share the lease. Each turn starts/stops the existing temporary server. Residency,
shared memory budgets, eviction, priority and rendering contention measurements
remain planned. No interactive latency guarantee is claimed.

The existing 9 GiB available-memory prerequisite is preserved. Agent turns can
wait at most ten seconds for transient teardown pressure to clear, inside their
supervised timeout. Storyboard's default remains immediate refusal. This bounded
admission wait does not lower the threshold or create a second resource manager.

Default task limits: 12 reasoning turns (host 1..32), two recoveries (0..4), 300
seconds active execution (1..600), 8 KiB prompt, 24 KiB combined prompt/observation
history, 24 KiB rendered model prompt, 48 KiB model request and 32 KiB action.
Native limits include 512-byte public intent / 4 KiB finish report and the
64-command journal. Oversized history is refused rather than silently discarded;
model-specific exact template-token admission is not implemented. The provider
uses an 8,192-token context, 768-token output cap, 105-second HTTP timeout and
120-second supervised turn timeout. The latter bounds admission/startup/inference
as a whole. Existing permission and text-file quotas remain enforced.

Polling does not wait for model output or a tool reply. Provider teardown uses
the existing process supervisor; scalar validation/text shaping remains on the
owner thread. Cancellation, drop and stale session/revision revoke requests and
proposals. Waiting for approval is untimed, but any live edit invalidates the
proposal. Structured logs remain in memory and bounded by step/history limits;
no persistent agent packages or automatic external log writes are introduced.

## Qualification and remaining work

Default native tests use deterministic model fixtures to check discovery, scoped
live context, scratch continuation, strict envelopes, recovery, stale revisions,
budgets, cancellation/drop, latest-scratch evidence and host-approved undo/redo.
Python tests check chat roles, normalization, refusal, provider reuse and memory
admission. The ignored native test uses actual installed Qwen against a Session
fixture and the real live Host: prepare/inspect, verify unchanged live state,
wait for host approval, apply the exact name and undo it. Enable it with
`AFS_AGENT_QWEN_STORE`; `AFS_AGENT_RECEIPT` saves its observed trace. Optional
request capture is diagnostic; capture-only deliberately fails real qualification.
Mocked tests alone do not establish inference acceptance.

This is an enrolled development macOS profile using the existing Runtime Manager
library root and generation Python environment. Availability identifies files,
not inference qualification or memory residency. Windows inference has no enrolled
offline provider here and is refused. Persistent packages, Agent Manager/node
and typed graph outputs were added in Phase 4; see
[Agent Manager and nodes](AGENT-MANAGER-AND-NODES.md). Packaged provider distribution,
general model selection, visual reasoning, generated Python isolation, scheduling
and MCP remain planned. No native desktop mouse acceptance or complete production
workflow is implied.

## Phase 5 provider adaptation

Longer production tasks exposed repeated incomplete function JSON from the
installed Qwen template. Native agents now request a small JSON response grammar
over the existing chat provider: one aliased name/arguments object, including a
transient `af_finish` control function only when Rust permits finish. This control
returns the native Finish action and cannot invoke approval or commit edits.
This grammar avoids large string repetition bounds unsupported by the installed
decoder. It constrains syntax, registered tool argument structure and the
function envelope; the original native tool schema, argument/byte budgets, scopes
and all project validation remain enforced by Rust. Existing storyboard calls
retain their default request behavior.

The newest Rust execution state, including remaining scratch composition
inspections and finish availability, is appended to each chat turn. A malformed
response executes nothing, logs a bounded rejected response/parser diagnostic and
uses the existing bounded invalid-action recovery loop. Rejected-response data
is supplied on the next turn so correction can address the actual format error.
No partial JSON extraction or automatic edit approval is introduced.

See progress (internal report not distributed) for exact real-inference qualification;
protocol admission alone does not establish reliable model performance.

Production discovery narrows reference fields to actual live granted template
objects and mask ownership pairs. This is native registry data, not model-generated
project state. Native validation is independent of decoder compliance. The final
bounded real-Qwen lower-third case passes with these schemas and explicit Finish;
see progress for the exact inventory and limits. A prior completion profile
looped even on the short rename fixture, so it is retained as failed evidence.
