# User guide

## Workspace

Use **Window** to show or hide panels, including Render Queue and Node Editor. Drag a panel heading to another panel’s edge to split the area, its center to stack panels, or a gutter to float it inside the application. Click a heading to collapse it. Save Workspace in the workspace controls stores the arrangement.

The Project panel holds imported assets, shapes, folders and compositions. File provides New and Import commands. Composition provides composition creation. Drag assets into Composition or anywhere below the timeline tab. Items are instanced, so one source can appear in several layers. Text is presented as composition-local content.

Click a Project item label to rename it; click its icon to open it. Shift/Cmd-click selects multiple items. Drag into folders to organize. Right-click a file-backed item for Reveal in Finder. Select a composition in Project to edit its name, dimensions, frame rate and duration in Properties.

## View navigation and tools

Fit, Zoom, safe-area guides and thirds live in the Composition bottom toolbar. Scroll zooms the canvas; vertical middle-button dragging also zooms. Hold Space over Composition to pan; releasing Space returns to Selection. Space elsewhere toggles playback. The Item viewer shares navigation controls.

Use the Text tool to create text, then edit text in Composition. Font controls apply to selected text layers, including font family, size, fill and stroke. Use Rectangle/Ellipse for shapes. A completed shape returns to Selection.

Pen draws a mask on a selected 2D layer, or a shape with nothing selected. Click for corners and drag for tangents. Close at the first point, with Enter, or with Close path in Properties. Point Selection edits existing anchors/handles; Shift-click or marquee selects multiple points. Convert Point removes tangents on click or pulls them out on drag. Escape cancels an edit, and undo restores committed changes.

## Layers and animation

Layer rows show stack index, visibility, label color and name, with optional Parent/Mode/Matte columns. Drag layers to reorder; drag clip bars to move them in time and edges to trim. Disclosure applies to the current multi-selection. Resize global column headers and the divider between layer controls and time lanes.

Scrub the master ruler without expanding a layer. Shift-wheel zooms time; the range slider pans. The green cache strip marks cached frames. Work-area handles set playback/render bounds. **Edit → Purge All Caches** clears cached previews.

Expand Transform to edit values and keyframes. The circle between key-navigation arrows adds/removes a key. Click a property label to select its keys. Key selection and edits work across timeline and graph views.

Graph Editor replaces the time lanes while keeping the layer controls. Choose the property/axis beside Linear, Smooth, Hold and Weighted. Select keys and choose Weighted to expose incoming/outgoing handles: horizontal movement changes time influence, vertical movement changes value influence. A drag commits one undo step; Escape cancels. Weighted curves currently stay within endpoint values and share easing across vector axes.

## Effects and nodes

Browse **Effects System** for Blur/Glow, Generate, Distort and Color categories. Effects controls expose parameters, bypass, removal and order. Effects render in their listed order. Noise and particles use deterministic seeds and time-based evolution.

**Window → Node Editor** shows the selected layer’s actual effect chain. Drag headers to arrange nodes. Connect a source/effect output to an effect input to move that effect after the source. Enabled controls bypass effects. Arrange resets layout. This initial editor supports one serial chain per layer, without branches or cross-layer inputs.

## 3D and camera

Use a layer’s 3D switch, Properties → 3D Layer, or Layer → Toggle 3D Layer. Ordinary visual layers become textured planes; existing 2D base transforms remain, with additional XYZ offsets, rotation and scale. Turning 3D off retains its settings.

**Layer → New Camera** creates the composition camera. Camera position and rotation can be keyed, and Properties exposes Zoom. The default camera preserves initial framing. This version supports one camera per composition and does not support 3D parenting or camera viewport gizmos.

## Render Queue

Open export, choose an inclusive frame range and output parent folder, enable video if needed, and choose a codec. Add to Render Queue creates a job with an immutable project snapshot. Jobs start automatically; Pause after current pauses following jobs. Continue editing while a job renders.

Each pending job has an editable video switch and codec selector. Save/Load Queue preserves jobs and codecs. Changing the active composition after queuing does not update that job’s snapshot.

| Output | Container | Transparency |
| --- | --- | --- |
| PNG sequence | Individual PNG files | Preserved |
| H.264 | MP4 | Flattened over black |
| Apple ProRes 422 | MOV | Flattened over black |
| Apple ProRes 4444 | MOV | Preserved |

PNG frames are retained alongside video. Video currently starts from 8-bit RGBA and needs even dimensions. Each export uses a new folder with timing/completion metadata and the source snapshot. Existing exports are not overwritten.

See [Known limits](LIMITATIONS.md) before using the alpha for a larger project.
