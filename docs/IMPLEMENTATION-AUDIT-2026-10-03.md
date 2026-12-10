# Implementation audit — 2026-10-03

This audit compares the active local source tree with the documentation in this
repository. It does not treat the GitHub checkout, old release notes, a control
existing in the UI, or a historical test report as proof of the current local
implementation. The feature matrix below is the initial 2026-10-03 audit;
the dated follow-ups at the end supersede snapshot-specific statements in that
matrix where the source has since changed.

## Provenance and version boundary

- Local checkout: `/Users/danracusin/.codex/.chatgpt-projects/g-p-6a32ae88d5c88191a038b91a8fdb634e/afs-001-headless`.
- Branch/HEAD: `agent/core/afs-001-headless`, `bceb4381137b12866fb740a0cfb5c65d80a01975` (`docs: update local 1.02.33 implementation guide`). Its parent is GitHub `main` at `33bbd50b4d21cd4b51de7d2711314e762f0eeb83`.
- Remote verified on 2026-10-03: `origin` is `https://github.com/danrac/AetherFlow-Standalone.git`; `HEAD` and `refs/heads/main` both resolve to `33bbd50b4d21cd4b51de7d2711314e762f0eeb83`, dated 2026-09-11, “Establish AetherFlow standalone alpha 0.21.0 with project documentation.” Tag `v0.21.0` resolves to that commit. GitHub `gh release view` returned “release not found”; therefore no published GitHub Release or binary asset is verified. The remote documentation branch resolves to `bceb438`.
- `APP_VERSION` is `1.02.33`. `Cargo.toml` separately declares crate version `0.1.0`. Neither file was changed for this audit. GitHub `main` and tag are the 0.21.0 alpha source baseline; they are not evidence of a published binary release.
- The local tree contains extensive tracked modifications and untracked source, tests, examples, native helpers, and tools. These local files are the implementation evidence below; they are not in `bceb438` or GitHub main. The exact worktree was preserved.
- A side-by-side app and PKG exist under `out/local-test/` with version `1.02.33`, ad-hoc signature, and a manifest listing 25 effect packages. Its manifest says the frame sandbox helper was verified and Camera/Roto helpers were not included. The bundle was last staged on 2026-09-30; this audit did not rebuild, install, or launch it, so it is not evidence that the bundle contains every current dirty-source change.

## Feature/status matrix

“Implemented” means connected to the relevant application path for the stated
scope. “Partial” means a usable subset exists. Testing describes only the
evidence named here. Unless explicitly identified as a published feature, the
newer implementations below exist only in the dirty local checkout.

### Project, timeline, Node Editor, and viewer

| Feature | Status and local implementation evidence | Prior documentation claim → corrected claim | Limits and validation evidence |
| --- | --- | --- | --- |
| Project model, persistence, edits | **Implemented** for the versioned native document, stable IDs, validation, atomic session edits, undo/redo, and save/reopen. `src/document.rs`, `src/session.rs`, `src/storage.rs`, `src/editor.rs`. | `CONTRACT.md` contains many historical “local 0.xx” milestones; do not read them as a single shipped version. Current behavior is the local schema in this checkout. | `tests/native_projects.rs`, `tests/history.rs`, and all-target tests on 2026-10-03. Media are referenced/collected by separate workflows; a project file is not by itself a media archive. |
| Composition Node Editor graph topology | **Partial, usable**: composition graphs are persisted DAGs with validated connections, branching/reuse, cycle rejection, memoized image evaluation, Viewer output, Timeline Stack, and stable layer-addressed contribution inputs. `src/node_graph.rs`, `src/render.rs`, `src/bin/studio_support/composition_nodes.rs`. | `ARCHITECTURE.md` incorrectly calls the Node Editor only a view of a serial effect list; the old limitations also describe only a 32-node flattened graph. Correct: there are live graph execution paths, but not a universal typed graph engine. | Image graph transport remains RGBA/image-oriented; specialized layer contribution sockets are not general image/audio/geometry/control ports. Capability restrictions exclude some source kinds/features. `tests/node_graph.rs` checks output pixels, branch reuse, cycles, timeline stack, undo and persistence; headless UI tests run in Studio all-target tests. Native visual acceptance not run. |
| Workflow graphs, Composition Input, Pre-comp, Sequencer | **Implemented for supported node kinds**: `src/workflows.rs` builds supported workflow outputs as project compositions; Pre-comp creates/reuses a real composition; Sequencer accepts Composition Input sources, lays their full durations in order, and applies per-slot frame offsets. | `NATIVE-PROJECTS-WORKFLOWS.md` describes only image overlays and detached render snapshots. Correct: newer workflow-to-timeline bridges make selected supported outputs into canonical timeline layers; do not imply every node graph is live-linked. | Sequencer accepts composition sources only. Workflow graph materialization and live bridge are distinct from arbitrary node graph evaluation. `tests/workflows.rs` (12 tests) covers sequencer duration/order/offsets, pre-comp and round trips; `tests/workflow_timeline.rs` (13 tests) covers connected socket creation/disconnection/reorder, live upstream refresh and undo. |
| Node-to-timeline live bridge and layer rows | **Partial, usable**: source IDs, connected row selection/order, inspector edits, disconnect and refresh are implemented for supported bridge operations in `src/workflows.rs`, `src/node_graph.rs`, and Studio UI. | `NODE-EDITOR-OVERHAUL.md` distinguishes legacy object inputs, contribution sockets and canonical order correctly, but understates the separate workflow bridge. Correct claim: only bridged supported workflow operations synchronize; this is not blanket bidirectional synchronization for every graph node/property. | Unsupported source edits reject atomically; legacy overlays are not silently migrated. `tests/workflow_timeline.rs` includes `semantic_upstream_edit_refreshes_live_output_and_undo_restores_workflow_and_output`, disconnect, reorder, save/reopen and rejection cases. No live artist interaction was performed today. |
| Node library clipboard/inspector/viewer UX | **Partially implemented and regression-tested** in `src/bin/studio_support/node_editor.rs`, `composition_nodes.rs`, `workspace.rs`, and viewer controls. | Historical UI notes describe particular snapshots; do not present their controls as a guarantee for the currently staged app. | Egui interaction tests are not physical mouse/trackpad or visual acceptance. This task did not launch the current checkout. |
| Viewer presentation and playback | **Partial**: smart Composition viewer, node output display, checkerboard/bounds controls and cached playback code exist in `src/bin/studio_support/preview.rs`, `node_canvas.rs`, `transport.rs`, `src/render.rs`. | Older preview docs describe discrete historical panel arrangements. Current design is one shared Composition viewer route; do not claim real-time cadence across arbitrary comps. | Cache hits and scheduler code do not establish display cadence or memory behavior. Live cadence/performance test not run 2026-10-03. |

