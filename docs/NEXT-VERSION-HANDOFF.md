## Current status — local source audit (2026-10-03)

`APP_VERSION` remains 1.02.33; GitHub `main` and tag `v0.21.0` remain at the
0.21.0 alpha source baseline. The GitHub Releases API returned no published
release object on 2026-10-03. This checkout has extensive uncommitted source changes. The staged
side-by-side app/PKG is ad-hoc signed and dated 2026-09-30; it was not rebuilt,
installed or launched during the October 3 audit, and its manifest omits the
Camera and Roto sandbox helpers. Local source capabilities must not be reported
as part of that app or release without a fresh build.

`sh tools/cargo.sh test --offline --locked --all-targets` passed (Studio 290
passed / 5 ignored; library 165 passed / 3 ignored; integration targets had no
reported failures). Formatting passed. `python3 tools/validate.py` stopped at
strict Clippy (`nonminimal_bool`, `src/workflows.rs:1907`); GPU, Windows,
release and native artist acceptance were not run. See the
[implementation matrix](IMPLEMENTATION-AUDIT-2026-10-03.md) and
[local implementation status](LOCAL-IMPLEMENTATION-STATUS-1.02.33.md).

The connected-layer transform crash reported by the user has not been
reproduced. The available September 29 macOS reports point to separate app
startup and test-run failures, not the inspector interaction. A fresh `.ips`
capture or panic report from the property edit is needed before attributing a
cause. See [Crash reports](CRASH-REPORTS.md).

The entries below document earlier increments and must not be read as current
validation claims.

## 1.02.8 — playback and camera-tracker entry point (2026-09-24)

The preview could display any completed frame from the current document revision
over the frame at the playhead. That let asynchronous cache-warming work replace
the visible playback frame. Presentation now requires an exact session,
revision, and frame match; other completed frames remain eligible for caching.
Focused regression coverage verifies that adjacent frames and stale revisions
cannot be displayed as the requested frame. Native playback cadence on the
reported 1080p source has not yet been measured in the UI.

The Effects System now includes **Tracking & Stabilization → 3D Camera Tracker**
for selected 2D video layers. Adding it opens the Tracking panel, where analysis
and review remain separate from the rendered effect stack; a pixel-preservation
test verifies the effect does not alter footage. Inspector fields commit their
edits on release or focus loss, without an Apply button. Property edits remain
undoable and drag gestures are grouped.

The local 1.02.8 camera-tracking test app is open on the saved 83.7-second
IMG_7330 review project. The menu path was visible, but disabled while a 3D cube
was selected; enabling and running it on a footage layer was not verified. UI
automation became unresponsive during this project, so live playback smoothness
and effect invocation remain outstanding. `python3 tools/validate.py` passes,
including formatting, strict clippy, the complete offline suite, release build,
reference render comparison, refusal and deterministic-repeat checks. The
stale oversized-key fixture now tests `MAX_KEYS + 1` rather than 4,097. The GPU
validator returned `not_run`: this host process exposed no Metal adapter.
Windows, GPU parity, and artist acceptance remain NOT RUN.

Next: exercise the selected-video effect entry and actual cached playback on a
responsive app session; measure dropped frames on the reported 1920×1080 clip.
Then continue camera-solver correction/ground-plane work. The app can be opened
from `out/prototype/AetherFlow Camera Tracking Test 1.02.8.app` with the saved
project at `out/camera-solve-img7330-full-15fps-seq-0924/IMG_7330-camera-solve-feature-review.afp`.
This is a local evaluation package, not a published release; independent
OpenMVG dependency redistribution review is still pending.

## Camera-solver CPU bring-up — local, not packaged (2026-09-23)

Pinned OpenMVG 2.1 (`01193a245ee3c36458e650b1cf4402caad8983ef`) was fetched
and built for arm64 CPU testing. The adapter now uses the actual seven-stage
v2.1 CLI (image listing, SIFT features, contiguous pair generation, matching,
essential-matrix filtering, the `INCREMENTAL` engine of `openMVG_main_SfM`, and
scene conversion). A previous draft pointed to a nonexistent executable and
used invalid matcher switches; the real integration fixture now guards this.

The local runtime is `.tooling/openmvg-runtime-v2.1`. Set
`AFS_OPENMVG_RUNTIME="$PWD/.tooling/openmvg-runtime-v2.1"` to run the ignored
CPU integration fixture. It reconstructs a known synthetic translating camera
on 8/8 frames with 122 landmarks and independently recomputed reprojection
error of 0.149 px median, 0.423 px p95, 1.142 px maximum. These measure image
reprojection, not camera pose or attachment accuracy.

`python3 tools/validate.py`: PASS after the integration changes; the normal
offline suite, strict clippy, formatting, release CLI build, reference pixels,
invalid-frame refusal and repeat-byte checks passed. The OpenMVG integration
test is opt-in because the local runtime is not part of repository CI. Live
Tracking-panel use, actual video decode-to-solve, camera attachment rendering,
Windows, and runtime relocation/license approval remain NOT RUN.

Next: run an authorized real footage shot through frame extraction and solve,
then add practical solve review/correction and ground-plane/origin controls
before calling the camera tracker artist-complete. Do not redistribute this
Homebrew-linked developer runtime. See [camera-solver status](CAMERA-SOLVING-STATUS.md)
and [OpenMVG local build](OPENMVG-LOCAL-BUILD.md).

## 1.01 — device transport packet contract (2026-09-23)

The scene GPU packet now has a bounded transport contract for transparent
occluders. The established header word keeps opaque triangle count in its low
16 bits and stores transparent count in its high 16 bits. Transparent records
are three padded positions plus `[transmission, red, green, blue]`. WGSL keeps
opaque blocking unchanged and computes a per-channel transport vector for
additional-light shadow rays. The packet can also carry the immutable
pre-group background after the occluder records, and WGSL has bounded bilinear
sampling for screen-space refraction. The CPU renderer remains authoritative
for newly edited transmissive groups until device/CPU image comparisons pass;
this increment does not claim GPU admission or Metal/DX12 parity. Packet
layout and shader contract tests pass.

Full native-host GPU validation completed 2026-09-23 on the Apple M4 Mac mini
through Metal. `python3 tools/validate_gpu.py` passed all 23 validation
commands, including 164 base correctness cases, 41 scene cases, keying,
textures/materials/normal maps, preview quality, and a 60-second soak (3,602
frames, no device errors). The report is `out/gpu/validation-report.json`.
The earlier `not_run` result came from the sandboxed process not seeing Metal;
it was not a hardware limitation. This validates currently admitted GPU paths;
new transmissive groups are still deliberately routed through the CPU renderer
until their own CPU/GPU image comparisons pass.

Next: enable a narrowly scoped accelerated transmissive path only after
CPU/GPU image comparisons pass on a display-capable host. Same-group
refraction, colored area-light shadows and path-traced quality remain outside
this bounded increment.

## 1.00 — colored transparent-shadow transport (2026-09-23)

Newly edited transmissive occluders now carry a bounded linear RGB tint into
the CPU direct-light path. Scalar transmission remains the visibility factor;
the tint is applied per channel after the deterministic hard/soft shadow
transport. The `colored-transparent-shadows.v1` feature is saved with the
material edit, while older projects retain white transport. The device path
still rejects screen refraction and transparent shadows, so no Metal/DX12
coverage is claimed on the current host. Focused scene-light tests, clippy,
formatting and the full offline validation pass.

Next: add an equivalent device-side background/shadow contract, then resume
the true 3D camera-solving workstream. Same-group refraction, colored area-light
shadows and path-traced quality remain outside this bounded increment.

## 0.98 — bounded transmission baseline (2026-09-22)

The renderer now exposes a saved **Transmission** material control (0–1) in
the native 3D material inspector. It is carried through the CPU scene path and
the 72-record GPU scene packet, and blends the authored surface with existing
environment irradiance plus a small reflection contribution. The new
`transmission-material.v1` feature gate, capability schema, serialization,
validation, and `tests/lighting.rs::transmission_is_bounded_versioned_and_persists`
cover the contract. This is an environment-based transmission tint baseline;
it deliberately does not trace through scene geometry, create transparent
shadows, or claim path-traced refraction. The sandboxed host exposes no Metal
adapter, so the GPU verifier is recorded as NOT RUN here; CPU and studio tests
pass.

The next renderer increment is a real screen/scene refraction design with
explicit depth and compositing rules. It remains separate from this bounded
transmission control.

For hands-on inspection, open `out/prototype/transmission-demo/environment-transmission.afp`;
it uses the bundled `environment-hdr.exr` and sets the sphere's transmission
to 0.75. The same two files are copied into the 0.98 app Resources bundle.

## 0.97 — renderer validation and restrained UI pass (2026-09-22)

The latest signed bundle is `out/prototype/AetherFlow Renderer Update 0.97.app`.
The node-graph reference is `out/prototype/displacement-demo/displacement-demo.afp`;
it connects the Texture Maps Height output to Mesh Material and sets a visible
20-unit displacement amount. For a Comp-viewer example, open
`out/prototype/displacement-demo/displacement-composition.afp`; it shows a
height-displaced sphere between the cube and cylinder, with a 2-unit amount.
The 3D text geometry cache is now bounded at 32 entries so concurrent viewer,
render, and test requests do not evict a live outline between reads. This keeps
editable extrusions stable while scrubbing and avoids unnecessary rebuilds.
The full offline all-target suite passes after this fix. The native Metal scene
suite also passes. Smooth and shadow-casting materials use CPU-refined displaced
geometry with the shared GPU rasterizer when available; only device-side height
sampling is limited to the shared flat/no-shadow mapping contract. The explicit
connected Mesh Material displacement fixture was rerun with native host access:
`connected_material_matches_real_gpu` passes with maximum normalized error
0.00004955 and mean absolute error 2.67e-9, including smooth displaced
geometry. The reproducible rendered outputs
are `out/prototype/displacement-demo/displacement-demo.png` (workflow Viewer)
and `out/prototype/displacement-demo/composition.png` (direct Comp viewer).
`examples/augment_displacement_shadow.rs` also generates
`out/prototype/displacement-demo/displacement-shadow-composition.afp`, a
receiver/light fixture for inspecting the displaced mesh in a lit scene.
`examples/compare_displacement_shadow.rs` compares that fixture against the CPU
reference; native Apple M4 Metal reports GPU use, maximum normalized error
`9.79e-7`, and mean absolute error `1.96e-7`.
The signed 0.97 app was reopened against the displacement fixture for visual
inspection. Toolbar icons now use a shared 0.85 scale, and active/selected
surfaces use neutral slate tones; purple remains only on intentionally semantic
legacy accents. The studio target reports 172 passed and 5 ignored tests after
the UI pass. Launch Services can still cache an older bundle registration on
this host, so direct executable launch remains the reliable fallback.
The focused `smooth_height_displacement_matches_reference_and_gpu_paths`
regression confirms that the smooth material renders visibly through both the
CPU reference and accelerated paths.

The material inspector now exposes **Emission color** when Emission is enabled.
It is a linear RGB tint independent of the base color, with a new
`emission-color.v1` feature gate. CPU shading, serialization, capability metadata,
undo, and save/reopen share this field. Colored-emission layers deliberately use
the CPU scene reference until a device-side packet contract is validated; legacy
white emission remains GPU-eligible. `tests/lighting.rs::emission_color_tints_material_output_and_persists_feature`
is the focused regression. Transmission/refraction remains the next renderer
research task; no unsupported transparent-shadow or path-tracing behavior is
claimed.

## 0.96.1 — adaptive height displacement GPU verification (2026-09-22)

Mesh Material accepts a typed Height input and a bounded Displacement amount.
Connected source triangles are refined in UV space before height samples are
applied; one refinement level is the default and a second is used for detailed
maps within a bounded triangle budget. Generated UV corners are used by base,
normal, and scalar map sampling. Smooth materials rebuild normals across
coincident displaced positions without bridging UV or geometric seams. Shared
Material nodes carry the amount, and the source mesh remains unchanged. The full offline validation suite is 388 passed
with 17 ignored; formatting, clippy, deterministic render, invalid-frame, and
repeat-byte checks pass. Bundle: `out/prototype/AetherFlow Adaptive Displacement 0.96.1.app`.

This is bounded CPU/shared geometry refinement. It does not provide continuous
screen-space tessellation and remains limited by the existing scene renderer.
The first GPU packet path now applies height samples and reprojects vertices on
device for shared mappings without smooth normals or shadow casters. Smooth or
shadowed displacement deliberately remains on the CPU reference until its GPU
normal/shadow contracts are validated. The initial sandboxed probe could not
see an adapter, but the same verifier with native host access found Apple M4
Metal and completed successfully. The scene suite, including `ultra64`,
matched the CPU reference within the declared tolerances.

The same build adds **Ultra · 64 samples** to Composition Settings. CPU and WGSL
use the deterministic 8×8 coverage grid, with the existing scene-quality feature
gate and unchanged output dimensions. It is intended for final-quality stills or
short renders; interactive navigation should use Off, Smooth, or Fine.

