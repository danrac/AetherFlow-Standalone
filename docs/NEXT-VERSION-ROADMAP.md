## Current status: validated candidate and canonical work in progress

The latest fully validated source candidate is the immutable snapshot at
`out/prototype/validation-snapshot-20260927-path-fix/afs-001-headless`.
Its report (`out/validation-report.json` inside that snapshot) records 582
passed, 0 failed, and 18 ignored across 60 Rust test suites, with format,
strict Clippy, release build, deterministic reference renders, and source
inventory checks passing. The snapshot contains 920 files and inventory digest
`96b104fcf27c22cbeae2c11bf8985e7a76ebb622adac6bef88c6b6452cd800f2`.
A packaging candidate 1.02.26 was derived from that snapshot with scoped
packaging-only fixes; neither artifact is a published or notarized release.

The canonical checkout has moved on since the snapshot and must not inherit its
pass claim. It now contains incremental path-stroke/Trim Paths authoring and
rendering work, editable RGB/Alpha curves and effect controls, Turbulence and
Voronoi controls, particle-system work, shared effect-module collapse state,
and node-editor refinements. Focused tests exist for several of those slices,
but the canonical checkout has not yet passed a complete inventory-bound
validation/package cycle. The current `out/validation-report.json` records a
later run that stopped at `cargo fmt --check`; use the immutable snapshot report
for the 582-test candidate and rerun the full validator after concurrent work
is frozen before claiming a newer complete pass.

macOS strict plug-in execution is implemented for the fixed 23-entry frame
worker enrollment in [`PLUGIN-SANDBOX-ENFORCEMENT.md`](PLUGIN-SANDBOX-ENFORCEMENT.md).
Strict analysis jobs, arbitrary third-party worker execution, equivalent
Windows/Linux enforcement, installer upgrade preservation/security acceptance,
notarization, and broad native artist acceptance remain open. A temporary
signed Roto CPU proof exists, but it is not production broker integration or
strict analysis support. See [`PHASE-VALIDATION-2026-09-26.md`](PHASE-VALIDATION-2026-09-26.md)
for the frame-sandbox and native-acceptance evidence and limits.

For node editing, the live graph remains an image-processing view while
`Composition.layer_order` remains canonical timeline order. Nested Object Input
inspection edits its referenced composition's real layer list; adding a layer
to a composition with a custom graph leaves its new input unconnected and
preserves existing graph wiring. The canonical Timeline Stack source is now an
explicit opt-in graph node: it renders the current composition through the
normal renderer while bypassing only that composition's own graph, then exposes
the full RGBA result to downstream image effects. It does not store a second
layer order or expose per-layer processing sockets. The next graph architecture
step is a renderer override API keyed by stable layer IDs that preserves
canonical timing, matte/blend, and grouped 3D behavior. Existing custom graphs
remain unchanged. Current graph connections are image-only; no non-image
socket support is claimed.

The older 1.02.22 plug-in pilot note below is retained as a dated record, not a
current status summary. Its package count, installer behavior, and validation
count have been superseded by the snapshot and evidence above.

## Historical: 1.02.22 — plug-in API v1 pilot (superseded status)

## Historical: 1.02.14 — layer Effects in Properties

Selected timeline layers now expose a collapsible Effects section in Properties,
including footage, audio, and camera layers. It uses the same effect stack as
the timeline: enable/disable, collapse, edit, multi-select, and drag to reorder.
Each effect is rendered as a bordered module with a separate header bar; its
disclosure chevron points down when expanded and right when collapsed. The
3D Camera Tracker is already addable to selected footage through the Effects
menu; its layer module now exposes and saves minimum inliers per frame and
initial focal length, then passes those values into the solver controls when
opened. Details: [`EFFECTS-PROPERTIES-10214.md`](EFFECTS-PROPERTIES-10214.md).

Camera Tracker attachment and Properties-section UI regression tests pass;
effect setting schema bounds are tested. Full offline tests and strict Clippy
pass. Native app visual acceptance is pending. The 3D solve itself remains
analysis-only until explicitly run in Tracking and does not alter source pixels.
OpenMVG limitations remain: point correction/exclusion, lens-distortion
correction, zooming-lens support, and broader real-shot attachment evaluation.

## Historical 1.02.6 — camera-solve parallax, scale, and origin controls

OpenMVG camera solving now measures median per-landmark triangulation-ray
parallax and rejects results below 0.1°, rather than accepting every nonzero
camera baseline. A synthetic tiny-baseline regression is refused. The supplied
`IMG_7330.MOV` real-shot pipeline passes with 40/40 sampled views, 6,373
landmarks, 8.035° median parallax, 0.447 px median / 1.937 px p95 reprojection,
camera attachment, save/reopen, and five full-resolution CPU renders. The
Tracking panel shows reprojection and parallax diagnostics and explains the
pinhole/principal-point contract. Camera test app:
`out/prototype/AetherFlow Camera Tracking Test 1.02.6.app`.

`sh tools/cargo.sh test --offline --locked --test camera_solve` passes 8 tests
with one runtime test ignored by default; the bundled OpenMVG synthetic test
passes at 8/8 views. Known camera-travel scaling is now available between two
solved frames and persists in the applied solve. `python3 tools/validate.py`
passes (406 passed, 18 ignored) with the origin control included. **NOT RUN:**
live UI solve/apply because macOS is locked; GPU, Windows, license clearance,
and notarization are also open. The camera solve remains incomplete:
ground-plane/orientation controls, feature correction, distortion correction,
and broader degeneracy footage tests remain. See
[`CAMERA-SOLVING-STATUS.md`](CAMERA-SOLVING-STATUS.md) and
[`IMG-7330-CAMERA-SOLVE-EVALUATION.md`](IMG-7330-CAMERA-SOLVE-EVALUATION.md).

The 1.02.6 panel also allows choosing a solved camera frame as the world origin.
That translation combines with the measured-travel scale and persists in the
solve; it does not infer or level ground axes. Focused camera tests, full offline
validation, bundled-runtime integration, and package signature verification
pass. Live UI acceptance remains NOT RUN while the Mac is locked.

## 1.01 — device transport packet contract

The material inspector and scene renderer now support a saved 0–1
`Transmission` control. `transmission-material.v1` remains compatible with
existing projects, while newly edited materials opt into `screen-refraction.v1`.
The CPU renderer now samples the immutable composited background behind the
contiguous 3D group with a bounded IOR/normal offset. Same-group geometry
refraction remains unimplemented; the device-side background/shadow packet and
shader contract are in place, but transmissive groups stay on the CPU reference
path until parity is measured. Newly edited
transmissive occluders now attenuate direct light with bounded scalar transport
and a clamped linear RGB tint. The device packet now has an explicit, bounded
transport section: opaque and transparent triangle counts share the existing
header word, transparent records carry scalar transmission plus linear RGB tint,
and the WGSL shadow path returns a per-channel transport vector. The packet can
also carry the immutable pre-group background after the occluder records, and
the shader has bounded bilinear refraction sampling for that input. The
accelerated admission gate still keeps screen refraction and transmissive
groups on the CPU reference until device/CPU image comparisons pass. The
transport and background packet contracts are implemented and tested, but
accelerated transmissive admission remains disabled. CPU and studio regressions
pass. The latest complete GPU validation passed on this Mac mini (Apple M4,
10-core GPU, macOS 26.5.2) using native Metal: all 164 base correctness cases,
41 scene cases, Luma Key, mesh texture/material/normal-map, preview-quality,
modifier/text renders, benchmarks and the 60-second soak completed without
device errors. A previous sandboxed invocation could not enumerate Metal and
recorded `status: "not_run"`; that was a process-sandbox limitation, not missing
hardware. This overall suite pass does not admit the still-CPU-only
transmissive-group path; that path needs its own CPU/GPU image comparisons.

Hands-on fixture: `out/prototype/transmission-demo/environment-transmission.afp`
uses the bundled HDR environment and a 0.75 transmission sphere. Place an
opaque solid behind it to inspect the new screen-space background bend.

## 0.97 — renderer validation and restrained UI pass

The signed test bundle is `out/prototype/AetherFlow Renderer Update 0.97.app`.
3D text geometry caching now retains a bounded 32-entry working set, preventing
parallel viewer/render requests from evicting an active outline. The full
offline all-target suite passes and the native Apple M4 Metal scene suite
passes. Smooth and shadow-casting displacement now have explicit GPU rasterizer
parity coverage while their geometry remains CPU-refined; device-side height
sampling is limited to the flat/no-shadow mapping contract. The native Metal connected
Mesh Material fixture is currently green (maximum normalized error 0.00004955,
mean absolute error 2.67e-9), and the workflow/direct-comp displacement demos
are available under `out/prototype/displacement-demo/` for hands-on inspection.
The shadow fixture comparison reports maximum normalized error 9.79e-7 and mean
absolute error 1.96e-7. The studio UI now uses a shared 0.85 icon scale and
neutral slate active states; purple is reserved for semantic legacy accents.
Materials now expose an independent linear RGB Emission
color, persisted through the existing material transaction and evaluated in the
CPU reference, preview, and export paths; colored-emission layers use the CPU
scene reference while legacy white emission remains Metal-eligible. The next renderer
step is transmission/refraction research with an explicit compositing contract;
it is not implemented by this increment.

## 0.96.1 — adaptive height displacement GPU verification

