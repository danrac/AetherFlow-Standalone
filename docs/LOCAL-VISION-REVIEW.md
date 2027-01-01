# Local lower-third vision review and correction

The experimental `adaptive-lower-thirds@1.1.0` package adds actual local LLaVA
review to the existing Qwen/native preparation loop. Version 1.0.0 remains a
geometry-only package for existing graph references. No model training, cloud
service, new project owner or second inference system is introduced.

## Execution and authority

Qwen chooses template roles using scoped native discovery and invokes
`production.lowerThird`. The existing immutable scratch journal retains the three
variations. `production.review` creates opaque native requests for original hold
and variation entrance/intermediate/hold/exit frames, using actual stable IDs.
The review includes original and variation hold detail crops alongside four full-canvas animation frames. Crops reuse the existing resident-GPU texture-copy implementation, with native design bounds and an exact-copy oracle; they do not reflow or rescale the composition. GPU rendering and explicit PNG codec readback run off the Studio owner thread.
Only bounded native PNGs go to the enrolled vision worker; the model cannot choose
files, scopes, interpreters or network endpoints.

The worker reuses `storyboard_prompt.request_plan`, the existing supervised
`language::Job`, temporary loopback Ollama server, network-denying sandbox,
cloud-disabled environment, memory admission floor and process-group cancellation.
Qwen and LLaVA run sequentially under the existing agent lease; observations remain
in Rust while models unload between calls. This is not the full Phase 7 scheduler.
The vision profile uses the installed `ollama-library/llava/latest` manifest;
Qwen's default provider behavior and model store remain unchanged.

Vision critiques are advisory. The initial actual LLaVA probe contradicted its
own flags and explanation, so a critique must never be treated as an authoritative
measurement or an automatic aesthetic pass. The native report includes complete
frame hashes, model receipts, critiques, native mask findings and a requirement
for human inspection. Full evidence stays in execution logs; compact findings
are sent back to Qwen. In the final real-model fixture, LLaVA returned `none` for
all three deliberately clipped cases before correction. Rust detected those
known defects and Qwen repaired them. Successful invocation and orchestration do
not qualify this installed vision model's defect sensitivity; autonomous visual
acceptance remains open.

`production.correctMasks` accepts only a created composition reference. Rust uses
the binding captured by the production journal and current outline/mask geometry;
model text cannot supply repair deltas. The supported correction expands the
right edge of a single hard additive rectangular text mask (including rectangular
Bezier paths). Path-key width fractions, key times/interpolation, font size,
positions, background geometry/height and source template remain intact. Repeated
repairs without a measurable defect are refused. Left/vertical clipping that
cannot respect constraints reports a design conflict. Other vision findings
remain explicit critique notes for human review, not arbitrary automatic edits.

## Review freshness and approval

The version 1.1.0 manifest uses `validation: latestScratchVision`. The host grant
enforces this independently of Markdown and Qwen output. A completed initial
review is required before automatic correction. Every scratch mutation rotates
its preview ID and invalidates approval evidence; after corrections all three
variations must be inspected and reviewed again. Native measurable mask defects
must be resolved before approval. Vision opinions cannot override that gate.

Only Rust can construct the provenance-bound review evidence. It must match the
client grant, live session/revision, exact preview ID, all expected compositions
and frame hashes. It is not an invocable model command. Premature approval is
refused without discarding the proposal. Qwen's Finish cannot commit. All initial
edits and corrections share one human-approved transaction and one undo action.
Graph reevaluation, scrubbing, opening or undo/redo cannot start an agent.

## Bounds and acceptance

There are at most three vision cases, six PNGs per case, 256 KiB per PNG and a
1 MB total transport budget. The runtime allows at most three review rounds and
six correction commands, within the 32-step, 20-minute task and existing 64-command limits. Current reviewed states cannot be selected for another redundant review, and final composition inspection is narrowed to the remaining native references. Full execution observations remain in Rust; a bounded recent tool/result window plus the exact current prepared state is supplied to Qwen. The saved 1.0.0 package retains its 10-minute limit.
Missing models, invalid images, stale state, cancellation and inference errors
fail explicitly; there is no cloud or CPU-rendering fallback.

Native rendering remains GPU based. PNG codec/readback and inference transport
are explicit CPU boundaries. Ollama's internal image decoding/preprocessing and
encoder offload require separate profiling; this work does not claim the whole
inference workflow is GPU complete or establish production responsiveness.

See current progress and exact evidence (internal report not distributed). Automated
source, actual-model/GPU fixtures and native desktop interaction are recorded
separately. A passing controlled fixture does not qualify every template, visual
judgment or installation. Models and the normal installed application remain
outside the test bundle and fixture.
