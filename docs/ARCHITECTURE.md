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

Project JSON explicitly declares required features. Older readers reject features they cannot interpret. Namespaced extensions preserve authoring metadata. The current schema implementation is authoritative; the contract document also contains historical milestones that should not be read as one current feature list.

Preview caches are bounded and tied to document session/revision/frame. Exports use composition resolution and immutable inputs. UI layout state is separate from authored visual content, although changing Node Editor connections changes actual effect order.

The initial Node Editor is a visual authoring surface for the existing ordered effect list, not an arbitrary graph execution engine. The initial camera operates on 3D planes/meshes with one camera per composition. See [limitations](LIMITATIONS.md).
