# User guide

Current local test build: **1.02.33** (not a published release). This guide
contains historical feature walkthroughs alongside current directions. For the
current feature boundary, verified evidence, and remaining acceptance work, see
[Local implementation status](LOCAL-IMPLEMENTATION-STATUS-1.02.33.md),
[Known limits](LIMITATIONS.md), and the [feature index](FEATURE-INDEX.md).

Hands-on visual acceptance is still required for the current local build.

Try the [reusable live 3D title workflow](TITLE-WORKFLOW.md) for a connected composition, Viewer and Render example.

Also available: [2D tracked attachment](TRACKED-ATTACHMENT-WORKFLOW.md) and [Runtime Manager](RUNTIME-MANAGER.md).

[Named batch outputs](BATCH-OUTPUTS.md) · [Hands-on test list](TEST-SESSION-060.md)

## Find the newer tools

| Task | Entry point / instructions |
|---|---|
| Track a footage feature | Window → Tracking; [tracking guide](TRACKING-KEYER.md), [Item Viewer controls](TRACKING-ITEM-VIEWER.md) |
| Solve a 3D camera from footage | Select a 2D video layer, then Effects System → Tracking & Stabilization → 3D Camera Tracker; review and analyze in Window → Tracking → 3D Camera Solver |
| Key a screen or brightness range | Effects → Keying; [Chroma Key](TRACKING-KEYER.md), [Luma Key](LUMA-KEY.md) |
| Paint a foreground selection | Roto Brush toolbar tool; [painting and propagation](WORKFLOW-UPDATE-0321.md) |
| Make an editable 3D title | Properties → Text Geometry → Extrude text; [text guide](LIVE-TEXT3D.md) |
| Add lights and shadows | Layer → New Directional Light / New Point Light; [lighting guide](SCENE-LIGHTS.md) |
| Illuminate from an image | Properties → Material & Scene Lighting → Diffuse environment; [environment guide](ENVIRONMENT-LIGHTING.md) |
| Inspect undo or restore layouts | [History and saved workspaces](FOUNDATIONS-UPDATE.md) |
| Recover work or run a script | File → Recover Project / Scripts; [recovery](RECOVERY.md), [scripting](LIVE-SCRIPTING.md) |
| Link animation parameters | [Expression editor](EXPRESSIONS.md) |


## Workspace

Use **Window** to show or hide panels, including Render Queue and Node Editor. Drag a panel heading to another panel’s edge to split the area, its center to stack panels, or a gutter to float it inside the application. Click a heading to collapse it. Save Workspace in the workspace controls stores the arrangement.

The Project panel holds imported assets, shapes, folders and compositions. File provides New and Import commands. Composition provides composition creation. Drag assets into Composition or anywhere below the timeline tab. Items are instanced, so one source can appear in several layers. Text is presented as composition-local content.

Click a Project item label to rename it; click its icon to open it. Shift/Cmd-click selects multiple items. Drag into folders to organize. Right-click a file-backed item for Reveal in Finder. Select a composition in Project to edit its name, dimensions, frame rate and duration in Properties.

## View navigation and tools

Fit, Zoom, safe-area guides and thirds live in the Composition bottom toolbar. Scroll zooms the canvas; vertical middle-button dragging also zooms. Hold Space over Composition to pan; releasing Space returns to Selection. Space elsewhere toggles playback. The Item viewer shares navigation controls.

Use the Text tool to create text, then edit text in Composition. Font controls apply to selected text layers, including font family, size, fill and stroke. Use Rectangle/Ellipse for shapes. A completed shape returns to Selection.

The toolbar’s expandable Pen tools icon contains Pen, Point Selection, and Convert Point as an icon-only dropdown. Hover an icon for its name; choosing one closes the menu and remembers that tool on the toolbar.

