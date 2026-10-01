# Architecture

AetherFlow has one validated document owner, immutable render snapshots and explicit revision checks.

- `src/document.rs` defines the schema, feature gates, references and resource limits. Invalid documents are rejected before adoption.
- `src/session.rs` owns mutation, atomic command batches, undo/redo and revision state. `src/editor.rs` provides shared authoring commands.
- `src/evaluate.rs` evaluates rational-time animation, transforms and weighted temporal curves.
- `src/render.rs` is the CPU compositor. Image effects are in `src/effects.rs`; vector coverage, parenting, text, Bézier geometry and 3D composition have separate modules.
- `src/gpu.rs` implements a bounded supported rendering subset with CPU equivalence checks. Unsupported image effects and scene features use the CPU path.
- `src/bin/studio.rs` and `src/bin/studio_support/` implement the egui desktop workspace, timeline, project browser, previews, docking, graph editing and authoring tools.
- `src/export.rs` renders immutable queued snapshots. `src/movie.rs` invokes `native/Movie.swift` for macOS decoding, video encoding and audio mixing.
- `src/bin/bridge.rs` exposes the script protocol described in [PROTOCOL.md](../PROTOCOL.md).

Effect extensibility is an active development preview. `src/plugin_api.rs`
defines a versioned manifest registry and a one-shot stdio image-worker protocol;
the sample package in `examples/plugins/channel-gain/` is exercised by focused
API tests. Nine bundled color effects now use manifest metadata in the Studio
Effects catalog, document validation, Properties and renderer through
allowlisted compiled host adapters. Other built-in effects remain in the
compiled evaluator. Third-party worker packages are not yet loaded by Studio.
Worker discovery does not execute code, but an explicitly invoked worker
currently runs with the user's OS permissions; API permission declarations are
metadata only and no OS sandbox, persistent worker pool, timeout or cancellation
is implemented. See
[`EFFECT-PLUGIN-API-1.md`](EFFECT-PLUGIN-API-1.md) before treating this preview
as a supported third-party extension interface.

Project JSON explicitly declares required features. Older readers reject features they cannot interpret. Namespaced extensions preserve authoring metadata. The current schema implementation is authoritative; the contract document also contains historical milestones that should not be read as one current feature list.

Preview caches are bounded and tied to document session/revision/frame. Exports use composition resolution and immutable inputs. UI layout state is separate from authored visual content, although changing Node Editor connections changes actual effect order.

The initial Node Editor is a visual authoring surface for the existing ordered effect list, not an arbitrary graph execution engine. The initial camera operates on 3D planes/meshes with one camera per composition. See [limitations](LIMITATIONS.md).

## Alpha 0.22 image graph and temporal sampling

`node_graph` stores composition graphs in a versioned document extension, validates connections and cycles, and evaluates a memoized image graph through the connected output. Source nodes retain layer effects and flatten to RGBA. `channels` converts legacy vector tracks to scalar axes while retaining key times and tangents. `motion_blur` integrates premultiplied frames across the centered shutter interval and freezes unflagged layers at the current time. GPU capability checks route these new features to the CPU. Runtime sample overrides are never serialized.
