# Node workflows, native projects and render links — 0.29.0

> **Snapshot note (2026-10-03):** The sections below preserve the 0.29.0
> workflow snapshot and its historical limitations. The current dirty local
> source has since added supported Pre-comp/Sequencer workflows and a bounded
> workflow-to-timeline bridge; it does not make every graph connection a live
> timeline layer. See the [current implementation matrix](IMPLEMENTATION-AUDIT-2026-10-03.md#project-timeline-node-editor-and-viewer).
> The workflow and bridge suites passed 12/12 and 13/13 respectively in the
> 2026-10-03 all-target test run. These local changes are not in GitHub main or
> the 0.21.0 alpha source tag.

## Artist workflow

Open **Window → Node Editor**. The Node Library now shows bordered modules in expandable Inputs, Compositing, Outputs, Keying, Blur & Glow, Generate, Distort and Color groups. Search filters modules. Drag a module into the graph or double-click it to add it.

Add **Composition Input**, select it, then choose a composition in the inspector. **Image inputs** sets zero to eight optional sockets. Connect Image outputs to these sockets to composite images over the selected composition in socket order, using normal over. Empty sockets are skipped. These are image overlays; they do not replace individual layers inside the source composition.

Connect the composition node's Image output to **Viewer** or **Render**. Select Viewer and use Preview output, or select Render and use Add to render queue. Render creates a new composition snapshot and queues its work range with the existing output defaults. Editing the workflow later does not alter previously created snapshots or queued jobs. The source composition remains unchanged. Existing graph limits, including 64 evaluated nodes, still apply; multiple composition inputs can expand into several evaluated nodes.

Workflow tabs and presets remain project-level. Composition nodes in imported presets relink by a unique matching composition name/type. Review bindings after loading a preset into a different project.

## Null items and tracking

**Layer → New Null** creates a project item and an instance in the active composition. Nulls support layer transforms, animation and parenting, and never render, even if their visibility is enabled. Reuse the project item by dragging it into a composition. Newly baked tracking helpers use this type. Older helper layers retain their existing representation.

In **Window → Tracking**, drag anywhere inside the feature box to move its feature center. Drag the corner handle to resize; drag the yellow attachment handle independently. Moving the feature preserves its attachment location through the offset, and commits one undo action on release. The numerical controls remain available. Analysis and correction behavior are described in [Tracking and Chroma Key](TRACKING-KEYER.md).

## Project saves

New projects default to **.afp**. Existing **.aetherflow** projects remain readable. This is an explicitly versioned native envelope: `AETHERFLOW PROJECT 1` followed by a newline and the existing validated JSON document. It preserves the existing document schema, atomic save/conflict checks, relative asset paths and 16 MiB document bound. It is not a media archive. Legacy JSON projects still open and can still be saved as JSON. Collect Project writes a native project alongside collected media.

Use File → Open, drop one .afp or .aetherflow file into the application, or pass its path as the first startup argument. Finder file association / double-click delivery is not implemented in this alpha.

## Render project links

**AetherFlow → Preferences…** (Cmd+,) contains global interface, navigation and keyboard settings, plus **Embed project path in renders**. Save preferences to persist them. This option defaults on.

When enabled and the project has a saved file, newly queued renders, single-frame PNG exports and command-line exports record the absolute project path and composition ID. PNG uses an iTXt entry named `AetherFlow.Project`; MOV and MP4 use a QuickTime description metadata item. The payload identifies `aetherflow.render-origin`, version 1. Audio mixing preserves the metadata. Existing queued jobs retain their captured settings.

Use **File → Open Project from Render…**, select a PNG, MOV or MP4, and AetherFlow opens the linked project through the normal unsaved-change flow. This is a locator, not an embedded project backup: the saved project and referenced media must still exist, and unsaved edits are not recoverable from the render. A moved/missing project produces an error. Unsaved projects have no link. Metadata stripped by another application cannot be recovered. The optional absolute path can reveal folder names to render recipients; disable embedding when that is unwanted.

## Implementation and validation

Document/edit/render changes reuse `src/document.rs`, `editor.rs`, `tracking.rs`, `storage.rs`, `render.rs`, `export.rs`, `movie.rs` and existing undo commands. `src/provenance.rs` validates the small metadata record; `native/Movie.swift` reads/writes it using AVFoundation. Node behavior lives in `src/workflows.rs` and the existing native Node Editor. There are no new dependencies or external services.

The standard suite verifies native/legacy save round-trips, unknown-version rejection, atomic saves, PNG pixels and metadata, non-rendering Null instances, dynamic composition inputs and Viewer/Render image output. Egui tests exercise feature-box dragging with preserved attachment and a single undo. Native macOS tests verify H.264, ProRes 422 and ProRes 4444 metadata after audio mixing, and existing video-only/no-overwrite behavior. Windows native codec and UI validation remain NOT RUN.