Pen draws a mask on a selected 2D layer, or a shape with nothing selected. Click for corners and drag for tangents. Close at the first point, with Enter, or with Close path in Properties. Point Selection edits existing anchors/handles; Shift-click or marquee selects multiple points. Convert Point removes tangents on click or pulls them out on drag. Escape cancels an edit, and undo restores committed changes.

## Layers and animation

Layer rows show stack index, visibility, label color and name, with optional Parent/Mode/Matte columns. Drag layers to reorder; drag clip bars to move them in time and edges to trim. Disclosure applies to the current multi-selection. Resize global column headers and the divider between layer controls and time lanes.

Scrub the master ruler without expanding a layer. Shift-wheel zooms time; the range slider pans. The green cache strip marks cached frames. Work-area handles set playback/render bounds. **Edit → Purge All Caches** clears cached previews.

Expand Transform to edit values and keyframes. The circle between key-navigation arrows adds/removes a key. Click a property label to select its keys. Key selection and edits work across timeline and graph views.

Graph Editor replaces the time lanes while keeping the layer controls. Choose the property/axis beside Linear, Smooth, Hold and Weighted. Select keys and choose Weighted to expose incoming/outgoing handles: horizontal movement changes time influence, vertical movement changes value influence. A drag commits one undo step; Escape cancels. Weighted curves currently stay within endpoint values and share easing across vector axes.

## Effects and nodes

Browse **Effects System** for Blur/Glow, Generate, Distort and Color categories. Effects controls expose parameters, bypass, removal and order. Effects render in their listed order. Noise and particles use deterministic seeds and time-based evolution.

External effect packages are a developer preview. The 1.02.22 app bundle includes 22 curated packages in `Contents/Resources/Effects`; first launch copies missing package folders into the user Effects folder without replacing existing directories. Byte-identical AetherFlow packages are enabled by default on first launch. Open **Window → Plugin Manager** to see installed modules, scan a folder, choose the Python worker runtime, and select which packages load on the next launch. Third-party packages start disabled and require explicit opt-in; settings are saved and take effect after restarting Studio. Drop each self-contained folder containing `aetherflow-effect.json` and its worker files into the configured Effects folder, then scan it. Discovery reads manifests only and does not execute worker code. Persistent RGBA image workers are integrated into the effect renderer. On macOS, the packaged **AetherFlow External Effects 1.02.22 Sandboxed Test** app uses a signed helper and bundled Python runtime to confine the 23 enrolled first-party frame workers. Strict mode rejects other frame workers and all analysis jobs; it does not sandbox arbitrary third-party commands. The Studio host itself is not App-Sandboxed. Builds without the strict policy marker use the visibly labeled legacy mode, where enabled external workers run without OS confinement. Camera Tracker and Roto Brush remain available only through the legacy analysis-job path; they are not enabled in strict mode and are not artist-validated. A disabled replacement with the same ID as a bundled effect safely uses the host implementation; incompatible or failed workers stop the render with an error. Only enable packages you trust.