Height is a typed Mesh Material input with a bounded Displacement amount. The
scene compiler now refines connected source triangles in UV space (one level by
default, two for sufficiently detailed maps) before sampling height, so the
lighting, normal, and shadow paths see useful detail without mutating source
meshes. Generated UV corners keep base, normal, and data maps aligned. The full
offline suite is 388 passed with 17 ignored. Smooth materials rebuild normals
across coincident displaced positions without bridging UV seams. The release
scene suite, including Ultra 64, passed against the CPU reference on Apple M4
Metal when run with native host access. Bundle:
`out/prototype/AetherFlow Adaptive Displacement 0.96.1.app`.

The shared 3D Scene node from 0.94 remains the current multi-geometry boundary.
The same build now exposes Ultra 64-sample scene antialiasing through the shared
CPU/GPU sample pattern for final-quality stills and short renders. The first GPU
displacement packet path is wired for shared UV mappings without device-side
smooth/shadow height sampling; smooth/shadow cases use the validated CPU-refined
geometry contract. Real Windows/DX12 verification remains a separate platform
task. Adaptive geometry and Ultra sampling remain
intentionally bounded. In sandboxed sessions, GPU access can still be withheld;
the verifier now reports that condition explicitly and the CPU path remains the
validated fallback.

## 0.94 — shared 3D Scene node

The Materials library now includes a Shared 3D Scene node with repeated
Geometry/Material pairs. Build creates a workflow-local nested composition so
all connected meshes render through the normal depth-aware scene renderer as one
Image branch. Source items remain unchanged; the scene node is bounded to four
pairs and currently uses static shared materials. The full Rust suite passes and
the packaged alpha is `out/prototype/AetherFlow Shared Scene 0.94.app`.

Next: height/displacement mapping for the scene/material boundary.

## 0.93 — shared Material node

The Materials library now exposes a typed Material node. Its reusable surface
controls connect to Mesh Material through a Material socket, while image and
data-map sockets remain explicit. The connection is serialized with the
workflow, leaves source items unchanged, and is covered by a render,
persistence, and source-isolation regression. The 0.92 evaluated branch work
continues to cover processed Image and Texture Maps outputs.

Next dependency-safe increment: a shared scene node that accepts multiple
geometry/material branches, then a real height/displacement consumer.

## 0.92 — evaluated texture branches

Mesh Material accepts processed Image and Texture Maps outputs from workflow
branches without baking intermediate project files. The workflow reference is
persisted in the document and evaluated through the normal render snapshot, so
scrubbing and rendering preserve authored source items. CPU and Metal paths use
the same typed color/data-map boundary. Focused branch checks pass, and the full
standard suite is 384 passed with 17 ignored. Metal, hands-on UI, and Windows
validation remain open because this host exposed no graphics adapter and could
not launch even the prior bundle through Launch Services.
See [Evaluated texture branches](EVALUATED-TEXTURE-BRANCHES.md).

Next dependency-safe increment: structured shared scene/material connections,
then a real height/displacement consumer. Production HDRI quality, captions,
camera solving, and assistant work remain separate roadmap items.

## 0.91.1 — connected Mesh Material baseline

Mesh Material accepts mesh Geometry and direct images/Texture Maps outputs, with
local shading controls and rendered Image output to Viewer/Render. Exact generated
Normal pixels, source/branch isolation, save/reopen, cache clearing, undo/redo and
framing are tested. 383 standard tests and the Metal suite PASS; the explicit
connected-material GPU comparison also PASS. Native project open verified.
Hands-on artist testing and Windows NOT RUN.

See [Mesh Material node](MESH-MATERIAL-NODE.md) and [handoff](NEXT-VERSION-HANDOFF.md).
Next: general processed texture inputs and structured scene/material connections,
then height/displacement. This is a deliberate one-mesh-to-image boundary, not a
shared 3D scene graph. Production HDRI quality remains open; captions remain paused.

## 0.90 — tangent-space normal maps

Normal-map image controls now affect mesh lighting in CPU and Metal rendering.
382 standard tests and the full existing Metal regression suite PASS, plus the
normal-map render fixture, save/reopen/cache-clear and numeric-data/undo checks.
The local bundle opened its example normally. Hands-on artist/Windows NOT RUN.
See [Normal maps](NORMAL-MAPS.md) and [handoff](NEXT-VERSION-HANDOFF.md).

Next: direct Material node connections carrying evaluated map data into mesh
shading, without render-time file writes or authored-document mutations.
Height/displacement, text-region map assignments and production HDRI quality
remain unfinished. Captions remain paused.

## 0.89 — roughness, metallic and occlusion maps

Mesh material controls now accept numeric maps and use them in CPU/Metal rendering.
379 standard tests and the full GPU suite PASS. The local bundle opened the example
through native Project Open. Hands-on artist testing and Windows NOT RUN.
See [Material data maps](MATERIAL-DATA-MAPS.md) and [handoff](NEXT-VERSION-HANDOFF.md).
Next executable tasks: tangent-space normal maps, then Material node connections;
height/displacement remains open. These scalar slots do not finish the PBR workflow.

## 0.88 — local generation nodes

Image Generator, research HDRI Generator, retained generated assets and Runtime
Manager package selection are integrated. Both actual packaged models passed
editor-handler generation/import/undo/redo/render checks. Source and package
limits are in [Generation nodes](GENERATION-NODES.md). This does not complete
production HDRI quality or public runtime distribution. Scalar PBR material-map
consumption is implemented in the 0.89 build; normal maps and connected Material
nodes remain incomplete. See [Material data maps](MATERIAL-DATA-MAPS.md).
Captions are still paused. Historical stage notes below are not current omissions.

## 0.87.4 — macOS project-open repair verified (2026-09-15)

The reported `.afp` alert was a missing native Open Document handler, not invalid
project bytes. Finder/Launch Services now queues URL paths through normal editor
Open and unsaved-change handling. Registration happens before cold-start events
via the launch notification; the existing winit lifecycle delegate is preserved.
The untouched startup example is marked clean, while subsequent edits still prompt.

Real bundled-app cold and warm Open Document tests PASS, including spaces and an
accented filename. Opt-in editor receipts are `out/prototype/native-open-cold.json`
and `out/prototype/native-open-warm-unicode.json`: both report Project opened,
correct existing project path, and pending=false. 170 studio tests PASS, including
Cocoa URL ordering/bounds and existing unsaved-open regression; four unrelated
runtime-dependent tests ignored. Formatting, studio clippy and release build PASS.
Full renderer/GPU suites were not repeated for this platform-only fix; prior 0.87
evidence remains below. Broad hands-on UI testing and Windows NOT RUN. CUA stalled
on inspection, so completion is based on actual native-event/editor receipts,
not on a successful `open` process exit. Failed candidates 0.87.1–0.87.3 are not
recommended builds. Current bundle: `out/prototype/AetherFlow Project Open 0.87.4.app`.

Next user priority: implement Image Generate and HDRI Generate with Runtime Manager
model dependencies before returning to material-map consumption. Neither generator
is implemented yet. CEP's exact HDRI candidate is research-only; managed bundles
carry hashes and productionAccepted=false. The installed CEP manifest also lists
FLUX Kontext and Qwen Image Edit, which are image-editing models rather than proof
of a text-to-image backend. Do not advertise them as interchangeable. The actual CEP image route has now been traced to Z-Image-Turbo through
`run_style_reference_image_generation`; see the integration audit for adapter
paths and remaining exact snapshot/license/packaging work.
No model downloaded/copied, no CEP files modified, no push/publication performed.

## 0.87 — Native texture-map workflow validated (2026-09-15)

Generate Texture Maps is integrated in the Materials node library with five
independent outputs: Normal, Roughness, Metallic, Height and Occlusion. This is
local image-detail derivation, not an AI model or physical material recovery.
PNG8/16 and EXR preserve numeric map values. The connected example is at
`out/prototype/texture-maps/texture-maps.afp`; its normal output was inspected.

All 374 standard tests, lint, release build and reference exports PASS, along with
the Metal suite. The rerun corrected an outdated solid-plane eligibility test
from the lighting increment and verifies enabled/disabled material behavior.
Map tests cover ports, values, persistence, undo/redo and both color-compositing
input boundaries. Commands: `python3 tools/validate.py` and
`python3 tools/validate_gpu.py`. Logs: `out/prototype/validate-texture-maps.log`
and `out/prototype/gpu-texture-maps-suite.log`. Native interaction testing,
Windows and 4K/performance characterization of this node are NOT RUN.

Local packaging target: `out/prototype/AetherFlow Texture Maps 0.87.app`.
Next: actual material-map consumption and an undoable material binding node,
then managed image/HDRI generation. These remain unfinished. No model copied or
downloaded. Captions remain paused. No push or publication performed. See
[artist instructions and integration notes](GENERATIVE-MATERIAL-NODES.md).

## 0.86.1 — Converted-solid ground lighting fixed (2026-09-15)

Plain converted 3D solids receive scene lights/shadows using source color, expose
material controls and remain eligible for GPU scene rendering. 370 standard tests
and the full Metal suite PASS; the reproduced point-light/solid-receiver fixture
checks darkening, caster movement, CPU/GPU agreement and persistence. Native UI
and Windows NOT RUN. See [SOLID-GROUND-LIGHTING.md](SOLID-GROUND-LIGHTING.md).

