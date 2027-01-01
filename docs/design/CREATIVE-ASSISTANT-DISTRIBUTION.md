# Creative Assistant: model-free distribution and release acceptance

Status: release requirements and gates prepared; no app built, installed, launched or qualified. Additional acceptance after the working deterministic chat panel, not a prerequisite to finishing that panel. Baseline: `3918d7c2488edb9b63efcdf153e16c04c88e9b57`; isolated branch `codex/quinn-chat-slice`.

## Existing patterns and limits

`tools/package_release.py` already rejects model weight paths and scans embedded archives; its five lightweight unit tests pass in this isolated checkout. This is packaging-guard evidence only, not evidence that an actual app archive is model-free or usable offline. Keep the current source/signing/install/runtime-manager release checks; add the task matrix below instead of weakening them.

`caption_runtime.rs` supplies manifest/tree verification, component installation and verified-root resolution. Reuse its transaction and component-verification patterns where the reviewed runtime APIs fit. A caption payload's contents must still be checked: a historical grouped payload is not automatically compliant with separately downloaded weights. `tools/generation/flux_node_worker.py` checks canonical runtime paths, pinned package versions and recorded file inventories on the Mac path. These checks do not themselves provide a consumer chat installer or establish Windows compatibility. Do not ship a developer virtual environment as a substitute for a reviewed distributable runtime.

The committed chat agent/live-host APIs and enrolled chat-model installer remain absent as described in the chat/model plans. Consequently no actual platform/model combination is advertised ready by this branch. Only exact combinations that complete the release matrix can receive an installable/qualified claim.

## Product contract

The signed app and its downloadable release archive contain no model weights, including nested archives, payloads or accidentally copied development caches. Audit every shipped component, including captions. First launch needs no model, account, network, Terminal, developer Python, manual file copying or normal administrator privileges. Opening/editing/saving an ordinary non-AI project works offline; an unavailable assistant does not block the editor or silently start setup.

Creative Assistant offers opt-in **Download & Use** routed to the shared Runtime Manager. Before consent show pinned model/runtime versions, source, applicable license/terms or required sign-in, exact component download sizes, total download and expanded/staging disk requirements, temporary-space headroom, minimum OS/architecture and memory requirements. Sign-in/license acceptance is an explicit setup step; do not select a model requiring an undisclosed account. No automatic download on project open or panel display.

Install verified runtime payloads and separately downloaded pinned model weights into the existing per-user library. Use shared background install jobs with bounded networking, cancellation/progress/retry and manifest validation. Verify byte counts and content digests, reject redirected paths/unsafe archive entries, stage within the destination volume and activate atomically. Failures, cancellation, insufficient space and invalid downloads preserve existing usable installations and the current working model. Handle space exhaustion during staging as well as preflight; a free-space snapshot is not a reservation. Do not overwrite a working install in place.

Runtime Manager owns staged candidates. A candidate must pass an actual bounded readiness operation with the exact runtime/model/adapter inventory before becoming the active Creative Assistant binding. File presence, digest verification, a successful import or model listing do not establish inference readiness. Where existing installers publish a verified component binding before qualification, keep that distinction explicit: it is not active assistant selection and must not displace the last qualified selection. Extend the shared API if deferred activation is missing; do not introduce a second installer.

After installation and consent, local execution requires no external networking and performs no cloud fallback. Preserve project/thread identity when changing models; provider changes do not export history or reroute in-flight turns. The cloud wizard remains separate, opt-in, secret-store backed and mock-only for this assignment. See the model-setup contract for payload consent and rollback.

## Exact-artifact release gate

For every advertised app binary/platform/runtime/model tuple:

1. Identify the actual distributable with app/archive digest, version, signing status, OS/architecture, runtime/adapter versions and pinned model manifest/digests. Record available memory/disk and source inventory. Never substitute the development executable for the packaged app.
2. Use an isolated new user/profile and library with no seeded cache, model weights, developer dependencies or borrowed runtime bindings. Prove that absence before first launch. Do not clear or repurpose Dan's profile, shared config, active apps or benchmark stores.
3. Deny external network access, launch the packaged app, open an existing non-AI fixture, edit/save/reopen, and confirm AI is optional without an account or setup prompt blocking the editor.
4. Allow networking only for the explicit supported install. Review the displayed requirements/source/license and consent, click Download & Use in Creative Assistant, observe shared Runtime Manager progress, verify the runtime and pinned weights, and confirm actual readiness before selection. No Terminal, manual Python or administrator intervention.
5. Deny external networking again, fully restart that app/profile, reopen the project and chat, run one real local Creative Assistant task to scoped preview, explicitly apply once, save/reopen and verify the expected edit. Check undo, stale-preview refusal and that restart did not repeat an edit. Verify no dependency on a warmed server or developer process.
6. Record exact results and artifacts, with failures and skipped tests explicit. An install pass on one macOS model is not support for another model, binary or Windows/NVIDIA configuration. Failed or untested tuples remain unadvertised/unqualified.

Cancellation, corrupt/truncated/oversized/digest-invalid downloads, unsafe archive paths and disk failures need bounded deterministic installer tests with fake streams/disk probes, using the shared installer. Also exercise a small real cancellation/install-failure path when native release acceptance is authorized. Test cancellation before activation and at the activation boundary, retry, existing-install preservation and late/stale completion. Do not download full models repeatedly just to simulate low disk, and do not fill the user's drive to provoke ENOSPC.

## Evidence and order

The adjacent release matrix is a template with null artifact identities and `not_run` gates. It cannot be used as a release receipt. Add one row only for an explicitly intended tuple; fill identities from actual artifacts when testing becomes authorized. A release is blocked for each advertised tuple until all required gates pass and source/app identities match. Keep source/unit tests, real inference, native desktop acceptance and platform qualification separate.

Current light verification: five existing package-release unit tests passed; design JSON and whitespace validated. No source/GPU builds, model installs, readiness inference, cloud requests, native app tests, signature/notarization operations, releases, pushes or merges performed. The independent benchmark retains priority. Resume heavy isolated acceptance only after that constraint is lifted and prerequisites land through an authorized committed baseline.

Implementation order remains: working deterministic project-chat slice; shared local model setup and mocked cloud consent/adapter; exact packaged-app clean-profile acceptance. Offline dictation is later and writes to the editable input without auto-send.