External worker packages are available for all nine color effects: [Color Gain](../examples/plugins/external-color-gain/aetherflow-effect.json), [Invert](../examples/plugins/external-invert/aetherflow-effect.json), [Exposure](../examples/plugins/external-exposure/aetherflow-effect.json), [Grayscale](../examples/plugins/external-grayscale/aetherflow-effect.json), [Contrast](../examples/plugins/external-contrast/aetherflow-effect.json), [Saturation](../examples/plugins/external-saturation/aetherflow-effect.json), [Hue](../examples/plugins/external-hue/aetherflow-effect.json), [Tint](../examples/plugins/external-tint/aetherflow-effect.json), and [Curves](../examples/plugins/external-curves/aetherflow-effect.json). Additional legacy-ID replacements cover [Blur](../examples/plugins/external-builtin-blur/aetherflow-effect.json), [Glow](../examples/plugins/external-builtin-glow/aetherflow-effect.json), [Gradient](../examples/plugins/external-builtin-gradient/aetherflow-effect.json), [Turbulence Noise](../examples/plugins/external-builtin-turbulence/aetherflow-effect.json), [Voronoi Noise](../examples/plugins/external-builtin-voronoi/aetherflow-effect.json), [Particles](../examples/plugins/external-builtin-particles/aetherflow-effect.json), [Wave](../examples/plugins/external-builtin-wave/aetherflow-effect.json), [Turbulent Displace](../examples/plugins/external-builtin-turbulence_distort/aetherflow-effect.json), [Fractal Displace](../examples/plugins/external-builtin-fractal_distort/aetherflow-effect.json), [Chroma Key](../examples/plugins/external-builtin-chroma-key/aetherflow-effect.json), and [Luma Key](../examples/plugins/external-builtin-luma-key/aetherflow-effect.json). Trusting a replacement uses its external worker; leaving it untrusted renders with the safe host implementation. These Python reference workers are not performance-qualified for full-resolution interactive playback and require `python3` to be available. The [Camera Tracker analysis package](../examples/plugins/camera-solver-job/aetherflow-effect.json) is available as source and runs OpenMVG in an external process; install it in the configured plug-in folder and enable it in Plugin Manager to route the Tracking panel through that worker. The host still checks source identity, solve quality, review and camera application. It is not preinstalled or artist-validated. The [Roto Brush package](../examples/plugins/roto-brush/aetherflow-effect.json) routes analysis through the job API and the app-installed SAM runtime; the host retains matte validation, asset import, undo, and Freeze. Neither analysis package is preinstalled or validated in a live artist workflow. The [analysis-job example](../examples/plugins/analysis-job-example/aetherflow-effect.json) shows the progress/result/cancel protocol. The separate [External Box Blur example](../examples/plugins/external-box-blur/aetherflow-effect.json) remains a distinct example effect.

**Window → Node Editor** provides project-level workflow tabs, a searchable module library, and an inspector. Object and Composition Input nodes reference project items; connect image outputs to processing nodes, Viewer or Render. Save/Load preset transfers graph settings and relinkable source slots. Render output captures a composition snapshot; it does not implement a timed sequencer or live variant delivery system. See [workflow instructions](NATIVE-PROJECTS-WORKFLOWS.md).

## 3D and camera

Use a layer’s 3D switch, Properties → 3D Layer, or Layer → Toggle 3D Layer. Ordinary visual layers become textured planes; existing 2D base transforms remain, with additional XYZ offsets, rotation and scale. Turning 3D off retains its settings.

**Layer → New Camera** creates the composition camera. Camera position and rotation can be keyed, and Properties exposes Zoom. The default camera preserves initial framing. Multiple cameras and an active-camera selector are supported. Four-view controls provide transform gizmos and a separate Editor Perspective view; Create camera from view makes an authored camera explicitly. Continuous camera piloting and general 3D hierarchy remain incomplete. See [camera navigation and authoring](EDITOR-CAMERA.md).

## Render Queue

Open export, choose an inclusive frame range and output parent folder, enable video if needed, and choose a codec. Add to Render Queue creates a job with an immutable project snapshot. Click **Render** to start enabled jobs; Pause after current pauses following jobs. Continue editing while a job renders.

Each job has an enable switch and expandable **Render Settings** and **Output Module** rows. Render Settings chooses Work Area, Full Composition, or custom start/end frames and shutter settings. Output Module selects PNG, H.264, ProRes 422 or ProRes 4444. Click **Output To** to choose a new output parent folder. Save/Load Queue preserves jobs and codecs. Changing the active composition after queuing does not update that job’s snapshot.

| Output | Container | Transparency |
| --- | --- | --- |
| PNG sequence | Individual PNG files | Preserved |
| H.264 | MP4 | Flattened over black |
| Apple ProRes 422 | MOV | Flattened over black |
| Apple ProRes 4444 | MOV | Preserved |

