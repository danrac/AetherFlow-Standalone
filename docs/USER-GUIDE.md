# User guide

Current local test build: **1.02.33** (not a published release). This guide
contains historical feature walkthroughs alongside current directions. For the
current local source boundary, verified evidence, and remaining acceptance
work, see the [2026-10-03 implementation audit](IMPLEMENTATION-AUDIT-2026-10-03.md),
[Known limits](LIMITATIONS.md), and the [feature index](FEATURE-INDEX.md).
Sections marked with older version numbers describe historical UI workflows;
they are not proof that the controls are present in the previously staged app
or GitHub `main`. GitHub tag `v0.21.0` exists, but no GitHub Release object or
downloadable binary was verified on 2026-10-03.

Hands-on visual acceptance is still required for the current local build.

Try the [reusable live 3D title workflow](TITLE-WORKFLOW.md) for a connected composition, Viewer and Render example.

Also available: [2D tracked attachment](TRACKED-ATTACHMENT-WORKFLOW.md) and [Runtime Manager](RUNTIME-MANAGER.md).

[Named batch outputs](BATCH-OUTPUTS.md) · [Hands-on test list](TEST-SESSION-060.md)

## Find the newer tools

| Task | Entry point / instructions |
|---|---|
| Track a footage feature | Window → Tracking; [tracking guide](TRACKING-KEYER.md), [Item Viewer controls](TRACKING-ITEM-VIEWER.md) |
| Solve a 3D camera from footage | Select a 2D video layer, then Effects System → Tracking & Stabilization → 3D Camera Tracker; review and analyze in Window → Tracking → 3D Camera Solver |
| Place a 3D attachment from a solve | Keep the footage layer selected, click a track point in the comp viewer, and choose **Create Tracked Null** in Tracking. For a **Tracked Solid**, Shift-click until three points on the same surface are selected. The first placement creates the solved camera if needed. |
| Align the ground or attach text and shadows | Shift-click three points on the same surface. Choose **Set Ground Plane and Origin** before creating the camera, **Create Tracked Text** for editable text, or **Create Shadow Catcher and Light** for a transparent receiver and a directional light. Keep the 3D caster and catcher together in the layer stack. |
| Key a screen or brightness range | Effects → Keying; [Chroma Key](TRACKING-KEYER.md), [Luma Key](LUMA-KEY.md) |
| Paint a foreground selection | Roto Brush toolbar tool; [painting and propagation](WORKFLOW-UPDATE-0321.md) |
| Make an editable 3D title | Properties → Text Geometry → Extrude text; [text guide](LIVE-TEXT3D.md) |
| Add lights and shadows | Layer → New Directional Light / New Point Light; [lighting guide](SCENE-LIGHTS.md) |
| Illuminate from an image | Properties → Material & Scene Lighting → Diffuse environment; [environment guide](ENVIRONMENT-LIGHTING.md) |
| Inspect undo or restore layouts | [History and saved workspaces](FOUNDATIONS-UPDATE.md) |
| Recover work or run a script | File → Recover Project / Scripts; [recovery](RECOVERY.md), [scripting](LIVE-SCRIPTING.md) |
| Link animation parameters | [Expression editor](EXPRESSIONS.md) |


## Workspace

Save As relocates particle bake references used by the current document after
the new project file is saved successfully. Matching references in Undo/Redo
history follow that current bake, so the session can keep using it if the old
project folder is removed. Save As does not collect unrelated media or distinct
older bakes that are absent from the current document.

Studio opens maximized. In a fresh workspace, the Node Editor is to the right of Composition, and Timeline and Render Queue share a tab strip below. Use **Window** to show or hide panels, including Render Queue and Node Editor. Drag a panel heading to another panel’s edge to split the area, its center to stack panels, or a gutter to float it inside the application. Click a heading to collapse it. Save Workspace in the workspace controls stores the arrangement.

The Project panel holds imported assets, shapes, folders and compositions. File provides New and Import commands. Composition provides composition creation. Drag assets into Composition or anywhere below the timeline tab. Items are instanced, so one source can appear in several layers. Text is presented as composition-local content.

Click a Project item to select it or click its icon to open it. Shift/Cmd-click selects multiple items. Drag items into folders to organize them. Right-click an item to rename it or reveal its source file in Finder, when available. Select a composition to edit its name, dimensions, frame rate, and duration in Properties.

With the pointer over Project, press Delete or Backspace, use **Delete** at the bottom of the panel, or right-click an item and choose **Delete**. A right-click on a selected row applies to the selection. Source files stay on disk. Clear timeline and Node Editor references before deleting an item in use. Move or select a folder's contents before deleting the folder, and keep at least one composition in the project. Use Cmd+Z to undo a deletion.

## Application Preferences

Use **AetherFlow → Preferences** on macOS (or the application menu on other
platforms). The sidebar groups guide styling, appearance, memory, disk,
project recovery, keyboard commands, and local runtimes. Changes preview
immediately; **Save Preferences** keeps them for the next launch.