Next user-requested priority: image/HDRI generation and image-to-PBR/material nodes.
CEP inspected read-only; no models copied. [Integration audit and next executable
step](GENERATIVE-MATERIAL-NODES.md). Generation nodes are NOT implemented yet.
Captions remain paused; camera solving stays on the roadmap after this new priority.

## 0.86 — Rendering quality baseline validated (2026-09-15)

Soft-shadow spread, optional GGX metallic/roughness materials (including named
text-region materials), and 16-sample raster antialiasing are integrated in the
native UI, commands, persistence and shared renderer. All 370 standard tests and
the complete Metal GPU suite PASS, including 38 scene checks and the sustained
run. Actual shadow and metallic PNGs inspected. Save/reopen/cache-clearing and
normal render entry checks pass for the new scene cases.

See [RENDER-QUALITY.md](RENDER-QUALITY.md) for controls, evidence and limits.
Soft shadows at 16 rays remain costly (roughly 170–195 ms at 640×360 in the recorded
fixture). Traced reflections, transmission/refraction, subsurface scattering and
path-traced rendering remain unfinished. This is a raster baseline, not completion
of the advanced rendering roadmap. Native gesture testing and Windows NOT RUN.
Captions remain paused. Next major workstream: true 3D camera solving, followed
by the embedded assistant; advanced rendering quality and performance remain open.

Validation commands: `python3 tools/validate.py` and `python3 tools/validate_gpu.py`.
Logs: `out/prototype/validate-render-quality-release.log` and
`out/prototype/gpu-render-quality-suite.log`. Scene fixtures are generated in
`out/gpu/mesh-scenes/`, including `native-soft-shadow.afp`,
`native-point-soft-shadow.afp`, `pbr-metal.afp` and `fine16.afp`.
Local package: `out/prototype/AetherFlow Render Quality 0.86.app`.
No push or publication performed.

## 0.85 — Live text bevels and face materials validated (2026-09-15)

The approval service recovered and the full Metal GPU suite passed. The new
beveled-title case has zero coverage disagreement, maximum channel error
1.08e-6, exact save/reopen/cache-purge pixels, and matching graph Viewer/Render
output. Actual GPU PNG inspected. All 364 standard tests also pass. See
[LIVE-TEXT-BEVELS.md](LIVE-TEXT-BEVELS.md) for controls, commands and limits.

The earlier approval-capacity blocker below is historical and resolved.
Local 0.85 packaging follows these checks. Native gesture acceptance and
Windows remain NOT RUN. Next native 3D increment: soft shadows, then fuller
physically based materials and the higher-quality render path. Captions paused.

## Live text bevel/material increment — integrated, GPU acceptance blocked (2026-09-15)

Implemented source-derived text bevel width/depth, monotone cubic profile handles,
Straight/Round presets, 1–16 subdivisions, explicit face-region classifications,
and named shared front/back/side/bevel materials using the native Surface shader.
The Properties editor commits pointer gestures once, cancels with Escape, and
keys drafts by session/revision/layer. Native commands and capability schemas
include the new authored data. Text remains editable; saved materials and curves
survive cache clearing. [Artist instructions and exact limits](LIVE-TEXT-BEVELS.md).

364 standard tests, lint, formatting and release/reference export checks PASS.
Known cap area/closed volume tests, bad inset containment rejection, profile/cache
changes, shared-material updates, undo and reopen tests PASS. A real Arial CPU
render was generated and visually inspected, then reopened with identical pixels:
`out/prototype/beveled-text-cpu/beveled-title.afp` and `beveled-title-cpu.png`.

GPU acceptance NOT RUN: automatic approval review rejected all three launches of
`python3 tools/validate_gpu.py` because its selected review model was at capacity.
Do not report earlier 0.84 GPU results for this code. Native UI and Windows remain
NOT RUN. Latest validated app bundle is still 0.84; the new 0.85 packager is ready
but deliberately not run without GPU evidence. No publication or dependency changes.

Next action: obtain successful approval for the existing Metal suite, inspect
`out/gpu/beveled-text3d/live-title.png`, resolve any failures, update evidence,
run `python3 tools/package_text_bevels.py`, then launch the resulting 0.85 bundle
with the generated live-title.afp. Retain the 0.84 bundle. Geometry/material
animation, text UV textures and general overlapping-outline unions remain limits;
no placeholder controls advertise them. Captions remain paused.

## 0.84 — Environment image reflections (2026-09-15)

Integrated shared CPU/GPU environment image reflections with UI and capability metadata, backward-compatible zero default, HDR radiance, roughness-based spatial mip blur, and normal undo/save/export paths. This is image-based reflection, not local scene reflection or a GGX/PBR implementation. See [workflow, limits and evidence](ENVIRONMENT-REFLECTIONS.md).

Validation: 362 standard tests, format/lint/release and deterministic export checks PASS (`out/prototype/validate-environment-reflections-final.log`). Full Metal suite PASS (`out/prototype/gpu-environment-reflections.log`), including 164 correctness cases and three added mesh reflection cases: zero coverage disagreement, maximum channel error 1.79e-6. Actual PNG output visually inspected. Native UI interaction and Windows NOT RUN. Initial GPU packet-size test expectation was updated for the new packet; no tolerances relaxed. No dependency changes or publication.

Next executable work: extend `src/text3d.rs` with stable front/back/side/bevel face regions, authored bevel width/depth/profile and cache identity; add shared material slot references and live profile editing through `Command::TextExtrusion`. Preserve glyph holes and reject unsafe offsets; test real geometry, undo, save/reopen, cache purge and CPU/GPU output. These text features remain **unfinished**, with no placeholder controls. Captions remain paused.

## Added native 3D requirement — custom live-text bevels (2026-09-15)

User approved continuing native 3D and requested editable bevel profiles for 3D text. Captions remain paused. Implement environment reflections first, then live-text bevels with width, axial depth, bounded profile sampling and a draggable curve editor. Straight and rounded presets should provide starting points; custom profiles remain authored data on the live extrusion, not baked replacement text.

Additional user requirement: live text participates in the shared shader/material system with separate front-cap, back-cap, side-wall and bevel material slots. Keep face classifications stable through text/font/profile edits, carry them into CPU/GPU scene preparation, and use reusable material references rather than only separate color swatches. Unassigned slots inherit a sensible base material. Verify visibly different face/bevel materials, shared edits, persistence, undo and preview/export agreement. Arbitrary individual-triangle assignment is not implied by this region-slot baseline.

Verified integration: `src/text3d.rs::Extrusion` currently stores only version/depth/side color; `geometry` caches outlines plus depth; `tessellate` builds flat caps and straight walls with nonzero/even-odd glyph counters. `studio_support/workspace.rs` edits extrusion through `Command::TextExtrusion`. Bevel geometry must extend this path and its cache identity, preserving glyph holes, font edits, source bounds, normal orientation, undo, save/reopen and common CPU/GPU mesh evaluation. No bevel implementation is complete yet.

Acceptance: edit the profile on a live title containing closed counters and concave outlines; verify front/back transitions, bounded sharp corners and explicit refusal of self-intersecting/collapsed profiles or excessive width. Edit font/text afterward, undo/redo, save/reopen, purge derived geometry and compare preview/export. Include curve-control UI tests and actual rendered bevel evidence. Controls must not be shipped before the geometry is functional.

## Active direction — 2026-09-15

User paused further caption work. The provisional branch-local caption layout edits were withdrawn before packaging. Existing caption functionality is retained. Next roadmap stage: advanced native 3D; inspect environment-reflection integration and material contracts first, building on existing diffuse environment lighting. No reflection implementation or quality claim yet.

## Current patch — 0.83.1 native source colors

Fixed source-color propagation: changing a native primitive source color now explicitly updates every referencing material across compositions, including previously different or f32-rounded colors. Other material settings are retained. This also reaches modifier copies through their layer material. Name/geometry/scale-only source edits retain local colors; a new source-color edit replaces instance colors. Existing projects are not changed merely by opening them: reapply a color edit for sources edited before this patch.

Validation: `sh tools/cargo.sh test --offline --locked --test primitive_sources` PASS (3 tests); `python3 tools/validate.py` PASS (360 tests); `python3 tools/validate_gpu.py` PASS (164 correctness cases and full mesh/modifier/text/soak coverage). New regression exercises rounded and distinct materials across two compositions, rendered changes, non-color settings, save/reopen and undo. Initial new-fixture validation missed the multi-composition feature flag; corrected the fixture, then all checks passed. Native interaction and Windows NOT RUN for this patch.

Bundle: `out/prototype/AetherFlow Source Color 0.83.1.app`; packager `tools/package_source_color.py`. Details: [source-color behavior](SOURCE-COLOR-0831.md). No commit/push/publication.

## Current increment — 0.83 universal 3D handles and preview resolution