The capability registry and GPU scene verifier now expose the same 64-sample
contract (`composition.sceneSamples` and `AFS_SCENE_CASE=ultra64`). The verifier
case was run on a real Metal adapter; Windows/DX12 remains NOT RUN.
The CPU text-edge fixture also renders the 8×8 mode and confirms the expected
fractional coverage, persistence, feature gate, and undo behavior.
The real-device material comparison now connects a Height output and nonzero
Displacement and passes on Apple M4 Metal: maximum normalized error 0.00004955
and mean absolute error 2.67e-9. The next renderer boundary is smooth and
shadow-casting displacement parity; Windows/DX12 remains a separate platform
validation task.

## 0.94 — shared 3D Scene node (2026-09-22)

Added a typed Shared 3D Scene node with up to four Geometry/Material pairs. The
workflow compiler creates a nested local composition, materializes each mesh as
a native 3D layer, and exposes that composition through one Image branch. This
uses the existing shared-depth scene renderer instead of compositing separate
flattened images. The source project items stay unchanged. Focused scene render
and full Rust tests pass; clippy and formatting pass. Bundle:
`out/prototype/AetherFlow Shared Scene 0.94.app`.

Current limits: static materials, four pairs, no scene-level animation controls,
and no height/displacement. GPU validation remains unavailable on this host.

## 0.93 — shared Material node (2026-09-22)

Added a reusable typed `Material` node under the Materials library. Mesh Material
now has a Material input and uses the connected node's authored surface settings,
with its existing local controls remaining a backward-compatible fallback. The
shared value is stored in the workflow, survives save/reopen, and does not alter
the source project item. Focused render/source-isolation/persistence regression
passes; the full standard suite is 385 passed with 17 ignored, and clippy and
formatting pass. Packaged bundle:
`out/prototype/AetherFlow Shared Material 0.93.app`.

This is still a one-mesh-to-image boundary. A multi-geometry shared scene node,
shared depth, and height/displacement remain next.

## 0.92 — evaluated texture branches (2026-09-22)

Mesh Material now accepts evaluated Image and texture-map outputs from workflow
branches directly. Effect/composite/generated-image branches are represented by
stable workflow references and evaluated from a bounded render snapshot at the
current time; no intermediate project asset is written and source items remain
unchanged. The result feeds both CPU and Metal material texture paths. See
[Evaluated texture branches](EVALUATED-TEXTURE-BRANCHES.md).