- **Grids & Guides:** set the width and height of Action Safe and Title Safe
  independently as percentages of the composition. Title Safe stays inside
  Action Safe. Pick a safe-guide color and a separate thirds color, opacity,
  and line width. The thirds remain at one-third and two-thirds. Guides
  affect viewers only and never export.
- **Appearance:** adjust Studio interface scale and brightness without
  modifying composition pixels.
- **Memory & Performance:** adjust the actual preview-frame budget, see
  counted preview memory and cached frames, or clear preview and source
  caches. This is not a limit on total process RAM or local model memory.
- **Disk & Cache:** choose an existing writable scratch folder and refresh
  its free-space readout. New native and FFmpeg video-decode intermediates
  go under its **AetherFlow Scratch** subfolder. A custom location keeps at
  least 1 GiB available at job admission; a full or missing drive is reported
  rather than redirected to the system disk. **Use System Folder** restores
  the default. This does not move projects, footage, exports, or models.

## Timeline and effect shortcuts

Select one or more layers and press **Control+Space** to search effects.
**Effects System → Search and Apply Effect** also opens the search.
Use ↑/↓ and Enter, or click a result
to apply it to the selected layers. Escape dismisses the search.

Click the Timeline ruler or the body of the work-area strip to jump to a
frame, then drag to scrub. Drag the work-area handles to change the range.
Scale starts linked per layer. Use the chain next to Scale in the Timeline or
Properties to unlink or relink the axes. Linked edits preserve the layer’s
current proportions. The switch saves with the project.

With the Timeline focused, **U** reveals keyframed properties on the selected
layers, or on all layers when nothing is selected. Press it again to collapse
the targeted layers. **A/P/S/R/T** reveal Anchor, Position, Scale, Rotation,
and Opacity. **E/M/F/L** reveal Effects, Masks, Mask Feather, and Audio Levels.
These use the same toggle. **Ctrl+Backtick** toggles full layer disclosure.

Hold **Shift** with any of those property letters to add that group to the
current reveal. For example, **P**, then **Shift+S**, shows Position and Scale
together. A plain property key returns to its single-group toggle.

| Default | Context | Action |
| --- | --- | --- |
| `=` / `-` | Timeline | Zoom in / out in time |
| `;` | Timeline | Toggle between the playhead's frame and the full comp |
| Shift+`;` | Timeline | Fit the whole comp in the time ruler |
| D | Timeline | Center the time view on the playhead |
| F4 | Timeline | Toggle Mode, Track Matte, and Parent & Link columns |
| G / Option+W (Alt+W) | Composition or Timeline | Select Pen / Roto Brush |
| Shift+`/` | Composition | Fit the active viewer |
| `'` | Composition | Toggle action and title safe guides |
| Page Up / Page Down | Timeline or Composition | Previous / next frame |
| Shift+Page Up / Page Down | Timeline or Composition | Previous / next ten frames |
| Home / End | Timeline or Composition | First / last frame |
| Cmd+Up / Down | Timeline | Select adjacent layer |
| Cmd+Shift+Up / Down | Timeline | Extend layer selection |
| Cmd+Option+Up / Down | Timeline | Move selected layers in stack |
| Cmd+Option+Shift+Up / Down | Timeline | Move selected layers to top / bottom |
| Shift+Home / End | Timeline | Select top / bottom layer |
| Option+Page Up / Page Down | Timeline | Move selected clips earlier / later one frame |
| Option+Shift+Page Up / Page Down | Timeline | Move selected clips earlier / later ten frames |
| Cmd+Y | Timeline or Composition | New Solid settings |
| Cmd+Shift+Y | Timeline or Composition | Edit selected editable Solid source settings |
| Cmd+Option+Y | Timeline or Composition | New Adjustment Layer |
| Cmd+Option+Shift+Y | Timeline or Composition | New Null |
| Cmd+Option+Shift+T | Timeline or Composition | New Text |
| Cmd+Shift+F / G / H | Timeline or Composition | Fit selected 2D layers to comp / width / height |

Use Ctrl instead of Cmd and Alt instead of Option on Windows. Clip movement
uses the native timeline move rules, including composition bounds, and applies
selected clips atomically. Solid Settings edits the actual shared native source
and applies to all layers using it. Fit commands operate on eligible 2D layers.