### 3D, animation, paths, and effects

| Feature | Status and local implementation evidence | Prior documentation claim → corrected claim | Limits and validation evidence |
| --- | --- | --- | --- |
| Render cameras | **Implemented, bounded**: camera layers, camera animation and a feature-gated maximum of 32 cameras per composition; first visible/time-active camera selection remains the render rule. `src/document.rs`, `src/evaluate.rs`, `src/editor_camera.rs`. | `ARCHITECTURE.md` says one camera per composition. Correct that statement: the older legacy contract remains single-camera unless `multiple-cameras.v1` is declared. | Editor Perspective is a separate preview camera; pilot/navigation is not equivalent to render-camera authoring. `tests/editor_camera.rs` checks bounds and camera operations; `tests/camera_planes.rs` checks animated camera projection. |
| 3D parenting/hierarchy | **Missing as general 3D parenting**. `src/parenting.rs` implements validated 2D affine layer parenting. `src/scene3d.rs` consumes that 2D world transform but does not provide parented XYZ scene transforms. | Older “general 3D hierarchy incomplete” claim remains correct; avoid implying 2D parenting supplies 3D parent/child transforms. | `tests/parenting.rs` tests the 2D contract. No general 3D parent hierarchy test or artist workflow exists. |
| Effect parameter animation | **Partial**: serialized effect tracks are sampled by `effects::animated` and accepted only for bounded known numeric parameters. `src/document.rs`, `src/effects.rs`. | Old notes variously claim static effect controls or animation generally. Correct: runtime/document sampling exists for supported parameters, but the standard effect inspector has no general keyframe-authoring controls/path. | Particle v2 explicitly rejects animated emission timing and supports only listed birth/render-time tracks. `tests/luma.rs` covers persistence/undo for a constructed track; all-target tests cover effect behavior. No comprehensive UI authoring path verified. |
| Effect package runtime and Plugin Manager | **Partial/developer preview**: manifest catalog, host adapters, external frame workers, user package discovery, manager controls and next-launch enable state exist. `src/plugin_api.rs`, `src/bin/studio_support/workspace.rs`, `src/bin/studio_support/alpha.rs`, `tests/bundled_effect_package_upgrade.rs`. | `ARCHITECTURE.md` is stale when it says third-party packages are not loaded by Studio and there is no timeout/cancellation. Correct: package execution is connected for supported frame-worker protocols; package trust/compatibility and sandbox boundaries remain. | A manifest/package is not an unrestricted native plugin ABI. The currently staged bundle lists 25 packages. Today’s all-target run includes upgrade rehearsal, but install/uninstall/restart UX was not manually tested. |
| OS sandboxing | **Partial, macOS-only**: strict mode enrolls known frame workers and has separate Camera/Roto broker/helper code. `native/sandbox/`, `native/camera/`, `native/roto/`, `src/camera_broker.rs`, `src/roto_broker.rs`, `build.rs`. | The broad claim “no OS sandbox” is outdated for enrolled helpers; saying plugins are universally sandboxed would also be false. | Arbitrary third-party executables/native plugins are not enrolled; development legacy mode is not confined; Windows/Linux confinement is not established. Existing sandbox harness evidence is dated and does not prove the 1.02.33 outer app contains all helpers; its manifest explicitly omits Camera and Roto helpers. Current `python3 tools/validate.py` passed macOS FD-canary and broker tests but did not run full signed helper acceptance. |
| Particles | **Implemented subset, not a full Particular-equivalent system**: seeded point/field/image/curve emission, sprite images/precomps, appearance variation, over-life curves, deterministic evaluation and project-associated motion bake code. `src/particle_core.rs`, `particle_emitter.rs`, `particle_curve.rs`, `particle_bake.rs`, `storage.rs`, `effects.rs`. | `PARTICLE-SYSTEM-DESIGN.md` contains historical design stages and correctly lists some still-open controls, but should not describe all particle functions as merely a design. Correct: usable renderer/effect path exists, while desired advanced controls are not all implemented. | Limits include bounded particle/state/asset work; particle bake is for supported layer effect data, not arbitrary graph nodes; v2 disallows animated emission timing and some animated controls. Current all-target tests include appearance, bake and project I/O; `tests/test_particle_worker_appearance.py` passed. No GPU or live playback/performance acceptance today. |
| Curves/color, Turbulence, Voronoi, other effects | **Implemented subsets** through effect catalog, bundled worker/host adapters, Properties and renderer; color curves and parameter controls are more than the old static five-point description. `src/effects.rs`, `src/plugin_api.rs`, `src/bin/studio_support/workspace.rs`, `examples/plugins/`. | Historical limitations incorrectly say editable RGB curves are pending. Correct: editable master/RGB/alpha curves exist for the implemented effect, plus newer distortion/noise parameters. | Each effect’s actual parameter schema, worker parity and unsupported GPU fallbacks bound the claim. `tests/curves_editable.rs`, gradient/turbulence/Voronoi tests, and `tests/image_effects.rs` passed in this run; no native visual review today. |
| Paths, Trim Paths and taper | **Implemented subset**: open path source, animated trim start/end/offset, stroke width and start/end taper are validated, evaluated and rendered. `src/path_geometry.rs`, `src/document.rs`, `src/evaluate.rs`, `src/render.rs`. | Old limitations say all paths are closed/static and that open strokes/animated path geometry are future work. Correct: open-path stroke/trim/taper now work; arbitrary animated control-point geometry and broader shape-layer modifiers remain separate. | `tests/path_strokes.rs` checks persistence, trim geometry, key/undo and taper. This does not establish full vector-editor/path-Boolean parity. |

### Tracking, roto, captions, rendering, and operations