- Shared Universal / Move / Rotate / Scale handles in single Composition, Active Camera / Editor Perspective / Pilot and all orthographic views. Axis translation, projected XYZ Euler rings, axis/uniform scale, Move center-plane translation, Shift precision, Escape cancel and one undo per completed drag. Cameras retain their move/rotate/pilot controls; the primary selected object is edited.
- Full / Half / Quarter in the Composition bottom toolbar. Persisted preview-only resolution; ordinary scene rendering actually reduces dimensions. Pose-tagged camera drafts remain visible while navigating without caching an old pose as current. Idle editor camera views avoid speculative full-timeline warming.
- `python3 tools/validate.py`: PASS, 359 tests; initial lint failure fixed. `python3 tools/validate_gpu.py`: PASS, 164 GPU correctness cases plus mesh, source precision, text, soak and new preview-resolution evidence. Final camera-toolbar/no-op-gesture UI cleanup was followed by another full standard validation/build; GPU/render code was unchanged by that cleanup.
- Apple M4/Metal, single 1080p cube fixture, three warm samples: median Full 16.33 ms, Half 5.44 ms, Quarter 1.63 ms, including GPU readback and CPU composition but excluding UI/decode. Full and Quarter rendered output inspected. No general real-time performance claim.
- Remaining limits: native mouse/trackpad acceptance and Windows NOT RUN; graph-backed previews still evaluate at full size before reduction; flattened Item/Node images do not expose native scene transforms; no multi-object pivot/snapping or orientation-mode selector. Existing document limit prevents a 4K fixture.
- Details: [controls, integration and evidence](UNIVERSAL-GIZMO-PREVIEW-083.md). Local bundle: `out/prototype/AetherFlow Manipulator 0.83.app`; packager: `tools/package_manipulator.py`. No commit, push or publication.

## 0.82 source properties and camera piloting — validated local build

Native primitive root inspectors, visual color controls, expandable camera viewport, and Maya-style camera piloting are integrated. See [artist workflow and contracts](SOURCE-PROPERTIES-CAMERA-082.md). All 355 standard tests, formatting, lint, release build, deterministic export checks, and the full Metal GPU suite pass after the projected-vertex precision fix. The six array comparisons have zero coverage mismatches and max channel error 3.58e-7. The packaged app was launched and its live Properties accessibility tree inspected: 3D source geometry and XYZ scale controls are present. Physical mouse/trackpad gesture acceptance and Windows remain NOT RUN. Older app bundles are retained.

Evidence: `python3 tools/validate.py` → `out/prototype/validate-properties-camera-082-final.log`; `python3 tools/validate_gpu.py` → `out/prototype/gpu-properties-camera-082.log`; source inventory: `out/validation-report.json`. Native preview PNG visually inspected: `out/gpu/modifiers3d-zoom.png`. No dependency or licensing changes.

## 0.81.2 — Viewport-resolution native 3D detail

The user's magnified screenshot exposed a second cause beyond sample quality: detail_preview excluded all modifiers and 3D layers, so zoom/HiDPI enlarged the composition-sized raster. Those exclusions are removed. The renderer now preserves source camera dimensions and projects native geometry into the zoomed/panned viewport before rasterization. Preview detail is bounded to MAX_PIXELS and remains asynchronous/revision-aware. Spatial-effect exclusions remain; exports retain composition resolution and the chosen antialias setting.

`python3 tools/validate.py` PASS: 349 tests, format/lint/release/reference renders. Then `python3 tools/validate_gpu.py` PASS against the fresh build. New independent scene-scale/panned-crop regression verifies camera framing and within-native-pixel detail. The GPU example asserts actual GPU execution for a 1200×800, 2.5× zoom render; `out/gpu/modifiers3d-zoom.png` visually inspected with crisp subpixel edges. Existing three-frame CPU/GPU comparisons retain zero coverage mismatches. Initial local compile shadowing error fixed before validation. Physical UI interaction and Windows NOT RUN.

Logs: `out/prototype/validate-3d-zoom-0812.log`, `out/prototype/gpu-3d-zoom-0812.log`. Source areas: detail preview eligibility/budget, render viewport metadata, scene projection and zoom regressions/GPU example. [Artist notes](MODIFIERS-3D-081.md). Local package only; no publication.

## 0.81.1 — Smooth 3D array edges and smoothed-sphere deletion

The 0.81 demo omitted sceneSamples and consequently used single-sample rasterization. It now uses the existing Smooth · 4 samples pipeline. Creating the first modifier on a 3D layer or enabling a 3D modifier stack chooses four-sample quality in the same document edit; ordinary modifier value edits retain the chosen quality. Existing projects retain their saved setting and can enable Smooth in Composition Settings/Properties. No postprocess blur or new renderer was added.

Also fixed smoothed-sphere deletion: orphan material bindings are pruned before editor source materialization validates a replacement document. Previously Smooth curved surfaces/texture-dependent material validation could reject deletion before the later session cleanup. Regression exercises deleting a smoothed sphere, deleting its unused source item, save/reopen/render and undo of both deletions. Protection of source items still used by surviving compositions remains.

Validation: `python3 tools/validate.py` PASS, 348 tests plus format/lint/release/reference renders, rerun after the deletion fix. Then `python3 tools/validate_gpu.py` PASS against the fresh build. Four-sample 12-object array at frames 0/24/71: zero coverage mismatches and maximum CPU/GPU channel error 3.58e-7. New regression checks fractional 3D edge coverage and quality persistence/undo. Rendered frame 24 visually inspected in `out/prototype/modifier-aa-0811`. Physical UI and Windows NOT RUN. Logs: `out/prototype/validate-modifier-aa-0811.log`, `out/prototype/gpu-modifier-aa-0811.log`.

Source areas: modifier UI creation, scene 3D activation, editor replacement cleanup, deletion/coverage tests and example quality settings. [Artist notes](MODIFIERS-3D-081.md). Local package only; no publication.

## 0.81 — Native 3D layer modifiers

Arrays, transforms, drift and wiggle now work on native 3D visual layers. Optional Z position and X/Y rotation extend the existing Z Rotation, uniform scale and opacity channels; old stacks default new axes to zero. Timeline/graph keys reuse the 0.80 addressing/editing path. World-space matrices preserve per-instance or whole-group pivots and compose without Euler decomposition. Shared scene preparation applies matrices before CPU/GPU rasterization and normal preparation, copies material bindings, and exposes instance selection cages. Authored layers remain unexpanded. Cameras/lights, track mattes and Roto remain excluded.

`python3 tools/validate.py` PASS: 347 tests plus format/lint/release/reference renders. Then `python3 tools/validate_gpu.py` PASS, including new actual Metal `modifiers3d` example at frames 0/24/71 with 12 instances: zero coverage mismatches, maximum channel error 4.77e-7 (tolerance 0.002). Independent authored-object render equivalence, pivot/order, noise determinism, save/reopen and undo tests pass. Initial order assertion incorrectly compared commuting local operations; corrected to the noncommuting group case before the full passing run. Preview frame 24 visually inspected. Physical UI interaction and Windows NOT RUN.

Logs: `out/prototype/validate-modifiers3d-081.log`, `out/prototype/gpu-modifiers3d-081.log`, `out/gpu/modifiers3d.json`. Example: `examples/modifier-stack-3d.json`. [Artist notes](MODIFIERS-3D-081.md). Source areas: modifier schema/evaluation, scene geometry/selection, 3D switch feature admission, timeline/stack controls, regression tests and GPU example/validator. No new dependencies. Local package only; no publication.

## 0.80 — Modifier keyframes in Timeline and Graph Editor

Modifier channel groups use the standard timeline rows, diamonds, scalar fields, key controls, marquee selection, clipboard, time/value movement, delete and double-click editing. Graph Editor includes modifier channels and weighted tangents. Previous/next-key shortcuts include modifier keys. Stable modifier-ID addresses route normal commands to nested tracks; saved projects never contain the disposable editor projection. Missing clipboard destinations reject atomically. Modifier expressions remain unsupported.

`python3 tools/validate.py` PASS: 344 tests, formatting/lint, fresh release and reference-render checks. Then `python3 tools/validate_gpu.py` PASS on the fresh build. New simulated-egui test covers actual timeline and graph key visibility/marquee, copy/paste, movement, deletion, undo, interpolation, toggling and persistence. New core test verifies independent rendered motion, reorder ownership and atomic rejection. Logs: `out/prototype/validate-modifier-keys-080.log`, `out/prototype/gpu-modifier-keys-080.log`. Physical app interaction and Windows NOT RUN. Local package only; no publication. [Artist instructions](MODIFIER-KEYFRAMES-080.md).

Source areas: `src/modifiers.rs`, `src/session.rs`, `src/editor.rs`, `src/evaluate.rs`, `src/document.rs`; studio timeline/key selection/graph/key dialog modules; `tests/modifiers.rs`; package helper and docs. No dependencies added.

## 0.79 — Editable solid and shape source properties

Select the original solid or shape in Project to expose Width, Height, and Color in Properties, including items with no instances. Referencing layers expose the same shared source controls. Source edits update linked sizes/materials; resizing scales source geometry and matching instance paths while preserving customized instance paths. The existing item-settings dialog shares the validated edit helper. Ordinary command transactions provide undo and save/reopen.

`python3 tools/validate.py` PASS: 342 tests plus formatting, lint, release build and reference renders. Fresh build followed by `python3 tools/validate_gpu.py` PASS. New regressions cover root selection without instances, linked updates, geometry overrides, invalid sizes, persistence and undo. Logs: `out/prototype/validate-source-properties-079.log` and `out/prototype/gpu-source-properties-079.log`. Physical UI and Windows checks NOT RUN. Local 0.79 package; no publication. See [artist notes](SOURCE-PROPERTIES-079.md).

## 0.78.2 — Modifier module cards and explicit drag cursor

