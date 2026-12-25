# AetherFlow Standalone

A native motion-design and compositing application for Apple silicon macOS and Windows x64, built with Rust and egui.

**Version 1.02.36 prerelease.** Adds Mac/Windows application update checks, explicit download/install/restart controls, Windows model-library persistence fixes, and automatic Windows speech/translation runtime installation. Models remain outside the application. Windows Roto processing and qualified FLUX installation remain unavailable; see the [qualification record](docs/RELEASE-QUALIFICATION-1.02.36.md) and [Windows model guide](docs/WINDOWS-MODELS.md).

**Download 1.02.36:** [Mac Apple silicon](https://github.com/danrac/AetherFlow-Standalone/releases/download/v1.02.36/AetherFlow-1.02.36-macOS-arm64.zip) · [Windows Setup](https://github.com/danrac/AetherFlow-Standalone/releases/download/v1.02.36/AetherFlow-1.02.36-Windows-x64-Setup.exe) · [Windows portable](https://github.com/danrac/AetherFlow-Standalone/releases/download/v1.02.36/AetherFlow-1.02.36-Windows-x64-Portable.zip) · [Release notes and checksums](https://github.com/danrac/AetherFlow-Standalone/releases/tag/v1.02.36)

Mac requires Apple silicon and macOS 26.0+; the app is Developer ID signed and notarized. Windows requires Windows 11 x64; this preview is unsigned. Install this version manually once to enable future update checks. Current update feeds contain no application packages. [Previous Mac release 1.02.35](https://github.com/danrac/AetherFlow-Standalone/releases/tag/v1.02.35).

**Development roadmap:** [Verified local progress and planned engineering work](docs/DEVELOPMENT-ROADMAP.md). Local review milestones are distinct from the published 1.02.36 prerelease.

[Browse the 0.21.0 source tag](https://github.com/danrac/AetherFlow-Standalone/tree/v0.21.0) · [User guide](docs/USER-GUIDE.md) · [Build from source](docs/BUILDING.md) · [Current implementation status](docs/LOCAL-IMPLEMENTATION-STATUS-1.02.33.md) · [Implementation audit](docs/IMPLEMENTATION-AUDIT-2026-10-03.md) · [Documentation index](docs/FEATURE-INDEX.md)

[Rendering quality and soft shadows](docs/RENDER-QUALITY.md) · [Live text bevels and materials](docs/LIVE-TEXT-BEVELS.md) · [Environment image reflections](docs/ENVIRONMENT-REFLECTIONS.md) · [Source-color fix](docs/SOURCE-COLOR-0831.md) · [Universal 3D manipulator and preview quality](docs/UNIVERSAL-GIZMO-PREVIEW-083.md) · [Point tracking and Chroma Key](docs/TRACKING-KEYER.md) · [Measured validation and limits](docs/TRACKING-KEYER-VALIDATION.md)

[Image formats and 8/16/32 bpc](docs/IMAGE-FORMATS-AND-PRECISION.md) · [Timeline/Roto workflow update](docs/WORKFLOW-UPDATE-0321.md) · [0.32 baseline](docs/releases/v0.32.0.md) · [Nodes, native projects and render links](docs/NATIVE-PROJECTS-WORKFLOWS.md)

[Tracking in the Item Viewer](docs/TRACKING-ITEM-VIEWER.md) · [Luma Key](docs/LUMA-KEY.md) · [Diffuse environment lighting](docs/ENVIRONMENT-LIGHTING.md) · [Scene lights and hard shadows](docs/SCENE-LIGHTS.md) · [Animated light controller](docs/LIGHT-CONTROLLER.md) · [Fill lighting](docs/FILL-LIGHT.md) · [Texture filtering](docs/TEXTURE-FILTERING.md) · [Native primitive textures](docs/PRIMITIVE-TEXTURES.md) · [Texture upload reuse](docs/GPU-TEXTURE-CACHE.md) · [Texture tiling](docs/TEXTURE-MAPPING.md) · [GPU mesh textures](docs/GPU-MESH-TEXTURES.md) · [Mesh image textures](docs/MESH-TEXTURES.md) · [Imported OBJ normals](docs/IMPORTED-MESH-NORMALS.md) · [Smooth primitive lighting](docs/SMOOTH-PRIMITIVES.md) · [3D antialiasing](docs/SCENE-ANTIALIASING.md) · [Live extruded text](docs/LIVE-TEXT3D.md) · [GPU mesh rendering](docs/GPU-SCENE.md) · [Editor camera navigation](docs/EDITOR-CAMERA.md) · [Native 3D primitives](docs/NATIVE-PRIMITIVES.md) · [Scalar expressions](docs/EXPRESSIONS.md) · [Live-editor scripting](docs/LIVE-SCRIPTING.md) · [Recovery checkpoints](docs/RECOVERY.md) · [Next-version roadmap](docs/NEXT-VERSION-ROADMAP.md)

[Mesh Material node](docs/MESH-MATERIAL-NODE.md) · [Adaptive height displacement](docs/HEIGHT-DISPLACEMENT.md) · [Shared Material nodes](docs/SHARED-MATERIAL-NODES.md) · [Evaluated texture branches](docs/EVALUATED-TEXTURE-BRANCHES.md) · [Normal maps](docs/NORMAL-MAPS.md) · [Material data maps](docs/MATERIAL-DATA-MAPS.md) · [Image and HDRI generator nodes](docs/GENERATION-NODES.md) · [Texture-map workflow](docs/GENERATIVE-MATERIAL-NODES.md)

## What is present in the inspected local source

The bullets below summarize the earlier 1.02.33 development baseline. The
1.02.34 preview adds release preparation, Runtime Manager updates and the local
generation/tracking work recorded in the release preparation audit. See that
record for current checks and the historical audits for earlier test boundaries.

- Native tracking, camera solving and Roto Brush analysis workflows, with real-footage and packaging acceptance still tracked separately.
- External effect packages and a Plugin Manager; Runtime Manager for supported local runtimes and models.
- A shared timeline/node workflow with Composition Input, Pre-comp, Sequencer, stable connected layers, and synced inspector edits.
- A smart Composition viewer, dockable panels, keyframe/graph editing, work areas, audio/video layers, recovery checkpoints, and local crash diagnostics.
- Color curves, keying, distortion/noise, particles, path modifiers, image generation, and a broader set of 3D materials, geometry, lights, and texture tools.
- Cached preview and Render Queue with image-sequence and macOS movie export paths.

See the [current implementation status](docs/LOCAL-IMPLEMENTATION-STATUS-1.02.33.md) and [documentation index](docs/FEATURE-INDEX.md) for detailed coverage and limits.

## Download AetherFlow

Use [GitHub Releases](https://github.com/danrac/AetherFlow-Standalone/releases) and download the attached app archive. GitHub's **Source code** ZIP/TAR files require a developer build. The repository is public; source and published release assets can be downloaded without repository access. Draft releases remain visible only to maintainers. The existing `v0.21.0` prerelease is a historical alpha; current development source is newer and must not be confused with that binary.

Models are separate from application downloads. Runtime Manager manages model locations and supported install/binding actions; see the [Runtime Manager guide](docs/RUNTIME-MANAGER.md). App replacement preserves models stored in the user's support folder. Recognized older managed caption packages upgrade automatically; unknown or modified packages are preserved and require supported removal or a fresh library. See [releasing](docs/RELEASING.md) for candidate packaging, checksums, draft prereleases, and remaining signing/acceptance requirements, or [build from source](docs/BUILDING.md) for development.

Version 1.02.36 adds **Help → Check for updates** on Mac and Windows, background launch checks, and explicit download/install/restart controls. Older published ZIPs require a one-time installation of this update-enabled package. Native SDK fixtures passed on both platforms; installed shipping-app upgrade acceptance remains pending; see [application updates](docs/DISTRIBUTION-AND-UPDATES.md). Windows model availability and setup are documented separately in [Windows models](docs/WINDOWS-MODELS.md).

The source tree includes sample projects; start with [the effects and camera source sample](examples/effects-camera-playground.json).

## Documentation

| Topic | Document |
| --- | --- |
| Workspace, authoring, animation and export | [User guide](docs/USER-GUIDE.md) |
| Local source and staged-bundle provenance, feature evidence, validation and gaps | [Implementation audit, 2026-10-03](docs/IMPLEMENTATION-AUDIT-2026-10-03.md) |
| Local implementation overview and open acceptance | [Implementation status 1.02.33](docs/LOCAL-IMPLEMENTATION-STATUS-1.02.33.md) |
| Measured workflow preview performance and optimized local test app | [Preview performance profile, 2026-10-06](docs/PREVIEW-PERFORMANCE-2026-10-06.md) |
| Feature specifications and workflow docs | [Documentation index](docs/FEATURE-INDEX.md) |
| Toolchains, builds and validation | [Building](docs/BUILDING.md) |
| Cross-platform development and Windows evidence | [Audit](docs/CROSS-PLATFORM-AUDIT.md) · [Progress](docs/CROSS-PLATFORM-PROGRESS.md) · [Windows handoff](docs/WINDOWS-DEVELOPMENT.md) |
| 1.02.34 scope, current verification and release status | [Release preparation](docs/RELEASE-PREPARATION-2026-12-11.md) |
| 1.02.35 automatic installs and remaining release gates | [Release qualification](docs/RELEASE-QUALIFICATION-1.02.35.md) |
| 1.02.36 updater bootstrap and Windows caption evidence | [Candidate qualification](docs/RELEASE-QUALIFICATION-1.02.36.md) |
| Candidate packaging, checksums and GitHub draft prereleases | [Releasing](docs/RELEASING.md) |
| Mac/Windows application updates, release channels, and plugin catalog | [Distribution and updates](docs/DISTRIBUTION-AND-UPDATES.md) |
| Ownership, validation and rendering | [Architecture](docs/ARCHITECTURE.md) |
| Alpha scope and missing features | [Known limits](docs/LIMITATIONS.md) |
| Crash reports and local diagnostics | [Crash reports](docs/CRASH-REPORTS.md) |
| Current local changes and test evidence | [Implementation handoff](docs/NEXT-VERSION-HANDOFF.md) |
| 0.21.0 alpha source snapshot notes | [0.21.0 notes](docs/releases/v0.21.0.md) |
| Script protocol | [Protocol](PROTOCOL.md) |
| Schema contract and historical additions | [Contract](CONTRACT.md) |
| Dependency inventory | [Dependencies](DEPENDENCIES.md) |
| Contribution process | [Contributing](CONTRIBUTING.md) |

## Validation status

On 2026-10-05, `python3 tools/validate.py` passed on the source snapshot before
the current Layer.effects Timeline follow-up:
formatting, source inventory, strict Clippy, 780 tests passed (0 failed, 19
ignored across 65 groups), release build, and CPU reference-render, refusal, and
repeatability checks. GPU validation passed on Apple M4 / Metal, macOS 26.5.2:
164 correctness cases and a 60-second soak (5,991 frames, zero device errors).
The staged 1.02.33 app has 25 plugins, 3 verified helpers, and a valid strict
deep ad-hoc signature; executable SHA-256 is
`9e4bb4336b5685e03f08eadebdd8bb602549283666e352e99d3a631dadc0f55a`. An
identically hashed copy launched and opened an RGB fixture, but macOS locked
before controls could be tested. The Oct 4 live smoke test applies only to its
earlier executable hash recorded in the audit. Oct 5 grouped RGB keying and
canceled-drag fixes have focused automated regressions. A later live check of
the aligned Timeline build is recorded below. The Layer.effects Timeline now
places each supported effect parameter's key lane beside its value control.
Six focused event-driven regressions cover aligned Amount lane dragging/undo,
keying an initially unkeyed Amount at the playhead, aligned Chroma RGB child
rows, compact control hit geometry, key alignment to the shared ruler, and
Particle System v2 keying/save/reopen/undo. Recovery tests cover bounded bytes,
malformed-slot preservation, archive restore paths, collisions and symlinked
entries (8/8 pass). The earlier Timeline/recovery source snapshot's final CPU
validation passed 797 Rust tests, 0 failed,
19 ignored across 65 groups (319 studio-bin tests passed, 5 ignored), plus
formatting, strict Clippy, release build, CPU render/refusal/repeatability checks.
The 972-entry source inventory SHA-256 is
`515ccaa4f1f30b0bc3ea8a77b7a612b8c206bcd1cbf59ada8fe140c3a5dbbdd5`.
GPU validation passed on Apple M4 / Metal with this same source inventory:
164 correctness cases and a 60.01-second soak (5,163 frames, zero device
errors). The newly staged local test app has 25 plugins, verified frame/Roto/
Camera helpers, and a valid strict deep ad-hoc signature; executable SHA-256 is
`055771341efeb065d8f386a66a71ab7039600199bb8851f97df11df401d3c5e1`. It was
not launched. Live Timeline and Graph Editor observations below belong to the
earlier aligned app SHA
`54e26de003403d5726314baedc5917874ad8b6a7abda1d75b819f3a30369bc0e`; manual
key dragging and weighted tangent-handle editing remain unverified. Windows,
optional FP16, public release acceptance, and full artist acceptance remain
unrun. See the
[implementation audit](docs/IMPLEMENTATION-AUDIT-2026-10-03.md).

An earlier source-only follow-up added Save As rebinding for the current
document's particle-bake references and matching Undo/Redo snapshots, guarded
point insertion/deletion, and validated Trim Path commits. Its `validate.py`
run passed 846 Rust tests, 0 failed and 19 ignored across 65 groups (338 Studio
tests passed, 5 ignored), including formatting, strict Clippy, release build,
and CPU render/refusal/repeatability checks. The 972-file source inventory SHA-256
is `2373b114bea4a4e07f79639461a8b18675bddc30173cf3049f0beb66ee89573d`.
GPU validation passed on Apple M4 / Metal: 164 correctness cases and 5,838
frames over 60.006 seconds, with zero device errors. These are automated
checks; this source snapshot received no native GUI acceptance.

Supported inline effect edits in a bridge-owned generated timeline/graph write
through to the canonical Workflow effect by stable node ID and rebuild bridged
instances. Stale edits are rejected atomically and node layout is preserved;
graph structure remains Workflow-editor-owned. Manual graphs, ordinary
Layer.effects, and nonbridged outputs are outside this write-through path. The
Workflow curve editor remains static. On refresh, generated child-layer effect
stacks are retained only when the prior graph/node-to-layer ownership witness
and newly compiled source identity match; branch stacks remain independent and
unproven ownership refuses refresh atomically. This preservation does not write
ordinary Layer.effects into the Workflow Book. Crash markers are unique per process;
only a process proven dead on Unix is reported as an unexpected exit. PID reuse
is conservatively treated as alive, non-Unix liveness is unknown, and native
macOS `.ips` files are not correlated automatically.

At the 846-test snapshot, the latest staged bundle was the earlier
`out/local-test/workflow-diagnostics-2026-10-05/AetherFlow Studio Local Test.app`
(25 effect packages, verified Frame/Roto/Camera helpers, strict deep ad-hoc
signature verified; executable SHA-256
`2e30a204ca3498a4da6639c220d8de6d5afe748b9939c7ae0fcd9a6975aa66f8`). It
predates that source-only follow-up. A later caption-runtime bundle is recorded
below; this earlier bundle was not launched for native UI acceptance.
Caption readiness checks required files only and do not establish model
loadability or quality. The installer validates the staged and copied package
inventory, modes, and hashes against its manifest, which is file integrity
relative to that payload, not model provenance. The selected Workflow effect
inspector supports numeric and grouped color keying; unsupported properties and
broader Workflow animation editing remain outside this change.

The caption Runtime Manager now installs or removes the grouped offline package
from the app's verified Resources payload into its private managed support root.
Install validates the complete bounded inventory and hashes before and after
copy; removal accepts only a verified managed package. The package is opt-in
when staging with `--with-caption-install-payload`; no download or Home-folder
write is performed by staging. Final validation passed 865 tests, 0 failed,
19 ignored across 65 groups (Studio: 340 passed, 5 ignored). The 973-file
inventory SHA-256, captured before this documentation update, is
`f3adabd34e5f999afaee96ddb60db62ec02d8b4c0b8759407673dfd7b651e6f0`. Metal
validation passed 164 correctness cases and 5,861 frames over 60.009 seconds,
with zero device errors. A temp-root install and offline English-to-Spanish
translation job passed; a known-phrase AIFF transcription also passed with
English identification and in-range word times, followed by verified managed
package removal. The helper returned exact requested PCM lengths for the
existing AIFF, WAV, and MOV fixtures; this acceptance did not transcribe the
MOV. The version-unchanged bundle at
`out/local-test/caption-runtime-2026-10-05/AetherFlow Studio Local Test.app`
contains 25 effect packages, the caption install payload, and verified
Frame/Roto/Camera helpers. Strict deep ad-hoc signature verification passed;
the main executable SHA-256 is
`a1616c364f74487bac612344dd5a137c6e59a531d32b086ff96b0df5d0d02a69`. It was
opened as PID 87532 for a startup-only check: Accessibility showed “First
motion study,” while Window-menu controls were disabled; Escape did not change
the observed AX state, and screenshot capture was unavailable. No native
interaction or feature acceptance is claimed.

Workflow key lanes support Shift-selection and session-only Copy/Paste of
multiple keys in one property. Copy/paste requires a compatible effect kind,
plug-in identity when applicable, and property. Paste aligns the earliest
copied key to the current Workflow preview frame and preserves values,
interpolation, tangents, and exact relative time offsets. Existing destination
tracks keep their interpolation; a new track inherits the copied interpolation.
Occupied-frame collisions reject the whole paste atomically. Group paste and
drag use a common exact time delta bounded by the core ±86,400-second time
limit; the moved anchor snaps to a rounded, range-clamped Workflow frame while
the other selected keys retain their exact relative offsets. Some may end up
outside the visible lane. Delete removes the selected keys without moving
them. Each accepted paste, move, or delete is undoable. Native and in-app Copy/Paste use
the same focused-lane route, while text editing keeps normal clipboard
behavior. Cross-property selection, marquee selection, value-batch editing,
and Workflow key Cut were unavailable in that earlier snapshot; the later
source-only follow-up below adds same-property Cut and Select All.

Crash-report notices can offer a manual macOS `.ips` match for the latest
eligible startup unexpected-exit report. Matching checks session PID, app
version/bundle/build, process name, and launch timing; the app writes only a
private sanitized companion summary and never copies the raw `.ips` or sends
reports. This does not capture all native crashes, establish exact binary
identity or cause, or scan/upload reports automatically.

The Caption Runtime Manager now offers separate Transcribe and Translate
install/remove actions backed by a verified v2 component manifest. A valid v1
full-package installation remains readable and is migrated only when ownership
is unambiguous; unrecognized files or incompatible shared components fail
closed. Removing the final managed component leaves an empty receipt that
prevents fallback from silently reactivating bundled/development models. The
manager distinguishes managed installation from legacy readiness. The offline
worker and existing models are reused; no network download is added.

An earlier 2026-10-06 source-only snapshot added same-property Workflow key
Select All and Cut, plus bounded repair for a damaged managed caption package.
Workflow key Cut copies the selected keys and removes them in one undoable edit;
text fields
retain native Cut, and empty or stale lane selections do not change the document
or clipboard. Caption repair is offered only when the existing receipt and
remaining files map to the trusted bundled manifest for the selected/shared
components. Unknown files, links, malformed receipts, and source/ownership
mismatches remain blocked for manual attention. Cleanup may leave a partial
previous-copy archive if safe retirement cannot finish. No real user Library,
repair, or native interaction was exercised in this batch.

Final CPU validation passed 886 tests (0 failed, 19 ignored across 65 groups;
Studio 343 passed, 5 ignored). Apple M4 / Metal validation passed 164
correctness cases and 5,834 frames over 60.006464 seconds, with zero device
errors. Both reports match the 973-file inventory SHA-256
`ef3f19272086832964ea267a08b0f4ef3a90453e191b72f0e84ce5dfc4c83762`. This
source snapshot was not staged or launched; the staged caption-runtime app
described above is an earlier v1-manifest snapshot and does not include it.

Final source validation passed 879 Rust tests (0 failed, 19 ignored across 65
groups; Studio 343 passed, 5 ignored) with format, strict Clippy, release build,
and CPU render checks. The 973-file source inventory SHA-256, captured before
this documentation update, is
`be733bb93ffcdd47a0b09599b7a0b66305cf6a578d4786f096b60eead7fd0536`.
Apple M4 / Metal validation matched that inventory and passed 164 correctness
cases and 5,835 frames over 60.006 seconds, with zero device errors. This
source-only follow-up was not staged or launched; the caption-runtime bundle
recorded above is the older v1-manifest app, and its startup-only check does not
cover these changes.

Staging refreshed its marked default local-test bundle path. The prior default
bundle hash was not captured, so restoration is not claimed. The uniquely named
caption-runtime app above is the verified staged artifact; it received only
the limited startup check described above, not native feature acceptance.

The local bundle is ad-hoc signed, not a public distribution. The following
0.21.0 validation counts are historical evidence for the alpha source snapshot;
they are not verified against a downloadable GitHub release asset.

The 0.21.0 application build passed 161 Rust tests, formatting/lint checks, 163 real Metal correctness cases, benchmark/soak checks, and native codec/audio export and re-import checks. Native visual/gesture acceptance and Windows validation remain pending. Release attachments contain the build manifest and detailed evidence; these counts describe that release, not every later commit.

No open-source license has been selected for the project. Third-party license notices are included in the application bundle and described in the dependency inventory.

[Editable SRT captions](docs/CAPTIONS.md) — import, correct, style and publish timed text layers.

[Offline transcription and caption languages](docs/LANGUAGE-WORKFLOWS.md) · [Editable caption publication](docs/CAPTIONS.md)

[Caption workflow nodes and localized delivery example](docs/CAPTION-NODES.md)

## Workflow key range selection and typed path closure — 2026-10-06 source-only

Workflow effect lanes now support a clipped horizontal range drag within one
property: plain drag replaces the selection and Shift-drag unions it. Marker
drags remain separate; clipped out-of-range badges are not range-selectable.
Range selection does not change the document, preview, or undo history, and
Escape or context changes cancel it. The Pen Properties panel can open or close
an editable typed Trim Path. The action changes only its path-geometry closure
flag, forks shared path sources, preserves the style flag and other instances,
and refuses active or stale point-edit drafts. Legacy shapes and masks are not
changed by this control. As of this 890-test snapshot, mask-stack reordering
was still open; the later section below records the bounded implementation.
Persistent mask identity across duplication and undo remains unresolved.

The final CPU validation passed 890 tests (0 failed, 19 ignored across 65
groups; Studio 347 passed, 5 ignored). Apple M4 / Metal validation passed 164
correctness cases and 5,874 frames over 60.002936 seconds, with zero device
errors. Both reports match the 973-file source inventory SHA-256
`ca95f55992cb9b035e286ff29525d47318b46dc229d5a6a076a43fc26e1a4cbe`.
This source-only update was not staged or launched; the earlier 865-test staged
app does not include it. Native GUI and artist acceptance were not run.

## Workflow key duplication and mask-stack reorder — 2026-10-06 source-only

Cmd+D / Edit → Duplicate Keys copies selected keys in the focused Workflow
property to one Workflow frame after the last selected key. Exact relative
times, values, and tangents are preserved; the Copy/Paste clipboard remains
unchanged. The edit is atomic and undoable, and any occupied destination time
refuses the whole group. Native and raw keyboard routes consume stale Workflow
lane targets rather than falling through to layer duplication. Text editing
retains focus priority; Duplicate keeps its node/layer meaning when no key lane
is focused.

The 2D mask controls in Timeline and Properties can reorder the stack with ↑/↓.
A clean point target on the moved mask follows that one accepted permutation.
An unrecognized document revision invalidates the index-based target until the
user selects **Edit path** again. Masks have no stable IDs; moving identical
masks can remap the transient selection without creating a document/undo edit.
3D mask reorder is unavailable. Automated egui interaction and renderer tests
passed; native mouse/artist acceptance was not run.

Final CPU validation passed 898 tests (0 failed, 19 ignored across 65 groups;
Studio: 355 passed, 5 ignored), including format, strict Clippy, release build,
and CPU render checks. Apple M4 / Metal validation passed 164 correctness cases
and 5,861 frames over 60.002278 seconds with zero device errors. Both reports
match the 973-file source inventory SHA-256
`729085f529460a8c7c3514929b745c35d6858fa8c66c85b0df4cb31008f1ce93`. This
source snapshot was not staged or launched. The earlier 865-test staged app
does not contain these changes; Windows execution and native feature
acceptance remain unverified.

## Workflow selected-key value editing — 2026-10-06 source-only

The focused Workflow effect inspector can edit the value of one selected
numeric or RGB-channel key in place. This exact-key field is separate from the
ordinary sampled property controls, which continue to edit at the preview
frame. Enter, Tab, or valid same-owner blur commits a changed value as one
undoable edit; confirming an unchanged value leaves history unchanged. Escape,
stale revisions and invalid input do not write. A valid blur to blank space
commits the selected-key value while preserving empty lane focus.
The key keeps its exact rational time and neighboring key metadata; the
Workflow Book and rendered output are rebuilt from the accepted edit. The
current preview frame is retained, and an empty lane focus remains a consuming
Delete no-op. This is single-key value editing: cross-property selection,
multi-key value editing, marquee value editing, and the Workflow curve/tangent
editor remain unavailable. Event-driven egui tests passed; this source-only
snapshot has not received native GUI acceptance or been staged.

Final CPU validation passed 899 tests (0 failed, 19 ignored across 65 groups;
Studio 356 passed, 5 ignored), including format, strict Clippy, release build,
and CPU render checks. Apple M4 / Metal validation passed 164 correctness cases
and 5,929 frames over 60.002663458 seconds, with zero device errors. Both
reports match the 973-file source inventory SHA-256
`c9be189d3be330a086cd9c5ec9595d2616040bac64264aab67bbd5cf1a45ab6c`. One
earlier full run intermittently failed during plugin-worker process-group
cleanup; the final full run passed, but the cause is unconfirmed. A diagnostic
now retains the raw `killpg` errno; cleanup policy was not changed. No
current-source app was staged or launched.

## Workflow preview profile and current local test app — 2026-10-06

On an isolated copy of a 640×360 project, strict macOS worker execution
rendered sampled frames in a median 1,343.49 ms after the chunked response
reader and Wave/Hue worker optimizations, down from 2,018.58 ms before those
changes (33.4% faster). All seven sampled frame outputs were bit-identical in
f32 and RGBA8. This direct renderer benchmark does not measure Studio playback
cadence; the warm median remains about 1.34 s per frame. Full CPU validation
passed 904 tests (0 failed, 19 ignored across 65 groups). Apple M4 / Metal
validation passed 164 correctness cases and 5,761 soak frames in 60,006.947 ms
with zero device errors. Both reports match the 975-file source inventory
SHA-256 `3855d14630c65b9ceb45e1d6d32766e1f38e53848be12ca30a9f2f88e82b9153`,
captured before these documentation updates.

The version-unchanged local test app is staged at
`out/local-test/perf-optimized-2026-10-06/output/AetherFlow Studio Local Test.app`.
Its executable SHA-256 is
`6ccc4e348c014b1dd6c2bf91f494e9b0fcb552e7f162dcb82fd95f7f770313be`; strict
deep ad-hoc signature verification passed. It contains 25 effect packages,
verified Frame, Roto, and Camera helpers, and the offline caption install
payload. Wave/Hue scripts and manifests match source in both main app
resources and the strict sandbox helper. It was not launched because the
existing app session is open and startup synchronizes known packages into the
shared Effects directory. Save and close the current session before opening
this test app. See the performance profile for exact methodology and limits.
