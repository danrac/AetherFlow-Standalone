# Creative Assistant model setup: audited integration contract

Update: the committed engine prerequisite is resolved at `880ca8c`. See the implemented deterministic preview slice (internal report not distributed) for current behavior and verification; prerequisite findings below describe the earlier `3918d7c` audit. Remaining setup/release work is not claimed complete.

Status: design prepared; no picker, downloader, credential backend, cloud adapter or authentication implemented. This extends the isolated chat assignment at committed `3918d7c2488edb9b63efcdf153e16c04c88e9b57`. Chat comes first. The agent/live-host dependency remains absent from this committed baseline.

## Additional committed-source findings

`runtime_locations::{snapshot,verify_component,bind_component}` and `model_library::snapshot` provide reusable discovery and verified binding. `ComponentStatus` distinguishes Missing, Detected, Verified, Qualified and RuntimeMissing; do not collapse those into Ready. `src/bin/studio_support/runtime_catalog.rs` explicitly performs read-only sentinel discovery and labels inference as unverified. Its Qwen entry is storyboard planning discovery, not a qualified agent model installer.

`runtime_locations::install_model` serializes installation and stages/verifies downloads, but explicitly rejects every component except `RotoSamSmall`. Its five-value `ComponentId` has no enrolled chat model. A cancelable local chat install/progress/readiness API is not established in this baseline. Extend the shared Runtime Manager after inspecting the reviewed committed implementation; do not add a panel-specific downloader or reuse SAM's payload/model identity for Qwen. Do not import uncommitted installer/model-catalog changes from the benchmark checkout.

No secure credential-store API or keyring dependency was found in the inspected committed Rust files/Cargo manifest. The model-library configuration must not become a plaintext API-key store. A reviewed platform credential abstraction is a prerequisite to a production cloud wizard; an in-memory fake credential store is sufficient only for isolated mock tests. No cloud provider is currently claimed supported or qualified by this branch. Select and implement one provider through the committed Reasoner interface when available, then verify its current wire contract before coding requests; no account creation or live verification call is authorized here.

## Panel flow

The existing Creative Assistant model control shows the selected provider/model and readiness, with **Download a local model** and **Connect a cloud model** entries. Local and cloud paths are separate. An installed model's presence, compatible runtime, verified binding, successful qualification and current residency are separate facts. Keep the working selection visible throughout setup.

Local flow: choose an enrolled catalog entry; show compatibility, required runtime, installation/temporary disk headroom and memory preflight; use **Download & Use** to start the shared Runtime Manager job. Render its progress/cancel/error/retry state. Verify staged bytes and binding, then perform the existing bounded readiness check before selecting. Memory preflight is not successful inference qualification. A failure/cancel preserves the prior working selection, the project binding, thread IDs, drafts and transcript. Verified completed downloads may remain managed assets; partial files stay governed by installer cleanup/retry policy. During the independent benchmark this flow is design/mock-only: no download or readiness inference runs.

Cloud flow: explicit provider opt-in; secure credential entry/reference; identify the remote endpoint and supported model/capabilities; show an exact outbound-payload review. Default payload is the new request plus explicitly approved project facts and selected references. Other threads, hidden transcripts and full current history are excluded. Text and image inclusion are separate controls; consent is tied to project/thread/provider/model, context selection and payload revision. Tool outputs may reveal project information too: sending further outputs needs the same disclosure/consent boundary. Changed payload/provider invalidates consent. Redact credentials in logs, errors, transcripts, project files and exports. Native tools, scopes, transaction checks and human approval remain authoritative for cloud reasoning too.

An explicit connectivity/capability check is a separately disclosed outbound operation and may be billable. In this assignment its implementation is exercised only against a fake transport, with fake secrets. Do not authenticate, provision an account or make a live check for Dan. A production check later requires explicit user action and the service's supported low-cost probe semantics; do not label arbitrary model listing as inference/tool-calling qualification.

## Switching and failure semantics

Setup state is not active selection. Snapshot the current selection at setup start; retain it on preflight/install/verification/credential/consent/connectivity/capability failure. Activate a candidate only after required checks succeed. If another explicit selection intervenes, stale setup completion cannot override it (generation/revision check). Retry creates a fresh attempt rather than reviving stale approval.

Bind each turn to an immutable provider/model configuration, context scope, consent revision and live session/revision. Switching the picker cannot reroute an in-flight turn. Either finish that turn on its original provider or explicitly cancel it before starting another. A newly selected provider uses the same project/chat identity, but receives only a newly reviewed bounded payload; retaining the chat locally never authorizes exporting its transcript. Reject late responses from canceled/superseded attempts. Never transfer a stored or pending project preview between provider attempts; revalidate/reprepare through the live host.

Local selection constructs only a local transport. No automatic cloud fallback, credential probing, external catalog refresh, telemetry or remote image fetch occurs during local execution. After installation, no-network operation must succeed with the existing local runtime/store; application-local IPC is distinguished from external network in the test harness. Missing local prerequisites produce a local error and setup option, never a cloud request. Restart restores the last qualified selection as a candidate to recheck, not blanket cloud consent or a resumed turn/preview.

## Implementation sequence and acceptance

1. Land/review the missing agent and live-host APIs, then deliver the original deterministic chat slice and isolation/restart tests.
2. Reuse the committed Runtime Manager's catalog and installer job boundary. Enroll one local agent model with pinned manifest, compatible runtime requirements, bounded progress/cancellation and qualification receipts. If these remain absent, keep the setup control unavailable with a specific reason rather than claiming an operational Download & Use flow.
3. Add a thin panel binding to that boundary and selection-state tests. Preserve the prior model through every failed stage and stale completion.
4. Add one cloud provider adapter to the same Reasoner/tool/permission boundary, using a fake HTTP transport and secret store first. Implement secure credential storage and per-payload consent before enabling real provider activation. Do not invent a second execution engine or alternate mutation path.
5. Run mock isolation, rollback, consent, cancellation, session-retention and no-network tests listed in the adjacent acceptance file. Only then perform explicitly authorized resource-heavy installation/inference and native UI acceptance after benchmark constraints are lifted. No build, model inference or credential changes were performed for this design update.

Dictation remains a later input feature: offline text lands in the same editable draft and requires Send. Cloud setup and dictation must not delay the deterministic chat milestone. Source/GPU builds, Windows/native credential acceptance, real provider qualification and distribution are deferred, not passed.


## Approved distribution requirement

Apply [model-free distribution and exact-artifact acceptance](CREATIVE-ASSISTANT-DISTRIBUTION.md) after the working panel. Runtime/weight setup must require no developer environment or normal admin privileges; no advertised tuple is qualified by these design documents.
