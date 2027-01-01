# Creative Assistant native design proposals

Status: incremental implementation; the real-model Studio-boundary sequence passed
on 2026-12-15. Native desktop and production-quality acceptance remain open.
No native GUI or release acceptance is implied by offscreen tests.

The artist supplies a brief through the existing project conversation input.
The host captures the current session/revision and supplies bounded canvas and
host font identifiers. Previous options are conversation-local proposal data,
not shared instructions or permission grants. Fresh conversations start blank.

The existing local agent Run uses a host-selected GeneralDesignV1 report
contract. It has read access only; all model tool actions are disabled for this
contract. The enrolled Qwen adapter asks for one compact JSON proposal rather
than running a discovery/property-edit inference loop. Existing semantic
interpretation contracts remain read-only and unchanged.

The same bounded Run performs two distinct reasoning phases. First it receives
only the unchanged original brief and a requirements schema: source copy,
option count/evidence, distinctness, line structure and explicit animation.
It receives no fonts, transcript or project styling in this phase. Rust verifies
verbatim source spans and repeated-copy counts; explicit numeric line-count
notation is independently checked against the original request. This literal
check does not classify artifact keywords or substitute a design template.

The second phase receives frozen native requirements and bounded canvas/font
facts. The provider's styling schema binds each supplied text line to an opaque
copy ID. The model chooses visual styling, measured-flow parameters, graphics
and motion; it cannot emit replacement source text or rewrite requirements.
Explicit stacked-line requirements bind the flow direction to column. A trusted
transport adapter reconstructs the existing native Design report, which Rust
validates independently before any scratch commands. On conversational revision,
requirements and copy IDs come from the previous validated pending proposal;
terse follow-up instructions are never used to re-extract production copy.

These checks do not independently prove every semantic extraction correct.
The real-model acceptance briefs remain independent expected-value oracles.
The compact scope binds output dimensions to the active canvas. Other delivery
sizes require explicit canvas setup. Extraction, styling and bounded recovery
share the same elapsed-time/retry budget; they do not restart the task deadline.

Text can use a generic row/column flow with canvas anchors, alignment, margins,
gaps and an optional fitted panel. Rust first creates native text outlines in
scratch, reads their actual dimensions, computes positions and background
geometry, extends that same journal with existing property/shape/order/track
operations, then re-inspects the exact native results. There is no font-size
reduction or copy removal on overflow; impossible measured layouts fail. The
layout module has no project state or pixel-rendering implementation.

Rust validates the version, bounds, identities, exact colours, fonts, timing,
and payload limits. It compiles the plan into existing composition.create and
creative.edit operations. Each option owns an independent revision-bound
journal on Studio's existing Host/session. Only this trusted compiler receives
creation rights and the fonts referenced by that option; it cannot edit existing
compositions. The model never receives these grants.

Native outlined text is inspected before rendering to catch measured canvas
overflow, missing visible outlines and overlapping explicitly stacked lines.
Font selection reuses the existing editor font-family metadata; matching
filenames by substring confused Georgian-script fonts with Georgia. The native
empty-outline regression reproduces and rejects that case. Host validation failures feed back through the same Run, with its
original elapsed-time and recovery budgets; the canceled model tool client
stays canceled. Native feedback cannot grant capabilities. Existing GPU preview rendering supplies the option cards. A failed
proposal is not established as accepted conversation design context. Preview
frames show the settled design after entrance motion where the duration allows.

A visual revision uses a one-option delta over the provider transport. The
model selects one existing ID; the trusted adapter retains the original ordered
other options and requirements, derives the changed ID and returns the complete
native report. Rust still verifies stable option/text identities, exact copy,
line count and unchanged unselected options. The model cannot rewrite those
invariants by repeating them. Unknown or multiple delta targets are refused. This initial
revision contract deliberately rejects copy changes; a separate content-change
contract is future work. Approval chooses exactly one ready journal at the
captured revision. Other journals are discarded. The existing transaction
system provides one labelled Undo. Cancellation disconnects all option clients;
revision changes expire proposals. Stored proposals never apply themselves.

The selectable compact-design adapter currently supports the installed
qwen3.5:9b profile only. Inventory/runtime preflight checks the referenced model
files and current memory admission asynchronously, without inference or network.
Preflight is explicitly not inference qualification. Unsupported/absent models
remain setup/status entries, and transient task failures do not blacklist them.
The inference provider rechecks its existing memory guard at execution time.

## Verification boundaries

Deterministic tests cover strict report parsing, unknown permission fields,
invalid geometry/colours, font binding, namespaced IDs, stable option identity,
exact-copy preservation, actual deliverable counts, unchanged unselected options,
same-run native recovery, generic flow arithmetic, actual font measurements,
fitted panel geometry, native post-layout property verification, raw-brief transport and
no-inference model preflight. Existing Studio/Host tests cover approval,
cancellation, stale results and Undo. The ignored real-model Studio acceptance
exercises blank-chat creation, two distinct rendered editable options,
conversational revision, chosen-option Apply/Undo and a different title brief.
Its receipts must be assessed separately from deterministic tests.

