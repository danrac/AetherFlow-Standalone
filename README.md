# AetherFlow Standalone

A native motion-design and compositing application for macOS, built with Rust, egui and a macOS media helper.

**Current local build: 1.02.33 (unpublished test build); latest published release: 0.21.0.** The local app is a development build with explicit limits, not a production-ready replacement for an established compositor. See [current implementation status](docs/LOCAL-IMPLEMENTATION-STATUS-1.02.33.md) for what is included and what remains unverified.

[Download the published 0.21.0 alpha](https://github.com/danrac/AetherFlow-Standalone/releases/tag/v0.21.0) · [User guide](docs/USER-GUIDE.md) · [Build from source](docs/BUILDING.md) · [Current implementation status](docs/LOCAL-IMPLEMENTATION-STATUS-1.02.33.md) · [Documentation index](docs/FEATURE-INDEX.md)

[Rendering quality and soft shadows](docs/RENDER-QUALITY.md) · [Live text bevels and materials](docs/LIVE-TEXT-BEVELS.md) · [Environment image reflections](docs/ENVIRONMENT-REFLECTIONS.md) · [Source-color fix](docs/SOURCE-COLOR-0831.md) · [Universal 3D manipulator and preview quality](docs/UNIVERSAL-GIZMO-PREVIEW-083.md) · [Point tracking and Chroma Key](docs/TRACKING-KEYER.md) · [Measured validation and limits](docs/TRACKING-KEYER-VALIDATION.md)

[Image formats and 8/16/32 bpc](docs/IMAGE-FORMATS-AND-PRECISION.md) · [Timeline/Roto workflow update](docs/WORKFLOW-UPDATE-0321.md) · [0.32 baseline](docs/releases/v0.32.0.md) · [Nodes, native projects and render links](docs/NATIVE-PROJECTS-WORKFLOWS.md)

[Tracking in the Item Viewer](docs/TRACKING-ITEM-VIEWER.md) · [Luma Key](docs/LUMA-KEY.md) · [Diffuse environment lighting](docs/ENVIRONMENT-LIGHTING.md) · [Scene lights and hard shadows](docs/SCENE-LIGHTS.md) · [Animated light controller](docs/LIGHT-CONTROLLER.md) · [Fill lighting](docs/FILL-LIGHT.md) · [Texture filtering](docs/TEXTURE-FILTERING.md) · [Native primitive textures](docs/PRIMITIVE-TEXTURES.md) · [Texture upload reuse](docs/GPU-TEXTURE-CACHE.md) · [Texture tiling](docs/TEXTURE-MAPPING.md) · [GPU mesh textures](docs/GPU-MESH-TEXTURES.md) · [Mesh image textures](docs/MESH-TEXTURES.md) · [Imported OBJ normals](docs/IMPORTED-MESH-NORMALS.md) · [Smooth primitive lighting](docs/SMOOTH-PRIMITIVES.md) · [3D antialiasing](docs/SCENE-ANTIALIASING.md) · [Live extruded text](docs/LIVE-TEXT3D.md) · [GPU mesh rendering](docs/GPU-SCENE.md) · [Editor camera navigation](docs/EDITOR-CAMERA.md) · [Native 3D primitives](docs/NATIVE-PRIMITIVES.md) · [Scalar expressions](docs/EXPRESSIONS.md) · [Live-editor scripting](docs/LIVE-SCRIPTING.md) · [Recovery checkpoints](docs/RECOVERY.md) · [Next-version roadmap](docs/NEXT-VERSION-ROADMAP.md)

[Mesh Material node](docs/MESH-MATERIAL-NODE.md) · [Adaptive height displacement](docs/HEIGHT-DISPLACEMENT.md) · [Shared Material nodes](docs/SHARED-MATERIAL-NODES.md) · [Evaluated texture branches](docs/EVALUATED-TEXTURE-BRANCHES.md) · [Normal maps](docs/NORMAL-MAPS.md) · [Material data maps](docs/MATERIAL-DATA-MAPS.md) · [Image and HDRI generator nodes](docs/GENERATION-NODES.md) · [Texture-map workflow](docs/GENERATIVE-MATERIAL-NODES.md)

## What is included

- Native tracking, camera solving and Roto Brush analysis workflows, with real-footage and packaging acceptance still tracked separately.
- External effect packages and a Plugin Manager; Runtime Manager for supported local runtimes and models.
- A shared timeline/node workflow with Composition Input, Pre-comp, Sequencer, stable connected layers, and synced inspector edits.
- A smart Composition viewer, dockable panels, keyframe/graph editing, work areas, audio/video layers, recovery checkpoints, and local crash diagnostics.
- Color curves, keying, distortion/noise, particles, path modifiers, image generation, and a broader set of 3D materials, geometry, lights, and texture tools.
- Cached preview and Render Queue with image-sequence and macOS movie export paths.

See the [current implementation status](docs/LOCAL-IMPLEMENTATION-STATUS-1.02.33.md) and [documentation index](docs/FEATURE-INDEX.md) for detailed coverage and limits.

## Run the published alpha

Download the macOS ARM64 ZIP from Releases, extract it, and open **AetherFlow Alpha 0.21.0.app**. The bundle targets macOS 13 or newer on Apple Silicon. It is locally ad-hoc signed, not Developer ID signed or notarized. If macOS blocks it, use Finder’s Open action or the application-specific approval in Privacy & Security after verifying the download. Do not disable Gatekeeper globally.

Keep existing versions open if they contain unsaved work. The release includes sample projects; start with **Effects and Camera.aetherflow.json** or [the source sample](examples/effects-camera-playground.json).

## Documentation

| Topic | Document |
| --- | --- |
| Workspace, authoring, animation and export | [User guide](docs/USER-GUIDE.md) |
| Current local build features, evidence and open acceptance | [Implementation status 1.02.33](docs/LOCAL-IMPLEMENTATION-STATUS-1.02.33.md) |
| Feature specifications and workflow docs | [Documentation index](docs/FEATURE-INDEX.md) |
| Toolchains, builds and validation | [Building](docs/BUILDING.md) |
| Alpha/beta distribution, opt-in updates, and future plugin catalog | [Distribution and updates](docs/DISTRIBUTION-AND-UPDATES.md) |
| Ownership, validation and rendering | [Architecture](docs/ARCHITECTURE.md) |
| Alpha scope and missing features | [Known limits](docs/LIMITATIONS.md) |
| Crash reports and local diagnostics | [Crash reports](docs/CRASH-REPORTS.md) |
| Current local changes and test evidence | [Implementation handoff](docs/NEXT-VERSION-HANDOFF.md) |
| Published release changes and evidence | [0.21.0 release notes](docs/releases/v0.21.0.md) |
| Script protocol | [Protocol](PROTOCOL.md) |
| Schema contract and historical additions | [Contract](CONTRACT.md) |
| Dependency inventory | [Dependencies](DEPENDENCIES.md) |
| Contribution process | [Contributing](CONTRIBUTING.md) |

## Validation status

The 1.02.33 local test bundle builds and stages successfully. In the current
checkout, all-target Rust tests and formatting passed; the full fast validator
is **not fully green** because strict Clippy stops on a `nonminimal_bool` warning
in `src/workflows.rs`. Current-branch real-GPU validation and live artist
acceptance were not run in this check. Historical GPU/test results describe only
the dated candidates that produced them. See [current implementation status](docs/LOCAL-IMPLEMENTATION-STATUS-1.02.33.md).

The local bundle is ad-hoc signed, not a public distribution. The published
0.21.0 app's validation counts below apply only to that release.

The 0.21.0 application build passed 161 Rust tests, formatting/lint checks, 163 real Metal correctness cases, benchmark/soak checks, and native codec/audio export and re-import checks. Native visual/gesture acceptance and Windows validation remain pending. Release attachments contain the build manifest and detailed evidence; these counts describe that release, not every later commit.

No open-source license has been selected for the project. Third-party license notices are included in the application bundle and described in the dependency inventory.

[Editable SRT captions](docs/CAPTIONS.md) — import, correct, style and publish timed text layers.

[Offline transcription and caption languages](docs/LANGUAGE-WORKFLOWS.md) · [Editable caption publication](docs/CAPTIONS.md)

[Caption workflow nodes and localized delivery example](docs/CAPTION-NODES.md)