| Feature | Status and local implementation evidence | Prior documentation claim → corrected claim | Limits and validation evidence |
| --- | --- | --- | --- |
| Point tracking and Chroma/Luma Key | **Implemented bounded workflows**: tracking state/commands, correction bindings and keyers are in `src/tracking.rs`, `tracking_match.rs`, `src/chroma.rs`, `src/luma.rs`, with Studio UI. | Feature docs contain measured earlier footage results; these are not current-run acceptance and must retain sample/range qualifications. | Current tests cover synthetic motion, persistence and keying; `tests/tracking_native.rs` is ignored without its generated media/helper. No current real-footage/UI test today. |
| 3D Camera Tracker / solver | **Partial**: layer-effect entry, analysis UI, OpenMVG CPU solve/apply, bounded broker code, saved solve review and camera creation exist. `src/camera_solve.rs`, `src/camera_solve/openmvg.rs`, `src/camera_broker.rs`, `src/bin/studio_support/tracking_ui.rs`. | Camera status describes useful earlier full-clip solve evidence but also a failed strict candidate-track coverage gate and unverified live UI; keep both. | `tests/camera_solve.rs`: 12 passed, 2 ignored in this run; OpenMVG runtime end-to-end is ignored without a local runtime. Prior offline solve/reprojection numbers are dated evidence, not artist acceptance. Current local app bundle omits Camera sandbox helper; no full clip rerun/live UI this task. |
| Roto Brush | **Partial**: paint/segmentation, effect, cache/freeze, matte export, strict broker/runtime and bounded worker protocol exist. `src/roto.rs`, `roto_runtime.rs`, `roto_broker.rs`, `src/bin/studio_support/roto_ui.rs`. | Old roadmap reports and sandbox probes are historical; do not present a small helper probe as shipping full-footage support. | Current all-target run covers host/UI and protocol tests; `python3 tools/validate.py` passed Roto worker/broker lifecycle tests. Current bundle omits Roto sandbox helper; full-size/temporal real-footage acceptance and packaging are not established. |
| Captions and language workflows | **Partial/feature present**: caption data/layout, editable text, workflow nodes, language task runtime and Runtime Manager code exist. `src/captions.rs`, `caption_graph.rs`, `language.rs`, `generation.rs`, `src/bin/studio_support/captions_ui.rs`, `language_ui.rs`. | README previously broadly advertised these as included without the readiness boundary. Correct: authoring/workflow paths exist; model/runtime install, offline package readiness, and end-to-end user acceptance are separate. | Unit coverage includes caption serialization/layout and worker protocols. Current run did not install models or run transcription/translation against user media; an ignored language test requires the explicitly built offline package. |
| CPU/GPU rendering and 3D materials | **Implemented bounded paths with fallback** in `src/render.rs`, `src/gpu.rs`, `src/gpu_scene.rs`, `shaders/scene.wgsl`, `src/scene3d.rs`. | Historical GPU reports are tied to their dated source snapshots. Correct: no current-branch Metal equivalence/performance claim from this audit. | `tests/correctness.rs` contains an ignored real GPU case requiring Metal/D3D12. `python3 tools/validate_gpu.py` was not run; GPU hardware was not probed in this validation. Windows/DX12 untested. |
| Image/video/media/export | **Implemented macOS paths with bounded formats** in `src/media.rs`, `src/movie.rs`, `native/Movie.swift`, `src/export.rs`, `src/precision.rs`. | Older 8-bit-only blanket statement is stale for still-image precision; it remains relevant to the video pipeline described in `IMAGE-FORMATS-AND-PRECISION.md`. Correct: still-image 16-bit/EXR paths exist; do not infer HDR video output from ProRes support. | Current `tests/image_formats.rs` passed PNG precision and EXR cases; Quartz/Illustrator/Photoshop helper cases were ignored. Native codec export suite and format round-trip not run today. Even-dimension and video precision constraints remain per-format. |
| Recovery and crash diagnostics | **Partial, local-only**: checkpoint/recovery plus Rust panic report and unclean-exit notice. `src/recovery.rs`, `src/crash_report.rs`, `src/bin/studio_support/crash_report_ui.rs`. | `CRASH-REPORTS.md` correctly separates in-app reports from macOS `.ips` files; README’s shorthand should not imply native crash collection/upload. | Current standard validation passed bounded crash-report unit tests; no forced crash/UI path or OS crash capture exercised today. Reports are not automatically uploaded and cannot diagnose a native crash they did not capture. |
| Updates, packaging, distribution | **Partial/development only**: update metadata notice and local app/PKG staging code exist. `src/bin/studio_support/release_updates.rs`, `tools/build_local_test.py`, `tools/package_alpha.py`. | Docs distinguish local `APP_VERSION 1.02.33` from GitHub `main` and tag `v0.21.0`. The Releases API returned no release object on 2026-10-03, so no downloadable published binary is verified. Local package presence is not proof of current installation success or public readiness. | Staged 1.02.33 app/PKG are ad-hoc signed; no current rebuild/install/launch, DMG, Developer ID signing, notarization, Windows package or release was performed. Update notice tests do not prove a current signed release feed. |

## Validation performed for this audit

Environment: macOS 26.5.2, arm64; Python 3.14.6; local checkout above. Date:
2026-10-03.

- `git fetch origin --prune` and `git ls-remote origin HEAD refs/heads/main refs/heads/agent/core/afs-001-headless`: passed; verified remote baseline and docs branch SHAs recorded above. No pull, reset or branch switch was performed.
- `python3 tools/validate.py`: **failed overall at strict Clippy** (`-D warnings`), with `clippy::nonminimal_bool` in `src/workflows.rs:1907`. Before that stop, source-inventory, payload-upgrade rehearsal, macOS FD canary, camera worker, Roto worker, Roto broker stdio lifecycle, particle worker appearance, and formatting checks passed. GPU, Windows, release, and artist-acceptance gates were reported not run.
- `sh tools/cargo.sh test --offline --locked --all-targets`: run separately because the validator exits at Clippy. **Studio 290 passed, 0 failed, 5 ignored**; library tests **165 passed, 0 failed, 3 ignored**; `tests/workflows.rs` 12 passed; `tests/workflow_timeline.rs` 13 passed. Other integration targets completed without reported failures. Ignored tests require optional native runtimes, generated media, Quartz helpers, codecs, or real GPU access.
- `sh tools/cargo.sh fmt --check`: passed within `tools/validate.py`.
- No app rebuild, package install, launch, manual UI acceptance, real GPU check, full-footage analysis, Windows test, notarization, or release procedure was performed for this documentation task.

## Interpretation

This matrix describes the dirty local implementation, not what users receive
from GitHub or the tagged 0.21.0 alpha source. The app bundle last staged on
2026-09-30 is also not assumed to match every current source change. Re-run
validation against the exact source and artifact before claiming acceptance or
distribution readiness. Historical release notes remain historical.

## Local source update — 2026-10-04

This addendum records code added after the 2026-10-03 audit; the dated matrix
and validation above remain the Oct 3 snapshot and are not retroactively revised.
The current local source now fingerprints referenced compositions during bounded
workflow timeline refresh (external asset contents are not included), and
supports current-time key authoring for bounded numeric amount/parameter controls
in the standard effect inspector. Chroma/Luma specialized numeric controls have
their own key controls, and Roto Brush `amount` is keyable; Roto brush/analysis,
and Camera controls remain outside these authoring paths. Particle-system v2
adds current-time keys for `emitter_x`, `emitter_y`, `emitter_width`,
`emitter_height`, `velocity_x`, `velocity_y`, `lifetime`, `seed`, and
`sprite_size`; emission scheduling, enum controls, and legacy v1 particle
controls remain static. Current 3D parent assignment writes
`scene-3d-affine-parenting.v1` links: eligible child
layers inherit parent translation, rotation, and scale through a bind offset.
Camera and light layers are excluded. Legacy documents declaring only
`scene-3d-translation-parenting.v1` retain translation-only behavior. Focused
tests cover assignment and effect-key behavior; this audit does not establish
manual UI or runtime acceptance.