When distinct treatments are requested, a conservative structural check rejects
options that differ only in labels/font IDs or tiny decorative shapes. It checks
material layout, typography scale, graphic structure and palette differences.
This is not a substitute for subjective creative review. Preview cards report
actual text/shape/animated-layer counts rather than trusting narrative claims.
The quietness oracle includes reduced luminance/contrast for grayscale designs;
chroma alone cannot measure an achromatic revision.

Native desktop docking remains a separate acceptance gate. The duplicate egui
widget ID root cause was fixed by tree-path scoping, with an offscreen nested
split regression. Full application source/GPU validation and packaged release
acceptance have not been run for this slice.

## Remaining scope

Persistent project chats/shared memory, post-commit conversational editing,
arbitrary paths/effects/3D design plans, independent subjective design review,
audio dictation, cloud adapters and clean-profile model installation/release
qualification remain separate milestones. No model weights or accounts ship
with this work. No cloud fallback is introduced.

## Historical creation milestone before quality follow-up

The real-font/GPU measured-flow test passes, preserving exact copy and native
font size, fitting a padded panel, verifying native placements and applying one
chosen composition as one Undo. A separate native GPU test verifies discard,
choose-one-only Apply, Undo/Redo and replay refusal. The actual local Qwen
Studio-boundary test now passes the full creation/revision/title sequence, using
qwen3.5:9b with no preset or supplied design template: two editable options in
60.724 seconds, revision of the second in 34.641 seconds, choose-one Apply and
exact original-document restoration with one Undo, then a fresh title card in
39.109 seconds. The run finished in 135.43 seconds with no timeout/recovery.
These are individual observed timings, not repeatability or warm/cold benchmarks.
The receipt is `general-design-live-17-bound-styling/acceptance.json` under the
local diagnostics record. It explicitly labels native GUI as not run.

Visual inspection confirms different compositions and a real palette/layout
revision while preserving the three exact strings. The initial second design
has weak contrast and an awkward isolated accent; the revised panel has no
padding, and the title accent is visually disconnected. These are functional
proofs of editable creation/revision, not professionally qualified designs.
The separate deterministic check suite passed 91 Rust tests and 78 Python tests,
format checks, strict Clippy and the offline Studio build. The real-model test
is one additional Rust test; full application validation was not run.

Zero offsets with fade disabled compile no tracks and are not counted as
animation. A requested entrance must contain effective motion. Structural
contrast checks and sampled renders are not professional visual-quality
qualification, glyph coverage certification or continuous-animation proof.

At that historical milestone, native desktop control returned an expired
node_repl-continuation error while
selecting the isolated test bundle. No UI state was obtained; no validation-app
log or process was observed afterward. This is not evidence of an editor hang.
Desktop menu/redocking/preview/approval remain unverified. Dan's Studio and
benchmark checkout were not operated. No commit or push was made.

The compact artist input currently covers new native designs and pending visual
revisions. Existing-target edit dispatch is not integrated into this compact
transport. The original scoped iterative editor and its explicit diagnostic
remain in source; it is never a rename/demo fallback. Post-apply revisions and
project chat persistence remain unsupported and are stated in the panel. This
is an incremental experimental branch, not an integration-ready replacement
for every existing editing workflow.

## Quality and reference refinements (2026-12-15 follow-up)

The prior complete real-model sequence remains a dated receipt, not proof of
later refinements. Follow-up runs exposed no-op recovery, wrong-option revisions
and omitted title motion. Their failure logs are retained alongside the reruns.

Font admission now prioritizes normal/regular faces before heavier or italic
variants, using existing font metadata. The former alphabetical subset could
exclude regular faces. Bounded model facts include real family/style/weight,
not just filename stems; no filesystem paths are exposed in those facts.

The pure native quality module checks settled native ink bounds against the
nearest covering opaque rectangle behind the text. It uses linear luminance
and actual alpha to calculate contrast; a confirmed ratio below 3:1 rejects the
scratch proposal and enters existing bounded correction. This is a narrow
proposal readability floor, not accessibility/legal certification. Partially
covered, translucent or absent backings remain unknown, with visible warnings.
It does not assume future footage is black or white. Tight panel padding is
reported for review. The styling decoder bounds new fitted-panel padding to at
least eight pixels; explicit flush-edge requirements must be reported as a
scope conflict, not silently rewritten. Native geometry and permissions remain
authoritative independently of decoder constraints.