Modifier sections are bordered rounded cards with shaded wide drag headers and compact spacing. Headers use painter text plus a drag-only hit area, eliminating selectable-label text cursor behavior. Grab on hover / Grabbing on drag; controls remain editable. Existing whole-module drop targets retained. Pointer regression asserts Grab before dragging into another card and verifies undo.

`python3 tools/validate.py` PASS: 340 tests, format/lint/release/reference render checks. Fresh build followed by `python3 tools/validate_gpu.py` PASS. Logs `out/prototype/validate-interface-0782.log`, `out/prototype/gpu-interface-0782.log`. Physical app UI/Windows checks NOT RUN. Local 0.78.2 package; no publication.

## 0.78.1 — Modifier drop targets and persistent side controls

Modifier drag handles span the header; drops accept the complete target modifier section, including controls. Pointer-event regression drops into the body and verifies undo. Node Library/Inspector now have unboxed mid-edge chevrons with retained collapsed side rails, separated from content hit regions. Project preview retains a 96×64 placeholder when selection is empty.

Also fixed the 0.78 legacy GPU coverage mismatch by applying vector bounds specifically to disposable modifier instances, preserving the legacy plain-solid CPU/compute contract. Fresh standard validation ran before GPU validation (the GPU script does not build binaries). Both PASS: 340 tests, lint/format/release and reference pixels, then complete Metal correctness/stress suite. Logs: `out/prototype/validate-interface-0781.log`, `out/prototype/gpu-interface-0781.log`. Re-rendered frame 24 in `out/prototype/modifier-antialias-0781` visually inspected; smooth edges retained. Native physical UI and Windows checks NOT RUN. No publication.

## 0.78 — Vector edges and interface refinement

Rotated plain-solid edges use supersampled vector coverage in preview/export; modifier name headers support drag reorder with insertion cue and undo. Project panel selected-item thumbnail/details use one revision-aware background worker; source nominal FPS is probed by the native media helper. Node Library/Inspector collapse via header chevrons and compact restore controls. [Artist notes](INTERFACE-REFINEMENTS-078.md).

Validation: `python3 tools/validate.py` PASS (340 tests, lint/format/release/independent pixels), `python3 tools/validate_gpu.py` PASS. `sh tools/build_movie.sh` PASS; `target/release/afs-movie probe 'out/prototype/Animation Preview.mp4'` reports 24 fps / 4 seconds. Rotated edge area/premultiplication test and native pointer-event drag/undo test pass; existing Node Library/Inspector toggle test passes. Rendered example frame 24 visually inspected in `out/prototype/modifier-antialias-078`. Initial thumbnail borrow/import and test-animation setup errors fixed before final pass. Logs `out/prototype/validate-interface-078.log`, `out/prototype/gpu-interface-078.log`.

Packaged locally with updated media helper; no publication. Physical application UI/Windows tests NOT RUN. Existing modifier 3D/matte/key-editor limitations remain. This is a focused UI increment, not completion of the entire redesign or roadmap.

## 0.77.1 — Modifiers inside Timeline layers

Expanded visual layers now expose the same Modifiers editor directly in the Timeline, beside Transform and Effects. Add, edit, key, enable, reorder and remove use the layer's existing authoritative stack and undo path. Timeline UI IDs are isolated from the Properties panel and controls clip at the layer/time divider. No render or data-model changes; 0.77 limits remain.

`python3 tools/validate.py` PASS (338 tests, lint, formatting, release and pixel checks). `python3 tools/validate_gpu.py` PASS. Logs: `out/prototype/validate-timeline-modifiers.log`, `out/prototype/gpu-timeline-modifiers.log`. Physical UI and Windows tests NOT RUN. Local 0.77.1 app; no publication.

## 0.77 — First working 2D layer modifier stack

Implemented Properties → Modifiers with ordered Array/Repeater, Transform, Drift and Wiggle; per-instance/whole-group scope, seeded motion, shuffled control-delay ordering, scalar keys, enable/reorder/remove, and gesture-grouped undo. Authoritative layer settings persist; disposable render expansion preserves source items. Preview/export and zoomed rendering share exact affine evaluation. [Guide and remaining scope](LAYER-MODIFIERS-077.md). Reproducible project: `examples/modifier-stack.json`.

Validation: `python3 tools/validate.py` PASS (338 tests; formatting/lint/release build/independent pixels/repeated output); `python3 tools/validate_gpu.py` PASS. Modifier tests cover known pixels, stack order/scope, deterministic random-access wiggle, expansion limit, scalar animation, viewport scaling, save/reopen and undo/redo. Three real example frames rendered; frame 24 visually inspected. Logs `out/prototype/validate-modifiers.log`, `out/prototype/gpu-modifiers.log`. Initial inspector borrow/command type and lint failures fixed before passing. No dependencies added.

**Not complete for every layer:** native 3D, Roto/track mattes, per-instance picking, modifier key Timeline/Graph integration and drag reorder remain open. Current modifier composition uses CPU compositing. Physical UI and Windows checks NOT RUN. Next modifier increment: native scene instance contracts and matching CPU/GPU scene transforms, then modifier-channel timeline editing. Other roadmap work remains unchanged; no publication.

## 0.76 — Timeline layer selection and stacking

Eight additional configurable shortcuts (56 total): Command/Ctrl Up/Down selects adjacent layers; Shift extends; Option/Alt reorders; Option/Alt+Shift sends to top/bottom. Stable ordering, undo, no-op history suppression, repeat and Timeline-only focus handling are integrated. [Artist guide](LAYER-STACK-SHORTCUTS-076.md).

Validation: `python3 tools/validate.py` PASS (334 Rust tests, lint, formatting, release build, independent pixels and repeated output); `python3 tools/validate_gpu.py` PASS on Apple M4 Metal. Logs: `out/prototype/validate-stack-shortcuts.log` and `out/prototype/gpu-stack-shortcuts.log`. Physical keyboard/UI and Windows checks NOT RUN. No release published. Existing roadmap work remains open.

# Animation keyboard controls — 0.75

The keyboard library has 48 configurable entries, with selected-key movement, property keyframe toggles, focus-aware 2D/3D nudges, Graph Editor and deselection. 333 standard tests and the full Metal suite passed. See ANIMATION-SHORTCUTS-075.md for units and limits; native keyboard-layout and Windows acceptance remain open.

# Timeline keyboard library — 0.74

Expanded the configurable keyboard library with sixteen timeline entries covering navigation, work areas and layer timing. Named keys and Shift/Option combinations are supported with conflict/reserved-key validation. See TIMELINE-SHORTCUTS-074.md for the tested subset and remaining differences from After Effects. 331 standard tests and the Metal suite passed; native keyboard-layout acceptance and Windows remain open.

# Spatial interaction and project commands — 0.73

Added main-view 3D move/rotate controls, temporary focused-panel maximize with tilde, Make composition from item, and empty-composition deletion support. See COMPOSITION-3D-CONTROLS-073.md and NEXT-VERSION-HANDOFF.md for limits and final evidence. These are targeted authoring improvements, not completion of the advanced 3D roadmap.

# Caption layout and Node Canvas cache — 0.72

Caption layout is integrated with saved tracks and node publication: word wrapping, safe margins, line-count and reading-speed warnings. A bounded 256 MiB visited-frame Node Canvas cache reuses the composition cache implementation and follows edits/workflow changes/global purge. See [artist instructions and limits](CAPTION-LAYOUT-072.md). The user verified the 0.71 interactions on 2026-09-14.

# Timeline and viewer update — 0.71

Timeline bars support click/Shift-click selection and empty-space marquee without moving the playhead. Item and Node Canvas viewers have bottom scrub strips with visible playheads. The 3D switch is visible beside layer visibility. All 323 standard Rust tests, lint/format, release build, independent pixel checks and the full Metal suite passed. Includes the 0.70 Runtime Manager, toolbar, text extrusion and wire-selection changes; native Runtime Manager/toolbar visual checks passed in 0.70. See [details](TIMELINE-VIEWERS-071.md). User verified the latest interaction changes on 2026-09-14. Windows remains NOT RUN.

# Editor interaction update — 0.70

Text now uses the timeline cube switch for live 3D extrusion; other visual layers retain their 3D-plane behavior. Workflow wires support click/Shift-click, marquee selection and undoable Delete. Rectangle/Ellipse are selection-aware mask/shape tools; Text and Roto Brush were reordered. Runtime Manager follows the read-only CEP summary/search/component-card reference. All 321 standard tests and the full Metal suite passed. See [details and limitations](EDITOR-REFINEMENTS-070.md). Native visual review pending.

# Caption workflow nodes — 0.69

Caption Source → Caption Style → Publish Captions is integrated with live saved references, branch-local typography and explicit undoable publication. All 319 standard Rust tests and the full Metal suite passed; the connected English/Spanish generator also passed, including the real egui Publish button, undo, rendered outputs and save/reopen. Native launch, Window → Node Editor and the visible categorized caption modules were smoke-tested. Full pointer-driven caption publication remains pending; the real egui publication harness passed. See [Caption nodes](CAPTION-NODES.md). Next: caption capability coverage and reading/layout diagnostics.

## Current language baseline — 0.68

