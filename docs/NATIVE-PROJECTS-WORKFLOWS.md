# Node workflows, native projects and render links — 0.29.0

See the [node library compatibility audit](NODE-LIBRARY-COMPATIBILITY.md) for Composition Input routes and the Text and Layers categories.

> **Snapshot note (2026-10-03):** The sections below preserve the 0.29.0
> workflow snapshot and its historical limitations. The current dirty local
> source has since added supported Pre-comp/Sequencer workflows and a bounded
> workflow-to-timeline bridge; it does not make every graph connection a live
> timeline layer. See the [current implementation matrix](IMPLEMENTATION-AUDIT-2026-10-03.md#project-timeline-node-editor-and-viewer).
> The workflow and bridge suites passed 12/12 and 13/13 respectively in the
> 2026-10-03 all-target test run. These local changes are not in GitHub main or
> the 0.21.0 alpha source tag.

## Direct generated-image and composition layers (local 2026-12-07)

In the unpublished local 1.02.33 source, connect a generated node's **Image**
output directly to a **Timeline Layers** socket on a bound **Composition Input**.
The bridge creates an ordinary editable layer in that composition; a manual
image-to-layer conversion node is unnecessary. Generate and retain a result
first: an empty generator or an item absent from its retained versions is
refused. The same source admission covers retained HDRI image assets, but does
not qualify an HDRI inference package.

A bound Composition Input's **Layer** output can also feed another composition's
Timeline Layers socket directly or through supported effects. Pre-comp outputs
retain their existing Layer connection. The bridge preserves source timing and
the target's settings; only the existing explicit Sequencer policy may extend
its target duration. Composition cycles and expansion/depth limits still apply.

New generated versions refresh the linked branch while retaining the connection,
generated-composition and public timeline-layer identities. Disconnect removes
that connection's owned layer; a duplicated layer that still references the
branch keeps it alive. Reordering, layer inspector edits and normal Undo/Redo
continue through the existing shared bridge. This is a bounded source-policy
extension, not a conversion of every graph port into a Layer.

Focused checks on macOS / Apple M4, 2026-12-07: `sh tools/cargo.sh test --offline
--locked --test workflows` passed 16 tests (zero failures, three ignored), and
`sh tools/cargo.sh test --offline --locked --bin aetherflow-studio
image_generator_image_port_routes_through_timeline_connect_action` passed one
synthetic egui socket/commit/Undo/Redo test. The tests import fixture PNGs using
`generation::accept`; they do not run a model or establish native mouse/keyboard
acceptance. Current provider/build evidence is tracked separately in
[Runtime model catalog](RUNTIME-MODEL-CATALOG.md). The older Artist workflow
section below describes historical image overlays, not the current primary
Timeline Layers sockets.


The final real FLUX normal-provider follow-up generated both qualified sizes on
MLX Metal. A separate SDK probe accepted those actual files while retaining two
versions, saved/reopened, connected the result to a timeline composition and
read back a finite, covered 512×512 GPU frame. This is separate from the fixture
checks above and from unverified native UI clicks. The original ignored test
still fails because its setup clears prior version history. See the
[exact provider/persistence evidence](RUNTIME-MODEL-CATALOG.md#final-normal-provider-generation-and-independent-persistence-probe).

## Current Workflow effect lanes (local 1.02.33 source)

The selected Workflow effect inspector shows a compact key lane for each
supported property, with previous/next-key controls. Clicking a key marker
selects that exact key and seeks preview to the rounded, range-clamped Workflow
frame; following value/key edits use that preview frame. Clicking blank lane
space focuses the property row for Paste and clears key selection. A visible
key can be dragged to a snapped, clamped frame; for a group, other selected
keys keep exact relative offsets. Occupied-key collisions are refused and
Escape cancels. Delete/Backspace removes the exact selected key. Accepted
moves/deletes are one undoable edit, while lane navigation is not. Text-field
and outside-lane focus clears the key target. Out-of-range keys
remain selectable/navigation/deletable through their badges, but the badges
cannot be dragged directly; an out-of-range selected key can move as a group
member when another visible key is the drag anchor. Shift-select keys in one property lane, then use Copy/Paste from the
lane shortcuts or Edit menu. Paste aligns the earliest copied key to the
current Workflow preview frame and preserves exact relative times, values,
interpolation, and tangents. The destination must match effect kind, plug-in
identity when applicable, and property. Existing tracks keep their
interpolation; a new track inherits copied interpolation. A time collision
rejects the entire paste. Group paste and drag are undoable and use a common
exact time delta bounded by ±86,400 seconds. For drag, the visible anchor snaps
to a rounded, range-clamped frame; other selected keys keep their exact relative
offsets and can move outside the visible lane. An out-of-range badge cannot be
dragged directly, but its key may move as another key's selected group member.
Delete removes selected keys without moving them. Text controls retain native
clipboard behavior. Edit → Select All selects keys from the focused property
without changing document, preview, or undo history. In a focused Workflow
lane, Cmd+X copies the exact selection and removes it in one undoable commit;
text/modal focus guards and empty/stale-selection no-ops preserve normal editor
behavior. Drag from blank lane space to select visible keys in that one property:
a plain drag replaces the selection, while Shift-drag unions it with the current
selection. The band is clipped to the lane; clipped out-of-range badges are not
range-selectable, though their keys can move as selected group members. Escape,
stale revisions, text focus, and modal state cancel without editing the document
or changing the preview. Marker dragging remains separate. Cross-property
selection, value-batch editing, and the Workflow curve editor remain unavailable. These lanes are
separate from the ordinary layer Effects Timeline and do not make every
Workflow property animatable. See the
[current implementation audit](IMPLEMENTATION-AUDIT-2026-10-03.md) for evidence
and boundaries.

When a key is selected, a separate inspector field edits only that exact
numeric or RGB-channel key value, preserving its rational time and neighboring
metadata. Ordinary sampled property controls still edit at the rounded preview
frame. Enter, Tab, or valid owner-local pointer blur commits a changed value as
one undo step; confirming an unchanged value leaves history unchanged. Escape,
invalid input, or stale revision cannot write. A valid blur to blank lane space
commits the selected-key value while retaining empty lane focus.
The accepted Workflow Book is rebuilt and checked. This field does not add
multi-key value editing or a curve/tangent editor. The UI evidence is synthetic
egui input, not native artist acceptance.

With keys selected in the focused property, **Edit → Duplicate Keys** (Cmd+D)
copies them to a position one Workflow frame after the last selected key.
Exact relative times, values, and tangents are retained; the reusable
Copy/Paste clipboard is unchanged. The operation is one undoable edit and
rejects any occupied destination time atomically. Without a focused key lane,
Duplicate retains its normal node/layer behavior. Text focus and stale lane
targets cannot redirect it to layer duplication.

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
