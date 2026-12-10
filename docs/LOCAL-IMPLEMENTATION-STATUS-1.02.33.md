# AetherFlow local implementation status — APP_VERSION 1.02.33

## Acceptance follow-up — small backups and native launch

The same Bounds executable was subsequently launched through its marked-profile
`.command` from Finder. The user confirmed that **Window → Runtime Manager opens
and responds**. A bounded process sample showed normal UI painting/Metal surface
acquisition and no AX-handler deadlock evidence; this is not a guarantee against
all hangs. Desktop automation returned one partial main-window accessibility
tree but repeated app attachment/screenshot calls timed out or reset their kernel.
Full Runtime Manager control/layout acceptance is therefore still unverified.

The production public backup API passed a separate **24 MiB synthetic** acceptance
run in a new marked profile. Two distinct 4.19 MB publications matched independent
source inventories, file hashes, directory modes, raw relative/external links and
manifest entries; the first publication was retained. A separate 20 MiB job was
cancelled after copying began and left no stage or publication. Source fixtures
were unchanged. The backup driver did not modify the real model library, normal
preferences or current Bounds profile; it used its separate fixture profile.
Native launch/user workspace changes are not claimed unchanged. No full-library
backup was run.

Evidence: `out/local-test/runtime-library-bounds-20261207-review/acceptance-followup.json`
and `backup-acceptance/acceptance-receipt.json` in that review directory. This
follow-up changes documentation/evidence only; application code, model weights,
version, signed app and the earlier CPU/Metal gate scope are unchanged.

## Backup-capacity follow-up — final local test app (2026-12-07)

The current unpublished source and new **Runtime Library Bounds** candidate support
200,000 backup entries, a 128 MiB aggregate metadata budget and a bounded 64 MiB
manifest writer. The measured library has 129,994 entries, metadata accounting
87,954,116 bytes and estimated manifest size 29,000,097 bytes: all fit. Payload
copying remains streamed in 1 MiB chunks; manifest entries are moved instead of
cloned. Ten focused model-library tests pass. No full-size backup was performed.

Final checks passed: **1,491 tests, zero failed, 530 ignored** across 81 groups,
formatting, strict all-target Clippy, release and render/refusal/repeatability;
**164 Metal correctness cases, 6,510 soak frames, zero device errors**, Apple M4,
macOS 26.5.2. The complete 1,256-file maps match at
`149c9b4d0498afe17a3c8ead78a4b27ed30b65da18f80435c9fabd434b7ad4ea`.
These inventories predate final documentation closure; application code did not
change during closure. Reports: `out/local-test/runtime-library-bounds-20261207-review/`.

Use `out/local-test/AetherFlow Studio GPU Runtime Library Bounds 20261207 Test.command` to start
`AetherFlow Studio GPU Runtime Library Bounds 20261207 Test.app` with its separate marked profile.
Version remains 1.02.33; no DMG, release or normal-profile replacement occurred.
Executable SHA-256: `149e68e1e2023c5be1e1159f36e2a46fdb8545ea43328fa47e1d75bc04c89742`.
Code-tree SHA-256: `981619452cd7c0a50acf11acdae86abf4d83065f3c11dd55e788b4726a505ec3`.
Strict deep ad-hoc signatures/provenance passed for the app and Frame/Roto/fresh
Camera helpers; the bundle contains 29 effects and the caption install payload.

Public profile setup qualified FLUX and verified its runtime, reused verified
caption Transcribe/Translate under the library, and selected the byte-verified
HDRI package at `<library>/runtime/hdri-research-20261207`. HDRI remains the
previously accepted 256×128 research model; no new HDRI inference was run.
The Roto capability probe passed `mps:0`, Torch 2.5.1, fallback disabled; it uses
the sealed helper checkpoint, independently of the optional loose SAM reference.
Active profile paths and helper/package symlinks have zero CEP dependency hits.
No new model inference or native app launch was needed for the capacity fix.
**Full native control/layout acceptance and a full-library backup remain
unverified; the later user responsiveness report and small API backups are
recorded above.**

Storage migration/cleanup completed: nine internal roots moved with verified
compatibility links, 34 legacy aliases retargeted directly and eight direct
aliases preserved. The measured internal gain was **50.89 GiB**, leaving
**365.76 GiB free**. Both CEP Git states and user edits were preserved.
See [storage evidence](STORAGE-LOCATIONS.md) for exact scope and exclusions.

## Earlier c46 model-library baseline — 2026-12-07

The latest unpublished source adds an editable Standalone Library folder, optional
verified backup controls and supported-component new-job enablement. Missing
selected storage refuses new caption writes, Roto imports and binding changes.
Discovery understands the migrated model/cache layouts and no longer scans the
internal store when no library is selected. Current focused checks and root-aware
128×128/512×512 offline FLUX generation passed. The formerly failing real-provider
fixture now preserves both versions and passes acceptance/save/reopen.
Full validation passed: 1,490 tests, zero failed, 530 ignored; formatting,
strict Clippy, release and render checks; 164 Metal correctness cases and 6,333
soak frames with zero device errors. CPU/Metal maps match all 1,256 files at
`c46b6ff2e8dbe7d65dcd089dc3a64eb81809efe2d3a6884789e2d799b4b74291`.
The inventories predate this documentation closure; application code is unchanged.

The signed non-DMG Runtime Library test app is staged with 29 effects and verified
Frame/Roto/fresh Camera helpers. Executable SHA-256:
`97a9c1f855a0e5913d7b0de21537403bb04475f60bff2f3f96cc08971a295bd4`.
Use `out/local-test/AetherFlow Studio GPU Runtime Library 20261207 Test.command`
for its new marked profile: common external library, qualified FLUX, verified
caption Transcribe/Translate, selected research HDRI package and valid sealed Roto
helper. The app remains unlaunched and native UI acceptance is pending. Evidence:
`out/local-test/runtime-library-20261207-review/`. Normal preferences and older
apps were preserved. The Runtime Connections app below predates this follow-up.

At this earlier c46 checkpoint, CEP separation and remaining cache/Ollama
migration were in progress. The later completed relocation is recorded above.
See [model-library management](MODEL-LIBRARY-MANAGEMENT.md) and
[storage locations](STORAGE-LOCATIONS.md) for supported scope and dated evidence.

## Earlier Runtime connections and compact Inspector — 2026-12-07

This is **unpublished local 1.02.33 work**, inspected in
`/Volumes/FrameFusion_C/AetherFlow-Standalone`. It does not describe a new release
or establish the present remote state; GitHub observations below retain their
original dates.

- Runtime Manager now supports a Models Folder, explicit component bindings,
  background verification and provider selection. Detection, integrity,
  qualification and actual inference are distinct statuses. Captions derive
  Transcribe/Translate separately. GPU Roto uses its signed helper's sealed SAM
  checkpoint; a loose SAM binding remains a legacy/reference path.
- Retained generated Image/HDRI results and bound compositions can feed
  Composition Input Timeline Layers directly. Focused regressions cover stable
  layer identity, refresh, reorder, disconnect, invalid cycles, persistence and
  the UI socket route. This is a bounded bridge, not universal graph conversion.
- Layer and connected-row Inspectors use compact grouped XY/XYZ Transform rows,
  percent displays, narrow-panel bounds, existing key controls and Tab/Undo
  behavior. These are automated interaction checks; native click-through of
  the new app is still unverified.
