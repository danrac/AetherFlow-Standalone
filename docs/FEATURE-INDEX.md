# AetherFlow documentation index

For the inspected local source implementation, start with the
[2026-10-03 audit](IMPLEMENTATION-AUDIT-2026-10-03.md), then read [Local
implementation status 1.02.33](LOCAL-IMPLEMENTATION-STATUS-1.02.33.md). The
audit distinguishes local uncommitted source, staged bundle, GitHub `main`, and
tag `v0.21.0`. No GitHub Release object was found on 2026-10-03. This page
indexes feature contracts, workflows, test evidence, and historical design notes.

## Getting started and distribution

- [User guide](USER-GUIDE.md) — workspace, timeline, viewers, effects, nodes,
  animation, and exports.
- [Building](BUILDING.md) — toolchains, local builds, and validation.
- [Distribution and updates](DISTRIBUTION-AND-UPDATES.md) — local packages,
  optional update checks, plugin package locations, and release prerequisites.
- [Known limitations](LIMITATIONS.md) — unsupported behavior and validation
  boundaries.
- [Recovery checkpoints](RECOVERY.md) and [crash reports](CRASH-REPORTS.md) —
  local recovery and diagnostic data handling.

## Timeline, viewers, and node workflows

- [EffectCraft workflow follow-up](EFFECTCRAFT-WORKFLOW-PLAN.md) — local workflow improvements and snapshot-specific acceptance.
- [Dedicated Shape items and geometry Contents](SHAPE-CONTENTS.md) — editable shared 2D geometry, ordered operators, and shape-tool dropdown.
- [Persistent masks and animation](MASK-ANIMATION.md) — saved names/IDs, inline 2D mask keyframes, cubic path editing, and validation boundaries.
- [HD mask rendering](MASK-HD-PERFORMANCE.md) — native GPU optimization measurements, pixel-parity checks, and current local-build acceptance.
- [Mask reuse and viewer performance](MASK-REUSE-AND-VIEWER-PERFORMANCE.md) — filtered GPU coverage reuse, HD/4K dual-view validation, and bounded memory accounting.
- [Uncached mask performance](MASK-UNCACHED-PERFORMANCE.md) — direct packed coverage, bounded filter dispatch, fresh-frame benchmarks and live playback acceptance.
- [Node editor overhaul](NODE-EDITOR-OVERHAUL.md) — shared composition layers,
  graph inputs, timeline bridges, and supported socket semantics.
- [Native projects and workflows](NATIVE-PROJECTS-WORKFLOWS.md) — project
  compositions and workflow graph behavior.
- [Node Canvas](NODE-CANVAS.md) and [node navigation](NODE-NAVIGATION-UPDATE.md)
  — graph editing, viewer routing, navigation, and selection.
- [Timeline viewer integration](TIMELINE-VIEWERS-071.md) — composition viewer,
  node viewer, and view controls.
- [Timeline shortcuts](TIMELINE-SHORTCUTS-074.md),
  [layer-stack shortcuts](LAYER-STACK-SHORTCUTS-076.md),
  [modifier keyframes](MODIFIER-KEYFRAMES-080.md), and
  [sequence audio](SEQUENCE-AUDIO.md).
- [Picture Sequence](PICTURE-SEQUENCE.md), [Sequencer and transitions](SEQUENCE-TRANSITIONS.md),
  and [batch outputs](BATCH-OUTPUTS.md).

## Effects, plugins, and runtime components

- [Model-library management](MODEL-LIBRARY-MANAGEMENT.md) — configurable Standalone library, component admission, optional verified backup and acceptance limits.
- [Storage locations](STORAGE-LOCATIONS.md) — external project/model stores, compatibility paths, verified cleanup and retained internal data.

- [Effect plugin API](EFFECT-PLUGIN-API-1.md) — manifests, parameter schemas,
  frame workers, and compatibility behavior.
- [Plugin sandbox plan](PLUGIN-SANDBOX-PLAN.md) and
  [macOS sandbox enforcement](PLUGIN-SANDBOX-ENFORCEMENT.md) — trust model,
  helper enrollment, evidence, and remaining platform limits.
- [Runtime Manager](RUNTIME-MANAGER.md) — supported local model/runtime status and actions.
- [Runtime model locations and image providers](RUNTIME-MODEL-CATALOG.md) — shared-root discovery, explicit bindings, FLUX routing, measured inference and remaining acceptance.
- [Local generative AI initiative](GENERATION-INITIATIVE.md) — existing model
  inventory, hardware evidence, roadmap, and Sugi & Nawa validation.
- [Effects in Properties](EFFECTS-PROPERTIES-10214.md),
  [effect controls](EFFECT-CONTROLS.md), and
  [render quality](RENDER-QUALITY.md).
- [Particle system design](PARTICLE-SYSTEM-DESIGN.md),
  [Trim Paths design](TRIM-PATHS-DESIGN.md),
  [Turbulence controls](TURBULENCE-NOISE-OCTAVES.md),
  [Voronoi controls](VORONOI-TRANSFORM-JITTER.md), and
  [Gradient controls](GRADIENT-CONTROLS.md).
- [Captions](CAPTIONS.md), [caption nodes](CAPTION-NODES.md),
  [language workflows](LANGUAGE-WORKFLOWS.md),
  [Roto Brush](ROTO-BRUSH.md), and [camera tracking](CAMERA-SOLVING-STATUS.md).

## Rendering, image quality, and 3D

- [Image formats and precision](IMAGE-FORMATS-AND-PRECISION.md),
  [texture filtering](TEXTURE-FILTERING.md),
  [texture mapping](TEXTURE-MAPPING.md), and
  [GPU texture cache](GPU-TEXTURE-CACHE.md).
- [3D scene renderer](GPU-SCENE.md), [native primitives](NATIVE-PRIMITIVES.md),
  [mesh textures](MESH-TEXTURES.md), [normal maps](NORMAL-MAPS.md),
  [height displacement](HEIGHT-DISPLACEMENT.md),
  [materials](MESH-MATERIAL-NODE.md), and [lighting](SCENE-LIGHTS.md).
- [Editor camera](EDITOR-CAMERA.md), [universal manipulator](UNIVERSAL-GIZMO-PREVIEW-083.md),
  [live 3D text](LIVE-TEXT3D.md), and [text bevels](LIVE-TEXT-BEVELS.md).

## Current evidence and history

- [Implementation audit, 2026-10-03](IMPLEMENTATION-AUDIT-2026-10-03.md) is
  authoritative for local source evidence, testing, and scope limits.
- [Current implementation status](LOCAL-IMPLEMENTATION-STATUS-1.02.33.md)
  summarizes the local version and outstanding acceptance gates; it does not
  claim the staged bundle contains all dirty source changes.
- [Next-version handoff](NEXT-VERSION-HANDOFF.md) and
  [roadmap](NEXT-VERSION-ROADMAP.md) include dated development notes. Treat
  older entries as historical unless their evidence is explicitly re-run for
  the current checkout.
- [Release notes](releases/) preserve the 0.21.0 alpha source snapshot and
  later local-alpha snapshots. Only the 0.21.0 tag is verified on GitHub for this audit;
  later notes do not describe the GitHub checkout or the unpublished 1.02.33
  local test app.

- [Source color interpretation](SOURCE-COLOR-INTERPRETATION.md) (source-color.v1)
- [Color finishing and output profiles](COLOR-FINISHING.md) (color-finishing.v1)