Offline source-item transcription and separate English→Spanish translation are integrated with editable caption versions, explicit review/publication and cancellation. Real short-fixture inference, delayed movie timing, native PCM trim, undo/reopen/render and synthetic UI checks pass. This completes the bounded language-panel increment, not the full caption-node/localization workstream. See LANGUAGE-WORKFLOWS.md and the handoff for current evidence; older audit rows below are historical.

Next: caption/text/style nodes and explicit publication bindings; workflow packages and broader model installation; then remaining advanced native 3D, true camera solving and embedded assistant work. Keep native acceptance, broader language-quality/layout tests and Windows packaging visibly open.

# Next-version program — current summary, 2026-09-13

## Historical effort ordering (2026-09-13; see current matrix and newer increments)

User direction (2026-09-13): finish the quickest complete artist workflows first, then progressively larger work. This is a relative implementation estimate, not a delivery schedule. Required contracts and regression fixes precede dependent features; validation runs with every increment. Completed environment lighting and Luma Key are excluded.

1. **Documentation and discoverability cleanup.** Reconcile current guides with 0.57, remove misleading historical status, and document where to find tested tools. Publication requires separate authorization. Acceptance: current local build, instructions and known limits agree.
2. **Presets for existing tools.** Start with a native 3D title and tracked attachment using implemented operations. Do not advertise caption/variant presets before their engines exist. Acceptance: open, edit exposed settings, save/reopen and render with collected dependencies.
3. **Targeted VFX and project-integrity fixes.** Exercise existing tracker, roto, keys, history, recovery and workspace workflows; fix reproduced failures. Native interaction and actual crash/display checks remain necessary. This is bounded workflow validation, not completion of all production hardening.
4. **Runtime Manager baseline.** Extend existing Roto runtime handling with clear installed-package status and intentional offline package management. Audit each package separately. A general multi-backend runtime manager is larger than this first increment.
5. **Named variants and batch outputs.** Establish missing timed-data contracts, then shared-body/CTA deliveries, deterministic queue outputs and branch-local changes; follow with sequencing including audio.
6. **Captions and localization.** Managed transcription, editable timed results, separate translation, style controls, idempotent composition publication and subtitle export. Build dependent caption presets here.
7. **Advanced native 3D.** Incremental materials, environment reflections, improved shadows, hierarchy and live-text refinements; higher-quality rendering, transmission and subsurface work follow the usable baseline.
8. **True 3D camera solving.** Licensed relocatable backend, calibrated timing/intrinsics, solve diagnostics, ground plane/scale and rendered attachment. Backend uncertainty makes this a high-risk estimate.
9. **Embedded assistant.** Expand capability coverage and permission/runtime integration first, then a local assistant operating through validated live-editor transactions.

Full cross-workflow release acceptance follows these increments; it is not a quick final checkbox. Expressions, scripting and capability gaps are addressed before any dependent workflow. The order of items 6–9 may change with measured backend and integration evidence; no roadmap feature is removed. The autonomous benchmark runner remains deferred.


Baseline checkout: `agent/core/afs-001-headless`, standalone Rust/egui application. Preserve the cumulative working tree; no publication authorized. The 0.34.0 checkpoint passed 239 automated tests. A fresh baseline is recorded in `out/prototype/next-version-baseline.log`. Production validation is not established for any row below. Native mouse acceptance is currently unavailable because the last UI inspection found the Mac locked.

## Current consolidated status — updated 2026-09-23

Latest local camera test build: **1.02.6**; the 1.01 renderer and transmission notes immediately above remain the current renderer status. OpenMVG 2.1 passes an 8-view synthetic solve (125 landmarks, 0.154 px median / 0.428 px p95) and the supplied real-footage CPU solve/apply/save/reopen/render path (40/40 views; 8.035° median parallax). Optional known camera-travel scale and solved-frame origin are implemented and persisted. The relocatable local runtime has no Homebrew path references but still needs independent redistribution/license clearance. The desktop remains locked, so live UI solve/apply and artist acceptance are open; GPU and Windows gates are also NOT RUN. No workstream is universally production-validated.

| Stage | Current delivered baseline | Remaining dependency-safe work |
|---|---|---|
| 1 Shared contracts | Authoritative document, rational time, revision-checked transactions; partial capability schemas | Full automation coverage and structured timed-media/text/scene/material graph contracts |
| 2 Project trust | Visible history, named workspace presets, atomic saves and recovery checkpoints | Native restart/crash/display-removal acceptance and comprehensive relink/collection fixtures |
| 3 Automation | Explicit live-editor Python staging/commit; six scalar expression channels with inline editors | Wider property references, expression types, extension registration and packaged Python path |
| 4 Native 3D | Primitives, imported OBJ normals/UVs, editable extruded text, camera navigation, shared GPU depth, texture filtering, animated point/directional lights, diffuse environment lighting and opaque hard shadows | PBR/reflections, light hierarchy, bevels, improved camera controls and broader quality/viewport acceptance |
| 5 VFX | Existing point tracking, brush roto, Chroma Key and native Luma Key; OpenMVG 2.1 camera solve runs on synthetic and supplied real footage through CPU apply, save/reopen and rendered attachment; median parallax gate rejects a tiny-baseline regression fixture | Live UI solve/apply, ground-plane/origin and scale controls, feature correction, distortion correction, broader pure-rotation/weak-parallax shot coverage, portable runtime/license clearance, Windows and artist acceptance |
| 6 Workflow outputs | Live project-item inputs, independent graphs/presets and named Render-output batches with coherent captured snapshots and timed Sequence nodes with opt-in direct-output audio and overlap fades; local Object instances, Layer Stack/Composition and interactive Node Canvas Viewer | Broader audio/transition acceptance, pinned/approved variants, workflow-local animation and group transform handles |
| 7 Language workflows | Editable SRT, offline transcription, separate English–Spanish translation, saved versions, Caption Source/Style/Publish nodes, repeatable text publication and sidecar export | Caption layout baseline delivered; branch-local layout, broader languages, capability coverage and richer publication controls |
| 8 Assistant | Shared validated command gateway; no embedded assistant yet | Local runtime adapter, scoped capability inspection/actions and permission-aware transactions |
| 9 Runtime/quality/release | Offline Roto/language packages, copy inventory/removal, grouped searchable Runtime Manager and signed local builds | General Runtime Manager, advanced rendering, reference projects, Windows/UI acceptance, documentation/release publication |

Read NEXT-VERSION-HANDOFF.md for exact commands, observed results and resumable steps. Each feature document states its limits. The table below records the initial audit; it is historical evidence, not the current completion matrix.

## Initial audit matrix (historical)

