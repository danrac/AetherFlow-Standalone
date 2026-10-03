# Node editor and composition model

## First slice: canonical layer inputs

The composition node graph remains an image-processing view over one
composition. Its Object Input nodes reference stable IDs already present in
`Composition.layers`; the composition's `layer_order` remains the single source
of truth for timeline order. The graph does not copy layer timing, keyframes,
transforms, or layer effect stacks.

The graph panel shows a vertical, draggable composition layer list in the same
front-to-back order as the timeline. A drop applies one undoable `layer_order`
edit after checking the captured session, revision, and composition. The list
and timeline selection follow the same stable layer ID. Reordering does not
rewrite graph nodes or connections. With the graph disabled, rendering follows
the normal timeline stack. With the graph enabled, its explicit connections
define processing and composite order, so a timeline reorder does not silently
alter a custom graph.
Current graph evaluation supports rendered color images only; audio-only and
camera layers do not advertise an image output. This is not a typed multi-port
graph contract.

If a layer referenced by an Object Input is deleted, the node retains its
well-formed ID as an unresolved binding so the timeline edit and project save
can succeed. The inspector reports the missing layer and allows rebinding;
rendering that connected node returns `MISSING_OBJECT`. Undo restores the same
layer ID and the Object Input works again. IDs that violate the project's
identifier format remain invalid.

Existing project-level Workflows remain unchanged. They continue to support
generation, presets, and building a separate composition. They are not
automatically migrated into live composition graphs, and workflow Build is not
the mechanism for editing an existing composition.

When an Object Input references a composition, its inspector now shows that
source composition's canonical layer list inline. The heading identifies the
shared source; add and reorder operations edit that real composition, so every
instance observes the same change. Add creates a canonical child layer and a
matching unconnected Object Input in the source composition graph in one
undoable document edit. The parent graph's selection, source binding, and
connections remain unchanged. A visible warning explains that adding an input
does not automatically connect it to an enabled custom graph. Inline reorder
captures the session, revision, parent node, instance layer, and source
composition, then rejects a stale or rebound drop. This is source-layer
management, not a multi-input composition node or new typed socket behavior.

## Timeline Stack source

`composition-stack.v1` adds an explicit Timeline Stack source node. It renders
the active composition through the canonical timeline renderer while bypassing
only that composition's own graph, then exposes the resulting RGBA image to
ordinary downstream image-processing nodes. The renderer continues to own
canonical layer membership/order, timing, transforms, effects, mattes, blend
modes, and grouped 3D composition. Nested compositions keep their own graph
evaluation. The existing Composition layers list above it remains the shared
selectable and reorderable source of truth. The opt-in feature below adds
stable-ID contribution sockets without changing legacy Timeline Stack nodes.
Adding Timeline Stack never rewrites an existing graph edge or changes graph
output wiring.

This is an opt-in composition render source. It remains distinct from the
versioned per-layer contribution mode described below: its output is the whole
canonical composition image, and its own graph is bypassed only while producing
that image.

## Opt-in per-layer contribution inputs

`composition-stack-inputs.v1` enables an explicit `layer_input` Object Input
and bindings on the Timeline Stack node. Legacy `source` Object Inputs remain
image sources unless the user opts into “Process this layer in graph”; existing
graphs are not converted automatically. The Timeline Stack editor and canvas
both list sockets for the composition's stable canonical layer IDs. A
contribution can connect only to the row for the same source layer, and
unbound rows continue through the normal timeline renderer. Connections are
undoable graph edits; the timeline remains the sole owner of layer order,
timing, animation, transforms, effects, and selection.

These are specialized post-appearance layer contributions, not general typed
image sockets. Each contribution is the canonical full-canvas premultiplied
result after that layer's appearance and matte processing and before its
composition blend. The compositor substitutes only that top-level layer's
contribution. Matte references continue to use canonical renders, so adding
an identity contribution does not change another layer's matte. Nested graph
evaluation carries the existing composition depth limit. Current support
excludes 3D/camera/light layers, modifier-expanded layers, motion blur, and
unsupported image-producing sources; the inspector reports why an input is
unavailable. Audio, arbitrary image ports, per-layer overrides inside matte
evaluation, and general graph port typing remain future work.

Focused headless Studio regressions cover the opt-in mode change, rejected
cross-layer wire, actual processed-output-to-matching-row connection, preserved
processing edge, one-edit undo/redo, save/reopen, and unresolved-source status
plus undoable disconnect. The native appearance and pointer feel have not been
visually inspected in this phase.

## Searchable node library