- FLUX's node worker includes a scoped MLX Metal pixel-to-byte conversion. Seven
  corrected GPU helper tests passed against an independent CPU oracle. Final
  normal-provider 128×128 and 512×512 jobs passed on Metal, with exact witness
  PNG hashes and successful result acceptance. A separate SDK probe retained
  both versions, saved/reopened, connected to a timeline and read back a finite
  512×512 GPU frame. At this earlier checkpoint the original ignored test failed because its fixture
  cleared prior versions; no source was edited to conceal that failure. Early
  RAM/receipt refusals are preserved as history; the 10 GiB floor is unchanged.

The frozen code passed `python3 tools/validate.py`: 1,462 tests passed, zero
failed, 530 ignored across 81 result groups, including formatting, strict
all-target Clippy, release and reference/refusal/repeatability checks. Metal
validation (`python3 tools/validate_gpu.py`) passed 164 correctness cases and
6,569 soak frames with zero device errors. Both captured the same complete
1,253-file map, SHA-256
`f6f498074fe686864a1dd3aa11e366704c6fa3bf3331c39c781c9d9e81c1f607`.
These inventories predate this documentation closure; application code did not
change during closure. Reports are archived under
`out/local-test/runtime-connect-review-20261207/validation-final/`.

The current candidate is
`out/local-test/AetherFlow Studio GPU Runtime Connections 20261207 Test.app`,
version unchanged at 1.02.33. Its executable SHA-256 is
`20b4fb572babd26889817827ff181b2ba579afe793f9237adab79b423bf10930`.
It contains 29 effect packages, verified Frame/Roto/Camera helpers, the caption
install payload and four FLUX worker sources. Strict deep ad-hoc signing passed;
`out/local-test/runtime-connections-20261207.json` links source-matched validation.
Launch using the **same-name `.command` sidecar** to select its isolated profile;
opening the app directly does not establish that profile. The candidate is
unlaunched. Its isolated profile now has Qualified FLUX model/Verified runtime
bindings and FLUX selected through public APIs, alongside verified captions and
the qualified research HDRI package.
Normal user preferences and older local apps are unchanged.