Focused processed-branch regression PASS, including branch isolation and the
no-baked-asset assertion. Full standard validation PASS: 384 passed, 17 ignored;
formatting, clippy, and release build PASS. A real Metal attempt was made, but
this session's host exposed no graphics adapter (`GPU_ERROR: metal found no
adapters`), so GPU validation is NOT RUN rather than a numerical pass. The
direct diagnostic is in `out/prototype/gpu-evaluated-branches-direct.log`.
Launch Services also returned its generic executable error for both the new and
prior bundles; their Mach-O binaries and deep signatures verify. Native open is
therefore NOT RUN in this host.

Limits: this remains one mesh-to-image boundary. There is no shared scene/depth
composition, material chaining, or height/displacement consumer yet, and branch
evaluation has no cross-frame analysis cache. Hands-on artist and Windows tests
remain NOT RUN. No commit, push or publication.

Next: structured shared scene/material connections, then height/displacement.

## 0.91.1 — connected Mesh Material node (2026-09-15)

Node Library → Materials → Mesh Material accepts mesh Geometry, optional base Image,
and Normal/Roughness/Metallic/Occlusion inputs. Its explicit output is a rendered
Image for Viewer/Render. Source mesh and image items stay unchanged; branch-local
material controls and map recipes are rebuilt from the authoritative workflow.
See [Mesh Material node](MESH-MATERIAL-NODE.md) for supported inputs and boundaries.

Focused CPU tests PASS: exact connected Normal/Viewer pixels, branch isolation,
Viewer/Render equality, undo/redo, persistence, cache clearing, wrong-port rejection,
and centered framing. Real GPU verification PASS: maximum normalized error 1.20e-7, mean absolute
9.73e-10. Full standard validation PASS: 383 passed, 17 ignored; full Metal suite PASS.
The explicitly run connected-material GPU test also PASS (not counted as a standard
test). Reports: `out/prototype/material-node-validation-report.json` and
`out/prototype/material-node-gpu-validation-report.json`.
The first candidate moved geometry into the corner; the corrected build retains
Object placement, and a permanent centroid assertion catches the regression.
The initial GPU suite also exposed a diagnostic stdout/JSON formatting issue in
map examples; diagnostics now go to stderr. No numerical tolerances were weakened.

Candidate 0.91 should not be used; corrected signed bundle is
`out/prototype/AetherFlow Mesh Material 0.91.1.app`.
Native Open receipt: `out/prototype/material-node-native-open.json` confirms
Project opened, pending=false. Corrected centered render visually inspected.
Example generator: `sh tools/cargo.sh test --offline --locked --test material_node`.
Project: `out/prototype/material-node/material-node.afp`.
Logs: `material-node-tests-final.log`, `material-node-gpu-final.log`,
`validate-material-node-final.log`, `gpu-material-node-suite-final.log` in `out/prototype`.
Packaging: `python3 tools/package_mesh_material.py`.

Limits: one direct mesh Object, direct image items or one Texture Maps derivation
stage. Transformed image/effect/video branches and material chaining are explicitly
unsupported. Rendering is a one-mesh-to-image boundary; it does not imply shared
3D depth among material-node image branches. Intermediate map evaluation has no
cross-frame cache yet. No model downloads or inference during rendering; selected
generator outputs are durable images. Hands-on artist/Windows tests NOT RUN.

Next: general evaluated texture branches and typed scene/material composition,
then height/displacement. Production HDRI quality remains a separate gap. Captions
remain paused. No commit, push or publication.

## 0.90 — tangent-space normal maps (2026-09-15)

Normal map (+Y) is integrated in mesh material controls, document feature admission,
normal Material commands, CPU shading and Metal shading. Numeric RGB is sampled in
its own atlas entry; UV derivatives preserve handedness and degenerate triangles
fall back to the original normal. See [Normal maps](NORMAL-MAPS.md).

Local signed bundle: `out/prototype/AetherFlow Normal Maps 0.90.app`.
Example: `out/prototype/normal-maps/normal-maps.afp`.
Native open receipt: `out/prototype/normal-maps-native-open.json` (Project opened,
pending=false). Rendered normal-only sphere inspected. Hands-on/Windows NOT RUN.

Focused tests PASS: three independent basis cases; numeric RGB precision and
persistence/undo regression; four actual CPU/Metal render cases, including a
normal-only change assertion and save/reopen/cache clearing. Maximum normalized
GPU difference 0.001190; normal-only absolute maximum 3.59e-6.
Full standard validation PASS: 382 passed, 16 ignored. Full Metal suite PASS.
Ignored tests are not counted as validated. Reports are
`out/prototype/normal-maps-validation-report.json` and
`out/prototype/normal-maps-gpu-validation-report.json`. The map examples passed
separately; the GPU runner now also includes them automatically on future runs.

Commands: `python3 tools/validate.py`; `python3 tools/validate_gpu.py`;
`sh tools/cargo.sh run --release --offline --locked --example normal_maps -- out/prototype/normal-maps`;
`python3 tools/package_normal_maps.py`.
Logs: `out/prototype/validate-normal-maps.log`, `out/prototype/gpu-normal-maps-suite.log`,
`out/prototype/normal-maps-gpu.log`, `out/prototype/normal-maps-document-tests.log`.

Next: Material node connection semantics. Existing workflow compilation is image-
based; geometry ports exist but cannot carry an evaluated material yet. Extend
that path deliberately so connected map pixels reach mesh shading without writing
files or changing authored assets while scrubbing. Direct connections, displacement
and text-region maps remain unfinished. Captions remain paused.

## 0.89 — scalar material maps (2026-09-15)

Roughness, metallic and occlusion map slots are integrated in mesh material controls,
validated document commands, persistence, and both CPU and Metal rendering. Maps
sample numeric red values without color-transfer distortion; opacity is ignored.
Occlusion modulates ambient and diffuse environment illumination only.

Build: `out/prototype/AetherFlow Material Maps 0.89.app` (ad-hoc signed).
Example: `out/prototype/material-maps/material-maps.afp`.
Native Open receipt `out/prototype/material-maps-native-open.json` confirms Project
opened and no pending dialog. The rendered checker sphere was visually inspected;
this is not a hands-on control interaction test. Windows/artist testing NOT RUN.

Validation: focused PNG16 precision/undo/serialization test and the real CPU/Metal
four-case example PASS. Maximum normalized error 0.002731, mean absolute error
1.59e-7. See [Material data maps](MATERIAL-DATA-MAPS.md) for tolerances and limits.
Formatting and all-target clippy PASS. Full standard validation PASS: 379 tests passed, 16 explicitly ignored.
Full Metal GPU suite PASS. Ignored tests are not evidence for this increment.
Reports: `out/prototype/material-maps-validation-report.json` and
`out/prototype/material-maps-gpu-validation-report.json`.
The first regression caught an outdated GPU packet-length expectation (246 words;
new packet is 254). Both exact bounds expectations were updated, not removed.

Commands: `python3 tools/validate.py`; `python3 tools/validate_gpu.py`;
`sh tools/cargo.sh run --release --offline --locked --example material_maps -- out/prototype/material-maps`;
`python3 tools/package_material_maps.py`.
Logs: `out/prototype/validate-material-maps-final.log`,
`out/prototype/gpu-material-maps-suite.log`, `out/prototype/material-maps-gpu.log`.

Next: normal-map tangent frames, followed by direct Material node publication/
connections and height/displacement. These are not completed by these scalar slots.
Generation nodes and Runtime Manager remain available from 0.88. No CEP changes,
model downloads, commit, push or publication in this increment.

## 0.88 — offline Image/HDRI nodes integrated (2026-09-15)

Image Generator and HDRI Generator now appear under the Node Library's Generation
category, with prompt controls, explicit Generate/Cancel, retained result versions,
and Image connections to Viewer/Render/Texture Maps. Runtime Manager lists their
local package, model availability, installed sizes and locations. Saved outputs
are ordinary durable project images; evaluating a graph does not run inference.

Both actual packaged models passed the live-editor handler test, including normal
undo/redo, import and rendering (`out/prototype/generation-live-editor.log`).
Image generation: MPS 256×256/9 steps, 147.75s total; HDRI: CPU 256×128, 13.51s total.
Timing includes startup, hash checks, loading and import. HDRI is explicitly
**internal research only**, limited vocabulary/resolution, not a production HDRI
service. No download feed or per-component package updater is implemented.

Two lifecycle regressions pass: document edits cancel stale jobs, and unfinished
property edits cannot be overwritten on result acceptance. Scratch is removed on
completion/cancellation; saved versions remain. Real generated files also pass
Viewer/Render equality and save/reopen, preserving HDR values through EXR.

Build: `out/prototype/AetherFlow Generation 0.88.app`.
Project: `out/prototype/generation-editor/generation-editor.afp`.
Optional runtime: `out/generation-package`; verified selection saved to the local
application profile, also available through Runtime Manager.
Guide, implementation paths, dependencies, packaging and remaining limits:
[Generation nodes](GENERATION-NODES.md).

Final standard validation: **378 tests PASS**, formatting/all-target lint/release
build and independent/repeat render checks PASS (`python3 tools/validate.py`,
`out/prototype/validate-generation-final.log`). Full Metal suite PASS
(`python3 tools/validate_gpu.py`, `out/prototype/gpu-generation-suite.log`).
Actual models separately executed with
`AETHERFLOW_GENERATION_DEVELOPMENT_ROOT="$PWD" sh tools/cargo.sh test --offline --locked --bin aetherflow-studio generation_ui::tests::real_models_commit_through_live_editor_handlers -- --ignored --exact --nocapture`.
Real bundled app native-open receipt confirms the generated project opened,
without a pending unsaved-change gate (`generation-native-open.json`).
Code/data sections of the signed app match the release binary; signing changes
the Mach-O signature/link-edit data. Hands-on UI acceptance and Windows remain NOT RUN.
Next unfinished integration: a material node and renderer consumption of separate
normal/roughness/metallic/height/occlusion outputs. Captions remain paused.

---

Historical handoffs below retain the evidence from each earlier build.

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

# Animation key commands — 0.75

Twenty more configurable entries: layer and selected-key nudges, property keyframe toggles, Graph Editor toggle and deselection. The library now has 48 entries total. Removed the old arrow path that bypassed panel focus, added correct 3D channel editing, and fixed opening empty compositions through the Example/recovery path. See ANIMATION-SHORTCUTS-075.md for actual units, group-key behavior and limitations.

Final result: **333 tests PASS**, format/lint, release build, independent pixels/repeated renders and full Metal suite PASS.

Commands: `python3 tools/validate.py` (final log `out/prototype/validate-keyframe-shortcuts-final.log`), `python3 tools/validate_gpu.py` (`out/prototype/gpu-keyframe-shortcuts.log`). Package script: `tools/package_animation_keys_update.py`. Native keyboard/Fn/layout acceptance and Windows remain NOT RUN. Existing releases/projects preserved.

# Timeline keyboard library — 0.74

Added sixteen configurable timeline commands, including named keys and Shift/Option bindings: first/last frame, one/ten-frame steps, layer in/out navigation, keyframe navigation, work-area bounds, moving layer bounds to the playhead and trimming bounds. Existing custom letter shortcuts are preserved with defaults for newly introduced commands. Scope is Timeline/Composition/Preview; text fields and dedicated node/source viewers retain their own input. Preferences validates reserved and conflicting keys.

Final validation: **331 tests PASS**, format/lint, release build, independent pixels/repeated render and full Metal suite PASS.

See [keyboard reference and limits](TIMELINE-SHORTCUTS-074.md). Adobe reference was checked directly. Reuses existing clip/work-area edits and normal undo; does not claim full AE compatibility. Commands: `python3 tools/validate.py` and `python3 tools/validate_gpu.py`; final logs `out/prototype/validate-timeline-commands-final.log` and `out/prototype/gpu-timeline-commands.log`. Package script `tools/package_timeline_commands_update.py`. Native keyboard-layout testing and Windows NOT RUN.

# Spatial controls and project commands — 0.73

Main Composition viewer: X/Y/Z move arrows and rotation rings for the selected 3D layer, live asynchronous draft preview, one property edit on release, cancellation on Escape/focus/revision/frame changes. Tilde/backtick maximizes the hovered dockable panel without rewriting workspace preferences; second press restores it. Project context menu adds Make composition from item (one live instance, source size/stored duration). Final-layer deletion is supported; the one-layer minimum and empty-selection panic are fixed.

See [instructions and limits](COMPOSITION-3D-CONTROLS-073.md). Project items have no distinct marked source in/out metadata; creation uses full stored source duration. Untimed items inherit active-comp duration/frame rate. 3D interaction uses XYZ rotation channels and one selected layer, not group transforms or a free-orbit trackball.

Validation result: **329 tests PASS**, format/lint, release build, independent pixel/repeated-render checks and full Metal suite PASS.

Regression coverage: projected-axis release/undo; tilde toggling preserves preferences/document; final native sphere delete/render/reopen/undo; source-preserving composition creation and duration. Initial new tests caught unapplied egui texture deltas in the harness and the real empty-selection panic; both were fixed. Final commands: `python3 tools/validate.py` and `python3 tools/validate_gpu.py`; logs `out/prototype/validate-spatial-project-complete.log` and `out/prototype/gpu-spatial-project-complete.log`. Native new-control acceptance and Windows remain NOT RUN. Package script: `tools/package_spatial_controls_update.py`.

# Node Canvas cache indicator — 0.72.1

Added a thin green frame-cache strip to the Node Canvas scrubber, matching the composition timeline. Dark gaps indicate uncached frames. Scope invalidation runs before drawing; completed frame results request repaint. The orange playhead stays above the cache marks. Shared scrubber behavior remains unchanged for the Item Viewer.

Validation: all 325 tests, format/lint, release build, independent pixels/repeated renders and full Metal suite PASS. Commands: `python3 tools/validate.py` and `python3 tools/validate_gpu.py`; logs `out/prototype/validate-node-cache-strip.log` and `out/prototype/gpu-node-cache-strip.log`. Package: `tools/package_node_cache_strip_update.py`. Native visual acceptance of the new strip and Windows are NOT RUN. Previous caption/cache implementation and user acceptance are recorded below.

# Caption layout and Node Canvas cache — 0.72

Caption layout is integrated with saved tracks and node publication: word wrapping, safe margins, line-count and reading-speed warnings. A bounded 256 MiB visited-frame Node Canvas cache reuses the composition cache implementation and follows edits/workflow changes/global purge. See [artist instructions and limits](CAPTION-LAYOUT-072.md). The user verified the 0.71 interactions on 2026-09-14.

Metal regression suite: **PASS**. Standard validation: **325 tests PASS**, lint/format, release build, independent pixel comparison and repeat render PASS. Commands: `python3 tools/validate.py` (final log `out/prototype/validate-caption-layout-final.log`), `python3 tools/validate_gpu.py` (Metal log `out/prototype/gpu-caption-layout.log`). Caption example generator: `sh tools/cargo.sh test --offline --locked --bin aetherflow-studio generate_caption_demo -- --ignored --exact captions_ui::ui_tests::generate_caption_demo`; PASS, output `out/prototype/caption-layout/captions.afp` and `captions.png`. Rendered image inspected: two lines, centered inside the safe area. No new model/dependency.

Packaged and launched `out/prototype/AetherFlow Caption Layout 0.72.app` using `python3 tools/package_caption_layout_update.py`; signing and strict verification passed. Native accessibility showed the running Node Canvas with **96 cached** frames. Full new caption-control interaction acceptance remains pending; the real egui publication test passed. Windows NOT RUN. Older builds preserved.

Next dependency-safe work: expose caption layout/operations through the capability API and branch-local layout overrides; then broader runtime installation/workflow packages, advanced 3D and camera solving. Existing long-form language quality and Windows acceptance remain open. Automatic full-range Node Canvas pre-render is not implemented.

# Timeline and viewer update — 0.71

Timeline bars support click/Shift-click selection and empty-space marquee without moving the playhead. Item and Node Canvas viewers have bottom scrub strips with visible playheads. The 3D switch is visible beside layer visibility. All 323 standard Rust tests, lint/format, release build, independent pixel checks and the full Metal suite passed. Includes the 0.70 Runtime Manager, toolbar, text extrusion and wire-selection changes; native Runtime Manager/toolbar visual checks passed in 0.70. See [details](TIMELINE-VIEWERS-071.md). User verified the latest interaction changes on 2026-09-14. Windows remains NOT RUN.

# Editor interaction update — 0.70

Text now uses the timeline cube switch for live 3D extrusion; other visual layers retain their 3D-plane behavior. Workflow wires support click/Shift-click, marquee selection and undoable Delete. Rectangle/Ellipse are selection-aware mask/shape tools; Text and Roto Brush were reordered. Runtime Manager follows the read-only CEP summary/search/component-card reference. All 321 standard tests and the full Metal suite passed. See [details and limitations](EDITOR-REFINEMENTS-070.md). Native visual review pending.

# Caption workflow nodes — 0.69

Caption Source → Caption Style → Publish Captions is integrated with live saved references, branch-local typography and explicit undoable publication. All 319 standard Rust tests and the full Metal suite passed; the connected English/Spanish generator also passed, including the real egui Publish button, undo, rendered outputs and save/reopen. Native launch, Window → Node Editor and the visible categorized caption modules were smoke-tested. Full pointer-driven caption publication remains pending; the real egui publication harness passed. See [Caption nodes](CAPTION-NODES.md). Next: caption capability coverage and reading/layout diagnostics.

## Offline speech and caption languages — 0.68

The caption panel now runs bundled offline Whisper Tiny transcription and separate English→Spanish OPUS translation. Source ranges and destination offsets are explicit. Results are reviewed before one atomic edit; corrected source cues and saved language versions survive switching/reopen, while publication remains an explicit protected text-layer update. Runtime Manager exposes language package/model details. Native AVFoundation PCM extraction preserves source PTS; no PyAV/GPL codecs are shipped in the language package. Exact model pins, notices and the small upstream lazy-import patch are recorded under native/language.

Real packaged inference, native WAV trim, delayed AAC/MOV timing, worker cancellation, stale proposals, synthetic egui review, publication, undo and rendered reopen checks pass. Speech fixture: all 11 words recovered; one-second delayed MOV first word 980 ms after reducing excessive VAD silence padding. Full standard and Metal GPU regressions pass; final logs are validate-language.log and gpu-language.log. See LANGUAGE-WORKFLOWS.md for commands and precise limits. Native menu/component/control smoke testing passed in 0.68; full hands-on inference and Windows remain NOT RUN. 0.68.1 corrects the model-storage summary, adds manager scrolling and uses the existing compact parameter fields. Next unblocked task: typed caption/text/style graph integration and explicit composition publication. Larger language-pair installation and caption layout constraints remain open, as do later 3D/camera-solving/assistant stages.

## Editable caption publication — 0.67

Window → Captions imports/edits plain-text SRT, stores composition-relative rational cue times, styles and explicitly publishes ordinary live text layers. Repeat publication preserves layer IDs; manual edits are refused unless explicitly replaced. Undo is one document transaction; saved cue data and publication ownership survive reopen. Source fingerprint comparison permits collected artwork relocation. Caption output renders through normal text layers and SRT sidecars export explicitly. No automatic transcription, translation or graph caption nodes claimed. See CAPTIONS.md for limits and exact commands.

Validation: core parser, actual egui Publish action, two-cue output boundaries, no duplicates, correction/conflict, relocation, undo/reopen tests. Original example captions.srt and explicit generator create caption-demo/captions.afp + PNG; image inspected. Full final logs: validate-captions-final.log, gpu-captions-final.log. Next dependency-safe language increment: caption/text/style graph contracts and explicit composition-output bindings, followed by managed transcription backend after license/packaging audit. Native acceptance remains pending.

## Workspace/runtime interface and marquee — 0.66

Node Canvas now has background marquee, Shift/Command add, Alt subtract, Escape restore, and Select All without document history edits. Runtime Manager adopts summary/component organization from read-only CEP reference, has a Window-menu entry, and retains only supported SAM operations. Saved Workspaces already provided creation/restore/rename/delete; Update now replaces an existing saved layout with the current arrangement. Validation logs: `validate-workspace-runtime.log`, `gpu-workspace-runtime.log`. Native acceptance remains pending while locked.

Roadmap audit: timed picture/audio sequencing and transitions are delivered baselines, not wholly missing. Next broad stage is editable captions/localization; managed transcription, translation, idempotent publication and approved variants remain unimplemented. Caption integration paths inspected: text::TextSource, authoring::build_text, font_panel::update_layer_text, existing rational LayerTiming and atomic document replacement. No caption code or models added in this increment.

## Node Canvas multi-selection — 0.65

Shift/Command-click selects multiple workflow-local instances. Drag translates the group in one transaction, Escape cancels, and Delete in the viewer removes the selected instances without modifying Project items. Individual bounds remain visible; scale/rotation/anchor handles are single-instance only. Synthetic pointer, undo, source-preservation, delete, and rendered save/reopen checks are in canvas_tests. Validation logs: `validate-node-multiselect.log`, `gpu-node-multiselect.log` in out/prototype. Package script: `tools/package_node_selection_update.py`. Native acceptance remains pending (Mac locked). Next: marquee selection/group transform tools and workflow-local timing; those remain incomplete.

## Expression editing follow-up — 0.64.3

Reproduced and fixed Escape leaving uncommitted inline formula text. Added local rejection diagnostics and readable channel labels. Extended the real egui interaction test with Enter, invalid syntax/refusal, Escape, and undo-driven draft refresh. Full logs: `validate-expression-editing.log` and `gpu-expression-editing.log` in out/prototype. Package: `tools/package_expression_editing_update.py`. Native UI inspection was blocked by the locked Mac; no native acceptance claimed. Next unblocked broader work remains node-local animation/multi-selection and caption contracts; no claim that those are implemented.

## Inline transform expressions — 0.64.2

Properties and expanded Timeline channels now expose inline ƒx controls for Position X/Y, Scale X/Y, Rotation and Opacity. Toggle creates/bypasses a formula, Enter or ✓ applies through the existing command system, and × removes it while retaining keyframes. An egui interaction test covers actual toggle/text entry/apply/bypass and undo. Results: `out/prototype/validate-inline-expressions.log`, `out/prototype/gpu-inline-expressions.log`. Native interaction acceptance remains pending. Includes the 0.64.1 navigation/menu fixes below.

## Node navigation/menu patch — 0.64.1

Space is reserved for navigation over Node Editor and Node Canvas Viewer; Timeline playback remains unchanged there. The Layer menu is grouped under Create, Edit, and View. 310 standard tests passed; GPU results are in `out/prototype/gpu-node-navigation.log`. See `NODE-NAVIGATION-UPDATE.md`. Native gesture acceptance remains pending. Inline numeric-field expressions are the next requested UI topic; the spoken example was incomplete.

# Node Canvas baseline — 0.64

- Workflow-local Instance offset/transform/opacity data; Layer Stack and Composition nodes compile through the established composition/node renderer. New internal passthrough preserves a single renderer output. Original assets/compositions are unchanged; workflow serialization/presets retain local values.
- Separate dockable Node Canvas Viewer follows active workflow and automatically renders its Viewer node. Image requests are bounded, revision/scene checked, and slow silent playback accepts completed frames from the same scene. Fit/wheel/pan/frame navigation, source-bound picking, movement, uniform scale, rotation and anchor handles implemented. Translation commits once and undo restores source-preserving state in an actual egui pointer test. Multi-item insertion and Viewer deletion protection covered there too.
- Project drops create Object instances; library has collapsible Inputs/Layers/Compositing/Sequencing/Effects/Outputs. Composition node edits workflow output settings. Viewer delete/second creation blocked for new workflows. Legacy extra Viewers retained, first displayed; no destructive migration. See NODE-CANVAS.md for gaps including multi-object selection, node keyframes/timeline, distorted-pixel picking and native acceptance.
- Initial regression found missing transform feature declaration and a default floating-viewer overlap; both fixed. Older library deletion test updated to assert the new retained Viewer invariant instead of an empty graph. Final standard validation PASS: 309 tests, lint/release/image gates in validate-node-canvas-complete.log. Final docking tests PASS in node-canvas-final-docking.log. GPU PASS in gpu-node-canvas.log. New example node_canvas.rs checks Viewer/Render pixel equality, local edit/reopen and produces collected AFP/PNG (node-canvas-example.log). PNG inspected. Native mouse/Windows NOT RUN.
- Local instance settings also propagate through Sequence sources, including opacity under overlap ramps. Viewer picking follows connected stack order and skips inactive sequence segments. New viewer initially docks with Composition when node authoring opens; ordinary workspace remains unchanged until then.
- Package script tools/package_node_canvas_update.py prepares separate 0.64 with example and guide after validation. No publication. Next: artist acceptance of scale/rotation/anchor/picking and workflow-local animation/timing; broader roadmap remains incomplete.

# Sequence overlap fades — 0.63

- Added shared overlap_frames (default zero), validation against half the shortest segment, ordinary opacity-key picture fades and outgoing audio envelopes. Sequence duration subtracts overlaps; source trims preserved. Transparent images use opacity-over, not full-RGBA interpolation. Direct-output audio limitation retained. Original sources are unchanged.
- Expected midpoint pixels, persistence, excessive overlap rejection PASS in workflow tests. Generated two-branch example has 12-frame overlaps and 60-frame output; save/reopen/render checks PASS in sequence-transition-example.log. Standard 307 tests/lint/release/image gates PASS (validate-transitions.log). GPU suite PASS (gpu-transitions.log). Native interaction and Windows NOT RUN.
- Actual 12-second H.264 and ProRes4444 crossfade exports pass RMS tolerance 0.005, peak <0.22, duration within 0.05 seconds and sample count within 2048 of576000. A peak near0.396 at incoming start was found despite average RMS passing; initializing gain at output time zero fixed it. Linear ramps use authored breakpoints; nonlinear/stacked curves retain frame sampling. Final native helper rebuilt and hard-cut/planner regressions rerun. See transition-audio-export.json and transition-hard-cut-regression.json. This is duration/gain testing, not long-form content lip-sync acceptance.
- Package script tools/package_transitions_update.py preserves older apps and collects Sequence Transition example. Guide SEQUENCE-TRANSITIONS.md. Signing/process evidence in transitions-update-validation.json. Next: native acceptance and broader audiovisual content fixtures, then caption/transcription contracts and managed backend integration. No publication.

# Sequence audio baseline — 0.62

- Opt-in source audio on Sequence nodes, default muted for old projects. Direct Viewer/Render connection required; intervening image processing explicitly rejected. Compiled composition-ID/layer-ID routing excludes duplicate graph input instances. Settings and captured routing persist without altering original sources. See SEQUENCE-AUDIO.md for boundaries.
- Fixed native mixer hard-cut ramp defect: right-open source end was sampled as zero and faded the last frame interval. Clamp ramp to inserted range and sample interior right limit. Native synthetic encode/decode tests PASS for H.264 and ProRes4444, 96,000 samples each; RMS 0.223572154 and 0.223599148 versus expected 0.223606798 (tolerance 0.012). Initial H.264 failure 0.129101988 retained in guide; no claim of general audio quality or artist acceptance.
- python3 tools/validate.py PASS (validate-sequence-audio.log), 307 tests, release/lint/image gates. python3 tools/validate_gpu.py PASS (gpu-sequence-audio.log). Final workflow regressions PASS after test-only unsupported-branch assertion (sequence-audio-final-workflows.log). Native helper rebuilt; check_sequence_audio.py and check_sequence_audio_export.py PASS. Native UI/Windows NOT RUN.
- tools/package_sequence_audio_update.py prepares a separate signed 0.62 bundle, preserving older apps. Package/process evidence in sequence-audio-update-validation.json. No publication. Next: transitions and broader AV synchronization/artist fixtures; caption work remains later. No work claimed beyond current execution.

# Picture Sequence baseline — 0.61

- Added typed Segment trim/length ticks and Picture Sequence node to existing workflow library/Inspector, compiled into normal nested composition instances and layer timing. Direct project references, hard cuts and centered native-size pictures only. Picture-only label explicitly excludes audio assembly and transitions. Existing workflow transactions/presets and Render Queue capture semantics retained. No new renderer/dependency.
- New workflow regressions PASS: six total, including exact cut pixels, trim mapping, immutable snapshots, save/reopen, source overrun rejection and different frame-rate composition sampling in out-of-order requests. Generator examples/picture_sequence.rs PASS: shared body to frame 47 and distinct end cards from frame 48; collected AFP and PNGs in out/prototype/picture-sequence. Frame 47 visually inspected.
- Initial full standard and GPU checks PASS in validate-picture-sequence.log and gpu-picture-sequence.log. Final standard rerun after explicit picture-only audio policy PASS: 307 tests, lint/release/image checks in validate-picture-sequence-final.log. Native movie helper rebuilt and tools/check_sequence_audio.py PASS: nested source trim, picture-only suppression and unrelated composition preservation. No encoded-audio quality claim; audio assembly intentionally not offered. Native gestures/Windows NOT RUN.
- Packaging script tools/package_sequence_update.py creates a separate signed build, collecting the example and guides. Process/hash checks are recorded in picture-sequence-update-validation.json.
- Next: audio-aware sequence contract and queue integration. This increment does not complete the audiovisual sequencer, approved variants or captions.

# Named batch outputs and model copies — 0.60

- Workflow menu → Queue all Render outputs prepares each named output from the same captured editor revision, validates the entire batch before queue mutation, preserves the open composition and rejects existing destinations. Uses normal Render Queue codecs and cancellation. Source edits affect newly queued batches, not queued snapshots. This is a same-time branch baseline; timed sequencing, audio transitions, CTA assembly and pinned approvals remain open.
- Preferences → Runtime Manager lists actual installed model copies, disk size and resolution precedence. Remove imported copy deletes only the personal checkpoint, refuses symlinks/busy runtime and preserves bundled copies and saved mattes. This filesystem action is not document undo. Still Roto/SAM only; no additional model downloaded or installed.
- New examples/named_outputs.rs produces a portable Shared Master composition and Original/Inverted Render branches. Exact rendered/reopened pixels checked. A real editor queue regression exports two jobs and compares decoded PNG pixels against captured documents; broken branches/collisions leave the queue unchanged. Temporary model-copy tests check fallback and unrelated-file preservation.
- python3 tools/validate.py PASS: 305 standard tests, lint, release build and image checks (out/prototype/validate-batch-manager.log). python3 tools/validate_gpu.py PASS (gpu-batch-manager.log). Final all-target clippy PASS (batch-manager-final-lint.log). Additional actual queue render test PASS (batch-queue-render-test.log). Explicit ignored offline model-import test PASS (model-copies-native-import.log), using isolated temporary installation. Native gestures and Windows NOT RUN; Mac locked. No runtime inference algorithm change.
- Package: tools/package_batch_outputs_update.py creates a separate signed 0.60 bundle, preserving older apps; named-output and existing title/tracking examples collected. See BATCH-OUTPUTS.md, RUNTIME-MANAGER.md and TEST-SESSION-060.md. Packaging and launch verification recorded in batch-outputs-update-validation.json. No publication.
- Next executable feature: typed timed-segment contracts and a validated shared-body/CTA sequence with audio policy, followed by named variant queue integration. General model catalog/backends require independently audited real packages; controls must not imply those exist.

# VFX validation refresh after 0.59

- Ran real installed Roto model on both native fixtures, not only ignored-test compilation. Photographic correction/propagation/Freeze/undo/collect workflow PASS. Old textured fixture assumed incomplete refinement and initially failed when eight mattes were produced. Replaced that assumption with independent square-motion silhouette/interior/leakage bounds and retained explicit incomplete-Freeze rejection. Final textured native run PASS; no engine code change.
- Frozen export in separate process with no adjacent runtime PASS, frame 7 exact decoded pixels. Real GPU Chroma regression PASS. Existing isolated offline model import/corruption test PASS. See VFX-059-VALIDATION.md for commands, timing, limits and the retained initial failure.
- Standard validation exposed timestamp-only temporary-directory collision risk in parallel recovery tests (cleanup/read errors). Added atomic serial and exclusive create_dir in tests/recovery.rs; unchanged recovery assertions passed five consecutive targeted reruns. Final standard validation PASS (302 tests) and GPU suite PASS in validate-vfx-fixed.log and gpu-vfx-final.log; structured log-hashed evidence in vfx-059-evidence.json.
- Updated tests/roto_native.rs, tests/recovery.rs and local evidence docs only; current app remains 0.59. Native interaction is still unverified. Next: broader runtime package contracts/status and focused remaining artist acceptance before timed variants; no claim of general multi-model or complete VFX production validation.

# Tracked attachment and Runtime Manager baseline — 0.59

- examples/tracked_attachment.rs uses the existing self-authored plate generator, native movie decoder and real ZNCC analysis. Generates portable AFP, media, correction anchor, baked target and Viewer/Render workflow JSON. Explicit checks cover all 24 initial frames, known source motion, target offset, preservation before correction frame, repeat bake equality, normal ReplaceDocument undo, durable samples after reopen/cache purge and three output frames. No simulated tracks/model added.
- Measured Apple M4 fixture: 24/24 initial valid samples, median source error 0.06035 pixels, p95 0.09044, analysis including decode ~3478 ms. Clean translation fixture only, no occlusion/false-acceptance benchmark claim. out/prototype/tracked-attachment.log; frame 23 visually inspected. Example helper lookup initially failed; placing existing afs-movie beside example fixed development execution. Packaged app already uses this convention.
- Preferences → Runtime Manager now exposes Roto runtime/model availability and actual nonblocking process status. Existing offline verified package import/unload shared with Roto Advanced controls. Inspection does not start a job or alter document state (new UI regression). Status does not certify integrity/model residency. General model catalog, alternate runtimes, removal/version switching and memory accounting remain open. No new model/runtime installed during this increment.
- python3 tools/validate.py PASS, 302 tests (out/prototype/validate-runtime-baseline.log). Final example renders PASS; full GPU suite PASS in out/prototype/gpu-runtime-baseline.log. Native mouse/install/unload acceptance and Windows NOT RUN. Existing Roto native inference acceptance is not rerun or claimed by this change.
- Package script tools/package_runtime_manager_update.py preserves 0.58 and collects the new example. Signed 0.59 bundle launched, PID 43934 observed; all signed executable hashes match. Bundled frames 0/12/23 match originals exactly (tracked-attachment-portability.json). Instructions: TRACKED-ATTACHMENT-WORKFLOW.md and RUNTIME-MANAGER.md. Broader VFX acceptance, timed sequencing/variants, captions, advanced native 3D and camera solving remain on the roadmap; no publication.

# Tracking Item Viewer integration — 0.58

- Tracking panel now holds settings/analysis/bake controls only. New tracker completion opens the Item Viewer; existing trackers use Open in Item Viewer. Item view shows the existing oriented source decoder, draggable boxes/attachment, trajectories and a composition-frame scrubber using existing trim mapping. Return to source and normal item/layer opening leave tracking mode.
- Shared revision/frame-tagged draft and document corrections retained; no tracking algorithm or project schema change. Draft invalidation cancels in-progress drags; changing tracker clears stale overlay eligibility. Panels do not own independent creative copies.
- Actual Item Viewer gesture regression passes, including one undo, attachment preservation, settings-panel absence of a canvas and exiting to source. Stale analysis tests retained. Initial compile-context argument and test texture-delta cleanup errors fixed. Full CPU validation PASS: out/prototype/validate-tracking-item.log; focused tests 2 PASS in tracking-item-final-tests.log. Full GPU validation PASS: out/prototype/gpu-tracking-item.log. Native gestures NOT RUN: fresh CUA inspection found Mac locked. Packaging evidence in tracking-viewer-update-validation.json.
- Artist guide: TRACKING-ITEM-VIEWER.md. Package script: tools/package_tracking_viewer_update.py, preserves 0.57. Separate signed 0.58 app launched with existing tracking demo, PID 41021 observed; signed executable hashes verified. Next: tracked-attachment reusable workflow and targeted VFX acceptance; this does not implement 3D camera solving.

# Resumable handoff — documentation and title workflow increment

- Historical entry: corrected the then-current guide discovery, project extension, camera and animated-effect descriptions. README distinguished local 0.57 from the 0.21.0 source snapshot; historical feature documents remain linked. New TITLE-WORKFLOW.md provided artist steps and exact limits. Relative effort order is recorded in NEXT-VERSION-ROADMAP.md.
- Extended existing examples/live_text3d.rs, not a second title implementation: generated AFP contains a live Composition Input feeding Viewer and Render, plus a portable workflow JSON accepted by existing Load preset. Font/text/depth remain editable through existing panels. No new interpreter, model, schema or app binary needed. A preset alone references a composition; the AFP supplies the complete title and outline assets.
- Generator checks unique relink, both output renders, live extrusion edit propagation, undo restoration and exact save/reopen/cache purge. Real Metal title result: zero silhouette disagreement, maximum RGBA error 3.5763e-7. PNG visually inspected. Existing 0.57 app opened with out/gpu/live-text3d/live-title.afp; native gestures NOT RUN.
- Full CPU checks completed successfully (out/prototype/validate-title-workflow.log); focused final example lint/format PASS. Full GPU suite PASS (out/prototype/gpu-title-workflow.log), including the final live edit and undo checks. Updated local guide links verified. No publication or signed-bundle modification.
- Next: reusable tracked-attachment example and targeted artist-workflow fixes. General workflow packaging/exposed parameter forms, variants and caption presets remain incomplete; this increment does not claim them.

# Resumable handoff — 0.57 Luma Key and project-opening fix

- Native luma_key effect in Keying catalog, scene-linear luminance range/softness/invert, existing keyframe controls and grouped refinement/mix. Shared Key Matte inspector retains its legacy panel identity; display is diagnostic-only. CPU reference and resident GPU pipeline share shaping/morphology/feather/premultiplied alpha contracts. No new dependency or model.
- Found and fixed source materialization trying to create a solid asset for a native light on project open. editor::materialize_sources now preserves light layers, with a permanent regression test. This fixes an integration gap not covered by the previous headless save/reopen checks; native mouse acceptance is still NOT RUN.
- `python3 tools/validate.py`: PASS, 301 tests / 11 ignored, clippy, release and deterministic images (`out/prototype/validate-luma.log`). Early test fixtures were corrected to use the actual ReplaceDocument effect edit route and required color-effects.v1 gate. `sh tools/cargo.sh test --release --offline --locked --test chroma -- --ignored`: PASS, 1 real GPU regression (`out/prototype/chroma-regression-after-luma.log`).
- `python3 tools/validate_gpu.py`: PASS, now permanently includes verify_luma alongside scene/environment/textures/live text/compositor/soak (`out/prototype/gpu-luma-final.log`). Release GPU hash verified against report. Four Luma cases: maximum RGBA difference 1.669e-6 (tolerance 5e-5), incoming alpha preserved; black/white/red composition comparisons pass. Normal render, exact save/reopen/cache purge and generated demo pass. Environment tests remain passing. PNG results visually inspected. No per-resolution Luma throughput/memory benchmark claim.
- Package script tools/package_luma_update.py creates separate 0.57 with collected Luma/EXR environment examples and documentation. Older app sessions preserved. Detailed launch/portability evidence goes in out/prototype/luma-key-update-validation.json and luma-portability.json. Documentation is local, not published; no commit/push/release performed.
- Next work: real camera-solving backend selection and relocated native packaging, then shot-to-camera/attachment acceptance. CAMERA-SOLVE-BACKEND-AUDIT.md records candidate inspection only; no backend installed, exact license audit incomplete. Timed graph contracts/sequencing remain independently unblocked. Advanced 3D, captions, Runtime Manager and assistant remain incomplete in the consolidated roadmap. Native input blocked by locked Mac; Windows/4K NOT RUN. No background work is claimed.

# Resumable handoff — 0.56 diffuse environment lighting

- Optional Light.environment image/intensity/yaw, environment-lighting.v1, existing Material transaction/capability/inspector. Source panorama is integrated into 9 diffuse SH coefficients using bounded 2048-sample quadrature and existing linear/HDR decode. CPU/GPU receive identical coefficients. Alpha and positive HDR retained, no reflection/PBR claim. No dependencies or model downloads.
- Reconciled roadmap: current stage summary now precedes the clearly historical initial audit. Older first-material notes explicitly point to current additions. Documentation remains local, not published.
- `sh tools/cargo.sh test --offline --locked --test environment`: 2 PASS. `python3 tools/validate.py`: PASS, 298 tests / 11 ignored, lint/release/deterministic image gates (`out/prototype/validate-environment.log`). `python3 tools/validate_gpu.py`: PASS (`out/prototype/gpu-environment-final.log`), release binary hash verified against report. Five environment fixtures include normal output, HDR >1, yaw, bypass, exact save/reopen/cache purge; maximum channel error 4.769e-7, zero coverage disagreement. Gradient/yaw images inspected. Native mouse, Windows and 4K NOT RUN. Per-stage environment memory/cold-decode benchmarks not measured; total scene timings in out/gpu/mesh-scenes/report.json.
- Packaging: tools/package_environment_update.py builds a separate 0.56 bundle including five collected EXR examples and preserves 0.55. No publication. Native acceptance remains open while desktop locked.
- Next executable phase: Luma Key through existing effect/refinement/GPU/animation pipeline; advanced native 3D remains on roadmap (PBR/environment reflections, soft/transparent shadows, hierarchy, bevels and higher-quality rendering).

# Resumable next-version handoff — 0.55.0 native scene lighting

- New `scene_lights.rs`, durable Layer.light / scene-lights.v1, AddSceneLight and LightSettings commands/capabilities. Layer menu creates directional/point lights; Properties and timeline edit/key intensity, RGB and reference falloff distance; standard XYZ controls and four-view markers position/rotate lights. History labels and atomic revision checks retained.
- Shared CPU/GPU preparation resolves up to eight active light layers. Native light presence replaces legacy direct key/fill, preserving ambient/emission and untouched older projects. Point falloff is bounded inverse-square; no photometric/PBR claim. Optional hard shadows collect up to 4096 opaque untextured triangles before camera clipping; same contiguous 3D group only. Explicit bounds errors, no silent caster dropping. No dependency/model change.
- Initial compile error in light setter fixed. Initial buffer-header regression expected the old 92-word packet; updated to the actual 192-word contract. Initial shadow comparison found CPU shared-edge cracks exposing back faces. Both raster paths now use a small barycentric edge tolerance, with the same acceptance thresholds retained. Isolated real Metal shadow fixture then passed: max 3.577e-7, zero coverage disagreement, warm total render 11.6–12.9 ms at 640×360; CPU 395.6 ms. This is a synthetic fixture, not a maximum-scene performance promise.
- Focused tests: `sh tools/cargo.sh test --offline --locked --test scene_lights`: 3 PASS (known falloff/occlusion, durable animation/undo/visibility/stale edit, rotation/limits).
- `python3 tools/validate.py`: PASS, 296 tests / 11 ignored, lint, release build and deterministic render gates (`out/prototype/validate-scene-lights-verified.log`). Final all-target clippy also PASS after adding the point-shadow example (`out/prototype/scene-lights-final-lint.log`). `python3 tools/validate_gpu.py`: PASS including six native-light cases, legacy scene/texture/live-text cases and soak (`out/prototype/gpu-scene-lights-final.log`). Final release afs-gpu hash matches the report: 384940d05f85c5f02b6d1d9c355aec086bc3dd91d52107900f2116bba3c43d26.
- Actual Apple M4 / 32 GiB / Metal: six new 640×360 cases have zero coverage disagreement and maximum channel error <=4.054e-6. Warm total scene render (planning/upload/readback included): point 2.02–2.38 ms, directional 1.86–1.90 ms, directional shadow 11.86–12.45 ms, point shadow 8.57–9.80 ms. CPU shadow fixtures 358–371 ms. Directional bypass comparison darkens 5054 pixels; geometry-change/cache restoration and exact save/reopen/purge checks PASS. Shadow PNGs visually inspected. No decode cost in these synthetic geometry scenes; per-stage lighting memory/time, 1080p native-shadow stress and maximum-bound performance NOT MEASURED. Reproducible generator: `examples/verify_scene_gpu.rs`.
- Packaged and signature-verified 0.55 app launched with native-shadow.afp, PID 15367 observed. Bundled frames 0/24 match the original exactly and animation changes output. Earlier sessions preserved. Packaging/launch verification recorded separately in `out/prototype/scene-lighting-update-validation.json` and `out/prototype/scene-lighting-portability.json`; see tools/package_scene_lighting_update.py. Separate app preserves earlier builds; no publication.
- Native interaction NOT RUN: fresh CUA inspection returned Mac locked. Windows and 4K NOT RUN; existing 3D path has a 2,073,600-pixel limit. Soft/transparent shadows, textured casters, environment/PBR/reflections, parenting light layers and advanced rendering remain open. See SCENE-LIGHTS.md for artist steps and actual limits.

# Resumable next-version handoff — 0.54.0 key-light controller

- New AddLightController command, capability and Layer menu create/select a non-rendering 3D null bound via optional Light.controller. Existing material inspector can change/clear the reference. Null rotations use normal objectRotation Track/Property editing; position/scale do not influence direction. Unsupported parenting is explicitly rejected. Deletion pruning clears binding; undo restores it.
- `lighting::at_time` resolves key direction from the controller at composition time. `evaluate::layer_enabled` separates visibility/range from renderability so non-rendering helpers can drive the light. GPU eligibility permits null helpers while geometry skips them. No change to shader/scene packet format.
- Early test used Channels (2D-only); corrected to the UI's editor::property track path. Then the test caught null renderability suppressing controller evaluation; fixed by the visibility/range distinction above. Focused tests passed including creation reuse, rotation, hidden state, deletion, save/parse, feature refusal and undo/redo.
- `python3 tools/validate.py`: verified final PASS, 293 tests/11 ignored, lint/release/deterministic render (`out/prototype/validate-light-controller-verified.log`). `python3 tools/validate_gpu.py`: PASS with final binary hash verified, controller/key/fill/texture/live text/compositor and soak cases retained. Controller max error 4.769e-7, zero coverage disagreement; exact reopen/purge. Logs: `out/prototype/gpu-light-controller-final.log`; before/after PNGs visually inspected.
- `python3 tools/package_light_controller_update.py`: PASS, separate signed 0.54 app launched. Bundled frames 0/24 match the originals exactly and differ from each other as expected (`out/prototype/controller-portability.json`). Earlier sessions preserved.
- Limits: key rotation helper only, not arbitrary scene light objects; no animated color/intensity, point lights, shadows or environment added. Native input/Windows/4K NOT RUN. Last native UI inspection found a locked Mac. No new dependency or publication.

# Resumable next-version handoff — 0.53.0 directional fill

- `lighting::Directional`, optional `Light.fill` and `fill-light.v1` extend shared composition lighting through the normal Material command/capability and compact inspector section. Default absent, bounded nonzero direction, intensity and linear color; invalid edits roll back. No parallel UI state.
- CPU and WGSL add a second conventional diffuse/specular contribution without repeating ambient/emission. Scene packets now 92 words, same coverage/alpha/texture code. No shadow, PBR or animated light-object claim.
- Independent tests check additive color, opposite/disabled fill, serialization, feature refusal, invalid edits and undo/redo. `python3 tools/validate.py` final PASS: 292 tests/11 ignored, lint/build/deterministic PNG gates. An initial needless-range-loop lint error was corrected; no skipped/removed tests. Log: `out/prototype/validate-fill-light-final.log`.
- `verify_scene_gpu` adds fill-cool/only/alpha/roughness-one and native example projects, including exact normal render versus reopen/purge. `python3 tools/validate_gpu.py`: final PASS with release binary hash verified, including texture cases, live text, compositor and soak. First fixture incorrectly selected a 2D background for smooth shading; corrected selection to native primitives, without changing validation. Final example lint PASS. Log: `out/prototype/gpu-fill-light-final.log`; fill max channel error below 5.812e-6, zero coverage disagreements. Cool/fill-only PNGs inspected.
- `python3 tools/package_fill_light_update.py`: PASS; separate signed 0.53 app launched. Four bundled light projects render exact original decoded pixels (`out/prototype/fill-portability.json`). Earlier sessions preserved; native interaction NOT RUN.
- Next: scene light objects and richer material/environment work; two static shared directional lights are only a usable lighting baseline. Native mouse/keyboard, Windows and 4K NOT RUN. No new dependency, push or publication.

# Resumable next-version handoff — 0.52.0 trilinear textures

- `mesh_texture.rs`: Filter enum and area-weighted premultiplied linear mip chain, odd/thin dimension support; perspective-correct per-sample screen UV derivatives and premultiplied adjacent-level blending. Default Bilinear preserves old authored settings.
- Material command/inspector/capability exposes Filter; `texture-mips.v1` admission. Shared scene planning packs full mip chain and separates atlas keys by level count so bilinear/trilinear instances cannot share incompatible storage. GPU packets now 84 words; levels/references checked. WGSL matches CPU derivatives/filtering. Existing 4M total atlas bound includes mips and falls back normally.
- `python3 tools/validate.py`: PASS 290 tests/11 ignored, lint/release/deterministic PNG. `--test mesh_texture` final: 6 PASS, including fractional blending and independently known odd-size HDR/alpha means. `out/prototype/validate-mip-textures.log`, `mip-final-tests.log`.
- Final `python3 tools/validate_gpu.py`: PASS with release binary hash verified (mesh/text/live title/compositor/soak); extended `textured_mesh` GPU run PASS all 15 cases including fractional gradient. Mip checker/alpha known means passed 0.0002 tolerance; peak CPU/GPU error across mip fixtures 1.812e-5, zero coverage disagreements. Logs `out/prototype/gpu-mip-textures-final.log`, `mip-gradient-gpu.json`. Final example lint PASS. Checker, alpha and gradient rendered PNGs visually inspected. Native mouse/keyboard, Windows and 4K NOT RUN; last direct native app inspection found a locked Mac. No dependency addition or publication.
- `python3 tools/package_mip_texture_update.py`: PASS; separate signed 0.52 app launched. Four collected mip examples match exact original pixels (`out/prototype/mip-portability.json`). Prior sessions retained.
- Next native 3D work: richer material texture inputs/environment lighting; anisotropic filtering and CPU mip reuse remain visible quality/performance gaps. Full roadmap incomplete; do not claim PBR/shadows/tracing.

# Resumable next-version handoff — 0.51.0 native primitive textures

- `primitives::texture_coordinates` generates version-one corner coordinates for cube/sphere/cylinder. Independent cube faces, seam-split longitude bodies, local sphere pole UVs and planar cylinder caps. No authored geometry conversion or generated mesh files.
- `mesh_texture::load` dispatches native coordinates or existing OBJ UVs. `lighting::set/validate`, `primitive-textures.v1`, material capability and inspector accept native mesh image references through the established command/undo path. Existing shading, sampling and resource bounds remain unchanged.
- Unit checks at 8/31/64 segments verify all coordinates, no degenerate UV faces, longitude seam span and known sphere/cylinder values. Commands/undo/redo, feature refusal and serialization/cache-purge covered. `python3 tools/validate.py`: PASS, 289 tests/11 ignored plus lint/build/deterministic render. Final focused mesh_texture tests: 5 PASS. Logs under `out/prototype/validate-primitive-textures.log` and `primitive-texture-final-tests.log`.
- `examples/textured_mesh.rs` adds native-cube/native-sphere/native-cylinder actual GPU versus CPU comparisons and native projects. `python3 tools/validate_gpu.py`: PASS, final release binary hash verified; eleven texture cases, other mesh scenes, live text, compositor and soak. Log: `out/prototype/gpu-primitive-textures-final.log`. New native texture maximum error 2.54e-6, zero silhouette disagreement. Native sphere/cylinder PNGs visually inspected.
- `python3 tools/package_primitive_texture_update.py`: PASS; separate signed 0.51 app launched, earlier sessions preserved. All three collected native texture examples match original decoded pixels exactly (`out/prototype/primitive-texture-portability.json`).
- Next: distance/mip texture filtering, then expanded materials/lighting. Other roadmap stages remain incomplete. Native interaction/Windows/4K NOT RUN; last direct native UI attempt encountered a locked Mac. No dependency change, push or publication.

# Resumable next-version handoff — 0.50.0 texture upload reuse

- Native mesh renderer skips unchanged atlas uploads using exact bytes plus destination offset. Buffer replacement and atomic purge generation invalidate the record; no authored state or shader/schema change. CPU assembly/comparison still runs; one atlas retained, not a multi-frame cache.
- `src/gpu_scene.rs`, `examples/textured_mesh.rs`: cache identity regression, eight actual Metal comparisons with per-dispatch upload counts, changed-image replacement/restoration without purge, exact reopen/purge output. See `GPU-TEXTURE-CACHE.md` for memory and performance limits.
- `python3 tools/validate.py`: first run hit `tests/recovery.rs:29` IO_ERROR/ENOENT. Immediate isolated `--test recovery` passed. Full rerun passed 287 tests, 11 ignored, formatting/lint/release/deterministic PNG gates (`out/prototype/validate-texture-cache-final.log`). No recovery code changed; intermittent failure remains unexplained and must not be called fixed.
- Final `python3 tools/validate_gpu.py`: PASS with current release binary hash verified; eight textured cases, other mesh scenes, live text, compositor and soak. Uploads for the 1080p/512² texture fixture: [4194304, 0, 0, 0] bytes; changed-image replacement/restoration without purge passed. Maximum texture channel error 1.44e-6, zero coverage disagreements. Log: `out/prototype/gpu-texture-cache-final.log`. Native input remains NOT RUN because the last direct attempt found the Mac locked. Windows/4K NOT RUN. No push or publication.
- `python3 tools/package_texture_cache_update.py`: PASS, ad-hoc signature verified; separate 0.50 bundle launched, prior sessions retained. Collected example renders exact original pixels (`out/prototype/texture-cache-portability.json`). Native gestures NOT RUN.
- Next native 3D work: mip filtering/native primitive UVs, then richer materials/environment/shadows. The full next-version roadmap remains incomplete; retain its other workstreams.

# Resumable next-version handoff — 0.49.0 texture mapping

## Repeat/mirror placement increment

- `mesh_texture.rs`: versioned-by-feature Mapping/Address types; default clamp/[1,1]/[0,0]. CPU bilinear neighborhoods address actual wrapped/reflected texel indices. Negative/zero scale and offsets supported within declared bounds.
- `lighting::Surface.mapping`, `texture-mapping.v1`, capability schema and existing Material command route edits through normal validation/undo. Inspector adds Edges, UV scale/offset U/V; mapping survives texture reassignment. No new dependency.
- `scene3d.rs`/WGSL: independent per-layer mapping despite shared-image atlas entries. Packet now 80 FP32 words; same filtering/alpha/HDR and resource limits. No source UV mutation.
- Tests include independent repeat seam average, reflected boundaries, negative coordinates, axis flips/constants, persistence/feature refusal/cache/undo. Real Metal Repeat/Mirror/shared-image probe passes with zero coverage disagreement, repeat peak error 1.08e-6, mirror 8.35e-7. Repeat PNG visually inspected. `python3 tools/validate.py`: PASS, 286 passed / 11 ignored plus fmt/clippy/release/deterministic render gates (`out/prototype/validate-texture-mapping.log`). Current-build `python3 tools/validate_gpu.py`: PASS with verified release hash; eight texture cases, twelve other mesh cases, live text and compositor/soak. Log `out/prototype/gpu-texture-mapping-final.log`; texture details `out/gpu/mesh-textures.json`.
- `python3 tools/package_texture_mapping_update.py`: PASS, separate signed 0.49 app launched with portable Repeat/Mirror projects. Collected Repeat project matches original CLI pixels exactly (`out/prototype/texture-mapping-portability.json`). Native CUA inspection attempted: Mac locked, automatic unlock failed; native input NOT RUN. Windows/4K NOT RUN. Older apps preserved, no publication. Next coherent work: persistent GPU texture reuse and native UV generation/mip filtering; static mapping is not animation, PBR or shadows. Full roadmap remains incomplete. See TEXTURE-MAPPING.md.


## GPU texture increment

- `scene3d.rs`: builds a bounded shared-item texture atlas and per-triangle UV/atlas metadata. Above 4M texels, existing CPU fallback runs before committing output. `gpu_scene.rs` validates finite texels/offsets/dimensions, reuses buffers and retains device storage checks. Packet size now 76 FP32 words.
- `shaders/scene.wgsl`: perspective UVs, clamp bilinear premultiplied-linear sampling, safe unpremultiply, base-color modulation and alpha composition. Fully transparent samples skip depth writes. Existing four-sample AA retained. No document schema or dependency change.
- Material inspector removes the CPU-only label; existing commands/data continue. CPU source decode/packing, per-render uploads and final group readback remain. No persistent GPU texture cache or improved transparency sorting claimed.
- Added GPU atlas validation test. Updated `textured_mesh` example requires actual acceleration and compares opaque, alpha, HDR, separate/shared images and 1080p/512-texture cases with unchanged tolerances. It is now included in `tools/validate_gpu.py`. CPU fallback cannot count as GPU evidence.
- Standalone first four Metal fixtures passed: zero coverage disagreement, peak HDR channel error 1.44e-6 (others 3.58e-7), exact reopened image. `python3 tools/validate.py`: PASS, 285 passed / 11 ignored plus format/lint/release/render gates (`out/prototype/validate-gpu-texture.log`). Expanded example lint passed separately. Final six actual Metal texture cases pass with zero coverage disagreement; peak HDR channel error 1.44e-6. 1080p with a 512×512 texture: CPU 46.20 ms, three later GPU calls 11.62/8.82/8.88 ms including preparation/upload/readback; first GPU call 15.61 ms. This small-geometry fixture is not a production playback guarantee. Saved GPU chart visually inspected. Current-release `python3 tools/validate_gpu.py`: PASS with verified binary hash, six texture cases, twelve other mesh cases, live text and compositor/soak. Log `out/prototype/gpu-texture-final.log`; detailed texture data `out/gpu/mesh-textures.json`. Native input/Windows/4K NOT RUN.
- `python3 tools/package_gpu_texture_update.py`: PASS; separate signed 0.48 local bundle verified and launched, retaining older apps. Collected texture project matches original CLI render exactly (`out/prototype/gpu-texture-portability.json`). No publication. Next dependency-safe work: persistent texture upload cache and repeat/mip filtering/native primitive UV generation; PBR/environment/shadows/tracing and the broader roadmap remain incomplete. See GPU-MESH-TEXTURES.md.


## Image texture increment

- `media.rs`: OBJ corner UVs retained in shared parsed-mesh cache; finite/bounded coordinates and indices checked. `mesh_texture.rs`: image-item decode through existing media system, premultiplied linear bilinear filtering, OBJ V inversion, clamp-to-edge and HDR preservation.
- `lighting.rs`: optional stable image ID in `Surface.texture`, `mesh-textures.v1`, source-kind/reference validation and atomic assignment preflight. `shade_color` avoids per-fragment String/material cloning. No image-file path duplicated in material data.
- `scene3d.rs`: perspective UV interpolation, base-color modulation and image-alpha × layer-opacity through ordinary shared-depth CPU groups. GPU eligibility explicitly falls back for an enabled textured group; untextured GPU paths retained. This is NOT GPU texture acceleration. Standard nearest-transparent-fragment limitation remains.
- Material inspector Base image dropdown and existing `material` capability/command share authoritative state. Bad/missing UVs, unreadable images or missing IDs reject assignments. Texture must be cleared before deleting its referenced image.
- `tests/mesh_texture.rs`: independent 2×2 orientation/filter chart, fractional alpha edge colors, HDR, render change, cache/persistence/undo, missing reference and missing UV rejection. `examples/textured_mesh.rs` creates the editable project and checks CPU evaluation plus exact reopen pixels. `python3 tools/validate.py`: PASS, 284 passed and 11 ignored; format/lint/release/deterministic render gates. `sh tools/cargo.sh run --release --offline --locked --example textured_mesh -- out/prototype/textured-mesh`: PASS; CPU cold 640×360 four-sample group 25.59 ms on this M4, not a real-time claim. PNG visually inspected. Logs: `validate-mesh-texture.log`, `textured-mesh-example.log` under out/prototype. Chart generator: `examples/mesh-texture/generate_chart.py`.
- Current-build `python3 tools/validate_gpu.py`: PASS, binary hash verified; existing twelve mesh cases, live text and compositor/soak checks retained. This does not claim GPU texture support.
- `python3 tools/package_mesh_texture_update.py`: PASS, separate signed 0.47 bundle verified and launched, older versions preserved. Collected OBJ/chart/project rendered with exact decoded pixels (`out/prototype/mesh-texture-portability.json`). No publication. Native UI/Windows/4K remain NOT RUN. Next step: actual GPU texture resources/sampling using this same data/color contract; then repeat/mip filtering and native primitive UVs. UV editing, MTL/PBR/shadows and the full roadmap remain incomplete.


## Imported normal increment

- `media.rs`: bounded shared parsed-mesh cache with optional per-triangle corner normals, preserving positive/negative OBJ references and hard edges. Read bounded before decode; zero/nonfinite/out-of-range normals rejected. Missing complete normals on a triangle uses its flat face normal. Cache purge includes both geometry and normals.
- `lighting.rs`, `scene3d.rs`: optional `Surface.imported_normals`, feature `mesh-normals.v1`, full affine cofactor mapping with per-corner interpolation in the existing CPU/GPU path. Defaults false; native primitive smoothing remains its separate control. No new dependencies.
- Material inspector and `layer.material` capability use existing validated command/undo ownership. Unsupported source kinds rejected; item preview is still the existing geometry preview, not a new material editor.
- `tests/mesh_normals.rs`: independent corner/index data, malformed input refusal, reflected/sheared transform perpendicularity, geometry/material render difference, persistence/purge, required-feature gate and undo/redo. `python3 tools/validate.py`: PASS, 282 passed / 11 ignored, release and deterministic render gates. Final importer guards also passed focused tests and all-target clippy. Logs: `validate-mesh-normals.log`, `mesh-normals-final-tests.log`, `mesh-normals-final-lint.log` under out/prototype.
- `examples/mesh-normals/octahedron.obj`: synthetic radial normals. GPU verifier adds a scaled imported-normal scenario and saves its native project. Actual Metal imported-normal fixture: zero silhouette disagreement, max channel error 3.16e-6, mean 8.59e-9; rendered PNG visually inspected. The fixture initially lacked media-sources.v1 after converting a native primitive to file-backed geometry; fixed its declaration without changing validation rules or tolerances. Packaging tool `tools/package_mesh_normals_update.py` collects the OBJ with relative paths into a separate 0.46 app.
- `python3 tools/package_mesh_normals_update.py`: PASS; separate signed 0.46 bundle verified and launched. Bundled OBJ/project renders identically to original with current CLI (`mesh-normals-portability.json`). Older bundles preserved. No publication.
- Full current-build `python3 tools/validate_gpu.py`: PASS, release binary hash verified. Twelve mesh scenarios, live text, compositor and soak checks passed; `out/prototype/gpu-mesh-normals-final.log`.
- Native UI/Windows/4K remain NOT RUN. Full roadmap incomplete. Next mesh/material work: preserve UVs and provide a real sampled base-color texture through the shared CPU/GPU pipeline, with document item references and collection; PBR, shadows/environment/tracing remain explicit separate work. Read `IMPORTED-MESH-NORMALS.md` for actual limits.


## Smooth primitive lighting increment

- `lighting.rs`: optional per-instance `Surface.smooth`, old saves default false. `smooth-primitives.v1` gates native primitive support; imported meshes/text are rejected if requested. No new dependencies.
- `primitives::shading_normals`: analytic sphere/cylinder corner normals, sharp cap/cube faces, full affine cofactor mapping. Handles nonuniform scale and reflected axes; degenerate transforms stay finite. CPU and WGSL perspective-interpolate these normals at each sample. GPU packets are 60 FP32 words (was 52), with existing count/bin bounds.
- `Command::Material` / `layer.material` capability: versioned schema, units, validated active-layer ID, atomic surface/shared-light edits, revision protection and undo. Material inspector now uses this same command and exposes Smooth curved surfaces for native primitives.
- `tests/primitives.rs`: independent ellipsoid-gradient normals, sharp cap checks, singular transforms, topology unchanged, render differences, persistence/cache/undo/redo and invalid transaction refusal. `python3 tools/validate.py`: PASS, 279 passed, 11 ignored, format/lint/release/deterministic render checks. Log: `out/prototype/validate-smooth.log`.
- `verify_scene_gpu`: smooth and nonuniformly scaled cases added; actual Metal standalone PASS, zero coverage disagreement, max smooth error 4.61e-6, max scaled error 1.44e-6. Existing tolerances unchanged. Smooth PNG visually inspected. Full current-build `python3 tools/validate_gpu.py`: PASS, recorded release binary hash verified; log `out/prototype/gpu-smooth-final.log`. Eleven mesh scenarios, live text, compositor regressions and soak all passed.
- `python3 tools/package_smooth3d_update.py`: PASS; separate ad-hoc signed 0.45 app verified and launch requested with open -n, older bundles preserved. Includes editable smooth/scaled primitive projects. Collected project versus original CLI renders have identical decoded pixels (`out/prototype/smooth-portability.json`). No font/model/dependency changes. Native mouse/trackpad, Windows and 4K remain NOT RUN.
- Remaining scope: imported normals/UV texture contract, PBR/environment/shadows, live text bevel/depth animation, camera solving, timed graph workflows and the rest of the matrix. The overall roadmap is not complete. Next coherent increment should build material textures on the shared scene contract, not add a disconnected viewer or renderer.


## Four-sample native 3D antialiasing

- `Composition.scene_samples`, `scene-antialias.v1`, `Command::SceneSamples` and capability `composition.sceneSamples`: optional 1/4 setting through normal transactions, undo and save/reopen. Existing projects retain one sample.
- `scene3d.rs` and `shaders/scene.wgsl`: independent quarter-pixel coverage/depth/shading, premultiplied linear resolve; includes native primitives and live extruded text. Unsupported GPU groups retain the same CPU sample contract. CPU fallback has an explicit extra memory cost (about 190 MiB for 1080p depth/fragment buffers).
- Composition Settings and Project comp inspector expose 3D antialiasing → Smooth · 4 samples. `tests/text3d.rs` asserts independent half-pixel edge coverage, persistence/feature gate, invalid commands and undo.
- `python3 tools/validate.py`: PASS, 277 tests, 11 ignored (not passes), format/clippy/release/render checks. Log `out/prototype/validate-scene-aa-final.log`. A helper placement lint was corrected; no lint was disabled.
- Current-build `python3 tools/validate_gpu.py`: PASS (`out/prototype/gpu-scene-aa-final.log`), release binary SHA256 matches the recorded report. Actual Metal title: zero coverage disagreement, max channel error 4.77e-7; save/reopen/cache purge exact. Nine mesh scenarios include four-sample coverage and camera/depth checks. The rendered title was visually inspected. See `SCENE-ANTIALIASING.md` for algorithm, bounds and commands.
- `python3 tools/package_quality3d_update.py`: PASS after correcting a packaging-only Python Path accessor typo. Separate ad-hoc signed 0.44 bundle verified and launched; process 57413 observed. Older app bundles preserved. `target/release/afs render` on the collected and original title projects produces identical decoded pixels with the same renderer. CPU versus GPU PNG differs by one byte level in one channel; float comparison remains within its declared tolerance. Evidence: `out/prototype/quality3d-portability.json`, `quality3d-update-validation.json`. Native interaction still NOT RUN.
- The live-title generator now writes portable native AFP bytes with a relative outlined source and enables four samples. Packaging uses `tools/package_quality3d_update.py`; it resolves relative source paths before collecting them. No font is bundled.
- Native mouse/trackpad acceptance and Windows remain NOT RUN. Full roadmap remains incomplete: bevels, smooth normals/UV/PBR, shadows/environment/reflections/tracing, camera solving, timed workflow nodes, captions/localization and assistant remain visible work. Next dependency-safe native increment: smooth mesh normals/material texture contract and preview implementation; do not call the current flat-shaded diffuse/specular renderer PBR.


## Live text extrusion baseline

- `text3d.rs`: versioned depth/side-color settings, bounded portable SVG reads, adaptive curve flattening, winding-aware cap tessellation and outward side walls. Derived cache is bounded/disposable. No new dependency or model.
- `text.rs`: existing outlining function moved from UI unchanged to share real font shaping with generator. Text stays a text source; font edits continue to fork shared sources and do not bake/replace the layer with an OBJ.
- `Layer.extrusion`, required feature `text-extrusion.v1`, `Command::TextExtrusion`, capability metadata: validated atomic edits, undo/redo and persistence. Nonzero text stroke, masks/spatial effects rejected explicitly rather than silently ignored.
- `scene3d.rs`, `gpu_scene.rs`: real geometry through existing CPU/GPU path; font fill/front override, side color, font alpha, spatial XYZ and source/anchor-sized selection cage. `workspace.rs` Properties → Text Geometry; `font_panel.rs` content editor for extruded text, no incorrect 2D overlay.
- `tests/text3d.rs`: known counter area/volume, curve-area tolerance, empty text, bounds, glyph hole pixels, alpha/color, cache/reopen/undo, invalid command rejection. Native UI handler tests edit text/size, preserve unselected shared instances and route editing to Font.
- `python3 tools/validate.py`: PASS, 276 tests, format/lint/release/render gates. `out/prototype/validate-live-text3d-final.log`.
- `python3 tools/validate_gpu.py`: PASS including actual live-text generator, `out/prototype/gpu-live-text3d.log`; text result zero coverage disagreement and max channel error 4.77e-7. Generated title inspected visually. Normal save/reopen/purge gave exact pixels.
- `examples/live_text3d.rs`: reproducible editable title + outlined source + PNG; optional installed font path. Bundle tool `tools/package_text3d_update.py`. Native interaction/Windows NOT RUN.
- Next work: antialiasing; current silhouette is pixel-center hard coverage. Bevel, animated depth, stroke expansion/union, full material controls and complex-script acceptance remain explicit. The entire roadmap remains incomplete. See LIVE-TEXT3D.md.

## Explicit camera authoring increment

- `scene3d.rs`: `create_camera` adds another camera, `activate_camera` changes only camera visibility; old `add_camera` retains its ensure/reuse semantics for preview callers. `editor_camera::create_from_view` copies a validated view into a new camera, never overwriting keys.
- `document.rs`: explicit `multiple-cameras.v1` required feature raises the single-camera limit to 32 per composition. Without the feature the original bound remains. Existing evaluated visibility/time behavior preserved.
- `Command::CameraFromView` / `ActivateCamera` and capability schemas expose the same atomic handlers to live scripts and bridge. Meaningful history action names; invalid batch leaves document unchanged.
- Four-view UI now has render camera selection / default view and Create camera from view; new creation selects the camera and returns to Active Camera. Layer → New Camera creates an additional camera. Orthographic views show the selected camera or active camera frustum; they do not show every frustum simultaneously.
- Five core editor-camera tests and live Studio action test cover original animation preservation, image agreement, serialize/reopen, undo/redo, invalid atomic batch, version gate and count limit. `python3 tools/validate.py`: 270 passes, format/clippy/release and deterministic render gates; log `out/prototype/validate-camera-authoring.log`.
- Current Metal suite: PASS, `python3 tools/validate_gpu.py`, log `out/prototype/gpu-camera-authoring.log`. The mesh verifier also commits an editor camera through Session and requires identical actual GPU pixels, writing `out/gpu/mesh-scenes/authored-camera.afp` and PNG.
- Package tool `tools/package_camera_authoring_update.py` writes separate signed `AetherFlow Camera Authoring Update.app` (0.42.0), preserves 0.41/0.40 bundles. No publication. Native mouse/trackpad, Windows and 4K tests NOT RUN.
- Next unblocked implementation: live extruded text, using outlined text with hole-aware geometry and current scene/GPU path. No text scaffolding added. Remaining full roadmap is not complete. Continuous camera pilot, clipping/AA, material textures/PBR/shadows, structured scene nodes, real camera solving, caption/localization and assistant work remain visible in the matrix.

## GPU mesh increment

- `scene3d.rs`: shared camera/world/lighting preparation feeds either CPU reference or bounded GPU mesh packets. All ordinary render paths (including export and nested comps) use this entry. Existing mixed/unsupported groups fall back without document changes.
- `gpu_scene.rs`, `shaders/scene.wgsl`: 16×16 tile bins, GPU pixel coverage/depth/perspective lighting, FP32 premultiplied output. Reused buffers, bounded planning and cache purge. Existing wgpu Metal/DX12 setup; separate context from existing keyer/solid preview. CPU group readback boundary remains.
- `studio.rs`: backend label reports actual mesh acceleration, while revision/generation rejection stays unchanged. `media.rs`: purge includes disposable mesh GPU buffers.
- `python3 tools/validate.py`: PASS, 266 Rust tests, format/lint, release build and existing deterministic render gates. Log: `out/prototype/validate-gpu-scene-final.log`.
- `python3 tools/validate_gpu.py`: PASS on Apple M4 Metal, current release, including seven mesh cases. Log: `out/prototype/gpu-scene-regression.log`; numerical results: `out/gpu/mesh-scenes/report.json`. Shader path cannot count CPU fallback as a pass.
- `sh tools/cargo.sh run --release --offline --locked --example verify_scene_gpu -- out/gpu-scene-release`: PASS. Six CPU/GPU comparisons plus independent red-front depth, mesh row swap, save/reopen and cache clearing. Zero silhouette differences; peak covered error ~0.0000332. Default PNG visually inspected. Native UI and Windows NOT RUN.
- Test-development failures were fixture mistakes: accidentally including a 2D background in a mesh-only group, then reversing the background above the meshes in the order test. Both corrected to production grouping/mesh-only reordering. No reference tolerances weakened or renderer features removed.
- Package: `python3 tools/package_gpu_scene_update.py`, signed separate `AetherFlow GPU Scene Update.app`; preserves old bundles. No publication.
- Next unblocked native task: live extruded text using existing authoritative text/outlined sources, with genuine hole-aware geometry and shared CPU/GPU scene path. Do not fake extrusion with stacked images. Need preserve font edits, bounds, material regions, portable outlines and undo. Current text outline shaping is in `studio_support/authoring.rs::outlined_text` (usvg), editing/forking in `font_panel.rs::update_layer_text`; core `text.rs` stores metadata. No new text implementation was made in this increment.
- Other explicit gaps: antialiasing, smooth normals/UVs, clipping, render-camera selection/pilot, full transparent depth, 4K document limit, materials/shadows/environment/tracing, real camera solve and all remaining roadmap stages. See `GPU-SCENE.md` and matrix.

## Editor perspective increment

- `editor_camera.rs`: bounded navigation, world-geometry framing, preview-copy camera adapter. No authoritative document changes. Core tests check target projection, framing, unchanged render-camera output and invalid state handling.
- `editor_camera_ui.rs`, `four_views.rs`: Active Camera / Editor Perspective selector; orbit, pan, dolly, F/Shift+F framing and matching pick/overlay projection. Gesture capture stays with the originating viewport. No pilot mode, active-camera selection or single-view editor mode yet.
- `studio.rs` preview requests: navigation uses cache generation, clears old-view cache, rejects stale results, retains last image during refresh and disables stale-camera picking. Test verifies requests use a preview copy without advancing Session revision. Exports continue using Session.
- `workspace_presets.rs`: optional validated editor camera pose in named local layouts, backward-readable old layout files; tested restoration without creative edits.
- `python3 tools/validate.py`: PASS, 264 tests, lint/release/render checks; `out/prototype/validate-editor-camera.log`.
- `sh tools/cargo.sh run --offline --locked --example editor_camera_views -- examples/native-primitives.afp out/prototype/editor-camera-demo`: PASS; both generated images visually inspected. `sh tools/cargo.sh clippy --offline --locked --example editor_camera_views -- -D warnings`: PASS.
- `python3 tools/validate_gpu.py`: current-build compositor regression in `gpu-editor-camera.log`; meshes still CPU. Native mouse/trackpad/Windows/Linux acceptance NOT RUN.
- Package `python3 tools/package_editor_camera_update.py`: separate signed `AetherFlow Camera Navigation Update.app`, manifest `editor-camera-update-validation.json`; older bundles preserved. No publication.
- Next native work: shared GPU scene/material path, then live 3D text. Pilot/render-camera selection, improved clipping/FOV, smoothing/UVs/shadows remain explicit. See `EDITOR-CAMERA.md`.

## Previously delivered native geometry

- `primitives.rs`, `ProjectItem.primitive`, feature `native-primitives.v1`: embedded versioned cube/sphere/cylinder geometry; bounded 16-entry generated-mesh cache; no generated media files.
- `Command::AddPrimitive` and capability `scene.primitive.create`; Layer menu actions create shared project sources and independently transformed/materialed 3D instances. `workspace.rs` exposes shared primitive type/segments. Scene light is preserved on creation.
- `scene3d.rs` uses native or imported geometry through the same depth/material/camera path. `media.rs` supports file-free primitive Item Viewer raster. Existing Project icons, instance drag/drop and storage reused.
- `tests/primitives.rs`: closed edges, outward nondegenerate triangles, bounds/limits, item rasters, save/reopen/cache, undo/redo, two-cube depth unchanged by layer order. Studio regression verifies real creation/selection through menu command dispatch.
- `python3 tools/validate.py`: PASS, 260 tests, lint/release/render checks; `out/prototype/validate-primitives.log`.
- `python3 tools/validate_gpu.py`: current-build compositor regression in `out/prototype/gpu-primitives.log`. This is NOT GPU mesh rendering evidence; meshes remain CPU rasterized.
- `python3 examples/generate_native_primitives.py --bridge target/release/afs-bridge --output examples/native-primitives.afp`: PASS; actual command API used. `target/release/afs render examples/native-primitives.afp --frames 0 --output out/prototype/native-3d-demo`: PASS. PNG visually inspected: cube, sphere and cylinder lit and visible; curved surfaces intentionally still faceted.
- Package: `python3 tools/package_primitives_update.py`, separate signed `AetherFlow Native 3D Update.app`, `primitives-update-validation.json`; no publication/replacement. Native mouse and non-macOS acceptance NOT RUN.
- Next native 3D task: editor navigation/render camera separation, followed by structured shared GPU scene preview and live text. Current depth is shared only inside contiguous 3D groups; no UV/smooth normal/PBR/shadow/environment/tracing claims. See `NATIVE-PRIMITIVES.md`.

## Previously delivered scalar expressions

- `expressions.rs`, `document.rs`, `evaluate.rs`, `session.rs`: bounded versioned scalar expressions for six 2D channels; same-layer links, time/value/math, looping authored keys, deterministic hash variation, cycle rejection and authored fallback diagnostics. Normal commands, undo, save/reopen and shared CPU/GPU evaluation. `capabilities.rs` has a schema for the new `layer.expression` operation; full capability coverage remains incomplete.
- `expressions_ui.rs`: Window → Expressions on macOS; File fallback elsewhere. Apply, bypass, remove, source editor and live diagnostics. Sample `examples/expression-motion.afp` with generator is bundled.
- `python3 tools/validate.py`: PASS, 256 tests, formatting/lint/release build and deterministic render checks; `out/prototype/validate-expressions.log`. Initial constructor/array-size compile issues and parser lint corrected. An existing test-directory race was reproduced in native_projects and fixed using a process-local atomic counter; no assertion removed.
- `python3 tools/validate_gpu.py`: freshly built release binary, `out/prototype/gpu-expressions.log`. Independent expression subframe fixture in `out/gpu/correctness.json` has zero CPU/GPU raw and RGBA8 differences, expected `[0.5,0,0,0.5]`.
- `target/release/afs render examples/expression-motion.afp --frames 0,12,24 --output out/prototype/expression-demo`: PASS. Frame 12 visually inspected: square at expected x=445/y=145. Native mouse interaction remains NOT RUN.
- `python3 tools/package_expressions_update.py`: separate signed `AetherFlow Expressions Update.app`, source/binary inventory in `expressions-update-validation.json`; no publication or replacement of older apps.
- Gaps: cross-layer/text/effect/3D expressions, dimensional type inference, compiled caching, export warning aggregation, graph plotting and native/Windows acceptance. Loop wrapped time is quantized to one microsecond. No new dependency/interpreter used for expressions. See `EXPRESSIONS.md`.

## Previously delivered live scripting

- `src/scripting.rs`: explicit trusted Python subprocess, immutable open-session input, bounded pipes, timeout/cancel, validated proposal. No new dependencies, sandbox claim, script auto-loading or model execution.
- `src/bin/studio_support/scripts_ui.rs`: File → Scripts, Python/script chooser, Run & Preview / Stop / Apply Edit / Discard. Applies to the actual Studio Session through shared PreparedEdit session/revision guards and `commit_named`. One named undo action. Input contains stable selection IDs and active composition/frame. Normal editor remains usable while Python runs.
- `tests/scripting.rs`: actual Python processes, errors/limits/timeout/cancel, save/reopen/rendered alpha, stale sessions/revisions, atomic failure and undo/redo. Studio handler test verifies live session edits and rejects stale preview commits. `examples/scripts/rename_selected.py` is bundled.
- `python3 tools/validate.py`: PASS, 251 tests, lint, release build, deterministic render checks; `out/prototype/validate-scripting.log`.
- `python3 tools/validate_gpu.py`: see `out/prototype/gpu-scripting.log` for final Metal result.
- Local package: `python3 tools/package_scripting_update.py`, `out/prototype/AetherFlow Scripting Update.app`, `scripting-update-validation.json`. No push/publication. Native mouse/Windows/Linux execution NOT RUN.
- Python 3 is currently separately installed/configured. Trusted code can have external effects; stop kills the immediate child only. Full capability schemas, selection-edit commands, script discovery folders, custom-node registration, expressions and untrusted isolation remain incomplete. See `LIVE-SCRIPTING.md`.

## Recovery increment

- `src/recovery.rs`, `src/bin/studio_support/recovery_ui.rs`: one asynchronous writer, 30-second committed-document checkpoints, three atomic slots per session, explicit File → Recover Project opens an unsaved copy. Preferences can disable recovery. Original projects and media are not overwritten.
- Storage faults, corrupt files, source links after cache purge, independent sessions and unsaved-copy restoration are covered by automated tests. Media are referenced, not backed up. Uncommitted drafts and the latest checkpoint interval remain unprotected.
- `docs/RECOVERY.md` documents storage locations, retention, limitations and artist steps. Native forced-crash and mouse acceptance remain NOT RUN.

### Recovery evidence

- `python3 tools/validate.py`: PASS, 248 tests, lint, release build and deterministic rendered pixel checks; `out/prototype/validate-recovery.log`. Initial lint failure (complex worker result type) corrected with a named type before the passing rerun.
- `python3 tools/validate_gpu.py`: PASS, Metal; `out/prototype/gpu-recovery.log`. The subsequent source correction only names the UI worker result type; rendering code is unchanged.
- Local package command: `python3 tools/package_recovery_update.py`; bundle `out/prototype/AetherFlow Recovery Update.app`; source/binary inventory `out/prototype/recovery-update-validation.json`. No publication.

## Previously delivered foundations

- Source-audited matrix and dependency roadmap: `NEXT-VERSION-ROADMAP.md`; incremental contract decisions: `ADR-NEXT-VERSION-CONTRACTS.md`.
- `session.rs`: 64-action labeled linear history, revision-aware retained-state navigation, explicit labels for callers, grouped pointer commits without suppressing revision invalidation. Undo/redo/new-future behavior retained.
- `capabilities.rs`: shared history inspection/navigation plus validated session-AND-revision-bound prepare/commit/apply gateway. Registry currently describes history only. Prepared previews return compact changed/removed-layer summaries.
- `history_panel.rs`, `docking.rs`, `menus.rs`: Window → History, dockable/collapsible; uses shared history handler.
- `workspace_presets.rs`, `ux.rs`, `docking.rs`: Window → Saved Workspaces, named local layouts with visibility/docking/collapse/floating sizes/positions/timeline widths/four-view/tab capture; restore clamps panels and filters missing tabs without editing document. Profiles have macOS/Windows/XDG locations.
- Bridge preparation/commit/application/history use the shared handlers. This remains a separate session, NOT control of the open editor.
- Local signed application: `out/prototype/AetherFlow Foundations Update.app`; prior app bundles preserved. No commit, push or publication.

## Evidence

- Prior baseline `python3 tools/validate.py`: PASS, `out/prototype/next-version-baseline.log` (0.34 baseline previously 239 tests).
- Final `python3 tools/validate.py`: PASS, 245 tests, formatting/lint/release build and render checks; `out/prototype/validate-foundations-release.log`, `out/tests.log`, `out/validation-report.json`.
- `python3 tools/check_history_bridge.py`: PASS, actual bridge process prepare/commit/history/stale checks; `out/prototype/history-bridge-check.json`.
- `python3 tools/validate_gpu.py`: PASS; `out/prototype/gpu-foundations.log` and `out/gpu/validation-report.json` record the required current-build Metal regression.
- `python3 tools/package_foundations_update.py`: builds a separate bundle, copies notices, signs locally, verifies signature, writes `out/prototype/foundations-update-validation.json` with source/binary hashes.
- Native mouse UI, native monitor removal/restart, Windows/Linux execution: NOT RUN. Last native inspection was blocked by the locked Mac; do not count synthetic egui tests as live acceptance.
- One new test-harness failure was fixed: egui texture deltas must be explicitly cleared in headless tests. No product functionality or assertions were removed to pass validation. Targeted and full reruns passed.

## Next executable tasks

1. Reconcile remaining capability metadata with actual Command handlers. Current registry is deliberately incomplete; add schemas/coverage checks and route more UI operations through the common gateway. Do not claim complete automation.
2. Exercise native recovery after forced quit and restart. The bounded checkpoint/restore baseline is implemented; power-loss, moving/deleting referenced media and non-macOS runtime acceptance remain open.
3. Native test Window → History and Saved Workspaces, including dragging a numeric field, redo navigation, docking/floating and relaunch. Inspect before touching open user projects.
4. Continue capability metadata and expression dependency support beyond the new bounded same-layer scalar baseline. Then proceed with native scene/text/GPU work; do not mistake this increment for full expressions or full 3D. Native script/expressions acceptance and managed optional interpreter packaging remain open.
5. Continue the roadmap: bounded expressions; typed native scene/text/GPU baseline; VFX completion/Luma Key/real 3D solve; timed variants and caption pipelines; managed assistant/runtime; advanced quality. These are not complete. Do not replace them with superficial image-only nodes.

## Constraints retained

Standalone only; CEP references read-only. No downloads, model execution, remote publication or new native renderer added in this increment. All cumulative user changes preserved. No autonomous benchmark agent. Capability metadata cannot grant permissions. History is linear/in-memory and cannot undo disk exports. Full program and release acceptance remain incomplete.

CEP speech/style follow-up inspection: installed `com.aetherflow.cep/html/js/main.js` lines 1901 onward declares Speech To Text with transcript/text/wordCues outputs, while the subtitle preset near line 8095 separates source, Speech To Text, Transcript File/Text and Subtitle Style. This confirms useful workflow concepts, not standalone implementation or production model licensing. Translation execution still needs source verification.

Packaging and launch: `python3 tools/package_manipulator.py` and bundle signature verification PASS. `open` of the 0.83 bundle with `examples/modifier-stack-3d.json` returned success. Native UI inspection was NOT RUN: the computer-use service reported the Mac locked and automatic unlock unsuccessful. Physical mouse/trackpad acceptance remains pending; no live-window verification is claimed.
