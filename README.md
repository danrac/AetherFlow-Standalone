# AetherFlow Standalone

A native motion-design and compositing application for macOS, built with Rust, egui and a macOS media helper.

**Local source version: 1.02.33 (unpublished development snapshot); GitHub `main` and tag `v0.21.0` remain at the September 11 alpha source baseline.** The GitHub Releases API returned no published release for this repository when checked on 2026-10-03, so no downloadable binary is verified. The active working tree contains additional uncommitted implementation changes that are not in GitHub `main` or the existing staged app. See the [implementation audit](docs/IMPLEMENTATION-AUDIT-2026-10-03.md) for provenance, feature-by-feature evidence, tests, and limits before treating a feature as available.

[Browse the 0.21.0 source tag](https://github.com/danrac/AetherFlow-Standalone/tree/v0.21.0) · [User guide](docs/USER-GUIDE.md) · [Build from source](docs/BUILDING.md) · [Current implementation status](docs/LOCAL-IMPLEMENTATION-STATUS-1.02.33.md) · [Implementation audit](docs/IMPLEMENTATION-AUDIT-2026-10-03.md) · [Documentation index](docs/FEATURE-INDEX.md)

[Rendering quality and soft shadows](docs/RENDER-QUALITY.md) · [Live text bevels and materials](docs/LIVE-TEXT-BEVELS.md) · [Environment image reflections](docs/ENVIRONMENT-REFLECTIONS.md) · [Source-color fix](docs/SOURCE-COLOR-0831.md) · [Universal 3D manipulator and preview quality](docs/UNIVERSAL-GIZMO-PREVIEW-083.md) · [Point tracking and Chroma Key](docs/TRACKING-KEYER.md) · [Measured validation and limits](docs/TRACKING-KEYER-VALIDATION.md)

[Image formats and 8/16/32 bpc](docs/IMAGE-FORMATS-AND-PRECISION.md) · [Timeline/Roto workflow update](docs/WORKFLOW-UPDATE-0321.md) · [0.32 baseline](docs/releases/v0.32.0.md) · [Nodes, native projects and render links](docs/NATIVE-PROJECTS-WORKFLOWS.md)

[Tracking in the Item Viewer](docs/TRACKING-ITEM-VIEWER.md) · [Luma Key](docs/LUMA-KEY.md) · [Diffuse environment lighting](docs/ENVIRONMENT-LIGHTING.md) · [Scene lights and hard shadows](docs/SCENE-LIGHTS.md) · [Animated light controller](docs/LIGHT-CONTROLLER.md) · [Fill lighting](docs/FILL-LIGHT.md) · [Texture filtering](docs/TEXTURE-FILTERING.md) · [Native primitive textures](docs/PRIMITIVE-TEXTURES.md) · [Texture upload reuse](docs/GPU-TEXTURE-CACHE.md) · [Texture tiling](docs/TEXTURE-MAPPING.md) · [GPU mesh textures](docs/GPU-MESH-TEXTURES.md) · [Mesh image textures](docs/MESH-TEXTURES.md) · [Imported OBJ normals](docs/IMPORTED-MESH-NORMALS.md) · [Smooth primitive lighting](docs/SMOOTH-PRIMITIVES.md) · [3D antialiasing](docs/SCENE-ANTIALIASING.md) · [Live extruded text](docs/LIVE-TEXT3D.md) · [GPU mesh rendering](docs/GPU-SCENE.md) · [Editor camera navigation](docs/EDITOR-CAMERA.md) · [Native 3D primitives](docs/NATIVE-PRIMITIVES.md) · [Scalar expressions](docs/EXPRESSIONS.md) · [Live-editor scripting](docs/LIVE-SCRIPTING.md) · [Recovery checkpoints](docs/RECOVERY.md) · [Next-version roadmap](docs/NEXT-VERSION-ROADMAP.md)

[Mesh Material node](docs/MESH-MATERIAL-NODE.md) · [Adaptive height displacement](docs/HEIGHT-DISPLACEMENT.md) · [Shared Material nodes](docs/SHARED-MATERIAL-NODES.md) · [Evaluated texture branches](docs/EVALUATED-TEXTURE-BRANCHES.md) · [Normal maps](docs/NORMAL-MAPS.md) · [Material data maps](docs/MATERIAL-DATA-MAPS.md) · [Image and HDRI generator nodes](docs/GENERATION-NODES.md) · [Texture-map workflow](docs/GENERATIVE-MATERIAL-NODES.md)

## What is present in the inspected local source

The bullets below describe the local 1.02.33 working tree, not the 0.21.0
GitHub source tag or a downloadable release. The checked-in changes remain
unpublished; see the implementation audit for the exact code and test boundary.

- Native tracking, camera solving and Roto Brush analysis workflows, with real-footage and packaging acceptance still tracked separately.
- External effect packages and a Plugin Manager; Runtime Manager for supported local runtimes and models.
- A shared timeline/node workflow with Composition Input, Pre-comp, Sequencer, stable connected layers, and synced inspector edits.
- A smart Composition viewer, dockable panels, keyframe/graph editing, work areas, audio/video layers, recovery checkpoints, and local crash diagnostics.
- Color curves, keying, distortion/noise, particles, path modifiers, image generation, and a broader set of 3D materials, geometry, lights, and texture tools.
- Cached preview and Render Queue with image-sequence and macOS movie export paths.

See the [current implementation status](docs/LOCAL-IMPLEMENTATION-STATUS-1.02.33.md) and [documentation index](docs/FEATURE-INDEX.md) for detailed coverage and limits.

## Build the tagged alpha source

The repository contains a `v0.21.0` source tag, but no published GitHub Release or downloadable release asset was found on 2026-10-03. Follow [Build from source](docs/BUILDING.md) to build a checkout. The local 1.02.33 app/PKG described in the audit is a separate, older staged test artifact and is not available from this source tag.

The source tree includes sample projects; start with [the effects and camera source sample](examples/effects-camera-playground.json).

## Documentation

| Topic | Document |
| --- | --- |
| Workspace, authoring, animation and export | [User guide](docs/USER-GUIDE.md) |
| Local source and staged-bundle provenance, feature evidence, validation and gaps | [Implementation audit, 2026-10-03](docs/IMPLEMENTATION-AUDIT-2026-10-03.md) |
| Local implementation overview and open acceptance | [Implementation status 1.02.33](docs/LOCAL-IMPLEMENTATION-STATUS-1.02.33.md) |
| Feature specifications and workflow docs | [Documentation index](docs/FEATURE-INDEX.md) |
| Toolchains, builds and validation | [Building](docs/BUILDING.md) |
| Alpha/beta distribution, opt-in updates, and future plugin catalog | [Distribution and updates](docs/DISTRIBUTION-AND-UPDATES.md) |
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

On 2026-10-03, all-target Rust tests and formatting passed on the current local
source; `python3 tools/validate.py` stopped at strict Clippy on
`clippy::nonminimal_bool` in `src/workflows.rs:1907`. The GPU, Windows, release,
and artist-acceptance gates were not run. The staged 1.02.33 app predates some
dirty source changes and was not rebuilt or installed in this audit. Historical
GPU/test results describe only their dated candidates. See the [audit](docs/IMPLEMENTATION-AUDIT-2026-10-03.md).

The local bundle is ad-hoc signed, not a public distribution. The following
0.21.0 validation counts are historical evidence for the alpha source snapshot;
they are not verified against a downloadable GitHub release asset.

The 0.21.0 application build passed 161 Rust tests, formatting/lint checks, 163 real Metal correctness cases, benchmark/soak checks, and native codec/audio export and re-import checks. Native visual/gesture acceptance and Windows validation remain pending. Release attachments contain the build manifest and detailed evidence; these counts describe that release, not every later commit.

No open-source license has been selected for the project. Third-party license notices are included in the application bundle and described in the dependency inventory.

[Editable SRT captions](docs/CAPTIONS.md) — import, correct, style and publish timed text layers.

[Offline transcription and caption languages](docs/LANGUAGE-WORKFLOWS.md) · [Editable caption publication](docs/CAPTIONS.md)

[Caption workflow nodes and localized delivery example](docs/CAPTION-NODES.md)