See [model/provider evidence](RUNTIME-MODEL-CATALOG.md),
[node bridges](NATIVE-PROJECTS-WORKFLOWS.md#direct-generated-image-and-composition-layers-local-2026-12-07)
and [Inspector checks](EFFECTCRAFT-WORKFLOW-PLAN.md). Native UI acceptance,
audio transcription, arbitrary model
installation, a shared GPU-memory scheduler and uncached HD/4K mask 24 fps
remain open.
Moving data to external storage frees disk space, not unified memory.

The model-storage migration completed on 2026-12-07. All 46 selected model directories were verified and relocated, with compatibility links preserved and verified internal backups removed. The observed gain was about 197.8 GiB (about 315.3 GiB free afterward). See [storage locations](STORAGE-LOCATIONS.md) for retained data, receipts and the pre-existing missing CEP weight.

## Historical status and acceptance records

**Historical status checked:** 2026-10-05
**Local version marker:** `APP_VERSION` = `1.02.33`
**Rust crate version:** `Cargo.toml` = `0.1.0`
**GitHub `main` and tag `v0.21.0`:** `0.21.0` (September 11 baseline)
**GitHub Releases API:** no release object found on 2026-10-03; no binary release verified
**Historical artifact boundary (2026-10-05):** source at that checkpoint includes the changes described below.
The latest version-unchanged staged test app is
`out/local-test/caption-runtime-2026-10-05/AetherFlow Studio Local Test.app`.
It contains 25 effect packages, the grouped caption install payload, and
verified Frame/Roto/Camera helpers; strict deep ad-hoc signature verification
passed. Main executable SHA-256:
`a1616c364f74487bac612344dd5a137c6e59a531d32b086ff96b0df5d0d02a69`. PID
87532 opened this exact executable for a startup-only check: Accessibility
showed “First motion study,” Window-menu controls were disabled, and Escape
did not change the observed AX state; screenshot capture was unavailable. No
native feature interaction acceptance is claimed. The local
PKG may be older. Staging refreshed the marked default local-test bundle path;
the prior default bundle hash was not captured, so no restoration is claimed.

This checkout contains substantial uncommitted application changes beyond the
GitHub source tag. They are primary evidence for the local feature audit, but
are **not available from GitHub `main` or tag `v0.21.0`**. For exact paths, current documentation claims, feature status,
validation evidence and limits, see the [2026-10-03 implementation
audit](IMPLEMENTATION-AUDIT-2026-10-03.md).

## Local implementation at a glance

- The timeline remains canonical for layer IDs/order/time and the Node Editor
  has an image-processing DAG plus separate workflow graphs. Supported
  workflow-to-timeline bridge operations include connect/reorder/disconnect,
  source edits and live output refresh. Refresh fingerprints referenced
  compositions within bounded limits, not external asset contents. This is not
  a general typed graph or universal bidirectional sync for every node.
- The local source supports bounded multi-camera documents, 2D parenting, and
  `scene-3d-affine-parenting.v1`: eligible 3D visual child layers inherit
  translation, rotation, and scale from same-composition 3D visual or null
  parents through a bind offset. Camera/light layers are excluded. Documents
  declaring only legacy `scene-3d-translation-parenting.v1` retain
  translation-only behavior. The standard effect inspector supports current-time
  keys for bounded numeric amount/parameter controls; Chroma/Luma specialized
  numeric controls have their own key controls, and Roto Brush `amount` is
  keyable. Particle-system v2 keys `emitter_x`, `emitter_y`, `emitter_width`,
  `emitter_height`, `velocity_x`, `velocity_y`, `lifetime`, `seed`, and
  `sprite_size`; Continuous v2 Rate is also keyable from 0.001 to 1000
  particles per second with Hold/Linear interpolation. Start/end timing, burst
  timing, enum controls, and legacy v1 particle controls remain static. Roto
  brush/analysis acceptance remains partial.
- Local test staging accepts explicit Camera and Roto helper paths and can
  verify their presence in the staged artifact; that does not establish runtime
  acceptance. The refreshed app manifest records Frame, Camera, and Roto helpers
  as verified. The PKG may be older.
- macOS strict sandbox code exists for enrolled helpers, but arbitrary third
  party native packages are not confined. Camera and Roto helper presence in
  the staged artifact does not establish live runtime acceptance or
  confinement of arbitrary packages.
- Current release status remains development only: not Developer ID signed or
  notarized, no current DMG/install-upgrade acceptance, and no public release.

## Validation performed 2026-10-04

- `python3 tools/validate.py`: passed on 2026-10-04. Formatting, strict Clippy,
  source inventory, the offline suite (776 passed, 0 failed, 19 ignored across
  65 result groups), release build, and CPU reference-render, refusal, and
  repeatability checks passed.
- `python3 tools/validate_gpu.py`: final AFS-002 report passed through the
  approved test-only run on Apple M4 / Metal, macOS 26.5.2
  (`out/gpu/validation-report.json`). Live and beveled text/3D GPU cases had zero
  coverage disagreement; maximum channel error was `3.5762786865234375e-7` and
  `1.0728836059570312e-6`, respectively, with exact pixels after reopen/cache
  purge. The 60-second soak completed 5,841 frames with no device errors. An
  earlier restricted run returned `not_run` because it could not access a Metal
  adapter; that result was superseded by the approved test-only run on actual
  hardware.
- Windows, optional FP16, release, and manual artist acceptance were not run.

## Validation and staging update — 2026-10-05

`python3 tools/validate.py` passed: 780 passed, 0 failed, 19 ignored across 65
groups; source inventory, formatting, strict Clippy, release build, and CPU
reference-render/refusal/repeatability checks passed. GPU validation passed on
Apple M4 / Metal, macOS 26.5.2: 164 correctness cases; the 60-second soak
completed 5,991 frames with no device errors (`out/gpu/validation-report.json`).
The Oct 5 staged test app was version 1.02.33, had 25 packages and 3 verified
helpers, and passed strict deep ad-hoc signing. Its executable SHA-256 is
`9e4bb4336b5685e03f08eadebdd8bb602549283666e352e99d3a631dadc0f55a`. Live UI
verification of this fresh bundle remains unrun because macOS was locked.

## Earlier source follow-up — 2026-10-05

Save As adopts verified particle-bake path/runtime-root mappings only after
the atomic project save succeeds. It rebases matching references in the current
document and its Undo/Redo history without creating content history; unrelated
media and distinct historical bakes not present in the current document are not
collected. Point Selection supports curve-preserving Option-click insertion
and anchor deletion while at least two points remain. Failed anchor edits
preserve the document and local point draft. Typed Trim Path commits validate
the final representation. Timeline Delete continues to target timeline items
under its existing focus rules.

Final CPU validation passed 846 tests (0 failed, 19 ignored across 65 groups;
Studio: 338 passed, 5 ignored). The focused `workflow_timeline` suite passed
20/20. Metal validation passed 164 correctness cases
and 5,838 soak frames in 60.006 seconds with zero device errors. Source inventory
count: 972; SHA-256:
`2373b114bea4a4e07f79639461a8b18675bddc30173cf3049f0beb66ee89573d`. These
checks cover source only. The latest staged app is the earlier 834-test
`workflow-diagnostics-2026-10-05` bundle (executable SHA-256
`2e30a204ca3498a4da6639c220d8de6d5afe748b9939c7ae0fcd9a6975aa66f8`); it
predates this update, and no current-source live acceptance is claimed.

At this 846-test snapshot, Workflow effect-key lanes/navigation and managed
caption-runtime install/remove were open. Both were implemented in later
snapshots below. Ownership-safe cleanup of orphaned particle-bake files remains
open; **Clear** drops a project reference but does not delete its cache body.

## Historical live-test boundary — 2026-10-05

The old PID 17055 was still running the Oct 4 binary (`899d91f...`). It saved
`out/ui-smoke/live-smoke-2026-10-05.afp` (SHA-256
`0c7f4b5c42e51d654bf3db20963cfa3f3971b5406271a96ad6d9af35fa322c2a`) after a
20/30→25/35 connected-row edit, Start frame 0→10, and source-node value check at
25/35. This applies to that older hash only; no new reorder is claimed.

Launch Services failed to start the original Oct 5 path (`NSCocoaErrorDomain`
256 / `-600`; logs showed a route to the old process's dead Mach port). A
hash-matched copy launched as PID 32112 and opened
`out/ui-smoke/rgb-effect-keyframes-smoke.afp` (`RGBKeyframesSmoke`, 9 items, one
Chroma effect; SHA-256 `246a6b0c5fde867640686185695b8a1ac153f9c10ebe2b3e7116a3c92dd5ccf6`).
The session locked before controls were exercised; new RGB controls, row drag,
and UI save/Undo remain unverified. PID 32112 remained alive; a scoped
crash-report lookup found no matching report in the preceding 20 minutes. No install or security/source
changes were made. The bounded keep-awake request did not guarantee unlock.

## Scoped live UI smoke test — 2026-10-04

The test used the staged 1.02.33 executable above (PID 17055 during the run;
main executable SHA-256 unchanged). It covered this specific workflow/UI path,
not general artist acceptance:

- Clicking an authored or bridge composition-node row without first selecting
  the composition header selected its owner; the owner outline and teal row
  highlight appeared, and the Selected composition layer inspector exposed
  Start frame and transforms.
- Editing Position X from 60 to 80 with Cmd+A/type and Tab advanced to Y; changing
  Y from 110 to 130 and committing with Enter worked. Start frame changed from 0
  to 5 with Enter. A saved project at
  `out/ui-smoke/live-smoke-2026-10-04.afp` was inspected by the stage agent: the
  authored Moving violet (`solid-red`) retained position 80/130, start frame 5
  (5/24 s), and original animation keys. Main Properties still showed 60/110
  at frame 0, as expected from those keys.
- Two live inputs (Midnight background (`solid-blue`) and Moving violet
  (`solid-red`)) produced two authored and two bridge rows, distinct
  per-connection wrapper compositions, and stable IDs in the project inventory.
  Editing the connected Moving node's instance offset to 20/30 persisted that
  value. Its generated wrapper's child solid remained at
  250/140, the evaluated position after applying that offset. Disconnect removed
  the second link, socket, bridge row, and wrapper item (5 to 4 project items);
  Undo restored them (back to 5) without removing the authored row. Timeline
  Cmd+Option+Down reordered the connected Moving layer and the Node Editor
  rows/socket indices updated immediately.
- Two Node Editor canvas drag attempts left ordering unchanged. A separate
  framed interaction regression passes, but manual row-drag behavior remains
  unverified; no product defect is inferred from these attempts.

Native save/reopen passed for this sample. Cmd+S cleared the dirty marker; Cmd+O
reopened `out/ui-smoke/live-smoke-2026-10-04.afp` (7 KB, modified 20:50 PDT).
Its SHA-256 is
`3f991285e51fba69e0781e2b08014eb0ea36f79b07a1252cafc9a5b580ac8ed4`.
The reopened project had five items and four target rows. Returning to the
`UISmoke` latest-phase tab restored the two green connections and their saved
slot order (Moving violet then Midnight background); authored rows remained and
the timeline order matched. Stage verification found Moving violet
(`solid-red`) at 80/130, start frame 5 (5/24 s), out point 4 s, with animation
tracks intact. The saved main composition order was Midnight background
(`solid-blue`), Moving violet (`solid-red`), solid 8, solid 5; its two bridge
slots targeted solid 8 and solid 5 through distinct generated
compositions. The connected node instance offset remained 20/30. No independent
CLI validation of the reopened project was performed. No macOS security settings
were changed. The captured pre-fix AccessKit panic remains documented below;
the covered interaction sequence passed on the fixed executable. At the final
check PID 17055 remained alive, with no new panic/native crash in the preceding
15 minutes.

## Not verified

Before the latest source fix, a focused row-inspector attempt at 2026-10-04
11:58:18 PDT (click Position X, Select All, type `80`, Tab) triggered a Rust
panic in AccessKit consumer 0.38 (`tree.rs:75`, focused ID absent from the node
list). The report is `crash-1791140298961-4861.txt` for app 1.02.33, PID 4861;
it confirms panic capture, not a layer-transform math defect. The source fix now
requests `icons::Number` focus in the same render pass that emits the editor,
and commits inline expressions on Enter. Its 12 focused shared-number tests
pass, including Tab/Shift-Tab, immediate typing, disappearing fields, and no
event replay. The workflow UI's direct authored/bridge row selection and
selected highlight fixes also pass focused tests and the scoped live sequence
above. UI visual acceptance,
broader interactive GPU performance outside the bounded harness, Windows, and
full-footage camera tracking/Roto were not verified. Public packaging still
requires release signing, notarization and end-to-end install/update acceptance.
The audit matrix describes each feature
and the exact boundary of its test evidence.

Earlier test/build counts in dated status notes describe only their named
source snapshots and must not be reused as current evidence.

## Source follow-up — 2026-10-05

Focused source regressions now cover grouped keying for Tint black/white,
Gradient start/end, and Chroma Screen RGB, including group navigation, mixed
key state, Session undo, JSON save/reopen, and rendered gradient output. A
canceled off-canvas composition row drag regression also passes; release, Escape,
and focus loss clear Composition/Pre-comp/Sequencer drag state, and composition
drops resolve by stable layer ID. The Oct 4 manual drag attempts remain
inconclusive, and these fixes have not had new live UI acceptance. See the Oct 5
[audit addendum](IMPLEMENTATION-AUDIT-2026-10-03.md#local-source-update--2026-10-05)
for exact tests and limits. Oct 5 full-source validation and staging passed (see
above); the new staged app remains without live UI verification because the
macOS session was locked.

## Layer Effects Timeline follow-up — 2026-10-05

Expand a layer's **Effects** disclosure in the Timeline, then expand an effect
to see its supported scalar parameter rows. Each row places the value control
and key toggle beside that property's lane; a lane is available before the
first key is created. Chroma screen color exposes ordered R/G/B child rows, each
with its own matching lane. Drag keys, press Delete to remove them, or
double-click a key to edit it. The Graph Editor supports effect tracks,
interpolation and weighted tangents; J/K timeline key navigation includes
effect keys. Undo restores edits. Effect-keyframe copy and paste are explicitly
unsupported. This covers ordinary layer Effects and supported RGB/scalar
parameters only.

Six focused event-driven regressions pass for aligned Amount lane
dragging/undo, creating an initially unkeyed Amount key at the captured
playhead without changing `Layer.tracks`, ordered/aligned Chroma RGB child
rows, compact control hit geometry, and property-key alignment to the shared
ruler at frames 0/12/48, and Particle System v2 emitter-key save/reopen plus
undo/redo. Recovery regressions pass 8/8 for byte-cap refusal, malformed-slot
preservation, Archive restore base selection, archive collision handling,
and symlinked/malformed folders. At that earlier source snapshot,
`python3 tools/validate.py` passed 797
Rust tests, 0 failures and 19 ignored across 65 groups (319 studio-bin tests
passed, 5 ignored), formatting, strict Clippy, release build, and CPU
render/refusal/repeatability checks. The 972-entry source inventory SHA-256 is
`515ccaa4f1f30b0bc3ea8a77b7a612b8c206bcd1cbf59ada8fe140c3a5dbbdd5`.
GPU validation passed on Apple M4 / Metal: 164 correctness cases and a
60.01-second soak (5,163 frames, zero device errors), with the same source
inventory SHA.

## Effect clipboard and particle-rate follow-up — 2026-10-05

The earlier statement above that effect-keyframe copy and paste are unsupported
is superseded by this focused follow-up. Copy/Cut accepts keys from one effect
instance; paste requires an explicitly selected destination effect row on the
selected layer, with a compatible effect kind and plug-in where applicable.
Single-property data must target the same property; multi-property data maps by
property name. Paste can create an unkeyed supported track, aligns the first key
to the CTI, and rejects mixed layer/effect or multiple-effect selections. Cut
is one undoable edit in a non-text-focused Timeline, and copied keys remain
available after removing their source effect.

Particle System v2 Continuous mode now exposes a positive 0.001–1000
particles-per-second Rate track in the Timeline. Its interpolation is limited
to Hold and Linear. Start/end times and burst timing remain static. The later
focused Studio-bin suite passed 325 tests (0 failed, 5 ignored), and the
`node_graph` suite passed 19 tests. At that point, full validation had not run
on the effect-clipboard/rate source snapshot; the later combined result is
recorded below.

## Workflow effect keying and final validation — 2026-10-05

In the source snapshot validated in this earlier entry, the selected Workflow effect-node inspector authored supported numeric
properties and grouped color channels at the Workflow Preview Frame. Values
are sampled on the Workflow frame clock, stored in the Workflow effect's
animation tracks, and used by its output. At that snapshot, generated
timeline/graph mirror edits did not yet synchronize back into the Workflow
Book; the current bridge-owned write-through behavior is recorded below.

After this addition, the focused Studio-bin suite passed 326 tests (0 failed,
5 ignored), and `tests/node_graph.rs` passed 19 (0 failed). Final
`python3 tools/validate.py` passed 813 Rust tests, 0 failures and 19 ignored
across 65 groups, including formatting, strict all-target Clippy, release
build, and CPU render/refusal/repeatability checks. The 972-entry source
inventory captured in the final validation run, before this documentation
update, SHA-256 is
`a6cde50f8e2faa49470036e66426464da652b6b7af83b656df40bd519ba5bd91`.
`python3 tools/validate_gpu.py` passed on Apple M4 / Metal: 164 correctness
cases and a 60.008-second soak (5,396 frames, zero device errors).

The version-unchanged local test app is
`out/local-test/effect-animation-2026-10-05/AetherFlow Studio Local Test.app`.
Its 25 packages and Frame, Roto, and Camera helpers were verified, as was its
strict deep ad-hoc signature. The main executable SHA-256 is
`f0777393fbaba88c4767801b1895e5669260c54cbe250611392ff24efc1a7e99`. This
newly staged bundle is separate from the earlier live-tested app and was not
launched or used for live UI acceptance.
The user's current open app and document were left untouched.

An earlier staged recovery app is
`out/local-test/recovery-archive-2026-10-05/AetherFlow Studio Local Test.app`;
it passed strict deep ad-hoc signature verification with 25 plugins and
verified frame/Roto/Camera helpers. Its executable SHA-256 is
`055771341efeb065d8f386a66a71ab7039600199bb8851f97df11df401d3c5e1`. It was not
launched. A scoped live check on the earlier aligned app (executable SHA-256
`54e26de003403d5726314baedc5917874ad8b6a7abda1d75b819f3a30369bc0e`) verified
one effect header, the compact Amount
row, Chroma R/G/B controls and diamonds aligned by row and to the global ruler
at frames 0 and 48, and CTI sampling at frame 24. Typing G=0.4 created a G key
at frame 24 while B remained 0.5; Cmd+Z removed the key and restored G=0.6,
B=0.5, leaving the title clean. The fixture
`out/ui-smoke/rgb-effect-keyframes-smoke.afp` was not saved or overwritten; the
app remained open at frame 24. A separate scoped Graph Editor pass on this same
build showed Screen Green keys at frames 0 and 48 with Linear interpolation
(1.0→0.2). Changing the first key to Smooth displayed the eased curve and an
“Edit applied” status; Cmd+Z restored the straight curve. Selecting Green at
frame 48 on the Timeline showed Linear again. The pre-existing dirty document
was preserved, not saved; the Smooth edit was the only action undone. Manual
key dragging and weighted tangent-handle editing remain unverified. Windows,
optional FP16, public release acceptance, and full artist acceptance remain
unrun. The pre-existing dirty project/app was preserved.

During the live edit, the app showed a `RECOVERY_FULL` banner: the recovery
folder was full and automatic checkpoint creation failed. This is a separate
existing recovery-storage issue; no source fix or cleanup was performed as part
of this Timeline task.

## Caption readiness and Workflow/pen follow-up — 2026-10-05

Caption actions now check operation-specific bundled runtime readiness in the
UI and immediately before worker launch. Transcription requires the worker,
speech model files, and the macOS `afs-movie` helper; translation requires the
worker and OPUS model files. Checks cover readable, nonempty files and
executable permissions where applicable; legacy roots are not rehashed during
readiness checks, and readiness does not establish model loadability or
quality. The grouped installer separately verifies every managed package file
against its bounded SHA-256/mode manifest, proving copied-file integrity
relative to the staged payload, not model provenance or quality.

Workflow refresh preserves generated child-layer `Layer.effects` stacks only
when the exact prior graph/node-to-layer ownership witness and newly compiled
source identity match. Separate bridge branches retain independent stacks;
unproven ownership refuses refresh atomically. This is preservation of
bridge-owned layer state, not synchronization of ordinary `Layer.effects` into
the canonical Workflow Book.

The effect inspector in a bridge-owned generated composition now keys supported
numeric and grouped color properties at that composition's current frame.
Edits write through by stable node ID to the canonical Workflow Book effect,
then rebuild all bridged instances. Stale edits are rejected atomically and
node layout is preserved. Structural edits to generated graphs remain
Workflow-editor-owned; manual graphs, ordinary Layer.effects, and nonbridged
outputs are outside this synchronization path. The Workflow curve editor
remains static. Pen stroke controls expose inherited/custom RGBA, cap, join,
and miter limit; numeric edits commit on Enter, Tab, or focus loss, and drag
edits group into one undo step. A focused renderer correction handles straight
cubics with a collapsed endpoint handle so miter and bevel joins render
distinctly; curved and backtracking cubics retain the existing path.

Crash sessions now use unique private markers per process. Startup reports an
unexpected exit only when Unix PID liveness is proven Dead, and removes only an
unchanged marker after writing its report. Live/unknown/malformed/symlinked
markers are preserved; legacy `session.active` is migrated only when valid and
proven dead. PID reuse is conservatively treated as Alive, and non-Unix
liveness remains Unknown. Native macOS `.ips` reports are not correlated.

Earlier source validation for the caption-readiness/Workflow/pen/crash-marker
snapshot passed `python3 tools/validate.py`: 834 passed, 0
failed, 19 ignored across 65 Rust test groups, plus formatting, strict Clippy,
release build, and CPU render/refusal/repeatability checks. The 972-entry
inventory captured before this documentation/staging update has SHA-256
`c83e9b2fea4e00817051ca4f0635867d00df23cc4c797a40a0f462f4056c5c03`. GPU
validation passed on Apple M4 / Metal with 164 correctness cases, 5,829 frames
over 60.003 seconds, and zero device errors. Regression coverage used Rust
and synthetic egui events; no native GUI test was run on this source snapshot.

The staged version-unchanged local test app for that earlier snapshot is
`out/local-test/workflow-diagnostics-2026-10-05/AetherFlow Studio Local Test.app`.
It contains 25 effect packages and verified Frame/Roto/Camera helpers; strict
deep ad-hoc signature verification passed. Main executable SHA-256:
`2e30a204ca3498a4da6639c220d8de6d5afe748b9939c7ae0fcd9a6975aa66f8`. It was
not launched. Earlier staged bundles and live observations describe only their
recorded snapshots.

## Grouped Caption Runtime Manager — 2026-10-05

Runtime Manager now explicitly installs or removes one grouped offline caption
package from the verified app Resources payload into a private managed support
root. The manifest is bounded to 512 entries/350 MiB; install validates the
payload and copied tree, and removal refuses unrecognized/damaged contents.
Worker jobs prevent swaps while active. Readiness remains operation-specific
and checks filesystem usability only, not model integrity or inference quality.
Independent model/component installs and downloads are not included.

Final CPU validation passed 865 tests, 0 failed, 19 ignored across 65 groups
(Studio: 340 passed, 5 ignored); formatting, strict Clippy, release build and
CPU render checks passed. The 973-file source inventory, captured before this
documentation update, has SHA-256
`f3adabd34e5f999afaee96ddb60db62ec02d8b4c0b8759407673dfd7b651e6f0`. Metal
validation passed 164 correctness cases and 5,861 frames over 60.009 seconds,
with zero errors. Host-authorized temp-root acceptance installed the full
payload, transcribed the known synthetic AIFF phrase with bounded English word
times, translated a known English cue with its ID/timing preserved, and removed
the managed package. The helper returned exact requested PCM lengths for the
existing AIFF, WAV, and MOV fixtures; the MOV was not transcribed in this run.
Native UI was not tested.

The latest version-unchanged test app is
`out/local-test/caption-runtime-2026-10-05/AetherFlow Studio Local Test.app`.
It contains 25 effect packages, the caption install payload, and verified
Frame/Roto/Camera helpers; strict deep ad-hoc signature verification passed.
The executable SHA-256 is
`a1616c364f74487bac612344dd5a137c6e59a531d32b086ff96b0df5d0d02a69`. It
received only the startup-only check recorded at the top of this status file;
earlier live observations and older staged app hashes do not apply to it.

Workflow effect properties also have compact per-property key lanes with
previous/next-key navigation. A lane click selects the nearest exact key; the
preview frame is rounded and clamped to the Workflow range, and subsequent
value/key edits use that preview frame. Navigation itself does not create a
content undo entry. Visible keys in supported numeric and R/G/B lanes can be
dragged to snapped, clamped Workflow frames; occupied-key collisions are
refused and Escape cancels. Delete/Backspace removes the exact selected key.
Accepted moves and deletes are one undoable edit; blank-lane, text-field, and
outside-lane focus clears the key target. Out-of-range keys remain selectable,
navigation/deletable through badges but cannot be dragged. Multi-key selection,
clipboard, curve-array animation, and the Workflow curve editor remain
unimplemented. Independent per-model install/remove also remains open.

## Workflow key-lane editing follow-up — 2026-10-05 local / 2026-10-06 UTC

`python3 tools/validate.py` passed 867 tests (0 failed, 19 ignored across 65
groups; Studio 342 passed, 5 ignored). The 973-file inventory SHA-256 is
`ec1db483045556f3246ebd431182167ecf2305502888d47dfbd711ede30e4217`. Metal
validation passed 164 correctness cases and 5,402 frames over 60.005 seconds
with zero device errors; its report records 60.004653 seconds. Formatting,
strict Clippy, release build, and CPU render checks passed.

This source-only follow-up was not staged. The current staged caption-runtime
app above is the earlier 865-test snapshot and does not contain these key-lane
editing changes. Its PID 87532 startup-only check (Accessibility showed “First
motion study”; Window-menu controls were disabled; Escape did not change the
observed AX state; screenshot capture unavailable) does not establish
interaction acceptance for this source.

## Workflow key clipboard and native-report matching — 2026-10-06 source-only

The Workflow effect inspector now copies/pastes one exact selected key. Paste
requires the focused destination property on a selected effect node to match
effect kind, plug-in ID when applicable, and property; it places the key at the
current preview frame, preserves values/tangents, retains existing-track
interpolation, and applies copied interpolation to a newly created track.
Occupied-key collisions reject the operation atomically. Keyboard and native
Edit-menu Copy/Paste share the same lane action path; text focus keeps normal
clipboard behavior. Workflow Cut and multikey selection remain unsupported.

The startup notice for an eligible modern unexpected-exit marker can manually
match a selected macOS `.ips`. Matching checks PID, process name, bundle/build,
app version, and launch time within 30 seconds; a capture timestamp more than
one second before the marker is rejected for rounding safety. Import reads at
most 2 MiB, rejects duplicate JSON keys, and writes a private no-overwrite
summary with selected metadata and up to eight faulting-thread app frames. It
does not copy the raw `.ips`, scan system folders, upload reports, identify the
exact binary, or establish crash cause. Native summaries count toward the
20-file cap and are pruned independently, so orphan summaries are possible.

Focused checks passed for Workflow lanes (4/4), key clipboard (1/1), mixed
point/menu Delete routing (1/1 each), and native crash reports (17/17). Final
`python3 tools/validate.py` passed 874 tests (0 failed, 19 ignored across 65
groups; Studio: 343 passed, 5 ignored). Apple M4 / Metal validation passed 164
correctness cases and 5,934 frames over 60.010 seconds, with zero device
errors. The matching 973-file source inventory SHA-256, captured before this
documentation update, is
`c3f371ee51b1f105eca903f91af543448dc0b345a9c1ccae4da8fdb2cf35cdf0`.
This source-only update was not staged or launched. The last staged
caption-runtime app is the older 865-test snapshot; its startup-only check does
not establish native interaction acceptance for this source.


## Multi-key Workflow lanes and per-operation caption runtime — 2026-10-06 source-only

Workflow effect lanes now Shift-select keys within one property and provide
session-only multi-key Copy/Paste. Paste aligns the earliest copied key to the
current preview frame and preserves exact relative offsets, values, tangents,
and interpolation. Existing tracks retain interpolation; new tracks inherit it.
Cross-property selection, marquee selection, value-batch editing, and Cut are
not supported in this 879-test snapshot; the later section below adds focused
single-property Select All and Cut. Paste and drag use a common exact time
delta within the core ±86,400-second limit; collisions fail atomically. Delete
removes selected keys without moving them and preserves the sampled base when
the final key is removed.

The caption Runtime Manager now installs/removes Transcribe and Translate
components separately under a v2 ownership manifest. Complete v1 packages
remain readable and migrate only with unambiguous ownership and compatible
shared-file hashes. Unknown mappings fail closed. Removing the last component
leaves an empty managed receipt and does not reactivate fallback. Readiness is
filesystem-level and does not prove model quality. Host temp-root tests and
transient explicit-path jobs passed; this did not test production `Job::start`
root discovery or native Runtime Manager interaction. No user Library was
modified. The older staged v1 app remains unchanged and rejects v2 receipts
fail-closed; current source was not staged or launched.

Final validation passed 879 tests (0 failed, 19 ignored across 65 groups; Studio
343 passed, 5 ignored). Metal validation passed 164 correctness cases and 5,835
frames over 60.005850583 seconds, with zero device errors. The matching 973-file
source inventory SHA-256, captured before this documentation update, is
`be733bb93ffcdd47a0b09599b7a0b66305cf6a578d4786f096b60eead7fd0536`. The older
874-test Workflow clipboard/crash-report section above is historical evidence
for its earlier source snapshot.

## Workflow key Cut/Select All and managed caption repair — 2026-10-06 source-only

Select All in a focused Workflow effect lane selects keys from that one
property without changing the document, preview frame, or undo history. Cut
copies those exact selected keys to the session clipboard, then removes them in
one validated, undoable edit; the clipboard is published only after commit
acceptance. Empty, stale, modal, or text-focused selections do not cause a
partial edit. Native Edit-menu and keyboard routes use the same focus guards;
text fields retain ordinary Cut/Select All behavior. As of this 886-test
snapshot, cross-property selection, marquee selection, and value-batch editing
remained unsupported; the later section below adds one-property visible-key
range selection.

Caption repair is available only for an existing managed root whose canonical
receipt identifies the selected components and shared files and whose entries
match the bundled manifest's expected paths, types, modes, sizes, and hashes.
It stages and verifies the trusted replacement before a no-replace promotion;
descriptor-relative cleanup removes only receipt-listed files and directories.
Unknown entries, symlinks, malformed receipts, incompatible ownership/shared
files, and incomplete or changed source payloads remain blocked for manual
attention. Repair does not run automatically, does not make an incomplete root
usable, and may leave some previous-copy archive files if cleanup is interrupted.
Only synthetic temporary-directory tests covered repair in this source batch;
no actual user Library repair or native Runtime Manager interaction was tested.

Final CPU validation passed 886 tests (0 failed, 19 ignored across 65 groups;
Studio 343 passed, 5 ignored), including format, strict Clippy, release build,
and CPU render checks. Apple M4 / Metal validation passed 164 correctness cases
and 5,834 frames over 60.006464 seconds, with zero device errors. The matching
973-file inventory SHA-256, captured before this documentation update, is
`ef3f19272086832964ea267a08b0f4ef3a90453e191b72f0e84ce5dfc4c83762`. This
source-only snapshot was not staged or launched; the earlier 865-test staged
v1 caption app and historical validation sections above do not describe this
snapshot.

## Workflow marquee selection and Trim Path closure — 2026-10-06 source-only

Workflow effect lanes support a full-height horizontal range band within one
property. Plain drag replaces that property's key selection; Shift-drag unions
with it. Only visible key markers inside the lane are selected by the band;
clipped out-of-range badges remain available through their existing individual
controls. Marker dragging stays separate. Escape, stale context, text focus, and
modal state cancel range selection without changing the document, preview, or
undo history.

Pen Properties can open or close an existing typed Trim Path by changing only
`PathGeometryV1.closed`. The operation forks shared source geometry before
editing, preserves authored anchors and layer style, and refreshes only a clean
active point draft while retaining selection. It is disabled during drawing,
dragging, marquee selection, or stale drafts; an inactive cached point target
does not block the Inspector action. Opening suppresses fill while preserving
the style flag; closing does not enable a fill that was off. Legacy shapes and
Bézier masks are unchanged.

Final CPU validation passed 890 tests (0 failed, 19 ignored across 65 groups;
Studio 347 passed, 5 ignored), including format, strict Clippy, release build,
and CPU render checks. Apple M4 / Metal validation passed 164 correctness cases
and 5,874 frames over 60.002936 seconds, with zero device errors. The matching
973-file source inventory SHA-256, captured before this documentation update,
is `ca95f55992cb9b035e286ff29525d47318b46dc229d5a6a076a43fc26e1a4cbe`. This
source snapshot is unstaged and has not received native GUI or artist
acceptance; the older 865-test staged app does not contain these changes.
As of this 890-test snapshot, mask-stack reordering remained future work because
stable mask identity across duplication and undo was not defined. The later
source-only section below adds bounded index-based reordering without claiming
persistent mask identity.

## Workflow Duplicate Keys and mask-stack reorder — 2026-10-06 source-only

**Edit → Duplicate Keys** (Cmd+D) is active when a Workflow effect property
lane is focused with selected keys. It copies that selection to one Workflow
frame after the last selected key, preserving exact relative times, values,
and tangents. The clipboard is unchanged. An occupied destination time refuses
the whole operation before commit; an accepted duplicate creates one undo
step and selects/seeks to the copied keys. Native menu dispatch and raw Cmd+D
use this route before the layer-duplicate fallback. Stale focused targets are
consumed safely; text fields keep focus priority. When no Workflow key lane is
focused, Duplicate retains its normal node/layer meaning.

Timeline and Properties expose ↑/↓ reordering for 2D mask stacks. A clean
point-edit target on the moved mask follows the accepted permutation by its
current index. Caller snapshots must exactly match the current stack, and dirty
or stale point drafts refuse reordering. If an unrelated document revision
intervenes, the old index witness is invalidated before the point editor resumes
(including when another tool is active); use **Edit path** to retarget. Masks
have no stable IDs, so identical-mask movement is a document no-op with only a
transient selected-index remap. 3D mask reorder is disabled. These are bounded
index guards, not persistent identity through Undo/Redo.

Event-driven Workflow and mask controls plus mask renderer/pixel tests pass.
Final CPU validation passed 898 tests (0 failed, 19 ignored across 65 groups;
Studio 355 passed, 5 ignored), including format, strict Clippy, release build,
and CPU render checks. Apple M4 / Metal validation passed 164 correctness cases
and 5,861 frames over 60.002278 seconds with zero device errors. Both reports
match the 973-file source inventory SHA-256
`729085f529460a8c7c3514929b745c35d6858fa8c66c85b0df4cb31008f1ce93`. This
source-only snapshot was not staged or launched; the earlier 865-test staged
app does not contain these changes. Native GUI/artist acceptance and Windows
execution remain unverified.

## Workflow selected-key value field — 2026-10-06 source-only

The selected Workflow effect key now has a direct value field for supported
numeric and RGB-channel keys. This field edits the exact selected rational-time
key, while the ordinary sampled property controls continue to edit at the
preview frame. Enter, Tab, and valid same-owner blur commit a changed value as
one undoable edit; confirming an unchanged value leaves history unchanged.
Escape, invalid input, stale drafts, and an empty-lane Delete do not replace a
key or delete the node. The Workflow Book is rebuilt and checked after commit;
the preview frame, adjacent keys, interpolation, and tangents remain unchanged.
Multi-key value editing and the full curve/tangent editor are still missing.
Coverage is automated egui input rather than native GUI acceptance.

CPU validation passed 899 tests (0 failed, 19 ignored across 65 groups; Studio
356 passed, 5 ignored), including format, strict Clippy, release build, and CPU
render checks. Apple M4 / Metal validation passed 164 correctness cases and
5,929 frames over 60.002663458 seconds with zero device errors. Both reports
match the 973-file inventory SHA-256
`c9be189d3be330a086cd9c5ec9595d2616040bac64264aab67bbd5cf1a45ab6c`. An earlier
full test run intermittently failed during plugin-worker process-group cleanup;
the final full run passed, but the cause is unconfirmed. A diagnostic now
retains the raw `killpg` errno; cleanup policy was not changed. This current
source snapshot was not staged at validation capture. After validation, a
version-unchanged local test app was staged at
`/Users/danracusin/.codex/.chatgpt-projects/g-p-6a32ae88d5c88191a038b91a8fdb634e/afs-001-headless/out/workflow-key-value-2026-10-06/AetherFlow Studio Local Test.app`.
Its executable SHA-256 is
`34f621898c43b13b97b3740ed046ea1c9666553ebac01e71e95f7426f1fa97bd`; it has
25 effect packages, verified Frame/Roto/Camera helpers, and the 441-entry
320,218,873-byte caption install payload. Strict deep ad-hoc signature
verification passed. It was opened as PID 40727 for a local test; this records
launch only, not native feature acceptance. No model installation or project
edit was performed. The older 865-test app remains a separate historical
artifact.

## Workflow preview profile and optimized local test app — 2026-10-06

On a task-owned 640×360 project copy, the direct strict-worker renderer's warm
median improved from 2,018.58 ms to 1,343.49 ms after the chunked response
reader and Wave/Hue worker optimizations (33.4% faster). Seven sampled f32 and
RGBA8 frame outputs were identical. This does not measure Studio playback
cadence; the current warm frame time remains about 1.34 seconds. See
[`PREVIEW-PERFORMANCE-2026-10-06.md`](PREVIEW-PERFORMANCE-2026-10-06.md) for
the project, runtime selection, comparison runs, and limitations.

Full CPU validation passed 904 tests, 0 failed, 19 ignored across 65 groups
(Studio: 356 passed, 5 ignored), including formatting, strict Clippy, release
build, and render checks. Wave and Hue Python oracles passed 2/2 and 4/4.
Apple M4 / Metal validation passed 164 correctness cases and 5,761 frames over
60.006947 seconds, with zero device errors. Both reports match the 975-file
inventory SHA-256
`3855d14630c65b9ceb45e1d6d32766e1f38e53848be12ca30a9f2f88e82b9153`,
captured before this documentation update.

The fresh version-unchanged local app is staged at
`out/local-test/perf-optimized-2026-10-06/output/AetherFlow Studio Local Test.app`.
Its executable SHA-256 is
`6ccc4e348c014b1dd6c2bf91f494e9b0fcb552e7f162dcb82fd95f7f770313be`. It has
25 effect packages, verified Frame/Roto/Camera helpers, and a 441-entry offline
caption payload (320,218,873 bytes). Updated Wave/Hue scripts and manifests
match source in the main app and strict helper resources; the bundle passed
strict deep ad-hoc signature verification. It remains unlaunched while the
existing app is open because startup synchronizes bundled packages into the
shared Effects directory. Save and close the current session before opening
this app. Bundle verification is not native UI or artist acceptance.

## Local Levels and Hue/Saturation source — 2026-10-06

The unpublished local source adds manifest-backed Levels and Hue/Saturation
workers with linear working-space controls, parameter keyframes, and explicit
package availability handling. Fresh first-run setup enables all 27 enrolled
effect packages; existing preference sets are preserved and do not
automatically enable the two additions. Projects retain valid effect settings
when a worker is missing or disabled, and rendering that effect reports the
unavailable package. See the [color-adjustments guide](COLOR-ADJUSTMENTS.md)
for control behavior and the Adobe reference baseline.

On the current Mac, Python worker tests passed 15/15 for Levels and 12/12 for
Hue/Saturation on 2026-10-06. A synthetic 640×360 Levels worker run measured
0.022 s for identity, 0.294 s for master gamma, 0.231 s for a channel map, and
0.223 s for alpha mapping. These results do not establish full-resolution
performance or production artist acceptance. Six focused offline, locked Rust
library tests passed: Levels/Hue/Saturation defaults and Hold-only
flags, persistent package coverage, first-party package trust, and bundled
package installation behavior. The Levels/Hue/Saturation persistent-worker
integration passed 1/1, bundled package upgrade passed 2/2, and Studio
color-adjustment egui tests passed 9/9, including sparse Levels defaults of
0/0.5/1, handle interactions, inspector widths of 180/260/400 px, channel
histograms, and draft invalidation when sample time changes. The Python runs
did not include screenshots. Automated egui input coverage is not native GUI or
production artist acceptance.

Full CPU validation passed 917 tests, 0 failed, and 19 ignored across 66 result
groups. Build, render, repeatability, PNG, and frame-24 refusal checks passed.
Apple M4 arm64 Metal validation passed 164 correctness cases and 5,748 frames
over 60.003144 seconds with zero device errors. Strict sandbox verification
passed 49 worker frames across 25 enrolled IDs, including public-renderer,
one-shot, persistent, and tamper-refusal checks. CPU and GPU reports match the
same 985-entry source inventory SHA-256:
`8b5a684ba4b8a908195e0c1f952a0704715cb479c3f47d51dc0ec839734f0b2a`.
The reports cover the source snapshot immediately before this final documentation
closure; only documentation changed afterward, so application code, manifests,
and workers are unchanged from the validated snapshot.
The binary was built, but no app bundle was staged or launched for these
changes; the last staged test app still has 25 packages, so the new controls
are not confirmed in a launchable app. Windows execution, native artist
acceptance, and full-resolution performance remain unverified.


## 2026-12-05: persistent masks and animation (local test build)

This supersedes the earlier index-only naming/animation boundary for the current local source. Masks now have optional saved IDs/names, with legacy migration on edits and identity-aware duplicate/reorder/remove/undo. The Timeline and Properties expose animated Path, Opacity, Feather and Expansion for 2D masks; scalar graphs use mask names and percentage opacity. Fixed cubic topology and the 3D-animation refusal remain explicit limits. The version-unchanged Mask Animation app is staged and ad-hoc signed; native rename/save and opacity-key entry passed, while Timeline/canvas gestures and playback acceptance remain incomplete. Fresh HD mask frames with feather/expansion are still slow; no smooth uncached animation claim is made. See [Persistent masks and animation](MASK-ANIMATION.md) for exact source/binary hashes, 1,412-test and native-GPU evidence, fixtures, launcher and performance measurements. No release or publication is implied.

## 2026-12-05: HD mask rendering follow-up

The current local source adds proven full-domain bounds elision, flat-row winding coverage, horizontal feather-window reuse, and current-time canvas mask outlines/hit testing. The bounded completed/readback HD benchmark fell from 279.75 ms to 143.03 ms mean across six changing frames (48.9% lower); this remains above a real-time frame budget. No CPU pixel fallback or quality reduction was added. See [HD mask rendering](MASK-HD-PERFORMANCE.md) for final validation/build/live acceptance and retained limitations. The earlier Mask Animation receipt remains historical evidence for its own binary. The final offline gate passed 1,414 tests (507 ignored), Metal passed 164 correctness cases and 6,519 soak frames with zero device errors, and the fresh Mask Hd Opt app passed the recorded native canvas/key-retiming/Undo/Redo/cached-playback smoke checks. The app is staged side by side; no release or publication occurred.

## 2026-12-06: filtered mask reuse and dual-view performance

The local source adds vertical feather-window reuse, bounded filtered-mask GPU page reuse, and a compact first-mask lookup table. Geometry/filter inputs invalidate the reusable pages; opacity and mode changes retain the exact ordered u8 math. The measured opacity-only resident-completed means are 9.48 ms HD and 36.72 ms 4K; the heavier changing-geometry/filter HD case remains 115.00 ms including readback. Both preview routes passed the release image matrix. The first app passed HD edit/undo/reopen and 4K Timeline/Node Half checks, but a live 4K Node Half-to-Full switch exposed competing hidden Timeline rendering and a bounded GPU resource refusal. The scheduling correction passed full validation and the original live switch, but continued Full-resolution node playback exposed canceled GPU jobs overlapping after their receivers were dropped. Shared cancellation-aware worker admission and valid-frame completion now pass the full 36-frame UHD regression and native Full playback. Final checks passed 1,423 tests (520 ignored), 164 Metal correctness cases and a 6,437-frame soak with zero device errors. The new Mask Playback test app passed targeted native HD inline controls, opacity/path editing, Undo/Redo, save/reopen, both viewer routes, 4K Half-to-Full playback and reverse handoff. Both earlier apps and failure receipts are preserved as historical failures; the separate final receipt records the accepted binary. Native checkpoints do not measure presented FPS or exclude intermittent one-frame artifacts. See [Mask reuse and viewer performance](MASK-REUSE-AND-VIEWER-PERFORMANCE.md) for scope, limits, final gates and the new local app.


## Uncached HD/4K masks: final gates and live playback (2026-12-06–07)

The unpublished local source now retains direct packed mask coverage, a packed-only flat-block shortcut, exact small-radius blur routing, conservative support-cropped filter dispatch and batched prefix submission. Final December 6 checks passed 1,433 tests (0 failed, 527 ignored across 81 groups), formatting, strict Clippy, release/render/refusal/repeatability, plus 164 Metal correctness cases and 6,482 soak frames with zero device errors. CPU/Metal reports share inventory `1a80eca32cb703bbd638261366004264179bd4c1264ea6725769be2bdfc050b4`; code-tree digest is `4ac1d36a03ca602bf27ded067c6853b1d5528123cf169ef8f6743f5ad1d473c7`.

On December 7, the same signed final test app passed Full-resolution HD and 4K native Timeline and Composition Input/Node playback checks using 36-frame, 24 fps synthetic curved-mask projects with Directional Blur and Drop Shadow. All four routes filled the cache and continued with no observed preview failure; stable cached GUI-selected texture-frame rates were approximately 24 fps. These are application-selection measurements, not physical scanout. Fresh-frame rendering is still slower than the 41.67 ms target: raw near-full masks averaged 61.99 ms HD / 222.46 ms 4K including readback; partial-mask workflow midpoint frames were 60.70 / 149.07 ms. Native fill also showed the remaining delay. The requested live checks are complete; uncached 24 fps and exhaustive artifact/production acceptance remain open. A quality-switch trace-header defect is documented and excluded from rate claims using sample-bounded analysis. See [Uncached mask performance](MASK-UNCACHED-PERFORMANCE.md) for route-specific timings, exact binary, fixtures, traces and remaining work. No new version, release, application code or dependency change was made during live acceptance.

## Runtime model catalog and FLUX startup (2026-12-07)

The local Runtime Manager now has cached asynchronous discovery, compact collapsible model rows, an explicit FLUX Storyboard entry point, Qwen/LTX/T5/RIFE dependencies, and a read-only bounded list of internal shared-model roots. Detection is distinct from package qualification and inference. Many legacy model roots are physically on the internal Mac drive; newer FLUX pilot weights/runtime remain on FrameFusion_C. No weights or global selections changed.

The FLUX pilot now routes no-reference requests to text-to-image and retains the reference-edit pipeline for supplied images, keeping one model resident per consecutive mode. Real network-denied Metal jobs passed at 432×768: 21.616 seconds text-only and 33.851 seconds for a one-reference edit, with peak MLX allocations of about 4.50/4.75 GiB. The separate Z-Image node's fail-closed package admission is unchanged. A playback trace scope-clock/cache-header correction is also included; compact mask storage is still a design/implementation follow-up and uncached 24 fps remains open.

The same source passed 1,442 Rust tests (0 failed, 527 ignored, 81 groups), formatting, strict Clippy, release/render/refusal/repeatability, 164 Metal correctness cases and 6,607 soak frames with zero device errors. A new version-unchanged local Runtime Models app is staged and signed. Finder launch and process identity were confirmed, but desktop control could not attach to the new window, so native Runtime Manager acceptance remains unverified. See [Runtime model catalog and local image startup](RUNTIME-MODEL-CATALOG.md) for exact stores, hashes, checks, build coverage and remaining work. No release or publication is implied.