`python3 tools/validate.py` passed on 2026-10-04; the final source result reports
776 passed, 0 failed, and 19 ignored across 65 result groups. Formatting, source
inventory, strict all-target Clippy, release build, and CPU render
deterministic/refusal checks also passed. The final AFS-002 GPU report passed
through the approved test-only run on Apple M4 / Metal, macOS
26.5.2 (`out/gpu/validation-report.json`). Live and beveled text/3D comparisons
had zero coverage disagreement, maximum channel errors of
`3.5762786865234375e-7` and `1.0728836059570312e-6`, and exact pixels after
reopen/cache purge. The 60-second soak completed 5,841 frames with no device
errors. An earlier restricted run returned `not_run` because no Metal adapter
was exposed; the approved test-only run on actual hardware superseded it.
Windows, optional FP16, release, and full artist acceptance remain unrun. The
GPU harness does not establish broader interactive performance. The refreshed
local test app manifest identifies version 1.02.33, 25 plugins, and 3 verified
helpers; strict deep ad-hoc signing passed. Its main executable SHA-256 is
`899d91f753527850f4e5147cd844953408be8b454ef816cd3e403915d5926dd4`. This exact
staged executable was live-tested on 2026-10-04 (PID 17055 during the run). A
bounded keep-awake request was later observed (PID 17176, approximately through
22:32 PDT); it is not a guarantee of unlock or prevention of every form of
locking. The local PKG may predate this app.

The scoped live smoke test covered the following path, not general artist
acceptance. Clicking an authored or bridge composition-node row without first
selecting its owner header selected the owner, showed its outline and teal row
highlight, and exposed Start frame and transform controls in the Selected
composition layer inspector. Position X changed 60 to 80 with Cmd+A/type and
Tab; Y changed 110 to 130 and committed with Enter; Start frame changed 0 to 5
with Enter. The saved project `out/ui-smoke/live-smoke-2026-10-04.afp` was
inspected by the stage agent: authored Moving violet (`solid-red`) retained
position 80/130, start frame 5 (5/24 s), and original animation keys; Main
Properties showed 60/110 at frame 0 as expected from those keys. Two live
connections (Midnight background (`solid-blue`) and Moving violet (`solid-red`))
produced two authored/two bridge rows and distinct wrapper compositions with
stable IDs. Moving's connected node instance offset
edited to 20/30 and persisted; its generated wrapper child solid remained at
250/140, the evaluated position after applying the offset. Disconnect removed
the second connection, socket, bridge row, and wrapper item (5 to 4 project
items); Undo restored them (back to 5) and retained the authored row. Timeline
Cmd+Option+Down reordered Moving, with immediate Node Editor row/socket-index
updates. Two Node Editor canvas drag attempts left ordering unchanged. A separate
framed interaction regression passes, but manual row-drag behavior remains
unverified; no product defect is inferred from those attempts.

Native save/reopen passed for this sample. Cmd+S cleared the dirty marker and
Cmd+O reopened `out/ui-smoke/live-smoke-2026-10-04.afp` (7 KB, modified
2026-10-04 20:50:39 PDT; SHA-256
`3f991285e51fba69e0781e2b08014eb0ea36f79b07a1252cafc9a5b580ac8ed4`). The
reopened project had five items and four target rows. Re-selecting the
`UISmoke` latest-phase tab restored the two green connections and saved slot
order (Moving violet then Midnight background); authored rows remained and
timeline order matched. Stage verification found Moving violet (`solid-red`)
at 80/130, start frame 5 (5/24 s), out point 4 s, with animation tracks intact.
The saved main composition order was Midnight background (`solid-blue`), Moving
violet (`solid-red`), solid 8, solid 5; the two bridge slots targeted solid 8
and solid 5 through distinct generated compositions. The connected node instance
offset remained 20/30. No independent
CLI validation of the reopened project was performed. At final check PID 17055
remained alive, with no new panic/native crash in the preceding 15 minutes. No
macOS security settings were changed for the run.

The earlier pre-fix app attempt at 2026-10-04 11:58:18 PDT (click, Select All,
type `80`, Tab on Position X) triggered a Rust panic in AccessKit consumer 0.38
(`tree.rs:75`, focused ID absent from the node list). Report
`crash-1791140298961-4861.txt` identifies app 1.02.33, PID 4861. This confirms
panic capture, not a layer-transform math defect. Since then, the source fix
requests `icons::Number` focus in the same render pass that emits the editor,
and commits inline expressions on Enter. All 12 focused shared-number tests
pass, covering Tab/Shift-Tab, immediate typing, disappearing fields, and no
event replay. The workflow UI direct authored/bridge row selection and
selected-highlight fixes pass their focused tests and the scoped live sequence
above, including native save/reopen for this sample.
No release or GitHub publication is implied.

## Local source update — 2026-10-05

This separate addendum records two source changes after the Oct 4 live smoke
test. Their focused regressions pass; they are not presented as having been
included in the Oct 4 bundle or live-tested in the app.

### Grouped RGB effect keying

The effect inspector adds grouped key controls for Tint black/white colors,
Gradient start/end colors, and Chroma Screen RGB. One group diamond keys the
group at the playhead, and previous/next-group-key navigation is available.
Groups can represent mixed, fully keyed, static, and keyed state. The group
diamond creates tracks from sampled colors at the playhead. Color-picker edits
update animated channels at the playhead and unanimated channels in the base
value. The group diamond removes current keys; removing the final key persists
the sampled color as the base. Two focused tests cover button events, helper
undo, and JSON persistence; a separate actual JSON reopen and rendered
gradient-pixel regression passed (1/1). These are test-level results, not native
save-dialog or UI acceptance.

### Canceled node-row drag cleanup

A Composition regression reproduced an unintended reorder after releasing a
drag off-canvas and then performing an ordinary row click. Composition, Pre-comp,
and Sequencer drag state now clears on release, Escape, and focus loss; composition
drops resolve their source layer by stable layer ID. Focused results: drag tests
4/4, `precomp_layer_modules_drag_reorders_inputs_on_the_node` 1/1, and
`composition_row_drag_resolves_source_by_layer_identity` 1/1. Successful
Composition and Pre-comp reorder tests also confirm Undo restores the prior
document. The Oct 4 CUA row-drag attempts remain inconclusive and unchanged; this
regression fix does not establish broad live row-drag acceptance.

### Oct 5 validation and staging (before the Layer.effects Timeline follow-up)

