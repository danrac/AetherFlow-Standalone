# AetherFlow Standalone

A native motion-design and compositing application for macOS, built with Rust, egui and a macOS media helper.

**Current release: 0.21.0 alpha.** This is a working development build with explicit limits, not a production-ready replacement for an established compositor.

[Download the alpha](https://github.com/danrac/AetherFlow-Standalone/releases/tag/v0.21.0) · [User guide](docs/USER-GUIDE.md) · [Build from source](docs/BUILDING.md) · [Known limits](docs/LIMITATIONS.md)

## What is included

- Project assets, folders, compositions, multi-selection and drag-and-drop authoring.
- Resizable, dockable panels; Composition and Item viewers; timeline composition tabs.
- Layer timing, parenting, blend modes, alpha/luma mattes, keyframes and weighted value graphs.
- Vector shapes, editable Bézier paths and masks, live text and font controls.
- Preview caching, work areas, a dockable Render Queue and PNG sequence export.
- H.264 MP4, Apple ProRes 422 MOV and ProRes 4444 MOV with alpha, with per-job codec settings.
- Blur, Glow, procedural generators, distortion and color effects; an initial effect-chain Node Editor.
- 3D mesh/plane layers and an initial keyable composition camera.

## Run the alpha

Download the macOS ARM64 ZIP from Releases, extract it, and open **AetherFlow Alpha 0.21.0.app**. The bundle targets macOS 13 or newer on Apple Silicon. It is locally ad-hoc signed, not Developer ID signed or notarized. If macOS blocks it, use Finder’s Open action or the application-specific approval in Privacy & Security after verifying the download. Do not disable Gatekeeper globally.

Keep existing versions open if they contain unsaved work. The release includes sample projects; start with **Effects and Camera.aetherflow.json** or [the source sample](examples/effects-camera-playground.json).

## Documentation

| Topic | Document |
| --- | --- |
| Workspace, authoring, animation and export | [User guide](docs/USER-GUIDE.md) |
| Toolchains, builds and validation | [Building](docs/BUILDING.md) |
| Ownership, validation and rendering | [Architecture](docs/ARCHITECTURE.md) |
| Alpha scope and missing features | [Known limits](docs/LIMITATIONS.md) |
| Latest changes and test evidence | [0.21.0 release notes](docs/releases/v0.21.0.md) |
| Script protocol | [Protocol](PROTOCOL.md) |
| Schema contract and historical additions | [Contract](CONTRACT.md) |
| Dependency inventory | [Dependencies](DEPENDENCIES.md) |
| Contribution process | [Contributing](CONTRIBUTING.md) |

## Validation status

The 0.21.0 application build passed 161 Rust tests, formatting/lint checks, 163 real Metal correctness cases, benchmark/soak checks, and native codec/audio export and re-import checks. Native visual/gesture acceptance and Windows validation remain pending. Release attachments contain the build manifest and detailed evidence; these counts describe that release, not every later commit.

No open-source license has been selected for the project. Third-party license notices are included in the application bundle and described in the dependency inventory.