The composition graph's Add node menu is organized into Inputs, Effects,
Compositing, and Outputs. Search matches node names, broad categories, effect
families, and project-source types, so terms such as “Composition” or “Color”
find the relevant entries. Input availability is capability-based: audio-only
project items and the selected layer when it has no image output remain
disabled with a short reason. Existing text-rendering layers remain eligible
when they expose an image. The menu uses the manifest-aware effect catalog to
avoid duplicate aliases and omits Roto Brush (analysis workflow) and 3D Camera
Tracker (its layer-effect implementation intentionally leaves pixels
unchanged). The current graph still has image-only connections. Viewer / Output
is a singleton. Search stays open while typing, closes on Escape or outside
click, and selection closes it before committing one graph edit; Enter does
not implicitly select a result.

Focused headless Studio regressions passed for category-aware filtering and
typing/shortcut/Escape behavior, one-edit Matte insertion with undo, Viewer /
Output singleton behavior, and disabled audio/camera Object Inputs. The native
menu's appearance and scrolling feel have not been visually inspected.

## Canonical layer effects view

The Layer Effects view lists the selected layer's existing effect stack as
compact rows. Selecting a row uses the same effect selection and Properties
controls as the timeline; enabling or reordering a row edits the canonical
`Layer.effects` stack. A reorder is one undoable stack command and preserves
stable effect IDs. Legacy effects without IDs remain display-only until an
actual edit needs IDs. The view does not create executable graph nodes, ports,
or duplicate render operations; the composition graph continues to use its
existing explicit processing connections.

Headless egui regressions exercise row selection without document/history or
pixel changes, plus pointer drag reorder with one undo and restoration of the
original stack. Native desktop appearance and interaction feel have not yet
been visually inspected.

## Validation record

`sh tools/cargo.sh test --offline --locked --test node_graph` passed (15 tests),
`sh tools/cargo.sh check --offline --locked --bin aetherflow-studio` passed, and
Studio UI regressions passed through actual egui events for layer reorder,
nested composition open/add/return, and inline source-stack add/reorder plus
stale parent rebinding. The model preflight regression also covers self/ancestor
cycle and over-depth rejection without session mutation. The inline model
regressions verify stable shared composition references, unchanged parent
selection/order and existing custom graph connections, one undoable add, and
save/reopen fidelity.
The composition graph canvas now uses egui's local Scene transform for pan and
zoom. `Find node` searches names and node families, then selects the stable node
ID, synchronizes the existing layer selection for Object Inputs, and centers
the node. `Frame selected` centers the current selection; `Fit graph` includes
every node bound. The view rectangle and fit zoom floor are transient egui state
keyed by session and composition, so navigation does not change project data,
graph connections, or undo history. Node drags use egui's active inverse Scene
transform to convert pointer motion back to saved graph coordinates. Middle
drag pans the canvas, including when begun on a node header; primary drag moves
the node. Scene height is bounded and Find results scroll within a capped
popup. Extreme Fit Graph views retain their lower zoom floor until the user
fits a different graph or session.

Headless egui regressions cover Find/frame without document edits, transformed
node drags at two zoom levels, persistent extreme-fit zoom, middle-pan over a
node header, wire-preview endpoint alignment, wheel input over the Find field,
and empty-graph safety. Native desktop appearance and trackpad feel have not
been visually inspected.

The regression coverage exercises capability filtering, order gap mapping,
stable IDs across save/reopen, undo/redo, and deleting then undoing a bound
source. The UI regression asserts one revision and undo entry for a drag,
undo/redo restores canonical order, cancellation outside the clipped list does
not mutate, and a stale-revision release is ignored. A native visual inspection
of the Studio window was not performed, so row appearance and interaction feel
remain unverified.

Each completed drag is one `Command::LayerOrder` session edit, committed only
after release; there are no per-frame document edits. If a graph edit also
commits in the same frame, graph replacement and layer reorder are separate
undo actions. The reorder is applied after graph storage so it cannot be erased
by applying an older document snapshot.

## Follow-up slices

1. Add per-layer graph processing only after extracting a canonical renderer
   API that accepts stable-layer-ID keyed overrides and preserves timeline
   timing, appearance, matte/blend, and grouped 3D semantics. Do not store a
   second layer-order list or retrofit existing custom graphs.
2. Extend two-way selection to multi-selection and effect-node/layer ownership,
   with tests for undo/redo.
3. Extend canonical effect rows with shared module disclosure state and
   multi-selection behavior where useful. Any future graph presentation of
   effects must remain a non-executing reference to `(layer ID, effect ID)`;
   it must not apply a canonical effect a second time.
4. Add versioned typed image, audio, geometry, and matte values only when the
   evaluator and render paths can execute those types. Keep current image-only
   graph connections explicit until then.
5. Add executable Layer, Materials/3D, Captions, and Generation entries as
   their graph constructors and evaluator support land. Grouping and reusable
   subgraphs need separate design and persistence work.
6. Define a versioned migration path for older workflow and graph payloads.
   Read existing `node-graph.v1` and `workflows.v1` data as-is; never silently
   replace a saved custom graph or materialize copies into a live composition.
