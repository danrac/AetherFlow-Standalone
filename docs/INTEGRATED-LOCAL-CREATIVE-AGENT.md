# Integrated local creative agent continuation — 2026-12-14

This record extends the earlier external Codex MCP benchmark and repository audit. Those historical benchmark images, projects and validation hashes remain unchanged. The optional integrated package uses the existing native `agents::Run`, supervised local model provider, scoped `Grant`, owner-thread `Host`, typed creative operations and Session validation/history. There is no second live document owner or separate execution architecture.

## Implementation

- Optional `examples/agents/creative-designer.json` package with explicit creative permissions, human approval, latest-scratch vision validation, 96 steps, four recoveries and a 20-minute deadline. Agent Manager exposes the creative permission and supported enrolled language model selection. The package is not installed, promoted, or made the default.
- Native planning, iterative observations, bounded working context, cancellation and exact-revision visual review are shared with existing agents. Legacy semantic/report behavior and its frozen messages retain their original contracts. Model narrative cannot commit or grant permissions.
- `creative.operations` discovers registered fundamental operations and retrieves selected exact schemas from the authoritative registry. Creative mode uses descriptive function aliases and includes an explicit native capability mapping. Discovery changes available schemas without changing authorization.
- Native batches contain at most32 sequential dependent operations, no nested batch, and at most64 generated native commands. A failed batch retains the preceding scratch proposal. Existing text-preparation, render, export and authorization limits still apply.
- Added timing, blending, path styling, modifier stack editing and anchor-position distribution. Distribution is explicitly over authored anchors; it is not world-bounds layout.
- Added native editable cubic path creation and geometry replacement. Geometry replacement forks its source asset to preserve other instances. Layer inspection returns actual source path geometry. Source reassignment is limited to compatible existing 2D source IDs and preserves transforms, timing, tracks, effects and masks. Native validation rejects invalid topology and composition cycles.
- Shared bounded operator protection-manifest capture now applies to external and integrated agents. The existing `AETHERFLOW_MCP_PROTECTED` host setting is an operator input, never a model tool argument. Captures are atomic; invalid targets do not partially alter a grant.
- Creative-only repeated identical read requests at the same revision/scratch enter bounded recovery after two native calls. This prevents an unproductive duplicate-read loop from consuming the full inference budget. It does not prevent valid repeated inspection after an edit.

## Models and resource limits

The host may select existing enrolled `qwen2.5-coder:7b` or `qwen3-coder:30b` through the existing provider. Vision continues to use the separately supervised enrolled LLaVA path. The host serializes its model calls through the existing lease; no new inference server or model downloads were added. Creative requests use16K model context and a4096-token output ceiling; legacy requests retain their earlier settings. Memory admission floors are13GiB for the creative7B run and a conservative24GiB for30B. These are policy thresholds, not measured peak usage or proof of inference readiness. Receipts distinguish admission snapshots from process peaks and global scheduling.

The machine reports32GiB physical memory. Chatterbox was found running and stopped normally at the user's explicit request. Available memory fluctuates with system use and other independent work. No unrelated applications or intent-recovery jobs were stopped. The30B model has not passed an actual load/inference benchmark in this continuation.

## Verification and real-agent qualification

The30 Python provider tests pass, including frozen legacy compatibility. Native runtime tests pass24 cases plus one ignored opt-in model test, including progressive schema discovery, bounded working context and duplicate-read recovery. Focused path, authorization and MCP regressions pass, as do all three real native GPU creative fixtures (including4096 independently prescribed path pixels). Strict all-target Clippy, cargo check, release build and the full real-GPU gate pass. The full repository run initially encountered an unchanged transport test timeout under load; the same assertion passed alone and the unchanged13-test transport group passed on rerun. The final unchanged full gate passes1702 Rust tests with zero failures and632 ignored opt-in/platform fixtures; current reports are in `diagnostics/local-creative-agent-20261214` in the collaboration workspace.

Actual unscripted7B creative trials are retained separately from deterministic fixtures. The first trials failed safely on incorrect IDs, invalid calls, or repetitive reads. No successful autonomous local creative project is claimed from those trials. The semantic-tool-name trial failed after277.27 seconds on repeated invalid operation names, with the live document unchanged. Its transcript identified a schema gap: operation discovery did not advertise its closed set of native kinds. The schema now enumerates those kinds from the same authoritative operations and errors list valid choices. The corrected-schema trial selected valid text schemas, but again failed safely after679.16 seconds of repeated reads and recovery attempts. It produced no editable proposal or saved project. The native live document remained unchanged. A real model must produce a proposal, editable changing animation, exact-scratch vision evidence and a valid saved project before it qualifies; scripted model actions cannot establish this.

## Remaining acceptance boundaries

Windows/NVIDIA execution, native GUI acceptance of the new Agent Manager controls, reliable local model creative quality and broad capability parity remain separate acceptance work. Approved-reference retrieval and deterministic diagnostics reuse the existing foundations; reference-aware local VLM comparison and comprehensive world-space layout remain incomplete. Native unsupported features are not fabricated. External Codex's earlier successful native infographic benchmark does not establish local model parity.

No commit, push, installed-app replacement, package promotion or project overwrite is performed by this continuation.

## Capability coverage added in this continuation