Explicit ordinal, numbered, quoted-name and multiword-label references resolve
against the pending conversation's options in Rust before inference. Short IDs
are accepted only when explicitly qualified/quoted; articles, one-second timing
and first-word text scope are not option references. Ambiguous/multiple targets
produce one focused clarification without changing the project. The resolved
ID restricts the styling decoder and Rust verifies changedOptions against it
before opening scratch journals. This prevents recovery from switching options.
It is generic resource-reference resolution, not a design-task preset.

For an explicitly animated deliverable, motion decisions are present rather
than omitted/null in the styling transport. An individual element may still be
static (zero offset and no fade); Rust independently rejects an entire option
with no effective motion. No element is automatically animated or committed
merely to satisfy a report.

Native GUI attempts found two concrete test-launcher failures: denied nested
sandbox creation, then Documents profile reads denied by macOS. Moving the
owned disposable workspace/profile under /private/tmp allowed a wrapper instance
to execute editor frame work, as shown by its owned-process sample. Native
control still returned timeouts/kernel resets, including an expired continuation
for a separate direct-Mach-O bundle. No successful native menu, redocking or
Apply/Undo interaction was obtained. Only the owned disposable process was
stopped during harness repair; no user Studio window or benchmark process was
operated. Offscreen docking remains distinct evidence. See the diagnostics
native-quality-validation-20261215/VALIDATION-STATUS.md for exact boundaries.

### Measured accent attachments

Flow optionally contains a bounded accent (edge, thickness, fraction of the
measured block, gap and colour). Rust reserves its space before anchoring the
whole block, places the bar relative to the measured text/fitted panel, and
compiles it into an ordinary editable native rectangle. It has no independent
project state or pixel-rendering path. Legacy reports without an accent keep
their previous layout. Invalid/nonfinite settings and impossible total bounds
fail without changing copy or shrinking type. Models can still propose
independent rectangles when that relationship is intentional; the transport
encourages the measured attachment for small accents.

Independent scalar tests cover exact attachment geometry on all four edges and
overflow. The real-font/GPU journal test additionally samples the native accent's
centre for the known opaque-red fixture value, checks its measured relationship
to the panel and preserves choose-one Apply/Undo. Preview cards count resolved
native layers, including generated panels and attached accents, rather than
only model-authored records. These tests establish the native path, not that
every model-generated ornament is appropriate or visually strong.

### Conversational style patches

The provider transport for a pending revision is now a typed patch of exactly
the native resolved target, not a complete restatement of every option's style.
Omitted option properties, text styles, graphics and flow fields retain their
previous validated values. Declared text-style keys remain limited to existing
copy IDs and cannot write content or identity. A declared graphics array is an
explicit bounded replacement; omitting it retains the existing graphics. A flow
patch inherits omitted top-level fields; a new panel or accent needs its complete
native parameters. The adapter reconstructs the full existing Design contract;
Rust still checks exact copy, selected identity, unchanged other options,
distinctness, geometry, effective animation and permissions. No project state
is mutated by merging this proposal data.

This avoids forcing models to regenerate coordinates for a colour/weight change
while still allowing an explicitly requested layout change. No phrase-specific
'quieter' preset or automatic restyling is introduced. The independent transport
regression verifies inherited geometry/font/graphics, a declared gap change,
exact unchanged other options and no mutation of prior proposal data.

Native readability errors now identify the option ID, local text ID and actual
foreground/backing colours. Local copy IDs are intentionally reused between
independent options; a bare copy-3 error was ambiguous to the model and caused
it to reason about the wrong backing. Repairable styling errors remain draft
rejections, not evidence that the requested task has been completed.

### Measured validation and correction provenance

Distinctness of unresolved flow layouts is deferred to the existing resolved
native check. Nominal model positions (often zero before flow) are not treated
as actual typography measurements. Known non-flow geometry retains its early
check. The native GPU test also prepares two identical measured options, proves
they remain unapprovable and confirms Apply cannot mutate the project. Labels
alone are rejected as visual revisions independently of model claims.

Native motion errors identify option/layer, start, duration, actual end and
remaining allowed duration. Invalid tracks are not truncated. Contrast errors
identify option and both colours and supply feasible effective linear-luminance
ranges, including when lighter or darker text cannot meet the floor.

Correction patches inherit the latest native-stage rejected styling draft for
the resolved target. Only drafts that passed typed checks and retain the original
requirements/copy IDs/content qualify as repair bases. Other options always
come from the original pending state. Existing nested panel/accent properties
can be patched without dropping their geometry. Rust revalidates the complete
result against the original conversation, revision, protected copy and authority;
a repair base never becomes approved/live state merely by being inherited.

The real-model test's quietness oracle now uses actual linear GPU pixels for
light output, retaining its 20% threshold and all existing image-difference,
content, target and transaction assertions. The former weighted sRGB-byte sum
was not physical luminance. An independent decoded-PNG audit of run 26 measured
22.659% lower emitted light, although the old oracle incorrectly rejected it.
This corrects measurement units; it is not subjective design certification or
a reduction of the required improvement threshold. Failed receipts are retained.