| Stage / feature | Source and evidence | Status | Acceptance / next task / risk |
|---|---|---|---|
| 1 Document, rational time, transforms | `src/document.rs`, `session.rs`, `evaluate.rs`, `parenting.rs`; correctness/camera tests | Tested bounded baseline | Retain single owner; document source/view/3D conversions; extend typed contracts before media/scene nodes |
| 1 Capability registry | Bridge has hand-written dispatch in `src/bin/bridge.rs`; UI `Studio::dispatch` is separate | Partial: shared history slice and command gateway now tested | Expand schemas/handlers, revision-aware inspection/preview/commit; track uncovered operations explicitly |
| 1 Typed graph values | `src/workflows.rs::inputs/outputs` strings Image/Audio/Geometry; `node_graph.rs` image evaluation | Partial | Define timed media/text/transcript/style/scene/material contracts, explicit conversions and cross-reference cycle checks; do not advertise image sockets as scene preservation |
| 2 Undo/history | `src/session.rs`: atomic batches, 64 snapshots, redo until new edit; no action labels/panel | Integrated / automated tests; native UI unverified | Labeled retained history and dockable panel now implemented; expand labels and verify all gesture routes in native UI |
| 2 Workspaces | `ux.rs::Preferences`, `docking.rs`, `font_panel.rs`; serialized docking, hidden/collapsed panels | Integrated baseline / automated tests; native UI unverified | Named save/restore/rename/delete/reset and bounds clamping implemented; verify actual multi-display restart |
| 2 Project trust | `storage.rs` atomic saves/conflict handling; `workspace.rs` collect/relink; `provenance.rs` | Tested bounded baseline | Recovery checkpoint/restore implemented in 0.36.0 (`recovery.rs`, `recovery_ui.rs`); validate native forced-crash, missing media and collection of durable analysis |
| 3 Expressions | `expressions.rs`, `evaluate.rs`, `expressions_ui.rs`, `Command::Expression` | Tested scalar baseline; native acceptance open | Six 2D channels, same-layer links/cycles, editor/bypass/fallback integrated; cross-layer/text/3D, dimensional inference and compiled caching remain |
| 3 Live scripting | `scripting.rs`, `scripts_ui.rs`, `capabilities.rs`; File → Scripts | Tested bounded live-editor baseline; mouse acceptance open | Explicit run/preview/atomic commit implemented. Optional installed Python, full capability schemas and untrusted-code isolation remain open. Separate bridge is still headless. |
| 3 Extension API | Existing effect catalogs and workflow kinds are compiled registries | Partial | Versioned typed registration, one functioning scripted tool; no native ABI claims |
| 4 Native scene / viewport | `scene3d.rs`, `four_views.rs`, `media.rs` OBJ; camera/plane tests | Partial / tested cases | Native primitives integrated in 0.39.0 (`primitives.rs`); editor perspective separation integrated in 0.40.0; pilot, hierarchy, clipping/FOV remain; explicit camera creation/selection integrated in 0.42.0; bounded GPU mesh groups integrated in 0.41.0. Shared depth remains contiguous-group based. |
| 4 Live extruded text | Native text exists; no extrusion geometry found | Absent | Font shaping outlines/holes, editable extrusion/bevel/material groups, cached geometry; Unicode/RTL evidence required |
| 4 GPU 3D / quality | `gpu_scene.rs`, `scene.wgsl`, shared `scene3d.rs` planner; `lighting.rs` conventional shader | Tested GPU mesh baseline; native UI open | Unmasked/effect-free mesh groups accelerated in preview/export; textured planes/effects remain CPU. AA, textures/PBR/shadows/environment; later coherent higher-quality backend, reflection/transmission/SSS with explicit limits |
| 5 Point tracking | `tracking.rs`, `tracking_match.rs`, `tracking_ui.rs`, tracking tests/docs | Tested bounded baseline | Reconcile source timing/parent limitations and artist correction/bake workflow against earlier brief; no replacement without evidence |
| 5 Roto | `roto.rs`, `roto_runtime.rs`, `roto_ui.rs`, native tests/docs | Tested bounded baseline | Recheck correction spans, image-conditioned refinement, Freeze offline render, invalidation and model-free frozen playback |
| 5 Chroma Key | `chroma.rs`, `gpu_chroma.rs`, `chroma_ui.rs`, WGSL and tests | Tested bounded baseline | Recheck eyedropper effect input, CPU/GPU matte/alpha/edge agreement and exports |
| 5 Luma Key | No dedicated native effect found | Absent | Scene-linear luminance matte, range/softness/invert/refinement, alpha preservation; integrate existing stack |
| 5 3D camera solve | Historical initial audit predated OpenMVG integration | Integrated, real CPU shot tested; live UI and production packaging unverified | See current camera status/evaluation documents; next: unlocked UI acceptance, then ground-plane/origin/scale alignment and correction/exclusion |
| 6 Items / variants / sequencing | `workflows.rs` live item IDs, presets, composition inputs; tests/workflows.rs | Partial | Timed sequencer incl audio; explicit named branches, pinned approval, atomic revision batch queue; doughnut reference project |
| 7 Speech/translation/captions/styles | Native text/font UI; no standalone timed transcript backend found | Absent pipeline | Read CEP concepts; managed offline model, editable source transcript, separate translations, caption/style data, idempotent publish and SRT |
| 7 Workflow packages | `workflows.rs` preset serialization/relink | Partial | Requirements/assets/exposed parameters, no implicit scripts/downloads; functioning caption/variant/tracking/3D-title presets |
| 8 Assistant | No native capability-driven assistant found | Absent | Shared capabilities only, modular local model, scoped state and autonomy, validated transactions and honest unsupported steps |
| 9 Runtime Manager | `roto_runtime.rs` bundled/approved SAM lookup and offline package import | Partial | Managed optional manifests/status/install/unload/remove, exact licenses; no implicit model changes or generation |
| 9 Hardening/release | Tests, validation scripts, local signed bundles | Partial | Five reference projects, recovery/cancel/reopen/render checks, Windows and actual native UI gates; no feature-count release promises |

CEP references inspected read-only: installed `AetherFlow_CEP/knowledge-base/architecture/runtime-manager.md`, `schemas/shader-definition-1.0.0.md`, and `architecture/hdri-generate-node.md`. Continue inspecting speech/caption/style sources before porting those concepts. The referenced HDRI research model is not production-accepted and has internal research-only terms. No weights or host coupling are copied.

The automated autonomous benchmark agent remains parked. Ordinary deterministic tests and recorded commands are sufficient for this program. Advanced rendering quality remains explicitly scheduled in stage 9; native 3D baseline stays stage 4.

## First increment after the initial audit (historical)

Implement visible history plus shared history capability handlers on the existing Session. This closes a concrete missing artist workflow while establishing the first small capability slice. It does not establish complete automation coverage or live Python control. Next: transaction preparation shared by UI/bridge, then named workspaces and recovery audit, then explicit live-editor script execution.

### Implemented after audit

- `src/session.rs`, `capabilities.rs`, `history_panel.rs`: labeled retained history, revision-aware state navigation, pointer gesture grouping, shared prepare/commit/apply gateway. CLI history inspection/navigation uses the same handlers as the live History panel. Tests cover stale project sessions as well as revisions. Capability introspection remains a history-only slice; full schema/operation coverage and live Python are incomplete.
- `workspace_presets.rs`, `ux.rs`, `docking.rs`: named local layout save/restore/rename/delete/reset, actual floating-window bounds capture, monitor-bound clamping and document-independent restoration. Synthetic UI tests pass; actual native input/restart/display removal remains NOT RUN.
- Initial audit found no recovery journal. The 0.36.0 increment below closes the bounded checkpoint/restore baseline; actual desktop crash acceptance remains open. Next: fuller capability metadata and live-editor scripting.

See `FOUNDATIONS-UPDATE.md` for instructions and precise limits. No differentiating workstreams have been removed from this roadmap.

### Recovery increment (0.36.0)

`src/recovery.rs` and `recovery_ui.rs` implement automatic bounded rotating checkpoints and File → Recover Project as an unsaved copy, using existing atomic storage. Preferences can disable automatic checkpoints. Recovery does not copy media or protect uncommitted drafts; native crash/power-loss and non-macOS acceptance remain open. `tests/recovery.rs` and UI restoration tests cover fault injection, original-file protection, rotation, session separation, corruption and referenced media after purge. See `RECOVERY.md`. Next unblocked task: expand capability descriptions/coverage and implement explicit live-editor Python staging against the existing PreparedEdit guard.

### Live scripting increment (0.37.0)

`src/scripting.rs`, `scripts_ui.rs` and File → Scripts run explicit trusted Python against a captured open-editor snapshot, then preview and atomically apply validated commands using the shared prepared-edit guard. Cancellation, timeout, output limits, save/reopen/render, undo and stale-result tests are included. Python is an optional separately installed interpreter; no sandbox or full capability coverage is claimed. See `LIVE-SCRIPTING.md`. Next: full command metadata/coverage and bounded expressions before the remaining native 3D work.

### Scalar expression increment (0.38.0)

`expressions.rs`, `evaluate.rs`, `Command::Expression`, `expressions_ui.rs` and `capabilities.rs` integrate six versioned 2D scalar channels, time/value/math, same-layer links, keyframe looping, deterministic seeded variation, cycle checks, bypass and diagnostics. CPU/GPU evaluation shares the same path. This is a bounded baseline, not complete cross-layer/text/3D expressions or dimensional inference. See `EXPRESSIONS.md`. Next: expand stable capability coverage and expression dependency support, then continue native scene/text/GPU work.

### Native geometry increment (0.39.0)

Project-owned cube/sphere/cylinder geometry now creates real 3D instances through Layer menu and `AddPrimitive`. Source geometry settings update shared instances; transforms/materials are per layer. Existing scene depth/camera/render and Item Viewer paths are integrated. Geometry, persistence, undo and order-independent depth tests pass; actual rendered demo inspected. Mesh preview/export remains CPU with flat normals. See `NATIVE-PRIMITIVES.md`. Next native task: editor camera separation/navigation, then shared GPU scene rendering and live extruded text. Native 3D is still incomplete.

### Editor camera increment (0.40.0)

`editor_camera.rs`, `editor_camera_ui.rs`, `four_views.rs`, preview generation handling and named workspaces provide a non-authoring Editor Perspective view with orbit/pan/dolly/frame selected/all. The render camera and exports remain authoritative and unchanged. Tests cover real preview requests, stale rejection, projection, framing, unchanged renders and workspace restoration. Native mouse/trackpad acceptance remains open. See `EDITOR-CAMERA.md`. Next: shared GPU scene rendering, then live 3D text; pilot/active-camera and clipping refinements remain explicit.

### GPU mesh increment (0.41.0)

`gpu_scene.rs` and `shaders/scene.wgsl` rasterize bounded tile-binned mesh groups with shared depth and per-pixel material lighting. `scene3d.rs` supplies exactly the existing camera/world preparation, used by both preview and export. Unsupported groups retain CPU rendering. Buffers are reused and purged without changing authored assets. Real Metal CPU-comparison, independent depth, order, save/reopen and cache tests live in `examples/verify_scene_gpu.rs` and run in the GPU validation suite. See `GPU-SCENE.md`. Next native task: live extruded text; antialiasing, smooth normals, textured shared-depth planes, shadows, PBR and environment remain incomplete.

### Explicit camera authoring (0.42.0)

`scene3d::create_camera/activate_camera`, `editor_camera::create_from_view`, two
Session commands and capability schemas integrate multiple cameras without
replacing old animation. Four-view controls create a camera from the editor view
and choose the rendered camera; the Layer menu adds additional cameras. The
versioned contract caps cameras at 32 and preserves the legacy ensure-camera API.
Tests exercise actual live action dispatch, undo, atomic failure, persistence and
rendered view agreement. This closes a camera-authoring gap needed for scene work;
live text, continuous pilot, clipping and the remaining native renderer work are
still incomplete.

### Live text extrusion baseline (0.43.0)

