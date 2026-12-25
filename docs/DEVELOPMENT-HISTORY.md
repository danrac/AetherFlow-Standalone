> **Status update (2026-12-24):** See [the current development roadmap and verified change log](DEVELOPMENT-ROADMAP.md). The October 2026 local snapshot and earlier development history below remain historical context; for published versions, see [GitHub Releases](https://github.com/danrac/AetherFlow-Standalone/releases).

# Current local source snapshot — APP_VERSION 1.02.33 (unpublished)

The local working tree contains substantial uncommitted work beyond GitHub
`main` and beyond the previously staged 1.02.33 side-by-side app. On
2026-10-03, all-target Rust tests and formatting passed; the fast validator
stopped at strict Clippy (`nonminimal_bool`, `src/workflows.rs:1907`). GPU,
Windows, distribution and manual artist acceptance were not run. The current
implementation audit records feature scope and evidence in
[IMPLEMENTATION-AUDIT-2026-10-03.md](IMPLEMENTATION-AUDIT-2026-10-03.md).

**GitHub `main` and tag `v0.21.0` remain the alpha source baseline.** The GitHub
Releases API returned no published release object on 2026-10-03, so a
downloadable application is not verified. The local notes
below describe historical local development snapshots unless a corresponding
published GitHub release is explicitly identified. They must not be read as
features shipped in 0.21.0.

# Historical local alpha 0.21.0 snapshot

Dockable Render Queue with per-job H.264/ProRes export, stable graph layout and weighted tangents, expanded effects, a first effect Node Editor, 2D-to-3D layer toggles and a keyable composition camera. See PROTOTYPE.md for controls and the explicit alpha limits. Source color precision remains 8-bit for video; ProRes 4444 retains alpha.

# Latest: working native alpha 0.20.0

Version 0.20.0 moves Composition Fit/Zoom into the bottom toolbar, clips the viewer under UI chrome, adds dedicated Point Selection and Convert Point tools, fixes closing paths, supports point marquee/group movement and converts primitive shapes/masks to editable paths.

Version 0.19.0 repairs Bézier selection/history, rerasterizes the visible 2D viewport at zoom resolution, restores heading-click collapse, and adds single-row global timeline columns, unrestricted clipped split widths and Shift-wheel time zoom.

Version 0.18.0 adds draggable split/stack/floating panels, safe/thirds overlays, Text and cubic Pen tools, independent tangent controls, Project composition properties, inline item renaming, icon-open behavior, composition-local text presentation and Frames/Timecode display. Shape coverage uses a 4× intermediate mask.

Version 0.17.0 adds persistent deselection, antialiased vector shapes/masks, refresh frame retention, Item viewer navigation, collapsible side stacks and a resizable layer/time divider.

Version 0.16.0 adds live Composition text editing, typed text sources, fitted text bounds, system-font dropdowns, multi-selection Font controls, fill/stroke, and Window-menu panel visibility.

Version 0.15.0 adds live cached-frame coverage, a split layer-list/graph timeline, draggable playback/render work areas, wheel zoom, panel hover borders and validated 2D parenting.

Version 0.14.0 adds shared multi-key selection/editing, graph scrubbing, bounded preview caching and interactive 2D scaling handles.

Version 0.13.0 adds panel hover routing, internal authoring copy/paste, anchor dragging, middle-mouse zoom, desktop imports, value graphs, editable vector text sources and pre-compose. See PROTOTYPE.md for usage and limits.

Version 0.12.0 replaces blocky numeric inputs with compact underlined scrub fields and adds closable timeline composition tabs with per-composition playhead memory.

Version 0.11.1 refines the Project browser with consistent compact rows, selection-wide folder disclosure and undoable folder reparenting.

The previous pass repairs split viewer/panel interactions and adds a nested Project tree, multi-item operations, Effects System dropdown, nine transfer modes and Alpha/Luma matte connections. See PROTOTYPE.md for usage, CPU rendering scope and remaining alpha limitations.

Reusable shape sources, multi-layer selection, dockable authoring panels, split Composition/Item views, an Effects panel, Project Settings and application keyboard preferences are implemented. See PROTOTYPE.md for usage and current limits.

The current alpha uses native creation/import menus, compact Project rows, folder and composition drops, visible drag placement feedback, and a compact icon timeline header. Escape cancels Project drags. See PROTOTYPE.md for current usage and limitations; the sections below retain the earlier engineering milestones.

See [PROTOTYPE.md](../PROTOTYPE.md) for the runnable app, usage, evidence and limits.
AFS-003 was authorized by the founder’s request to continue to a working prototype.
Version 0.8 adds shared live scrubbing, visible draggable/trimmed clip bars, corrected playback, Project-to-timeline drops, Finder reveal and XYZ mesh transforms. The earlier archives remain preserved milestone baselines. Version 0.7 adds reusable project items, multiple/nested compositions, draggable color-labeled layer cards, compact key controls, animated transforms, color effects, image/SVG/video/audio/OBJ imports, collected media, and audio-bearing MP4 export. Native macOS menus and earlier authoring/export tools remain available.

# AetherFlow headless correctness slice

**AFS-001 + AFS-002 · CPU/GPU engineering prototype.** Implements the bounded
correctness and GPU experiments from foundation 0.1.0. The later AFS-003 prototype adds the GUI and private script protocol; 0.7 adds bounded media decoding; no AI or Blender. The founder explicitly dispatched AFS-002 after CPU review.
Read [GPU-EXPERIMENT.md](../GPU-EXPERIMENT.md) and [GPU results](../out/gpu/RESULT.md).
The directory and scoped branch retain their original AFS-001 names; the original
AFS-001 source-and-evidence ZIP remains preserved in the parent directory.

## Run

This checkout has Rust **1.95.0** installed only under `.tooling/`, with no global
PATH/profile changes. Dependencies are pinned in Cargo.toml/Cargo.lock and cached
locally. The declared minimum is 1.95.0; earlier toolchains were not tested.
Python 3.9+ with standard library only runs validation (tested interpreter identity
is recorded by the report). Use:

```sh
python3 tools/validate.py
sh tools/cargo.sh run --offline --locked --release --bin afs -- render examples/two-solids.json --frames 0,6,12,23 --output out/frames
```

The first command formats-checks, lints, tests, builds, renders, independently
decodes PNG output, checks invalid-frame refusal and reproducibility, and writes
out/validation-report.json (historical generated artifact: `out/validation-report.json`). It works offline now
that this checkout's toolchain and dependencies are installed. A fresh copy needs
the declared toolchain and lockfile dependencies provisioned; the archive does
not contain the toolchain/cache. `tools/cargo.sh` deliberately uses local paths.
A future installer must never silently create global environments.

## Contract and APIs

[CONTRACT.md](../CONTRACT.md) defines the implemented subset and differences from
future architecture. Modules: document, evaluate, render, session and storage.
`Document::parse/validate/serialize`, `Session::snapshot/apply/undo/redo`,
`render::at_frame/at_time`, and `SaveTarget::save` are functioning Rust APIs.
The original CLI exports selected frames. The later afs-bridge adds a private stdio command/query protocol and optional Python example; no network command server exists.

A command batch changes base position/opacity or replaces a track. An animated
property's track overrides its base value; changing its base does not remove keys.
Snapshots are owned clones. The owner compares both session and revision to reject
stale render/save results. Nothing presents a frame automatically in this slice.
History stores bounded before/after snapshots as inverse state (64 undo items),
not a generic event-sourcing system. No-op batches do not advance revision.

## Independent evidence

The tests use hard-coded expected frame values plus an independent f64 formula
for 48 alpha/opacity combinations. The Python verifier decodes RGBA8 PNG chunks,
CRC, zlib and scanline filters without calling the Rust encoder/renderer/transfer
function, then compares every decoded pixel to the founding hand-authored table.
Raw premultiplied pixels and exact rational sample time accompany each PNG.

Frame 0 (historical generated artifact: `out/frames/frame-0000.png`), frame 6 (historical generated artifact: `out/frames/frame-0006.png`),
frame 12 (historical generated artifact: `out/frames/frame-0012.png`), frame 23 (historical generated artifact: `out/frames/frame-0023.png`).
These are deliberately 4×2 test images, not visual product demos.

## Limits and unresolved gates

One composition; up to 256 normal solid layers using only linear position/opacity
tracks; no referenced effects or hidden-input dependency graph is implemented.
The default fixture has exactly two solids. This small generalized count permits
later same-operator stress tests without claiming extra creative capabilities.
16 MiB JSON input/serialized content; 16,384 total keys (raised for full-clip camera solve projects); 2,073,600 pixels (1080p; raised for BENCH-02); positive
solid size and position magnitude bounded at 1e9. Working RGBA occupies at most
31.64 MiB, encoded-pixel staging 7.91 MiB, plus PNG compression/output, document and
history allocations. These are logical allocation bounds, not measured peak RSS.
Raw JSON diagnostics can be larger; this CLI writes them one frame at a time.

Save is same-directory write/flush/replace with directory synchronization on Unix.
Fault tests preserve the previous destination and remove incomplete temps. Existing
external modification is detected against an opened save target. There is no OS
multi-writer lock: a separate process changing the destination in the small final
check/rename window remains a known race. Directory-sync failure after replacement
reports DURABILITY_UNCERTAIN rather than pretending rollback. Persistent recovery
journals/backups, crash-kill tests and Windows replacement semantics are deferred.

The actual task host reports an Apple M4 Mac mini with 32 GB RAM. Metal rendering
is measured in AFS-002; this does not identify machine ownership. No independent
human graphics review, artist acceptance, Windows validation or release checks
occurred. Source identity is an uncommitted scoped local Git branch plus file
inventory hash; no remote or commit was created. AFS-003 now has a working bounded prototype; broader acceptance gaps are recorded in PROTOTYPE.md.


### 0.9 alpha extension

Compact icon toolbar, grouped properties, floating workspace panels, an After Effects-style Project browser with persistent one-level folders, Item Viewer, serial render queue, rectangle/ellipse shapes and masks, and keyable XYZ OBJ transforms with shared opaque scene depth are implemented. New document features: `animated-3d.v1`, `shape-masks.v1`, `scene-3d.v1`. See PROTOTYPE.md for alpha bounds and usage. Validation: 76 Rust tests, format/lint/release build and 163 real Metal cases passed.