## Latest verification — 2026-12-16

Current source passes the real installed qwen3.5:9b Studio-boundary sequence in
175.29 seconds: two native options in 87.277 seconds, second-option revision in
45.940 seconds, choose-one Apply and exact one-Undo restoration, then a fresh
animated Evening Light title in 41.644 seconds and discard. The title uses an
actual measured left-edge amber accent, not a detached absolute-position block.
The native GUI field in the acceptance receipt remains not_run. Receipts are in
`general-design-live-27-quality-linear-oracle` under the local diagnostics root.

The same source passes 104 focused Rust tests, 84 Python tests, format checks,
strict lib/Studio Clippy and an offline locked Studio build. The real-model
sequence is one additional passing Rust test. Full application source/GPU
validation, native mouse-driven GUI/redocking, packaged/Windows acceptance and
unseen-brief design-quality qualification remain open. The real fixtures were
reused during development; these observations do not establish general semantic
reliability, subjective design excellence or a latency/repeatability benchmark.
All changes remain uncommitted; no user Studio window was operated.

## Scoped long-name qualification and readiness — 2026-12-16

The existing `production.lowerThird` capability now accepts one to three
variations, preserving the legacy three-output workflow and proportional native
command/text-preparation budgets. This enables one B-derived revision through
the same Host/session journal without broad creative authoring permission. It
adds a composition; it does not replace the original B or retain its ID.

An independently authored animated-mask fixture tests a 48-character name,
unchanged typography, positions, padding, graphic height, FPS/duration and text
tracks; mask control geometry expands while key times/interpolation remain
exact. Eight actual GPU frames cover entrance/hold/exit. Original A/B and the
live document remain unchanged before approval. Explicit Apply creates only
one revision branch, and one Undo restores the exact original document. An
impossible canvas fit refuses without live edits. These are functional tests,
not professional design-quality or native desktop qualification.

The picker consumes installed supported runtime inventory and strict preflight
reports. LocalQwen returns an already-unwrapped action: reading an extra action
level incorrectly produced a false RAM failure. The corrected reader rejects
malformed/inconsistent reports instead of inventing memory values. Real local
preflight admits installed qwen3.5:9b; absent and unsupported models stay out of
the selectable list. File/size/memory preflight is not inference qualification.
A transient model failure does not permanently blacklist an installed model.

Native production-tool availability is independent of provider qualification:
disabling repeat production invocation after preparation must not disable the
enrolled reasoner during inspection/finalization. The model cannot use this
qualification to obtain permission; the native grant still controls invocation.
The qualification run narrows its grant to inspection plus production, leaving
composition creation internal to that validated batch.

Compact GeneralDesignV1 revisions still preserve frozen source copy. Content
revision through the artist Send path is not integrated by these scoped-engine
tests. Native GUI/redocking remains unverified because native computer controls
are unavailable in this session. No user Studio window was operated. Full
application validation and packaged/platform acceptance remain open.

The corrected real qwen3.5:9b qualification passes in 164.725 seconds. Its three
model-selected calls are composition.inspect, production.lowerThird, and
composition.inspect, followed by truthful awaitingApproval. Actual timed GPU
previews, explicit Apply and exact one-Undo restoration then pass through Studio's
Host/session. No standalone duplicate is staged. Receipt: local diagnostics
`long-name-real-qwen-02/qwen-acceptance.json`; nativeGui remains not_run and the
receipt explicitly names the scoped-engine entry point rather than compact Send.
This is one observed run, not a latency benchmark or an autonomy claim.

The prior failed run is retained in `long-name-real-qwen-01`: it staged an
unnecessary duplicate and then failed provider enrollment after preparation,
without live mutation. The corrected bounded checks cover missing/malformed
preflight reports, inventory filtering, proportional production cardinality,
impossible fit, five legacy construction methods, transactions and docking IDs.

## Queued rough-cut work: bounded native prerequisite

An explicit native GPU integration test now stages three synthetic 12-second
source compositions as a reordered 24-second sequence, selecting source seconds
2–10 from each through existing creative.edit instance/timing operations. Source
opacity ramps independently prove rendered source-time mapping after placement;
half-open cut boundaries have no overlaps. Scratch previews leave live state
unchanged, source compositions remain exact, and one Apply/Undo restores the
original. No new timeline, command system, inference path or dependency was added.
This is not a chat/video/transcription acceptance pass: there are no real clips,
audio, captions, model-generated selects or conversational timing revision in
this prerequisite. Existing language::Job, captions persistence and Studio caption
publication should be reused for those next steps; absent speech inference must
remain an explicit blocker rather than generating guessed captions.