`text3d.rs`, shared `text::outlined_text`, optional Layer.extrusion, Session command
and capability provide editable text-driven front/back/side geometry. Properties
controls enable depth/side color; the Font panel edits content/typography, preserving
unselected shared instances. Scene rendering, GPU eligibility, selection cages,
persistence and undo are integrated. Known-area/volume, curve, font edit and real
GPU fixtures validate the bounded baseline. Bevels, animated depth, stroke expansion,
complex-script acceptance and rich materials remain incomplete. Next immediate
quality work: antialiasing, then remaining native text/material work.

### 3D edge coverage (0.44.0)

Composition.sceneSamples, the shared command/capability and Composition Settings
expose optional four-sample native 3D coverage. CPU and GPU independently evaluate
depth/shading at four subpixel locations and resolve premultiplied colors; it is
not a blur. Old projects retain one-sample coverage. Half-covered-edge, undo,
persistence and actual GPU text/primitive comparisons are included. CPU memory
cost and remaining renderer quality limitations are documented in
SCENE-ANTIALIASING.md. Next: bevel/material work and the remaining native 3D
roadmap, without claiming the stage or whole program production-complete.

## Native smooth-surface increment (0.45 tested baseline)

`lighting::Surface.smooth`, `primitives::shading_normals`, CPU/WGSL per-corner interpolation, Material inspector and `layer.material` capability provide optional analytic sphere/cylinder shading. Caps/cubes remain sharp; per-instance settings persist. Independent gradient and transaction tests pass. Full regression passed (279 tests) and actual Metal tests passed; native UI is NOT RUN. Imported normals/UVs, PBR, shadows and the wider roadmap remain incomplete. See SMOOTH-PRIMITIVES.md.

## Imported OBJ normal increment (0.46 tested baseline)

`media.rs` now preserves face-corner normals in the existing bounded mesh cache; `scene3d.rs` maps them through the actual affine transform. Material inspector and `layer.material` expose opt-in imported normals. Tests verify corner identities/invalid inputs/persistence/undo; GPU and full regression results are recorded in the handoff. UVs/MTL/textures/PBR remain incomplete; native input acceptance NOT RUN.

## 0.47 imported UV/image material baseline
OBJ UV corners, stable image material references, inspector, validated commands, linear bilinear filtering and CPU scene/export integration implemented. Tests cover sampling/alpha/HDR and persistence/undo. Full validation recorded in handoff. GPU texture sampling remains the next dependency-safe step; do not describe this CPU baseline as GPU accelerated. UV generation/MTL/PBR/shadows remain incomplete.

## 0.48 GPU texture increment
Existing texture data now flows through GPU atlas sampling with shared-item reuse, bounded validation and CPU fallback. Shader semantics match CPU linear/alpha/HDR behavior; six actual-device fixtures exercise the path. Full validation and measured timings recorded in handoff. Native UI/Windows/4K unverified. Persistent GPU texture caching, UV generation/filter modes and full materials/shadows remain outstanding.

## 0.49 texture mapping increment
Clamp/Repeat/Mirror, per-layer UV scale/offset, index-correct CPU/GPU bilinear filtering and inspector/capability/persistence integrated. Focused tests and actual Metal probes pass; final regression evidence in handoff. This completes static address/placement baseline; persistent GPU texture caching, native UVs and mip filtering remain next candidates. Full material/shadow roadmap is incomplete.

## 0.50 texture upload reuse increment

Existing preview/export GPU mesh groups now reuse the last identical texture atlas upload. Exact contents and destination offsets prevent stale placement; replacement buffers and generation-based purge invalidate reuse. Authoritative project/material data is unchanged. CPU atlas planning still runs. Unit and real-GPU fixture evidence lives in GPU-TEXTURE-CACHE.md and NEXT-VERSION-HANDOFF.md. Mip filtering, broader texture/material/lighting work and advanced rendering remain incomplete.

## Native primitive texture increment

Native cubes, spheres and cylinders now enter the same image-material workflow as imported UV meshes. Per-corner deterministic coordinates preserve curved longitude seams, sphere poles and cylinder caps; material commands, live inspector, serialization and feature admission share the existing path. CPU/GPU texture sampling is unchanged. Acceptance: assign chart image, edit mapping, undo/redo, save/reopen, purge and render each primitive with CPU/GPU comparison; portable sample projects. Distance filtering/mipmaps remain the next texture-quality increment, followed by richer materials, lighting and the rest of the native 3D roadmap.

## 0.52 trilinear image filtering

Integrated optional per-material trilinear filtering for imported and native mesh textures. Shared linear-premultiplied area reduction, perspective derivatives, adjacent-level interpolation, image references and cache invalidation serve preview/export. Controls and scripts use the existing Material command, undo and feature-gated serialization. Known-answer checker/alpha fixtures plus CPU/GPU comparison provide acceptance evidence. Isotropic filtering only; anisotropic filtering, persistent CPU mip cache, PBR maps, environment lighting and shadows remain separate work.

## Optional directional fill lighting

The shared composition lighting baseline now supports an optional second directional light with independent color/intensity/direction. The live inspector and capability registry use the ordinary Material transaction, feature-gated save/open and CPU/GPU shader evaluation. Acceptance covers known additive response, backward/disabled fill, undo/redo, invalid-direction rollback, colored/alpha/roughness GPU scenes and exact reopen/purge output. This is still two static shared directions, not arbitrary animated light objects. Native point/spot/area light objects, environment/PBR/shadow work remain on the roadmap.

## Key-light rotation controller

A Layer-menu action creates an authoritative non-rendering 3D null and binds it to key-light direction. Normal rotation keys/gizmos drive the direction at composition time; visibility/trims disable the key contribution. Same-composition unparented binding, idempotent creation, deletion cleanup and undo are validated. Controller time evaluation is distinct from renderable-layer eligibility. This is an animated rotation helper for the existing key, not arbitrary light objects; point/spot lights, keyable intensity/color, shadows and environment remain unfinished.

## 0.55 native lighting increment

`scene_lights.rs`, Layer.light, Session commands/capabilities, Layer menu, Properties/timeline and four-view markers implement up to eight native directional/point lights, animated intensity/RGB/falloff, and bounded opaque hard shadows. CPU and GPU consume the same scene preparation; legacy lighting remains for projects without native lights. Acceptance evidence is in NEXT-VERSION-HANDOFF.md and SCENE-LIGHTS.md. Environment/PBR, transparent/soft shadows, advanced rendering and native input acceptance remain open; do not infer those from the hard-shadow baseline.

## 0.57 VFX increment

Luma Key is integrated in the native effect catalog, animated controls, shared matte inspector, CPU reference and GPU key/matte/composite path. Full validation passes; see LUMA-KEY.md and NEXT-VERSION-HANDOFF.md. Project-open legacy source migration now leaves native light layers untouched, with a regression test. Camera solving backend inspection is recorded in CAMERA-SOLVE-BACKEND-AUDIT.md; no solver is implemented or installed yet.

### Documentation and title workflow increment (0.57-compatible)

Current guides corrected; reusable live title AFP and portable workflow JSON now generated by examples/live_text3d.rs. Existing node editor evaluates the live composition through Viewer and Render. Full CPU and GPU validation passed, including depth-edit propagation, undo and save/reopen/cache clearing. See TITLE-WORKFLOW.md. Native interaction remains unverified. Next smallest increment: tracked-attachment example; general exposed-parameter workflow forms and package dependency manifests are not implemented by this example.

### Tracking Item Viewer integration (0.58)

Tracking controls and image placement are now separate: source image/overlays live in Item Viewer; analysis/settings/bake remain in Tracking. Shared drafts and document transactions retained. Full CPU/GPU suites pass; native input remains NOT RUN while Mac locked. See TRACKING-ITEM-VIEWER.md. Tracked-attachment preset remains next; no camera solver added.

### Tracked attachment and Runtime Manager baseline (0.59)

Real-decoder/analysis attachment AFP and portable composition-reference workflow now generated with measured translation accuracy, correction and repeat-bake checks. Preferences centralizes existing Roto offline package import/unload with process and on-disk availability inspection; it does not implement arbitrary packages. See TRACKED-ATTACHMENT-WORKFLOW.md and RUNTIME-MANAGER.md. Broader VFX native acceptance and multi-backend package management remain incomplete. Next dependency-safe work: close reproduced VFX workflow issues and extend runtime package requirements before speech/assistant; timed node contracts and named variants remain separately unblocked.
## Current priority order — local 1.02.33 (2026-10-01)

The 1.02.33 test app builds, but the full validation gate is not green and the
latest UI has not received artist acceptance. Prioritize:

1. Reproduce and diagnose the intermittent connected-layer Position/Scale
   inspector crash; attach the actual macOS `.ips` or Rust panic report before
   assigning a cause.
2. Resolve the current strict Clippy warning in `src/workflows.rs:1907`, then
   rerun `python3 tools/validate.py` on the frozen checkout.
3. Validate the unified smart viewer, node row selection/reordering/inspector,
   effects controls, and cached playback in the live macOS app.
4. Rebuild/rehearse the local install pathway including its helper payloads;
   current local app build did not include Camera or Roto sandbox helpers.
5. Run current-branch Metal equivalence/performance and representative footage
   acceptance; keep Windows/DX12 status separate.
6. Finish release preparation separately: installer/update acceptance,
   Developer ID signing, notarization, and production feed credentials.

This is the current order, not evidence that those items have been completed.
Older roadmap entries below are historical.
