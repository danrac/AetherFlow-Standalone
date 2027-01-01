# Architecture

This document describes the current local source tree. For implementation and
validation scope, including the boundary between local source, staged app, and
GitHub, see the [2026-10-03 implementation audit](IMPLEMENTATION-AUDIT-2026-10-03.md).

## Core application

- `src/document.rs` defines the versioned schema, feature gates, references,
  and resource limits. Invalid documents are rejected before adoption.
- `src/session.rs` owns mutation, atomic command batches, undo/redo, and
  revision state. `src/editor.rs` provides shared authoring commands.
- `src/evaluate.rs` evaluates rational-time animation, transforms, and effect
  parameter tracks for the supported parameter subset.
- `src/render.rs` is the CPU compositor. `src/effects.rs`, `src/path_geometry.rs`,
  `src/scene3d.rs`, and related modules implement specialized render paths.
- `src/gpu.rs`, `src/gpu_scene.rs`, and `shaders/` implement bounded GPU paths;
  unsupported features can use CPU fallback. Current Metal parity and
  performance acceptance are not established by this audit.
- `src/bin/studio.rs` and `src/bin/studio_support/` implement the egui desktop
  workspace, timeline, previews, graph and workflow editors, and authoring UI.
- `src/export.rs` renders queued snapshots. `src/movie.rs` invokes
  `native/Movie.swift` for macOS media decode, video encoding, and audio mix.
- `src/bin/bridge.rs` exposes the script protocol in [PROTOCOL.md](../PROTOCOL.md).

## Graphs and compositions

`src/node_graph.rs` stores a versioned composition DAG. Connections are
validated, cycles are rejected, and image outputs are memoized during
evaluation. The graph supports branching and reuse but primarily transports
RGBA images; specialized layer contribution sockets do not make it a general
typed graph for arbitrary media, audio, geometry, or control values.

`src/workflows.rs` contains higher-level composition workflows. Supported
workflow operations can materialize and synchronize canonical timeline layers;
Pre-comp creates or reuses a project composition, and Sequencer arranges
composition sources with per-slot frame offsets. Those bridges have bounded
supported operations and are distinct from arbitrary graph-node evaluation.
The timeline and graph should not be described as universally
bidirectionally-synchronized.

Project JSON declares required features. Older readers reject features they
cannot interpret. Namespaced extensions preserve authoring metadata. The
versioned document schema is authoritative; historical contract and release
notes describe the snapshot named in those documents, not every later local
change.

## Cameras, parenting, and animation

The legacy project contract remains single-camera unless `multiple-cameras.v1`
is enabled. That extension allows up to 32 camera layers; the first visible,
time-active camera is selected for render. The Editor Perspective camera is a
preview/navigation camera and is separate from composition render cameras.

Layer parenting currently supplies 2D affine transforms used by the 2D and 3D
render paths; it does not implement a general parented XYZ scene hierarchy.
Effect parameters can carry and sample animation tracks for supported numeric
parameters, but the regular Effects inspector does not provide general
keyframe authoring for every effect control.

## Effects and external workers

The effect catalog, manifest registry, host adapters, and worker protocols are
connected for the supported effect packages. The Plugin Manager controls
discovery and next-launch enable preferences. This is a developer-preview
package interface, not a stable unrestricted native binary ABI. Strict macOS
App Sandbox helpers and brokers cover selected enrolled workers, including
frame effects and analysis helpers in source. Arbitrary third-party native
plugins are not enrolled, development legacy mode is not confined, and
equivalent Windows/Linux isolation is not established. The staged app examined
by the audit does not contain the Camera and Roto helpers.

## Playback, cache, and export

Preview caches are bounded and associated with document revision and frame.
Cached frame availability does not alone prove smooth screen presentation or a
real-time frame cadence. Exports use composition resolution and immutable
inputs. UI layout state is separate from authored visual content; changing
composition graph connections changes graph evaluation order, while timeline
layer order is represented by the project layer stack.

## Version boundary

`APP_VERSION` in the active local checkout is 1.02.33. GitHub `main` and tag
`v0.21.0` remain at the alpha source baseline. The GitHub Releases API returned
no release object on 2026-10-03, so a published binary is not verified. The
dirty local source tree
contains work not present in that remote baseline, and the staged app is a
separate artifact with its own recorded source boundary. See the audit before
making availability or release-readiness claims.

## Agent control reconciliation (2026-12-14 development source)

The historical sections above describe their named snapshots. The current local
agent/control inventory, source boundary, completed Human Review Packet
reconciliation and capability gaps are recorded in
Agentic creative control audit (internal report not distributed).
Native agents already use scoped `capabilities::dispatch` grants, scratch journals
and the bounded `capabilities::live` Client/Host queue. Studio remains the live
Session owner. Semantic intent drafts, model reasoning, advisory vision and
trusted command authorization are distinct systems.

The first audit milestone introduced a read-only headless MCP adapter. That
historical limitation is superseded by the live creative-control continuation
below and its actual benchmark evidence. The private `afs-bridge` remains an
independent headless construction/testing interface.

## Optional creative control continuation

The current MCP/live-control vertical slice builds on the existing native
Client/Host queue and scoped dispatcher. `capabilities::control` is the typed
transport-neutral boundary; `capabilities::ipc` forwards requests to Studio's sole
Session owner. `mcp` adapts stdio JSON-RPC and returns actual revision-tagged GPU
PNG content. Native `creative::Operation` composes the existing Commands rather
than implementing document semantics in the adapter. Host Grants pin authoring,
source/font/output scope and preservation criteria. Immutable previews are
revalidated against owner revision before accepting their results.

`agents::Run` now has an explicit optional creative-plan artifact and general
`design.review` support alongside the specialized production workflow. The same
native snapshot request returns images to external clients or supplies the
existing enrolled local vision provider. Semantic report runs cannot enable the
creative planning mode. Plans and critiques confer no execution authority.
Knowledge/reference retrieval is local and bounded; artist approval and digests
are host inputs, never model-assigned permissions. Current evidence, coverage and
limitations: implementation report (internal report not distributed).