`python3 tools/validate.py` passed: 780 passed, 0 failed, 19 ignored across 65
groups; source inventory, formatting, strict Clippy, release build, and CPU
reference-render/refusal/repeatability checks passed. GPU validation passed on
Apple M4 / Metal, macOS 26.5.2, with 164 correctness cases. Its 60-second soak
completed 5,991 frames with no device errors (`out/gpu/validation-report.json`).
The Oct 5 staged app is version 1.02.33 with 25 packages and 3 verified helpers;
strict deep ad-hoc signing passed. Main executable SHA-256:
`9e4bb4336b5685e03f08eadebdd8bb602549283666e352e99d3a631dadc0f55a`. Windows,
optional FP16, release signing, notarization, and public packaging remain
unverified.

### Oct 5 live-test boundary

PID 17055 was still running the earlier Oct 4 hash (`899d91f...`). It saved
`out/ui-smoke/live-smoke-2026-10-05.afp` (SHA-256
`0c7f4b5c42e51d654bf3db20963cfa3f3971b5406271a96ad6d9af35fa322c2a`) after a
connected-row edit 20/30→25/35, Start frame 0→10, and source-node check at
25/35. These observations apply only to that old binary; no new reorder is
claimed.

Launch Services failed on the original Oct 5 path (`NSCocoaErrorDomain` 256 /
`-600`; logs showed a route to the old process's dead Mach port). A hash-matched
copy launched as PID 32112 and opened
`out/ui-smoke/rgb-effect-keyframes-smoke.afp` (`RGBKeyframesSmoke`, 9 items,
one Chroma effect; SHA-256
`246a6b0c5fde867640686185695b8a1ac153f9c10ebe2b3e7116a3c92dd5ccf6`). The
session locked before controls were exercised, so the new RGB controls, row
drag, and UI save/Undo remain unverified. PID 32112 remained alive; a scoped
crash-report lookup found no matching report in the preceding 20 minutes. No install or
security/source changes were made; the bounded keep-awake request did not
guarantee unlock.

### Layer Effects Timeline follow-up — 2026-10-05

Expand a layer's **Effects** disclosure in the Timeline, then expand an effect
to see its supported scalar parameter rows. Each row places the value control
and key toggle beside that property's lane, which is available before the
first key is authored. Chroma screen color has ordered R/G/B child rows with
individual matching lanes. Keys can be selected, moved, deleted, or opened in
the key editor by double-clicking. The Graph Editor supports effect-track
interpolation and weighted tangents; J/K navigation includes effect keys.
Deleting a final key preserves the sampled value as the static effect base;
mixed layer/effect deletion is one undoable edit. Effect-keyframe copy and
paste are explicitly refused. This UI path covers ordinary layer Effects and
supported scalar/RGB controls.

Six focused event-driven regressions pass for aligned Amount lane
dragging/undo, creating an initially unkeyed Amount key at the captured
playhead while preserving `Layer.tracks`, aligned Chroma RGB child rows,
compact control hit geometry, key alignment to the shared ruler at frames
0/12/48, and Particle System v2 emitter-key native save/reopen and undo/redo.
Recovery regressions also pass 8/8. At that earlier source snapshot,
`python3 tools/validate.py` passed
797 Rust tests, 0 failures and 19 ignored across 65 groups, including 319
studio-bin tests passed and 5 ignored; formatting, strict Clippy, release build,
CPU reference render, invalid-frame refusal, and repeat-byte checks passed. The
972-entry source inventory SHA-256 is
`515ccaa4f1f30b0bc3ea8a77b7a612b8c206bcd1cbf59ada8fe140c3a5dbbdd5`. GPU
validation passed on Apple M4 / Metal against this same source inventory:
164 correctness cases and a 60.01-second soak (5,163 frames, zero device
errors).

An earlier staged recovery app is
`out/local-test/recovery-archive-2026-10-05/AetherFlow Studio Local Test.app`;
it passed strict deep ad-hoc signature verification with 25 plugins and
verified frame/Roto/Camera helpers. Its executable SHA-256 is
`055771341efeb065d8f386a66a71ab7039600199bb8851f97df11df401d3c5e1`. It was not
launched. A scoped live check on the earlier aligned app (executable SHA-256
`54e26de003403d5726314baedc5917874ad8b6a7abda1d75b819f3a30369bc0e`) verified
the effect header and compact Amount
row; Chroma R/G/B controls and key diamonds shared their child-row y positions
and ruler x positions at frames 0 and 48. With the CTI at frame 24, the preview
showed R=0, G=0.6, B=0.5. Typing G=0.4 authored a G key at frame 24 while B
remained 0.5; Cmd+Z removed the new key and restored G=0.6/B=0.5 with the title
clean. The fixture `out/ui-smoke/rgb-effect-keyframes-smoke.afp` was not saved
or overwritten, and the app remained open at frame 24. A separate scoped Graph
Editor pass on this same build showed Screen Green Linear keys at frames 0 and
48 (1.0→0.2); setting the first key to Smooth showed the eased curve and
“Edit applied.” Cmd+Z restored Linear and the straight curve; selecting Green
at frame 48 again restored the expected graph. The pre-existing dirty project
was preserved without saving; only the Smooth edit was undone. Manual key
dragging, weighted tangent-handle editing, and every supported effect are not
covered by this check. Windows, optional FP16, public release acceptance, and
full artist acceptance remain unrun. No live acceptance is inferred from
automated checks.

During this live edit, the app displayed `RECOVERY_FULL`: the recovery folder
was full and automatic checkpoint creation failed. This is a separate existing
recovery-storage issue; this task made no source fix and performed no cleanup.

### Effect clipboard and particle-rate follow-up — 2026-10-05

The earlier Timeline addendum's statement that effect-keyframe copy and paste
are explicitly refused describes the earlier source snapshot. The later
focused implementation supports Copy/Cut from one effect instance and Paste to
an explicitly selected compatible effect parameter on the selected layer;
single-property data requires the same property, while multi-property data
maps by name. Paste can create an unkeyed supported track. Mixed layer/effect
and multi-effect selections are refused, and Cut is one undoable edit when the
Timeline has non-text focus. Particle System v2 Continuous mode now exposes a
positive 0.001–1000 particles-per-second Rate track with Hold/Linear
interpolation; start/end and burst timing remain static.

The focused follow-up passed 325 Studio-bin tests (0 failed, 5 ignored) and 19
`node_graph` tests. The CPU/GPU counts and source inventory above describe the
earlier snapshot; full validation has not run on this follow-up snapshot.

### Workflow effect keying and combined validation — 2026-10-05

In the source snapshot validated in this earlier entry, the selected Workflow effect-node inspector authored supported numeric
properties and grouped color channels at the Workflow Preview Frame. Values
are sampled on the Workflow frame clock, stored in the Workflow effect's
animation tracks, and used by that Workflow's output. At that snapshot,
generated timeline/graph mirror edits did not yet synchronize back into the
Workflow Book; the current bridge-owned write-through behavior is recorded
below.

The combined follow-up passed `python3 tools/validate.py`: 813 passed, 0 failed,
19 ignored across 65 Rust test groups; formatting, strict all-target Clippy,
release build, and CPU render/refusal/repeatability checks passed. The 972-entry
source inventory captured in the final validation run, before this documentation
update, SHA-256 is
`a6cde50f8e2faa49470036e66426464da652b6b7af83b656df40bd519ba5bd91`. The
focused Studio-bin suite passed 326 tests (5 ignored), and `tests/node_graph.rs`
passed 19. GPU validation passed on Apple M4 / Metal with 164 correctness cases
and a 60.008-second soak (5,396 frames, zero device errors).

The version-unchanged local test app at
`out/local-test/effect-animation-2026-10-05/AetherFlow Studio Local Test.app`
contains 25 packages and verified Frame/Roto/Camera helpers; strict deep ad-hoc
signature verification passed. Its executable SHA-256 is
`f0777393fbaba88c4767801b1895e5669260c54cbe250611392ff24efc1a7e99`. This
staged bundle was not launched, and the current open app/document were not
altered. No live acceptance is inferred from automated validation.

### Caption readiness and pen rendering follow-up — 2026-10-05

The current source snapshot adds operation-specific language runtime checks:
transcription requires its worker, speech components, and macOS `afs-movie`
helper; translation requires its worker and OPUS components. UI gating and
pre-launch validation use the same packaged root. Checks establish readable,
nonempty files and executable permissions where applicable, not model
integrity, loadability, or inference success. No user media was processed.

Workflow refresh preserves generated child-layer `Layer.effects` stacks only
when the exact previous graph/node-to-layer ownership witness and newly
compiled source identity match. Distinct bridge branches keep independent
stacks; unproven ownership refuses refresh atomically. This preserves
bridge-owned materialized layer state and is separate from canonical Book
write-through.

The effect inspector in a bridge-owned generated composition keys supported
numeric and grouped color properties at that composition's current frame.
Edits write through by stable node ID to the canonical Workflow Book effect,
then rebuild all bridged instances. Stale edits are rejected atomically and
node layout is preserved. Generated graph structure remains source-owned and
must be changed in the Workflow editor. Manual graphs, ordinary Layer.effects,
and nonbridged outputs are outside this write-through path. The Workflow curve
editor remains static. Pen Inspector controls include inherited/custom RGBA,
cap, join, and miter limit; numeric edits commit on Enter, Tab, or focus loss,
and drag edits group into one undo step. The stroke-only renderer correction
converts only straight cubics with a collapsed endpoint handle to an
exact-locus line for stroke joining; curved, backtracking, and noncollapsed
paths retain their existing cubic behavior.

Crash sessions now use unique private markers per process. Startup reports an
unexpected exit only when Unix PID liveness is proven Dead, then removes an
unchanged marker after its report is written. Live, unknown, malformed, and
symlinked markers remain untouched; the legacy singleton marker is migrated
only when valid and proven dead. PID reuse is conservatively treated as Alive,
and non-Unix liveness remains Unknown. Native macOS `.ips` files are not
correlated automatically.

That source snapshot passed `python3 tools/validate.py`: 834 passed, 0
failed, 19 ignored across 65 Rust test groups; formatting, strict Clippy,
release build, and CPU render/refusal/repeatability checks passed. The 972-entry
inventory SHA-256, captured before this docs/staging update, is
`c83e9b2fea4e00817051ca4f0635867d00df23cc4c797a40a0f462f4056c5c03`. GPU
validation passed on Apple M4 / Metal with 164 correctness cases and 5,829
frames over 60.003 seconds, with zero device errors. UI regression coverage
used synthetic egui input; this source snapshot received no native GUI test.
The staged version-unchanged local test app for that snapshot was
`out/local-test/workflow-diagnostics-2026-10-05/AetherFlow Studio Local Test.app`;
it includes 25 effect packages and verified Frame/Roto/Camera helpers, passed
strict deep ad-hoc signature verification, and has main executable SHA-256
`2e30a204ca3498a4da6639c220d8de6d5afe748b9939c7ae0fcd9a6975aa66f8`. It was
not launched; earlier staged apps and live observations apply only to their
named snapshots.

### Save As and point-editor follow-up — 2026-10-05

Particle Save As now returns verified sidecar/root relocation mappings only
after the atomic project write succeeds. Studio adopts them only for the exact
saved snapshot, updates matching bake references in the current document and
Undo/Redo history, advances the non-content revision when paths change, and
invalidates old-root render work. It does not rebase unrelated media or copy
distinct historical bakes absent from the saved document. Tests cover failed
save preservation, stale-snapshot rejection, same-root normalization, and
Undo/Redo/render after the source folder is removed.

Point Selection now inserts an anchor by Option-click while preserving the
curve and deletes selected anchors only when at least two remain. Failed anchor
edits preserve the document and local point draft; Timeline Delete retains its
existing layer/item behavior. Trim Path edits validate the final typed source.

The final source snapshot passed `python3 tools/validate.py`: 846 passed, 0
failed, and 19 ignored across 65 groups (Studio: 338 passed, 5 ignored;
`workflow_timeline`: 20/20). Format,
strict Clippy, release build, and CPU render/refusal/repeatability checks passed.
Metal validation passed 164 correctness cases and 5,838 frames over 60.006
seconds, with zero device errors. The 972-file inventory SHA-256 is
`2373b114bea4a4e07f79639461a8b18675bddc30173cf3049f0beb66ee89573d`. The latest
staged app listed above predates this source-only follow-up; no current-source
bundle or live GUI acceptance is claimed.

At the 846-test snapshot, open follow-ups included Workflow effect-key
Timeline lanes/navigation, grouped caption-runtime install/remove, and
ownership-safe cleanup of orphaned particle-bake files. Caption package
management and Workflow key lanes were implemented in later snapshots below.
Ownership-safe cleanup of orphaned particle-bake files remains open. The
current **Clear** action drops the project reference without deleting its
cache file.

### Grouped Caption Runtime Manager follow-up — 2026-10-05

Runtime Manager installs/removes one grouped offline package from the staged
Resources payload into a private managed support root. Install verifies a
bounded complete manifest and copied inventory; removal accepts only a
verified managed tree, and active jobs block swaps. Install/remove checks
inventory, modes, and SHA-256 relative to the staged manifest. Runtime
readiness remains filesystem-based and does not establish model provenance,
semantic validity, or quality. Independent component installs/downloads are
not implemented.

Final CPU validation passed 865 tests (0 failed, 19 ignored across 65 groups;
Studio: 340 passed, 5 ignored). GPU validation passed 164 correctness cases
and 5,861 frames over 60.009 seconds with zero errors. Source inventory count
973; SHA-256 `f3adabd34e5f999afaee96ddb60db62ec02d8b4c0b8759407673dfd7b651e6f0`.
A host-authorized temp-root install transcribed the existing synthetic AIFF
phrase, translated a known English cue with ID/timing preserved, and removed
the package. Native UI was not tested; MOV inference was not part of this
acceptance.

The latest version-unchanged staged app is
`out/local-test/caption-runtime-2026-10-05/AetherFlow Studio Local Test.app`.
It includes the caption payload, 25 effect packages, and verified Frame/Roto/
Camera helpers. Strict deep ad-hoc signature verification passed. Its main
executable SHA-256 is
`a1616c364f74487bac612344dd5a137c6e59a531d32b086ff96b0df5d0d02a69`. PID
87532 opened this exact executable for a startup-only check: Accessibility
showed “First motion study,” Window-menu controls were disabled, Escape did not
change the observed AX state, and screenshot capture was unavailable. No native
feature interaction acceptance is claimed.

The same 865-test snapshot adds per-supported-property Workflow effect key
lanes and previous/next navigation. A click selects the nearest exact key;
preview seeks to a rounded, range-clamped frame, and subsequent value/key edits
use that preview frame. Navigation alone adds no content undo entry. The
following 867-test source update adds key drag and exact selected-key deletion,
described below. The Workflow curve editor remains static. Recovery now
copies available particle bake bodies into a nested `Particle Cache` with
content deduplication, keeps references whose bodies are unavailable, and
accounts recursively for cache, pending, and archive files under a 3 GiB limit.
Admission reserves twice the serialized project plus new unique bake bytes;
traversal is bounded to 65,536 entries and 64 directory levels. **Clear**
still removes only the project reference; automatic orphan-file cleanup is not
implemented.

A host-authorized temporary-root acceptance installed the staged payload, ran
synthetic AIFF transcription and English-to-Spanish translation, then removed
the package. The staging tool also refreshed its marked default bundle path
without capturing its prior hash, so no restoration is claimed. The uniquely
named caption-runtime app above is the current staged bundle; it received only
the limited startup check recorded above, not native feature acceptance.

### Workflow key drag/delete and safe shortcut routing — 2026-10-05 local / 2026-10-06 UTC

Visible keys in supported numeric and R/G/B Workflow lanes drag to snapped,
clamped Workflow frames. Occupied-key collisions are refused, Escape cancels,
and Delete/Backspace removes the exact selected key. Accepted move/delete is
one undoable edit. Blank-lane, text-field, outside-lane focus, and pointer
interaction outside the lane clear the key target, preserving ordinary point
and node Delete behavior. Out-of-range keys are still selectable, navigable and
deletable through badges but are not draggable. Multi-key selection/clipboard,
curve-array animation, and the Workflow curve editor remain unavailable.

Final `python3 tools/validate.py` passed 867 tests, 0 failures, and 19 ignored
across 65 groups (Studio: 342 passed, 5 ignored). The 973-file inventory SHA-256
is `ec1db483045556f3246ebd431182167ecf2305502888d47dfbd711ede30e4217`.
Formatting, strict Clippy, release build, and CPU render checks passed. Metal
validation matched this source hash and passed 164 correctness cases plus
5,402 frames over 60.005 seconds (report duration 60.004653 seconds), with zero
device errors. This source-only follow-up was not staged; the staged
caption-runtime bundle and PID 87532 startup-only observation above describe
the earlier 865-test source and do not establish acceptance for this update.

## Workflow key clipboard and native report matching — 2026-10-06

The current source adds session-only single-key Copy/Paste for focused Workflow
effect lanes. Paste requires a compatible effect kind, plugin where applicable,
and property; it aligns the key to the current frame, preserves interpolation
and tangents, and refuses collisions atomically. Cut and multi-key clipboard
remain unsupported. Native crash import is limited to the startup notice for
an eligible unexpected-exit marker and a user-selected `.ips` file. It stores
a sanitized private companion summary; it does not scan for crash files,
upload, retain raw `.ips` data, identify the exact binary, or establish crash
cause. Companion reports share the report-count limit and are pruned
independently, so orphan summaries are possible.

Final validation of this source passed 874 tests, 0 failures, and 19 ignored
across 65 groups (Studio: 343 passed, 5 ignored). The 973-file source inventory
SHA-256 is `c3f371ee51b1f105eca903f91af543448dc0b345a9c1ccae4da8fdb2cf35cdf0`.
Metal validation matched this inventory and passed 164 correctness cases plus
5,934 frames in 60.010 seconds, with zero device errors. This source-only
update was not staged or launched; the earlier 865-test caption-runtime bundle
and its startup-only observation do not verify this source snapshot.


## Workflow multi-key clipboard and caption components — 2026-10-06 source-only

Workflow effect lanes support Shift-selection and session-only multi-key
Copy/Paste within one property. Paste aligns the earliest copied key to the
current preview frame, preserves exact relative times and key data, and rejects
time collisions atomically. Existing interpolation is retained; a newly
created property track inherits copied interpolation. Group operations use an
exact common time delta bounded by ±86,400 seconds. Cross-property selection,
marquee selection, value-batch editing, and Cut remained unsupported in that
879-test snapshot; the later section below adds focused single-property Cut and
Select All.

Runtime Manager has separate Transcribe and Translate Install/Remove controls
backed by manifest v2 component ownership. It reads complete v1 package roots
and migrates only when file ownership and shared hashes are compatible.
Unknown mappings fail closed; an empty managed receipt after final removal
prevents fallback reactivation. Hash checks validate files against the bundled
manifest, not model provenance or quality. Temp-root host jobs returned
validated nonempty results using explicit `Job::spawn` paths; production
`Job::start` root discovery and native manager interaction were not exercised.
No user Library was modified and no current-source app was staged or launched.

The full CPU gate passed 879 tests (0 failed, 19 ignored; Studio 343 passed, 5
ignored). Apple M4 / Metal passed 164 correctness cases and 5,835 frames over
60.005850583 seconds with zero device errors. Matching 973-file source inventory
SHA-256, captured before this documentation update:
`be733bb93ffcdd47a0b09599b7a0b66305cf6a578d4786f096b60eead7fd0536`. Earlier
874-test clipboard/crash-report evidence above describes a prior source state.

## Workflow key Cut/Select All and managed caption repair — 2026-10-06 source-only

The focused Workflow effect lane supports Select All for its single property.
Selection changes no document content, preview frame, or undo history. Cut
copies the exact selected keys into the session clipboard, then removes them in
one validated document edit; clipboard publication follows accepted commit
only. Empty/stale selections are no-ops. Native Edit-menu and keyboard routes
share focus checks, while text controls keep their normal Cut/Select All
behavior. Cross-property selection, marquee selection, and value-batch editing
remain unsupported.

Managed caption repair is limited to an existing root with a valid canonical
receipt that identifies all selected and shared files. Repair uses only the
matching trusted bundled payload subset, validates expected paths, file types,
modes, sizes, and hashes, and promotes a verified staged tree without
overwriting a concurrent destination. Descriptor-relative cleanup removes
receipt-listed entries only. Unknown entries, links, malformed/untrusted
receipts, incompatible component ownership/shared hashes, and missing or
changed source payloads remain blocked for manual attention. The bounded scan
limits are 512 entries, depth 64, and 350 MiB. Failed archive cleanup can leave
some previous-copy files after the repaired root is active; it does not promise
a complete rollback or intact full archive. Synthetic temporary-directory
tests passed; no real user Library repair or native Runtime Manager interaction
was exercised.

Final validation of this source passed 886 tests (0 failed, 19 ignored across
65 groups; Studio 343 passed, 5 ignored), strict Clippy, release build, and CPU
render/refusal/repeatability checks. Apple M4 / Metal validation passed 164
correctness cases and 5,834 frames over 60.006464 seconds, with zero device
errors. The matching 973-file source inventory SHA-256, captured before this
documentation update, is
`ef3f19272086832964ea267a08b0f4ef3a90453e191b72f0e84ce5dfc4c83762`. This
source-only snapshot was not staged or launched; older 879/874/865 test and
bundle records above remain historical. Windows/Linux runtime execution was
not tested.

## Workflow range selection and typed path closure — 2026-10-06 source-only

Workflow effect lanes support a clipped horizontal range drag scoped to the
active property. Plain drag replaces selection and Shift-drag unions it;
visible key markers are selected, while clipped out-of-range badges are not.
Marker dragging is separate. Escape, stale target/revision, text focus, and
modal context cancel the gesture without changing project content, preview
frame, or history.

The Trim Path Stroke inspector can toggle the `closed` flag on typed path
geometry. A shared source is forked before mutation, while authored anchors
and handles, layer style, transform, and timing remain intact. A clean active
point draft is refreshed with its selection; active gestures and stale drafts
refuse the action. An inactive cached target does not block the selected
Inspector row. Open geometry suppresses fill without clearing the stored style
flag; legacy shapes and Bézier masks are unchanged. This is a bounded topology
control, not general path topology or mask-stack editing.

Final CPU validation passed 890 tests (0 failed, 19 ignored across 65 groups;
Studio 347 passed, 5 ignored). Strict format/lint, release build, and CPU render
checks passed. Apple M4 / Metal passed 164 correctness cases and 5,874 frames in
60.002936 seconds, with zero device errors. The matching 973-file source
inventory SHA-256, captured before this documentation update, is
`ca95f55992cb9b035e286ff29525d47318b46dc229d5a6a076a43fc26e1a4cbe`. This
source-only snapshot was not staged or launched; native GUI and artist
acceptance were not run. As of this 890-test snapshot, mask-stack reordering
was deferred pending stable mask identity semantics. The later 898-test
source-only update adds bounded index-guarded 2D stack reordering; persistent
mask identity across duplicate and undo remains unavailable.

## Workflow selected-key value editing — 2026-10-06 source-only

The focused effect inspector now edits one selected numeric or RGB-channel
key's exact value. It does not reuse the ordinary sampled property controls:
those remain preview-frame edits, while this field targets the selected key's
exact rational time. Valid Enter, Tab, or same-owner blur commits a changed
value as one edit; confirming an unchanged value leaves history unchanged.
Escape, invalid input, and stale revision do not write. A valid blur to blank
lane space commits the selected value and retains empty lane focus. Accepted
changes rebuild and validate the canonical Workflow Book while
preserving preview position, neighboring keys, interpolation, and tangents.
The event regression covers typed and drag input, exact off-frame selection,
bounds, undo/redo, save/reopen, stale-draft cancellation, and the evaluated
render output. It is automated egui coverage, not native UI acceptance. Full
multi-key value editing and the Workflow curve/tangent editor remain gaps.

Final CPU validation passed 899 tests (0 failed, 19 ignored across 65 groups;
Studio 356 passed, 5 ignored), including strict Clippy, release build, and CPU
render checks. Apple M4 / Metal validation passed 164 correctness cases and
5,929 frames over 60.002663458 seconds with zero device errors. Both reports
match the 973-file source inventory SHA-256
`c9be189d3be330a086cd9c5ec9595d2616040bac64264aab67bbd5cf1a45ab6c`. An earlier
full run intermittently failed during plugin-worker process-group cleanup; the
final full run passed, but the cause is unconfirmed. A diagnostic now retains
the raw `killpg` errno; cleanup policy was not changed. This
source-only update was not staged or launched; native UI/artist acceptance and
Windows execution remain unverified.

## Workflow preview performance and fresh local test app — 2026-10-06

After the bounded worker-response reader and bit-preserving Wave/Hue worker
optimizations, a strict host run over a task-owned 640×360 project copy
measured a 1,343.49 ms warm median, compared with 2,018.58 ms before the
changes (33.4% faster). Seven sampled f32/RGBA8 frames matched exactly. This
direct renderer measurement excludes Studio playback, its queue and preview
cache; the warm frame time remains about 1.34 seconds. The actual enabled
external workers were persistent Wave and Hue. Turbulence noise used its native
fallback because its ID was not enabled in the captured preferences. Only the
Wave native-fallback comparison was output-equivalent; disabled-effect cases
are not treated as equivalent performance baselines. See
[`PREVIEW-PERFORMANCE-2026-10-06.md`](PREVIEW-PERFORMANCE-2026-10-06.md).

The complete CPU suite passed 904 tests, 0 failed, and 19 ignored across 65
groups. Independent worker oracles passed Wave 2/2 and Hue 4/4. Apple M4 / Metal
validation passed 164 correctness cases and 5,761 frames over 60.006947
seconds, with zero device errors. Both reports match the 975-file source
inventory SHA-256
`3855d14630c65b9ceb45e1d6d32766e1f38e53848be12ca30a9f2f88e82b9153`,
captured before the documentation edits.

A fresh version-unchanged local test app is staged at
`out/local-test/perf-optimized-2026-10-06/output/AetherFlow Studio Local Test.app`.
Its executable SHA-256 is
`6ccc4e348c014b1dd6c2bf91f494e9b0fcb552e7f162dcb82fd95f7f770313be`; it has
25 effect packages, verified Frame/Roto/Camera helpers, and the 441-entry
320,218,873-byte offline caption install payload. Current Wave/Hue scripts and
manifests match the main resources, strict helper resources, and source. The
bundle passed strict deep ad-hoc signature verification. It was not launched
while the current app remained open because app startup refreshes recognized
packages in the shared Effects directory. Save and close the current session
before opening the new test app; this bundle has no native UI acceptance yet.