PNG frames are retained alongside video. Video currently starts from 8-bit RGBA and needs even dimensions. Each export uses a new folder with timing/completion metadata and the source snapshot. Existing exports are not overwritten.

See [Known limits](LIMITATIONS.md) before using the alpha for a larger project.

## Four-view camera workspace

The grid icon beside Zoom switches between the normal Composition viewer and four views. Each view has independent wheel zoom, middle-drag zoom, and Space-drag pan. Hover focuses that viewport and highlights its border; F fits only that view. Fit/Zoom in the Composition toolbar apply to the focused viewport. Active Camera shows the rendered composition. Front, Side and Top show selectable 3D layer cages and the camera frustum with horizontal/vertical angle of view. Click an object cage to select it. Use its colored axes to translate it in 3D; dragging the center moves it in the view plane. Converted 3D layers no longer use the 2D canvas selection box or 2D drag handles. Drag a colored camera axis to translate along it, or the camera center to translate in the view plane. Choose Rotate in the bottom Composition toolbar to expose a rotation ring for the selected object or camera. Drag the ring horizontally to rotate around that view’s normal axis. Shift-drag also rotates. Choose Translate to return to axis handles. Translate/Rotate is one global mode shared by all four views; each viewport retains its own Fit and navigation controls. The wireframes update during the drag; the rendered camera preview updates on release. Escape cancels. Each completed gesture is one undo step and edits existing camera animation at the playhead.

Converted 3D layers use compact XYZ controls and mute their retained 2D transforms. The new MB / 3D column sits after Layer. Enabling a layer’s Motion Blur switch also enables the global preview switch. Disabling a layer affects only that layer. The global Timeline toolbar switch can override motion blur for the whole composition. Composition Settings controls samples (2–32) and shutter angle (0–720°). This alpha uses centered temporal sampling on the CPU, including for exports.

New 2D timeline rows expose Position X/Y and Scale X/Y separately. Editing one axis of an older combined track splits its animation while preserving key times and easing. Combined XY changes the control layout. Older combined tracks remain stored until edited; use the graph property selector to access them.

## Effects and connected composition graphs

Effects append to the stack. Click an effect name to select its component; Shift/Cmd-click adds another. Drag selected names up or down to reorder the group; a line marks the drop location. Delete or Backspace while hovering Effects deletes selected effects, never the layer. Each effect has a disclosure and eye icon. Add effects through Effects System. Eye icons enable/bypass effects. Tint maps luminance between black/white colors. Curves provides five draggable control points with straight interpolation between points.

In Node Editor, switch from **Layer Effects** to **Composition Graph**. Add Layer Sources from selected timeline layers; add Effect, Composite, Matte Layer and Viewer / Output nodes. Drag an Image output onto a named input to connect them; clicking output then input also works. Right-click an input to disconnect. Select a node to edit its source, effect or blend/matte mode. Composite combines Background with Foreground. Matte Layer uses alpha or luma, optionally inverted.

Enable **Use connected output** when the Viewer / Output is connected. That result drives the composition preview and newly queued renders. Cycles and incomplete enabled output graphs are rejected. The layer-effect view remains available. Composition graph nodes flatten each source layer to an image; they do not share a 3D depth buffer across source nodes.

## Preview panel and timeline toolbar

**Window → Preview** opens the dockable playback panel. Its icons jump to the first frame, step back, play/pause, step forward, and jump to the last frame. Frame stepping pauses playback; Play uses the current composition work area. Preview can be stacked, collapsed, floated, hidden and reopened like other authoring panels.

The Timeline’s bottom toolbar contains Graph Editor, global Motion Blur, Combined X/Y and Modes/Parenting icons with tooltips and active-state highlighting. Playback controls are in Preview; Space still controls preview playback outside a canvas. Composition playback displays only the exact cached frame at the playhead; background cache-warming frames are kept out of the viewer. Smooth native playback on long 1080p footage still needs hands-on measurement.