| Area | Current implementation | Acceptance boundary |
| --- | --- | --- |
| Integrated general creative package | Implemented; uses native runtime and existing provider | Actual7B trials failed; autonomous creative quality is not qualified |
| Typed operation discovery | Implemented; exact selected schemas and registered-kind enum | Metadata cannot add permissions |
| Native dependent batches | Implemented and focused-test verified |32 operations,64 commands, no nested batch |
| Timing/blending/modifier stacks | Implemented via trusted native operations | Native document validation and property limits apply |
| Cubic path creation/editing | Implemented; source-fork regression and independent GPU oracle pass | One editable contour,2–256 cubic anchors |
| Layer source reassignment | Implemented and focused-test verified | Compatible authorized2D sources; cycles and private sources rejected |
| Distribution | Implemented and focused-test verified | Authored anchor positions; complex world-bounds fitting remains partial |
| Shared protected properties | Implemented and atomic-capture regression verified | Host-selected manifest; no model authority |
|30B host selection | Implemented; adapter/schema tests pass | Actual loading, inference and quality unverified due memory admission |
| Knowledge/approved references | Existing shared foundations reused | Rich image-guided local comparison remains partial |
| GPU production rendering | Three native creative fixtures pass | Full GPU gate and final binary provenance recorded separately |
| Native GUI controls | Implemented | New controls not exercised manually in this continuation |

## Prioritized remaining work

1. Qualify a language model that can reliably choose and sequence native operations; retain the same brief and interface for comparison with Codex. Do not promote the failing7B model.
2. Run the30B provider only with sufficient verified memory, or qualify a smaller capable locally stored alternative. File presence alone establishes neither readiness nor creative quality.
3. Add approved-reference images to local vision comparison, avoiding base64 data in a text-only planner's context.
4. Extend scoped typed capabilities where native functionality already exists: workflow graphs, markers/audio timing and measured world-space layout.
5. Complete native GUI and Windows/NVIDIA acceptance on the exact built artifacts.

## External Codex differential control exercise

To separate native control failures from local model reasoning failures, this Codex agent exercised the current release MCP server on a new scratch ORBIT project. It independently chose an orbital editorial treatment, discovered actual fonts and schemas, created native text/shapes/a cubic contour and seven editable tracks, rendered five exact frames, and inspected the actual PNG images. Native text ink bounds exposed an offset title; visual review also identified secondary text too close to the contour and an off-center orbit marker.

The agent revised title alignment from measured bounds, forked and edited the native cubic path geometry, separated the secondary information, and updated the marker trajectory. It rendered/inspected again, accepted only intentional full-bleed background safe-area warnings, committed within the previously authorized scratch scope, and saved the project. The saved project has six layers, two editable text sources, seven native tracks and retained original/forked path sources. The41-request successful client transcript has zero failed native responses. Client harness input-pipe/terminal issues are retained separately and are not counted as native API failures.

Read-only MCP reopen using the current release reproduces ORBIT frame90 exactly (`53361fdeda668a7af43cbd0edbe350f160899f9a3de41c1a7c0efbc36155116e`). The original infographic also reproduces frame150 exactly (`f683cbdde4ccad4fd041080405ecae0a5d3450caccc4dd6b935cce64a982d406`). This is an actual external-agent exercise. It does not establish autonomous local model parity, continuous temporal quality, or human aesthetic approval.

The native GPU gate passes164 correctness cases and all three creative fixtures. Its60-second soak completes6654 frames with zero device errors. Exact source/binary inventories and the later documentation-only delta are retained with the delivery evidence; Windows/NVIDIA remain unverified.

Final verification: `cargo fmt --check`, `cargo check`, strict all-target Clippy, release build, full `tools/validate.py` and real `tools/validate_gpu.py` pass. The original timeout failure and unmodified successful retests remain retained. No warnings were suppressed and no assertions were weakened.

## Subsequent Qwen3.5 and inspection continuation

The earlier gate results above apply to their recorded source inventory. The subsequent Qwen3.5 continuation (internal report not distributed) installs the pinned9B candidate in the same Runtime Manager library, verifies actual response-format enforcement on its compatible installed runner, adds bounded scoped project/asset inspection, and preserves units/preconditions and resource budgets through the internal provider boundary. It also adds precise native alignment/plan diagnostics and explicit benchmark task-scope narrowing. Current final validation and actual-model receipts are recorded separately; these changes do not inherit an earlier build's qualification.


## 9B repeated-edit investigation

The measured recovery continuation (internal report not distributed) updates the optional 9B provider to deliberate reasoning and bounded direct native image observations, and fixes shared native no-op/state/inspection defects. Earlier LLaVA-only and text-only planner statements describe the original 7B/30B implementation. The actual R20 9B trial demonstrates planner image input but fails creative completion and visual repair; the optional local agent remains experimental. The final verification delivery binds new native/build/GPU results to their own source inventory.

## Mistral Small 3.2 24B qualification

The 24B candidate record (internal report not distributed) documents verified installation in the existing library, real bounded Metal/image inference, the shared Runtime Manager controls, and the actual focused repair failure. The model fits the measured configuration but did not produce a valid repair; the full creative benchmark was not run. This does not change the optional local agent's experimental status.

## Local model and host execution-control qualification

The [December15 continuation](LOCAL-MODEL-SOLUTION.md) records actual Gemma26B repair success, stronger-model screens, the failed original infographic trials, and the host-owned material-state repetition guard. The local general designer remains experimental; model/transport probes are distinguished from checked native execution.