Bindings can be changed in **Preferences → Keyboard Commands**. Clear a
binding to leave it unassigned; earlier custom bindings take precedence over
new defaults. The existing timeline defaults follow the [EffectCraft shortcut registry](https://github.com/storytold/effectcraft/blob/113f2115cfff1aa0c8dac61e6298f40e0193eced/crates/ui-egui/src/menus/commands.rs)
for corresponding Studio features. F4 operates Studio's existing combined
columns toggle. Command+T remains reserved for path transforms, not Type.
Shortcut handling leaves text editing, dialogs, and other panels alone.


## View navigation and tools

Fit, Zoom, safe-area guides and thirds live in the Composition bottom toolbar. Scroll zooms the canvas; vertical middle-button dragging also zooms. Hold Space over Composition to pan; releasing Space returns to Selection. Space elsewhere toggles playback. The Item viewer shares navigation controls.

Use the Text tool to create text, then edit text in Composition. Font controls apply to selected text layers, including font family, size, fill and stroke. Use Rectangle/Ellipse for shapes. A completed shape returns to Selection.

The toolbar’s expandable Pen tools icon contains Pen, Point Selection, and Convert Point as an icon-only dropdown. Hover an icon for its name; choosing one closes the menu and remembers that tool on the toolbar.

Pen draws a mask on a selected 2D layer, or a shape with nothing selected. Click for corners and drag for tangents. Close at the first point, with Enter, or with Close path in Properties. Point Selection edits existing anchors/handles; Shift-click or marquee selects multiple points. Convert Point removes tangents on click or pulls them out on drag. Option-click a path segment to insert an anchor while preserving the curve. Delete removes selected anchors only when at least two remain. Escape cancels an edit, and undo restores committed changes. These shortcuts apply to the focused Composition point editor; Timeline Delete continues to delete the selected layer or timeline item.

Press **M** with the Timeline focused to reveal Masks on selected layers.
Click a mask row name in Timeline or Properties to select its path for editing.
Use the disclosure arrow to expand its controls; double-click the name to rename
it. Names and IDs are saved with the project. Older static masks gain persistent
metadata on their first naming, animation, or stack edit, rather than on open.
Unfinished point edits must be committed or cancelled before another mask edit.

Right-click a mask row name in Timeline or Properties for **Duplicate mask** or
**Remove mask**. A duplicate is inserted after its source with the same settings
and animation, a new ID, and its path selected. Removal also removes that mask's
tracks. Each action is one undo step. Use ↑/↓ to reorder the stack; names and
tracks follow their masks. A clean point selection follows an immediate reorder.
After an unrelated document revision or Undo/Redo, select the path again before
editing if its old target was cleared. A layer supports up to 32 masks. Stack
and point-edit actions refuse unfinished or stale drafts and are unavailable on
3D layers.

On 2D layers, expanded masks expose **Opacity**, **Feather**, **Expansion**, and
**Mask Path** with inline key controls and Timeline lanes. Move the playhead,
add a key with the diamond, and edit the value. Once a property has a track,
edits write a key at the playhead. Opacity displays 0–100%; Feather and Expansion
use source pixels. Scalar mask tracks are also available in Value and Speed
graphs under their mask names. Mode, inversion, and visibility remain static.

Adding the first Path key converts a rectangle or ellipse to an editable cubic
contour. Select the path, move to the desired frame, then edit its anchors or
handles. Clean overlays follow scrubbing; a draft made at another time must be
cancelled before editing. Every key must keep the same point order and count.
Use **Remove Path Animation** to retain the current evaluated contour and enable
point insertion/deletion again. Double-click a Path key on a composition frame
to edit it on the canvas; subframe Path keys can be moved in time but cannot be
opened in the frame-based canvas editor. Paths do not use a scalar value dialog
or graph. See [Persistent masks and animation](MASK-ANIMATION.md) for bounds,
compatibility, and the exact validation/build status.

For an editable Trim Path, the Stroke section in Properties has an **Open path**/**Close path** control. It changes only the typed path's open/closed contour state; shared path sources are copied before the change so other instances keep their geometry. Opening suppresses fill while preserving the stored fill-style setting; closing does not turn fill on if it was previously off. The control is unavailable during an active or stale point-edit gesture, and ignores an inactive cached point target. It does not change legacy Bézier masks or ordinary legacy shapes.

For selected shape strokes, Properties exposes inherited or custom RGBA color,
cap, join, and miter-limit controls. Straight paths with a collapsed endpoint
handle preserve the exact line locus for stroke joins; this focused rendering
case does not imply broader path-editor parity.

## Layers and animation

Layer rows show stack index, visibility, label color and name, with optional Parent/Mode/Matte columns. Drag layers to reorder; drag clip bars to move them in time and edges to trim. Disclosure applies to the current multi-selection. Resize global column headers and the divider between layer controls and time lanes.

Scrub the master ruler without expanding a layer. Shift-wheel zooms time; the range slider pans. The green cache strip marks cached frames. Work-area handles set playback/render bounds. **Edit → Purge All Caches** clears cached previews.

Expand Transform to edit values and keyframes. The circle between key-navigation arrows adds/removes a key. Click a property label to select its keys. Key selection and edits work across timeline and graph views.

Graph Editor replaces the time lanes while keeping the layer controls. Choose a property and, for vector value graphs, an axis. **Fit Selected Keys** frames the selected keys on the displayed track. With no keys selected on that track, it frames all its keys. Fitting changes the view only.

The Graph Editor uses the **Value Graph** only. Drag a key in time or value, or edit weighted tangent handles. Previous Speed view state resets to Value; this does not change any authored animation.

Select keys in the Timeline or Graph Editor and open the key context menu or **Selected Keys** menu. Linear makes both sides linear; Hold stops the outgoing segment until the next key; Easy Ease eases both sides with one-third influence and zero endpoint speed. Easy Ease In and Out change only the incoming or outgoing side respectively. F9, Shift+F9, and Cmd/Ctrl+Shift+F9 are the configurable shortcuts for those three ease actions. Use Track Default clears side overrides. Track Default controls remain available; keys without overrides inherit the original track interpolation. Discrete effect properties and integrated particle-rate tracks retain their track-level modes and reject selected-key interpolation edits. All these changes are editable and undoable; no key times or values are changed.

In the Value graph, choose Linear, Smooth, Hold, or Weighted where supported. Weighted handles control time influence horizontally and value influence vertically. A drag commits one undo step. Escape cancels. Weighted curves stay within endpoint values and share easing across vector axes.

## Effects and nodes

Browse **Effects System** for Blur/Glow, Generate, Distort and Color categories. Effects controls expose parameters, bypass, removal and order. Effects render in their listed order. Noise and particles use deterministic seeds and time-based evolution.

External effect packages are a constrained developer preview, not a general native plug-in ABI. The local source includes a Plugin Manager, versioned manifests, supported frame-worker execution and package compatibility handling. The earlier staged 1.02.33 test app lists 25 packages, includes the v1 grouped caption payload, and records Frame, Camera, and Roto helpers as verified. It is ad-hoc signed and received a startup-only check; the Runtime Manager and feature interactions were not exercised there. The newer per-operation caption manager source is validated but not staged in that app. macOS strict sandboxing covers only enrolled helpers. It does not confine arbitrary third-party native code, and development builds without the strict marker use an unconfined legacy path. Windows/Linux enforcement is not established. Camera Tracker and Roto have separate analysis paths and brokers, but helper presence does not establish live-footage acceptance. See [sandbox evidence](PLUGIN-SANDBOX-ENFORCEMENT.md) and the [implementation audit](IMPLEMENTATION-AUDIT-2026-10-03.md) before enabling or distributing packages.

Worker manifests and reference examples live under `examples/plugins/`; their existence does not mean the matching helper/runtime is installed in the staged application. The current matrix lists which tests exercise worker parity, package upgrades and sandbox brokers, and which real-media or native UI checks remain open.

The current local source also includes unpublished **Levels** and **Hue/Saturation** worker effects. Their controls, linear working-space behavior, package availability, and verification limits are described in the [color-adjustments guide](COLOR-ADJUSTMENTS.md).

**Window → Node Editor** exposes the Composition image graph and project Workflow graph. The Composition graph has supported image branches and specialized stable-layer contribution inputs; it is not a universal typed graph. Workflow nodes include supported Composition Input, Pre-comp and Sequencer operations. Sequencer accepts compositions, preserves their durations, and applies per-slot frame offsets. Selected workflow connections bridge to canonical timeline layers for a constrained set of operations, including reorder, disconnect and live output refresh. Not every graph node becomes a live timeline layer, and unsupported source edits are rejected. See [Node Editor model](NODE-EDITOR-OVERHAUL.md), [workflow guide](NATIVE-PROJECTS-WORKFLOWS.md), and the [status matrix](IMPLEMENTATION-AUDIT-2026-10-03.md).

## 3D and camera

Use a layer’s 3D switch, Properties → 3D Layer, or Layer → Toggle 3D Layer. Ordinary visual layers become textured planes; existing 2D base transforms remain, with additional XYZ offsets, rotation and scale. Turning 3D off retains its settings.

**Layer → New Camera** creates the composition camera. Camera position and rotation can be keyed, and Properties exposes Zoom. The default camera preserves initial framing. Multiple cameras and an active-camera selector are supported. Four-view controls provide transform gizmos and a separate Editor Perspective view; Create camera from view makes an authored camera explicitly. Continuous camera piloting and general 3D hierarchy remain incomplete. See [camera navigation and authoring](EDITOR-CAMERA.md).

## Render Queue

Open export, choose an inclusive frame range and output parent folder, enable video if needed, and choose a codec. Add to Render Queue creates a job with an immutable project snapshot. Click **Render** to start enabled jobs; Pause after current pauses following jobs. Continue editing while a job renders.

Each job has an enable switch and expandable **Render Settings** and **Output Module** rows. Render Settings chooses Work Area, Full Composition, or custom start/end frames and shutter settings. Output Module offers PNG or EXR sequences and H.264, HEVC, ProRes 422 or ProRes 4444 video. Use **Manage presets** to save a named output preset for reuse. Applying a preset leaves the job destination and frame range intact. The current render shows frame progress, elapsed time and estimated time left while rendering. Click **Output To** to choose a new output parent folder. Save/Load Queue preserves jobs and codecs. Changing the active composition after queuing does not update that job’s snapshot.

| Output | Container | Transparency |
| --- | --- | --- |
| PNG sequence | Individual PNG files | Preserved |
| H.264 / HEVC | MP4 | Flattened over black |
| Apple ProRes 422 | MOV | Flattened over black |
| Apple ProRes 4444 | MOV | Preserved |

Enable **Keep PNG sequence** to retain PNG frames alongside video. Video currently starts from 8-bit RGBA and needs even dimensions. Each export uses a new folder with timing/completion metadata and the source snapshot. Existing exports are not overwritten.

See [Known limits](LIMITATIONS.md) before using the alpha for a larger project.

## Four-view camera workspace

The grid icon beside Zoom switches between the normal Composition viewer and four views. Each view has independent wheel zoom, middle-drag zoom, and Space-drag pan. Hover focuses that viewport and highlights its border; F fits only that view. Fit/Zoom in the Composition toolbar apply to the focused viewport. Active Camera shows the rendered composition. Front, Side and Top show selectable 3D layer cages and the camera frustum with horizontal/vertical angle of view. Click an object cage to select it. Use its colored axes to translate it in 3D; dragging the center moves it in the view plane. Converted 3D layers no longer use the 2D canvas selection box or 2D drag handles. Drag a colored camera axis to translate along it, or the camera center to translate in the view plane. Choose Rotate in the bottom Composition toolbar to expose a rotation ring for the selected object or camera. Drag the ring horizontally to rotate around that view’s normal axis. Shift-drag also rotates. Choose Translate to return to axis handles. Translate/Rotate is one global mode shared by all four views; each viewport retains its own Fit and navigation controls. The wireframes update during the drag; the rendered camera preview updates on release. Escape cancels. Each completed gesture is one undo step and edits existing camera animation at the playhead.

Converted 3D layers use compact XYZ controls and mute their retained 2D transforms. The new MB / 3D column sits after Layer. Enabling a layer’s Motion Blur switch also enables the global preview switch. Disabling a layer affects only that layer. The global Timeline toolbar switch can override motion blur for the whole composition. Composition Settings controls samples (2–32) and shutter angle (0–720°). This alpha uses centered temporal sampling on the CPU, including for exports.

New 2D timeline rows expose Position X/Y and Scale X/Y separately. Editing one axis of an older combined track splits its animation while preserving key times and easing. Combined XY changes the control layout. Older combined tracks remain stored until edited; use the graph property selector to access them.

## Effects and connected composition graphs

Effects append to the stack. Click an effect name to select its component; Shift/Cmd-click adds another. Drag selected names up or down to reorder the group; a line marks the drop location. Delete or Backspace while hovering Effects deletes selected effects, never the layer. Use the disclosure arrow to expand or collapse an effect. Add effects through Effects System. Eye icons enable/bypass effects. Tint maps luminance between black/white colors. The current local Curves implementation supports master/RGB/alpha curve channels and editable points; interpolation and the exact exposed controls depend on the effect schema. Automated curves tests passed in the 2026-10-03 run, but native visual acceptance was not performed. This updated implementation is not included in the GitHub 0.21.0 alpha.

To animate an ordinary layer effect, expand **Effects** under that layer in the Timeline, then expand the effect. Each supported scalar parameter has its value control, key toggle and key lane on the same row; the lane is present before its first key. The key toggle samples the value at the current time indicator (CTI). In Effects or Properties, double-click the label of a supported effect parameter to reveal its exact instance and row in the Timeline. The Timeline opens the layer and effect, scrolls to the row, and highlights it without adding a key. Chroma screen color has separate R, G and B child rows, each with a matching lane. Particle System v2 exposes keyable emitter position/size, velocity, lifetime, seed and sprite size. In v2 Continuous mode, **Rate** is also keyable from the Timeline; its positive range is 0.001–1000 particles per second and the Graph Editor permits Hold or Linear interpolation. Start/end times and burst timing remain static. Select or drag keys; Delete removes selected keys, and double-click opens the key editor. Turn on **Graph Editor** to choose an effect property and interpolation, or drag weighted tangent handles where supported. J/K moves between timeline keys, including effect keys. Undo restores each completed edit.

In Node Editor, switch from **Layer Effects** to **Composition Graph**. Add Layer Sources from selected timeline layers; add Effect, Composite, Matte Layer and Viewer / Output nodes. Drag an Image output onto a named input to connect them; clicking output then input also works. Right-click an input to disconnect. Select a node to edit its source, effect or blend/matte mode. Composite combines Background with Foreground. Matte Layer uses alpha or luma, optionally inverted.

Enable **Use connected output** when the Viewer / Output is connected. That result drives the composition preview and newly queued renders. Cycles and incomplete enabled output graphs are rejected. The layer-effect view remains available. Composition graph nodes flatten each source layer to an image; they do not share a 3D depth buffer across source nodes.

In a Workflow, select an effect node to show its inspector. Supported numeric
properties and grouped color controls can be keyed at the Workflow Preview
Frame; the sampled values and keys use the Workflow's frame rate and are saved
in the canonical Workflow Book's effect. The Workflow output evaluates those
keys. Each supported property has a compact key lane with previous/next-key
controls. Clicking a lane selects the nearest exact key while preview seeks to
the rounded, range-clamped frame; later value and key-toggle edits use that
preview frame. Drag a visible key to a snapped, clamped Workflow frame; with a group selected,
the visible anchor moves and the other keys keep their exact relative offsets.
An occupied-frame collision is refused, and Escape cancels. Delete/Backspace
removes the exact selected key. Accepted moves/deletes are one undoable edit;
blank-lane, text-field, and outside-lane focus clears the target. Out-of-range
keys remain accessible for selection/navigation/deletion through their badges
but their badges cannot be dragged directly. A selected out-of-range key can
move with a group when a visible key is the drag anchor. Lane navigation does
not create a content undo entry.
Shift-select multiple keys in one property lane, then Copy and Paste from the
lane shortcuts or Edit menu. Paste aligns the earliest copied key to the
current Workflow preview frame and preserves exact relative times, values,
tangents, and interpolation. The destination must match effect kind, plug-in
identity when applicable, and property. Existing tracks keep their
interpolation; new tracks inherit the copied interpolation. A time collision
rejects the paste atomically. Group paste and drag use a common exact time
delta bounded by ±86,400 seconds. For drag, the visible anchor snaps to a
rounded, range-clamped frame while other selected keys retain exact offsets and
may move beyond the visible lane. An out-of-range badge cannot itself be
dragged, though that key can move as a selected group member. Delete removes
selected keys without moving them. Each accepted action is one undo step. Empty
focused lanes consume Delete without changing the node or layer. Drag in blank
space within a Workflow effect lane to select its visible keys: a plain drag
replaces the selection and Shift-drag unions it with the current selection for
that same property. The horizontal band spans the lane height and is clipped to
the lane. It selects no clipped out-of-range badges. Selection changes no
document, preview frame, or undo history; Escape, stale revisions, text focus,
and modal state cancel the selection without editing the project. Marker drags
remain separate. Cross-property selection, value-batch editing, and the Workflow
curve editor remain unavailable.

To edit one key's value directly, select its marker and use the selected-key
value field in the Workflow inspector. It edits that exact numeric or R/G/B key,
including off-frame keys; the regular property value controls still edit at the
rounded preview frame. Enter, Tab, or a valid same-inspector blur commits a
changed value as one undoable edit; confirming an unchanged value leaves
history unchanged. Escape cancels; invalid input or stale context cannot write.
The exact key time and neighboring key metadata are preserved, and the
canonical Workflow output is rebuilt. This does not provide multi-key value
editing or the full Workflow curve/tangent editor.

Press Cmd+D or choose **Edit → Duplicate Keys** to duplicate the selected keys
in the focused property. The first copy lands one Workflow frame after the
last selected key; exact group offsets and key metadata are preserved. A
collision refuses the entire edit, and Duplicate leaves the Copy/Paste
clipboard unchanged. The native menu labels this action **Duplicate Keys**;
otherwise Duplicate keeps its node/layer meaning. Text-focused and stale lane
actions are consumed without duplicating a layer.

Select **Edit → Select All** or press Cmd+A while a Workflow effect property
lane has focus to select that property's keys. This selection does not change
the document, preview frame, or undo history. In a focused Workflow lane, Cmd+X
copies the exact selected keys to the session clipboard and removes them in one
undoable edit. The clipboard changes only after the document commit succeeds;
an empty or stale selection is a no-op. Text fields retain normal Select All
and Cut behavior, and node clipboard shortcuts remain independent.
Separately, for a bridged
generated composition, supported inline effect edits in its
timeline/graph mirror write through to the canonical Workflow effect by stable
node ID and refresh the bridged instances. Stale edits are rejected atomically
and node layout is preserved. Structural edits to a generated graph must be
made in the Workflow editor. Manual graphs, ordinary Layer.effects, and
nonbridged outputs are not synchronized into the Workflow Book. These controls
cover supported numeric/color properties on the selected native effect node;
they do not make every Workflow property animatable.

When a Workflow refresh rebuilds a bridged composition, effect stacks on its
generated child layers are retained only when their exact prior graph/node to
layer ownership and compiled source identity still match. Separate bridge
branches keep separate stacks; uncertain ownership rejects the refresh. This
retains bridge-owned layer effects and does not make ordinary `Layer.effects`
write through to the Workflow Book.

## Video Generation workflows

In **Node Library → Generation**, add **Video Generation** and choose
**Workflow / Model** in its inspector. This one node offers WAN 2.1 VACE 1.3B,
experimental FastMetal WAN 2.2 5B, and the experimental One-to-All Animation
1.3B v1 body-motion pilot in the isolated candidate. The selection governs input ports, required
connections, resolution, video length, frame rate, and Generate readiness.
FastMetal accepts optional Image and Text inputs; legacy WAN is text-only.
Connected Text overrides the prompt box.

One-to-All requires **Character Image** and **Motion Video**, with optional
**Text**, and a verified native GPU worker and model package. The character image
supplies identity and style; there is no separate style-reference port. Full node
execution and visual review remain pending; the pilot does not promise usable
character motion or tool contact.

One-to-All preparation uses a bounded 384×512, 25-frame, 24-fps output preset.
Choose an inclusive **Source frames** range (numbering starts at 1) and a
normalized **Motion crop** containing the full subject. **Reference crop** uses
the original image coordinates. Direct original image/video Object connections
are required; transformed branches are refused. Crop and alignment preserve
aspect and source timing.

**Reference pose** defaults to **Automatic**, using genuinely predicted neck and
limb joints while omitting facial motion. Unreliable body predictions require
review; they do not trigger a hidden manual fallback. **Import reference pose…** provides
an explicit alternative for reviewed BODY18 controls tied to the original image
SHA-256. Missing joints stay absent. Choosing Automatic retains imported points
without using them; **Clear imported pose** removes them. Importing controls does
not establish visual acceptance or label manual points as automatic detection.

Old WAN projects appear as the unified node while keeping their model selection,
settings, connected inputs, retained versions, and selected saved output. Changing
models preserves compatible connections and authored values. An occupied input
that the new model cannot accept refuses the whole switch; disconnect that input
explicitly before retrying. Unsupported saved dimensions or lengths remain visible
and must be corrected before Generate is enabled.

Connect the node's **Layer** output to **Composition Input → Timeline Layers** to
place the selected saved clip in the composition. Its **Video** output, or an
Object bound to video, can feed **Motion Video** conditioning. Generation runs only
when explicitly requested; composition preview and rendering consume the saved
media. See [Video Generation details](GENERATION-NODES.md).

## Preview panel and timeline toolbar

**Window → Preview** opens the dockable playback panel. Its icons jump to the first frame, step back, play/pause, step forward, and jump to the last frame. Frame stepping pauses playback; Play uses the current composition work area. Preview can be stacked, collapsed, floated, hidden and reopened like other authoring panels.

The Timeline’s bottom toolbar contains Graph Editor, global Motion Blur, Combined X/Y and Modes/Parenting icons with tooltips and active-state highlighting. Playback controls are in Preview; Space still controls preview playback outside a canvas. Composition playback displays only the exact cached frame at the playhead; background cache-warming frames are kept out of the viewer. Smooth native playback on long 1080p footage still needs hands-on measurement.

## Project sources and effect editing (0.24)

Starter solids and imported legacy inline solids/shapes appear as Project items. Creating a solid creates both its reusable source and timeline instance in one undo step. Double-click a non-text layer in the Timeline or Composition to inspect its source. Double-click 2D text to edit on the canvas. Click away, press Escape, or press Command-Return to finish. The canvas editor uses its own font metrics for caret placement.

Expand a timeline layer’s Effects disclosure to edit the same effect components as the Effects panel. Click effect names, Shift-click to add, drag to reorder, and Delete to remove the selected effects. Collapse state belongs to each layer. Cmd+C copies selected effects; select one or more destination layers and Cmd+V appends copies, including parameters and eye state. Copying a layer or Project item switches the clipboard back to that type.

Select a Layer Effects node to expose its Node Inspector. Composition Graph → Add node → Project Item / Composition creates a source instance and source node together. A selected source node’s Project input menu can assign a new project source by creating a replacement instance; the previous instance remains available in the timeline. Active composition and cyclic nesting are refused. Image and video inputs contribute pixels; audio assets can be instances, but graph sockets do not carry audio. Enable Use connected output to route the connected Viewer / Output into the composition preview and render queue.

## Keyframe copy and selection (0.25)

Select keyframes and press Cmd+C. Move the playhead, then Cmd+V: the earliest copied key lands at the playhead and the group keeps its spacing. To paste onto another layer, select that destination before pasting. A single layer’s copied keys can paste onto multiple selected layers. Multi-layer groups return to their original layers in the same composition; an equal number of other selected destinations maps in front-to-back stack order.

Shift-click adds/removes keys. Shift-drag from empty time space draws an additive selection rectangle in either the timeline or graph editor. It selects visible keys across the enclosed rows without scrubbing or moving clips. Release to finish; Escape cancels the selection gesture. Click a property label to select that property’s keys.

Pasting replaces keys at matching property/time positions and is one undoable edit. Groups that violate the destination’s duration or property limits are rejected without partial changes. Times preserve seconds when copying between frame rates. Existing destination tracks retain their interpolation mode; new tracks inherit the copied mode, and tangent values are retained. Copying a layer, Project item or effect switches away from the keyframe clipboard.

### Effect keyframe copy, cut and paste

Select keys from one effect instance in the Timeline or Graph Editor and press
Cmd+C. The clipboard stores the selected parameter names, relative key times,
values, interpolation and tangents, so the source effect can be removed after
Copy or Cut. Select the destination effect’s actual parameter row in the
Timeline before pasting. The destination must be on the selected layer and have
the same effect kind; plug-in effects also require the matching available
plug-in. A single-property copy can only paste onto that same property. A
multi-property copy maps each property by its original name. Clicking an
unkeyed supported parameter row creates its track on paste. The earliest key
lands at the CTI; invalid or out-of-range times reject the whole operation.

Copy/Cut refuses a selection that mixes layer keys with effect keys or includes
more than one effect instance. In a non-text-focused Timeline, Cmd+X copies and
deletes the selected keys as one undoable document edit. Text fields keep their
normal Cut behavior, and node clipboard shortcuts remain independent.

### Deselecting keyframes (0.25.1)

Click empty timeline or graph time space to clear selected keys. Control-Shift-drag from empty space removes enclosed keys from the selection; Shift-drag adds them. Subtractive selection keeps the layer selection and playhead intact. Deselecting keys preserves the keyframe clipboard, so copied keys can still be pasted. Combined X/Y defaults are unchanged.

## Rulers and guides (0.26)

In the single Composition view, toggle the ruler icon in the bottom toolbar to show pixel rulers along the top and left. The labels follow composition coordinates as the view pans and zooms. Drag from the top ruler to create a horizontal guide; drag from the left ruler for a vertical guide. Guides use whole-pixel composition coordinates.

With the Selection tool active, drag a guide to move it. Drop it outside the viewer or back onto a ruler to remove it. Escape cancels the current guide drag. The adjacent guide icon shows/hides guides; right-click it for Lock guides and Clear composition guides. Guide positions are saved with each composition and edits undo as one gesture. Guides are overlays and never appear in renders. Up to 256 guides per composition are supported. Rulers and editable guides are currently available in the single Composition view, not the four-up workspace or Item viewer.

Node-based local authoring: see [Node Canvas Viewer and layer instances](NODE-CANVAS.md).

## Your own workspaces

Arrange, resize, dock and collapse panels, then open **Window → Saved Workspaces**. Enter a name and choose **Save current layout**. Restore switches to that layout. **Update** replaces that entry with your current arrangement; Rename uses the name entered above; Delete removes only the saved layout. Up to 16 layouts live in the local preferences, separate from project content. The saved layout includes panel visibility, docking, sizes, collapse state, composition tabs, timeline columns and supported editor camera/view layout. Restore clamps floating panels to the available screen. Native multi-display acceptance is still pending.

### Choose a generation model and image size

Select an Image Generator node and use **Workflow / Model** in the inspector.
The choice belongs to that node; **Application default** keeps the Runtime
Manager selection. Ready and unavailable labels distinguish a usable workflow
from a checkpoint that is merely installed. Saved output versions remain available
when the model changes.

For both Image Generator and Video Generator, type **Width (px)** and **Height (px)**
or choose a size preset. The inspector shows the selected model's alignment and
workload limits. Unsupported dimensions stay visible and disable Generate; they
are not silently rounded. Larger video dimensions can reduce the available clip
length. One-to-All's current local motion pilot remains fixed at 384×512 and
25 frames at 24 fps, which the inspector explains beside its size controls.


### Masked adjustment layers

Select a 2D Adjustment Layer, then drag with the Rectangle or Ellipse tool or draw a closed Pen path in the composition viewer. Edit the mask stack using the existing layer mask controls: mode, inversion, opacity, feather, expansion and animated mask path. The effect stack processes the layers below the adjustment, and the masks determine where that adjusted image is mixed back into the original backdrop. The adjustment's own opacity scales the mask coverage; layers above it are unaffected. An adjustment with no enabled mask retains its original whole-backdrop behavior. Adjustment track mattes and non-Normal blend modes remain unsupported.


### Expanded 2D blending modes

The Timeline Modes column now includes Soft Light, Hard Light, Color Dodge, Color Burn and Exclusion, also available on image Composite nodes. These modes blend straight linear-working-space RGB in the overlapping region, then composite with premultiplied source-over alpha. For these five modes, overlapping straight RGB is bounded to the normalized 0–1 range; nonoverlapping HDR values remain untouched. Dodge prioritizes zero backdrop over a white source and Burn prioritizes white backdrop over a zero source, avoiding division by zero. Existing modes retain their established behavior. These modes are for 2D visual layers or image graph composites, not direct 3D object or Adjustment Layer blending.

### Composition-output Scopes

Open **Window > Scopes**, dock the panel where desired, and turn on **Live capture**. Select Luma waveform, RGB parade, Vectorscope, or Histogram. These measure the current authored composition's resident GPU preview, not an isolated layer or an effect's input. The panel shows the exact source frame number, preview extent and deterministic sample extent (up to 384×216). It updates at most about six times a second, discards stale results during scrubbing, and does not read back the full composition pixels. Cached display-only frames or non-authored editor views have no current source; park the authored composition and use **Refresh current composition frame** if necessary.

The working RGB is linear sRGB/Rec.709 primaries. Scope values use the Rec.709 OETF (extended symmetrically for negative input), **before** any monitor or export transform. Waveform vertical axis is signal ×100, horizontal axis is image position; RGB parade shows the same signal separately for R′/G′/B′. Vectorscope uses Cb=(B′−Y′)/1.8556 on X and Cr=(R′−Y′)/1.5748 on Y. Histogram uses RGB and Y′ counts and square-root count height. The standard signal plot covers 0–1 (0–100 reference); extended covers −0.25–2. Vectorscope covers ±0.5 or ±1. Outside-range samples are counted explicitly rather than falsely clipped to the chart's border. Invalid sample counts are visible. The default samples straight RGB, ignores zero-alpha color, and reports transparent count; **Over black** measures the actual premultiplied color composited over black instead. These are composition signal scopes, not a broadcast-legalizer, monitor-transform or HDR mastering analyzer.