## Project sources and effect editing (0.24)

Starter solids and imported legacy inline solids/shapes appear as Project items. Creating a solid creates both its reusable source and timeline instance in one undo step. Double-click a timeline layer name to inspect its source in Item viewer. Double-click artwork in Composition to open its source; double-click text still edits text live.

Expand a timeline layer’s Effects disclosure to edit the same effect components as the Effects panel. Click effect names, Shift-click to add, drag to reorder, and Delete to remove the selected effects. Collapse state belongs to each layer. Cmd+C copies selected effects; select one or more destination layers and Cmd+V appends copies, including parameters and eye state. Copying a layer or Project item switches the clipboard back to that type.

Select a Layer Effects node to expose its Node Inspector. Composition Graph → Add node → Project Item / Composition creates a source instance and source node together. A selected source node’s Project input menu can assign a new project source by creating a replacement instance; the previous instance remains available in the timeline. Active composition and cyclic nesting are refused. Image and video inputs contribute pixels; audio assets can be instances, but graph sockets do not carry audio. Enable Use connected output to route the connected Viewer / Output into the composition preview and render queue.

## Keyframe copy and selection (0.25)

Select keyframes and press Cmd+C. Move the playhead, then Cmd+V: the earliest copied key lands at the playhead and the group keeps its spacing. To paste onto another layer, select that destination before pasting. A single layer’s copied keys can paste onto multiple selected layers. Multi-layer groups return to their original layers in the same composition; an equal number of other selected destinations maps in front-to-back stack order.

Shift-click adds/removes keys. Shift-drag from empty time space draws an additive selection rectangle in either the timeline or graph editor. It selects visible keys across the enclosed rows without scrubbing or moving clips. Release to finish; Escape cancels the selection gesture. Click a property label to select that property’s keys.

Pasting replaces keys at matching property/time positions and is one undoable edit. Groups that violate the destination’s duration or property limits are rejected without partial changes. Times preserve seconds when copying between frame rates. Existing destination tracks retain their interpolation mode; new tracks inherit the copied mode, and tangent values are retained. Copying a layer, Project item or effect switches away from the keyframe clipboard.

### Deselecting keyframes (0.25.1)

Click empty timeline or graph time space to clear selected keys. Control-Shift-drag from empty space removes enclosed keys from the selection; Shift-drag adds them. Subtractive selection keeps the layer selection and playhead intact. Deselecting keys preserves the keyframe clipboard, so copied keys can still be pasted. Combined X/Y defaults are unchanged.

## Rulers and guides (0.26)

In the single Composition view, toggle the ruler icon in the bottom toolbar to show pixel rulers along the top and left. The labels follow composition coordinates as the view pans and zooms. Drag from the top ruler to create a horizontal guide; drag from the left ruler for a vertical guide. Guides use whole-pixel composition coordinates.

With the Selection tool active, drag a guide to move it. Drop it outside the viewer or back onto a ruler to remove it. Escape cancels the current guide drag. The adjacent guide icon shows/hides guides; right-click it for Lock guides and Clear composition guides. Guide positions are saved with each composition and edits undo as one gesture. Guides are overlays and never appear in renders. Up to 256 guides per composition are supported. Rulers and editable guides are currently available in the single Composition view, not the four-up workspace or Item viewer.

Node-based local authoring: see [Node Canvas Viewer and layer instances](NODE-CANVAS.md).

## Your own workspaces

Arrange, resize, dock and collapse panels, then open **Window → Saved Workspaces**. Enter a name and choose **Save current layout**. Restore switches to that layout. **Update** replaces that entry with your current arrangement; Rename uses the name entered above; Delete removes only the saved layout. Up to 16 layouts live in the local preferences, separate from project content. The saved layout includes panel visibility, docking, sizes, collapse state, composition tabs, timeline columns and supported editor camera/view layout. Restore clamps floating panels to the available screen. Native multi-display acceptance is still pending.
