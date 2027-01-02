# Alpha 0.32.0 Roto Brush effect and Layer Viewer

See [Roto Brush](docs/ROTO-BRUSH.md), [validation](docs/ROTO-VALIDATION.md), and [release notes](docs/releases/v0.32.0.md). Native brush selection, temporal corrections, image-conditioned matting, Freeze and durable rendering are integrated. This remains a bounded local alpha.

# Alpha 0.30.0 media import and preview navigation

See [release notes](docs/releases/v0.30.0.md) for MOV import, Project deselection, configurable preview memory, node wheel zoom, grid and minimized side panels.

# Alpha 0.29.0 node modules and native projects

See [release notes](docs/releases/v0.29.0.md) for grouped node modules, Composition inputs, Render outputs, Null items, native project saves, render provenance, global preferences and tracker dragging.

# Alpha 0.28.0 native point tracking and Chroma Key

See [artist and technical guide](docs/TRACKING-KEYER.md) and [validation](docs/TRACKING-KEYER-VALIDATION.md). Two integrated tools, native decoded PTS, durable measurements, GPU matte processing and the combined synthetic demo.

# Alpha 0.27.0 independent workflows and timeline navigation

See [release notes](docs/releases/v0.27.0.md) for tabbed workflows, typed Object inputs, portable presets, output compositions, compact rulers, Item scrubbing and Timeline deselection/scrolling. Native visual acceptance remains pending.

# Alpha 0.26.0 local build

Composition rulers and editable horizontal/vertical guides, saved per composition with undo. See docs/releases/v0.26.0.md.

# Alpha 0.25.1 local build

Empty-space clicks clear keyframe selection; Control-Shift-drag subtracts enclosed keys in the timeline and graph editor. Translate/Rotate are shared across the four-view workspace via the bottom Composition toolbar. See docs/releases/v0.25.1.md.

# Alpha 0.25.0 local build

Keyframe clipboard and additive Shift-drag selection in the timeline and graph editor. See docs/releases/v0.25.0.md for behavior and regression coverage.

# Alpha 0.24.0 local build

Project-source migration, shared timeline/Effects controls, effect clipboard, layer-source opening, projected 3D cages, node inspectors and draggable graph connections. See docs/releases/v0.24.0.md. Native visual acceptance remains pending.

# Alpha 0.23.0 interaction fixes

See [release notes](docs/releases/v0.23.0.md) for draggable effect components, 3D object/camera controls, independent four-up navigation, the Timeline icon toolbar and dockable Preview panel.

# Alpha 0.22.0 additions

See [release notes](docs/releases/v0.22.0.md), [user guide](docs/USER-GUIDE.md), and [current limitations](docs/LIMITATIONS.md). Four-view camera wireframes, motion blur, independent dimensions, effect selection, composition image nodes and an expanded Render Queue are implemented. The historical evidence below records earlier milestones.

# Latest alpha 0.21.0

Render Queue now uses the same dock/float/collapse system as every authoring panel. Pending jobs store their own video codec and allow it to be changed before rendering: H.264 MP4, Apple ProRes 422 MOV, or Apple ProRes 4444 MOV with alpha. Saved queues retain codecs; older queues default to H.264. All exports retain the PNG sequence. Native encode/decode tests verify codec FourCC, timing, import and ProRes 4444 alpha. Video inputs use the macOS decoder. Source precision remains 8-bit RGBA, even for ProRes exports; this is not a 10/12-bit mastering pipeline. Even dimensions are required for video.

Graph view preserves the timeline's existing left columns, disclosure states, property controls and selection. Only the time lanes change to the graph. The property/axis selector sits with Linear, Smooth, Hold and Weighted below the graph and in Properties. Select keys, choose Weighted, and drag their blue incoming/outgoing handles. Horizontal motion changes time influence; vertical motion changes value influence. A gesture commits one undo entry; Escape cancels. Tangents are serialized and used by preview, rendering and audio volume. This first temporal model stays within endpoint values, shares normalized easing between X/Y, and does not support overshoot or independent per-axis easing.

Font no longer has a New Text Layer button. Releasing temporary Spacebar Hand mode returns to Selection.

Effects System includes Blur, Glow, Gradient, Turbulence Noise, Voronoi Noise, Particles, Turbulent Displace, Wave, Fractal Displace, Exposure, Contrast, Saturation, Hue, Grayscale and Invert. Effects have enabled switches, compact parameter controls, reordering and removal. Spatial/generator effects run deterministically in composition pixels through the CPU image pipeline, before mattes/compositing; generator colors follow existing layer coverage. Noise/particles use a seed and time-based evolution. Parameters are static (no effect-keyframe tracks yet). Blur is a separable box kernel; effects are not GPU accelerated. Spatial effects and 3D currently use composition-resolution preview rather than the zoomed vector-detail pass.

Window → Node Editor opens a dockable first node workspace. Drag node headers to arrange; connect a source/effect output to an effect input to move that effect after the source. The displayed chain is the actual effect order, so connections change rendering and undo normally. Enabled controls bypass nodes. Arrange resets layout; workspace preferences save node positions. This is a single-input serial effect graph per layer, with no branches, cross-layer connections or arbitrary graph evaluation yet.

Layers have a 3D toggle beside visibility, also available in Properties and Layer → Toggle 3D Layer. Ordinary visual layers become textured planes with X/Y/Z position offsets, rotation and scale, while preserving their 2D base transform; disabling retains 3D settings for later re-enabling. Layer → New Camera creates a composition camera. Camera position and rotation can be keyed; Zoom is adjustable in Properties. Default camera framing matches the existing comp. Initial limits: one camera per comp, 3D planes bounded by the existing texture/pixel budget, no 3D parenting, no camera viewport gizmo, and the existing nearest-surface depth model for translucent 3D intersections. Camera and spatial-effect source features are version-declared and validated on load.

Validation evidence: out/prototype/manifest.json, ui-0210.json, movie-validation.json, out/validation-report.json and out/gpu/validation-report.json. Automated checks cover timeline layout continuity, docking, tangent gestures/undo, independent weighted curve math, effect order, camera projection, codec import/export and core render regressions. Native visual/gesture acceptance remains pending; no native UI automation claim is made.

Earlier milestone notes follow; current behavior above supersedes them.

# Latest alpha 0.20.0

Composition Fit and Zoom now live in the bottom toolbar alongside safe/thirds overlays. The rendered image, detail preview, guides, path handles and in-canvas text editor are clipped to the viewport between the viewer tabs and bottom toolbar. Panning/zooming cannot paint over that UI.

The toolbar has Object Selection, Pen, a separate white-arrow Point Selection tool and Convert Point. Pen closes a path by clicking the first vertex (a green ring indicates the close target), pressing Enter, or choosing Close path in Properties. Two or more vertices can close a cubic path. Pointer events are processed once per UI frame. Closing switches to Point Selection.

Point Selection: click an anchor or handle; Shift-click toggles points; drag a box on empty canvas to select anchors; Shift-marquee adds anchors. Drag a selected anchor to move all selected vertices and their handles together. Each drag is one undo step. Convert Point: click an anchor to remove both handles and make a corner, or drag it to pull out mirrored tangents. Option-drag with Point Selection temporarily converts a vertex. Individual handles remain independently draggable. Escape cancels a path-edit gesture and clears point selection.

Select a shape layer or mask and use Properties → Convert shape/mask to editable path for rectangles, ellipses and polygons. Conversion is undoable; ellipse conversion uses the standard four-segment cubic approximation. Properties chooses which mask to edit when a layer has several. Editing operates on one path at a time. Point insertion/deletion and path animation remain future work.

Evidence: out/prototype/ui-0200.json and manifest.json. Automated pointer tests cover draw/close, two-point Enter-close, marquee/group movement, corner/tangent conversion and undo; a tessellated-image test checks the render clip against the canvas bounds. Native visual acceptance remains pending.

Earlier milestone notes follow (current behavior above supersedes them).

# Latest alpha 0.19.0

Select a Bézier layer and activate Pen to reopen its anchors and handles. Properties can choose a specific Bézier mask to edit. Anchors take precedence over coincident zero-length handles. Incoming/outgoing tangent controls remain independent. Each completed drag is an undoable edit; undo/redo reloads the visible path from document history. While drawing an unfinished path, undo removes its last point and redo restores it, without undoing an unrelated document change.

Zooming a 2D Composition now triggers an asynchronous rerender of the visible crop at screen pixel density. Shapes and masks are rasterized from geometry at that resolution rather than stretching native composition pixels. The base preview stays visible while detail renders, and stale detail results are discarded by document revision, frame and viewport. Viewport images are bounded to 4096 pixels per side. Export dimensions and pixels are unchanged. Compositions containing 3D layers retain the base preview; nested composition contents and imported raster media retain their source sampling. Native visual acceptance remains pending.

Click a docked panel's title to collapse/expand it; dragging that same title still moves it. The disclosure button also works. Collapsing stacked Properties/Font/Effects gives their space to expanded panels.

Timeline layers now occupy one row: Switches (disclosure, grip, label, index, visibility), Layer name, Parent, Mode and Matte. Drag column-heading separators to adjust widths globally across all layers. Widths are saved with workspace preferences. The layer/time divider is independent: it can clip those columns to leave almost all available space to either side, retaining only a small grab area.

Shift + mouse wheel over Timeline zooms around the pointer in both regular and graph views. The range slider pans through a zoomed timeline; Fit time restores the full composition. Scrubbing, clip moves/trims, keyframe dragging, work-area controls and Project drops use the visible time range. Offscreen keys are not piled onto the viewport boundary.

Evidence: out/prototype/ui-0190.json and manifest.json. Tests include simulated heading clicks, a Bézier anchor drag, draft/completed history, Shift-wheel and drop mapping, small divider widths and an independent zoomed-circle coverage oracle.

Earlier milestone notes follow (current behavior above supersedes them).

# Latest alpha 0.18.0

Drag a panel heading onto another panel: blue edge zones split horizontally/vertically; the center stacks collapsible panels. Drop in the space between panels to detach into a floating in-app window. Resize splits by their divider. Window reopens hidden panels; Save Workspace saves the arrangement. Floating windows remain within the main application window; Render Queue retains its separate window.

The Composition bottom toolbar toggles Action/Title safe areas (90%/80%) and a thirds grid. Overlays never enter renders. The main toolbar includes Text (click to create/edit text at that position) and Pen. With a 2D layer selected, Pen creates a mask in layer coordinates; deselect first to create a reusable shape. Click corners or drag to create smooth tangents, then click the first point or press Enter to close. Drag anchors and incoming/outgoing handles independently. Properties provides tangent lengths and angles plus corner conversion. Paths are closed, static cubic Bézier geometry; open strokes, point insertion/deletion and animated paths are not implemented yet.

The timeline reserves space for Parent/Mode/Matte controls before time lanes. Project Settings selects Frames or non-drop-frame Timecode; rulers and clip labels follow the project setting. Timecode uses the composition's nominal rounded frame rate; timing and rendering remain rational-frame based. Timecode mode displays the current time read-only; scrub the ruler to change it.

Select a composition in Project to edit its name, dimensions, frame rate, duration and viewer background in Properties without switching the active composition. Background color is a viewer setting; exported transparency is preserved. Click an item label to rename (Enter or click away commits; Escape cancels); click its icon to open. Shift/Cmd-click still selects multiple items, and dragging rows still adds/reorders items. Text layers are composition-local in the UI and no longer appear in Project. Internal immutable outlined sources remain stored for rendering, history and portability.

Shapes/masks rasterize at final composition resolution with a 4× intermediate coverage mask and area downsampling, including cubic curves. This improves edge sampling but does not create an infinitely resampled zoom preview: high zoom still exposes composition pixels. The latest missing screenshot could not be inspected, so the user's remaining visual antialiasing issue needs native confirmation.

Evidence: out/prototype/ui-0180.json and manifest.json. Automated checks cover dock geometry/tree persistence, Pen edits/undo/validation, independent curved-area raster coverage, time display and Project rename/selection. Native drag, Pen gesture and visual acceptance remains pending because UI automation stalled during the previous milestone.

Earlier milestone notes follow (later notes above supersede them).

# Latest alpha 0.17.0

Escape or Edit → Deselect All Layers (Cmd+Shift+A) clears the current selection, as does clicking unoccupied Composition canvas. Empty selection stays empty through edits and undo. Full-frame background layers still count as occupied artwork.

Shapes remain editable vector geometry and now rasterize with antialiased path coverage at final composition resolution, using a 2× intermediate mask and area downsampling. Rectangles, ellipses, polygons and enabled masks use this path. Fully opaque unmasked solid behavior is unchanged. Very high canvas zoom can still expose preview pixels; this is not an infinitely resampled display surface.

The Composition viewer retains its last valid image from the same composition/session while a new revision renders. Old results are still rejected; opening another composition/project does not reuse the wrong frame. Item viewer also keeps its same-source image while refreshing and now supports scroll-wheel zoom around the cursor, middle-button vertical zoom, Space/Hand panning, Zoom tool clicks and Fit.

Properties, Font and Effects dock into one shared column per side, with individually collapsible headers and scrollable contents. Header placement menus choose left/right/floating. Closing hides the panel; Window reopens it. Collapse states, dock choices and timeline column width are included in saved workspace preferences. Future authoring panels can use the same stack layout. Floating windows retain their native collapse behavior; custom panel reorder/tab-dragging is not implemented.

Drag the vertical divider between layer controls and time lanes to resize both normal and graph timeline layouts. Layer names are left-aligned. Modes / Parenting shows Parent, transfer Mode, Matte source and matte type together on one horizontal row.

Evidence: out/prototype/ui-0170.json and manifest.json. Native visual, gesture and playback acceptance remains pending; automated checks cover selection persistence, stacked geometry, timeline column alignment, refresh identity and antialiased shape area.

Earlier milestone notes follow.

# Latest alpha 0.16.0

Text is now an editable `text` source with a T icon in Project and Timeline. Characters, font family/face, size, tracking, alignment, fill, and stroke remain editable metadata; cached SVG outlines provide portable rendering. Existing outlined text with stored metadata remains editable and becomes a typed text source on its next edit. Imported arbitrary SVG artwork is not converted to text.

Create from Layer → New Text Layer. Double-click text in Composition, use Properties → Edit text, or Layer → Edit Text in Composition. An editor anchored to the text appears inside Composition. Typing updates the rendered source immediately without Apply; Done or Escape ends editing. Enter inserts a line break. This is an in-canvas editor, not yet a rotated glyph-level caret/selection system. It currently writes an immutable outlined source per text change and records change-level undo; source files are retained for history. Rendering remains asynchronous.

Window → Font opens shared typography controls for selected text layers. Properties also provides these controls. Changed attributes apply together, preserving each layer's characters and unchanged attributes. Shared sources are made independent when needed so unselected instances are unaffected. The searchable dropdown lists installed font faces. Install fonts opens selected TTF/OTF/TTC files in Font Book; complete installation there, then Refresh. Installation was not performed during automated testing. Font files are required to edit typography, but already rendered outlines do not require fonts on export/open. Automatic font packaging, per-character styles and text animation are not implemented.

Source bounds fit the glyph outlines including stroke, rather than the whole composition. Current outlined source limits remain 1920 × 1080; oversized text reports an error. Whitespace-only text remains editable as a blank source. Fill supports alpha; stroke includes width and color with alpha.

Window provides Show/Hide commands for Project, Composition, Timeline, Properties, Font, Effects, Item viewer and Render Queue. Panel headings include a close control; hidden panels can be reopened from Window. Save Workspace stores panel visibility including Font, and Reset Workspace restores the main authoring panels.

Validation: out/prototype/ui-0160.json and manifest.json. Native visual/typing performance acceptance remains pending; automated live text input, render/bounds, selection isolation and panel toggling are checked.

Earlier milestone notes follow.

# Latest alpha 0.15.0

The timeline now draws green coverage above its ruler for cached frames. Dark segments are uncached; cache eviction and Edit → Purge All Caches update coverage. Preview remains automatic and bounded to 120 frames / 128 MiB.

Graph Editor keeps a scrollable layer/property selector at left and the graph at right. Select layer rows or expanded animated properties to change the graph. Both views retain a scrubbable ruler and Project drop target.

The narrow work-area bar below cache coverage has draggable in/out ends. Right-click for Set In/Out at Playhead or Use Full Composition. End frames are inclusive. The range persists per composition, supports undo, loops playback and supplies the Render/Queue dialog default. Explicit export ranges remain editable. Shortening a composition clamps the effective work area.

Wheel scrolling over Composition zooms around the cursor. Hovered authoring panels show a violet inside border. Existing middle-button zoom and Space-hand navigation remain.

Enable Modes / Parenting in Timeline for the Parent chooser. 2D children inherit parent position, rotation, scale and anchor animation. Linking, reparenting and detaching preserve current world placement using a bind offset; local property values remain intact. Selection, scaling and anchor handles follow the result. Circular and cross-composition links are rejected. Deleting a parent detaches surviving direct children at the current frame. Parent/child chains must remain together when pre-composing. 3D parenting is not implemented; opacity and effects are not inherited. Parented compositions render on CPU. Copying a layer to another composition without its parent detaches at the current time; duplicates retain their original parent.

Validation and source inventory: out/prototype/manifest.json; current interaction checks: out/prototype/ui-0150.json. Native visual and playback smoothness acceptance still require user testing; automated geometry checks are not a substitute for that review.

Earlier milestone notes follow.

# AetherFlow Alpha — 0.14.1

## 0.14.1 — Aligned time tracks and automatic caching

All layer time tracks and property lanes use the ruler's exact horizontal bounds. The controls column has a fixed width, with long filenames clipped/truncated instead of pushing the track sideways. Existing in/out timing is preserved.

Preview caching starts automatically when a project opens or changes, within the existing 120-frame / 128 MiB bound. The manual Cache Preview button is removed. Edit → Purge All Caches clears composition preview textures, Item viewer textures, decoded source images/video frames and parsed mesh geometry. It invalidates in-flight preview results and prevents pre-purge source loads from repopulating the caches. Automatic rebuilding resumes immediately. Imported source files are retained; there is no disk preview cache in this alpha.

Regression tests cover long-name column alignment and rejection of pre-purge results with automatic rebuilding enabled. Native visual review remains pending.

## 0.14.0 — Keyframe groups, scrubbing, cache and scaling

Shift/Cmd-click keys to toggle selection in either timeline view. Click a Transform property label to select its keys; Shift/Cmd adds that property's keys. Selection is shared between views. Drag a selected timeline key to shift the group in time. Graph dragging shifts selected keys in time and changes values for the active property/component. Key spacing is preserved; moves clamp together at composition boundaries, and collisions or invalid values reject the whole edit. Delete removes selected keys when Timeline has hover focus; deleting a whole track preserves its current sampled value. Clicking a layer header or pressing Escape clears key selection. Marquee selection and group Bézier tangent editing are not implemented.

The graph has an independent frame ruler, including when the selected layer has no animation. Drag the ruler or empty graph space for live playhead scrubbing. X/Y value graphs share the same selected key identities.

Preview textures are cached per document session and revision. Cached frames are reused immediately; rendering looks ahead during playback. Cache Preview warms frames from the current playhead. Cache storage is bounded at 120 frames and 128 MiB; high-resolution compositions fit fewer frames. Editing, switching compositions or opening another project invalidates the cache. Right-click Cache Preview to clear manually, including after external media edits. This is an in-memory preview cache, not a disk cache or a guarantee of real-time performance. Native playback smoothness measurements remain pending.

Selected 2D layers show four corner scale handles. Drag a corner to resize with the opposite corner fixed; hold Shift for proportional scale. The bounding outline updates during dragging, and artwork updates on release in one undoable edit. Handles coincident with the anchor give priority to anchor dragging; use another corner. This changes the layer's 2D scale, not 3D object geometry. Escape cancels the gesture.

Validation covers group spacing/value edits and undo, collision refusal, property-key selection/deletion, live graph scrubbing, cache eviction/revision invalidation and rotated proportional scaling with a fixed opposite corner. Native visual review remains pending.

## 0.13.0 — Authoring interactions, graphs, text and pre-compose

Hover Project, Timeline or Composition to target shared commands without clicking. Text editing retains keyboard ownership. Copy/paste supports source items, compositions and layer selections within the current project; copying Project items and pasting over Composition creates instances. Source and composition duplication is atomic and preserves internal layer IDs through remapping. Clipboard contents are internal to AetherFlow, not an OS interchange format; folder copy/duplicate and cross-project paste are not implemented. Delete removes unused items, unused compositions and empty folders; referenced sources and the final composition remain protected.

Hold the middle mouse button and drag vertically in Composition to zoom. Selected layers show anchor crosshairs; drag one to change anchor and position together while preserving the visible 2D transform at the current time, as one undoable edit. Escape cancels anchor navigation. Completing a rectangle/ellipse returns to the arrow tool. Panel headings and property labels are left aligned. Properties transforms collapse independently. Composition settings prominently show duration in seconds and frames.

Drop desktop video/image/audio files onto the application to import through the existing importer; imports appear as selected Project items in the current folder. Supported types, file-size bounds and codec requirements match File → Import. Native operating-system drop delivery still needs manual review.

Toggle Graph Editor in the timeline. Select an animated layer and property, choose X/Y for vector tracks, then drag keys to edit time and value. Linear, smooth and hold interpolation are available. This is a value graph; speed graphs and editable Bézier tangent handles are not implemented. Key collisions are refused by the document validator. Return to the normal timeline with the same toggle.

Layer → New Text Layer opens a multiline editor with a font-file picker, size, tracking, color and left/center/right alignment. Choose TTF, OTF or TTC files; Arial is the macOS default. Text becomes a reusable vector Project source plus editable namespaced metadata. Select its layer and use Edit text in Properties or Layer → Edit Text. Edits update source instances. Saved SVG outlines render without the original font; changing text requires that font file. Font-family/style browsing, per-character animation and rich mixed-format text are not yet implemented. The existing SVG preview resolution limit still applies.

Layer → Pre-compose Selected Layers (Cmd+Shift+C) moves an adjacent selected block into a new composition and replaces it with one instance. This preserves the composition size, timing and layer properties, and is one undo step. Initially limited to normal-blended 2D layers; connected matte pairs must be included together. Non-adjacent, 3D or non-normal selections are refused to avoid silently changing compositing. No collapse-transform mode is claimed.

Automated coverage includes hover routing, copy/paste, composition duplication, anchor compensation, middle-mouse zoom, shape completion, graph key dragging, text-outline rendering without fonts, and pre-compose pixel equivalence/undo. Native visual acceptance remains pending.

## 0.12.1 — Layer disclosure and visibility

Expanded timeline layers now show separate Transform and Effects groups. Transform includes 2D and available 3D properties; audio layers show an Audio group. Property shortcuts automatically reveal their filtered group. Eye / crossed-eye icons replace visibility checkboxes and preserve the same visibility/audio behavior. The per-row ellipsis menu is removed; native Layer menu actions and drag reordering remain available.

## 0.12.0 — Compact parameters and composition tabs

Numeric fields now share a compact underlined appearance across Properties, timeline, effects and dialogs. Drag a value to scrub or double-click to type. Transform rows use aligned labels and smaller fields without surrounding card borders.

Double-click a Project composition to open a timeline tab. Creating a composition opens its tab automatically. Click tabs or use Ctrl+Tab / Ctrl+Shift+Tab to switch. Each composition remembers its playhead for the current document session. Tabs scroll horizontally when necessary. The × closes a tab without deleting the composition; the last tab stays open. Open-tab state resets when a new document is opened and is not yet persisted between app sessions. Native visual review remains pending.

## 0.11.1 — Project row refinement

Folders and items now share full-width, 24-pixel rows with alternating shading, subtle separators and aligned icons. Shift/Cmd selection includes folders. A selected folder disclosure expands or collapses all selected folders; an unselected disclosure affects that folder only. The global Expand all button is removed. Folder context menus also offer selection disclosure actions.

Drag folders onto folders or Project root to reparent them in one undoable edit. Circular nesting is rejected before changing the document. Mixed folder/source selections insert only source items into compositions. Validation includes selection disclosure, cycle refusal and reparent undo regressions. Native visual review remains pending.

## 0.11.0 — Project tree, panels, transfer modes and mattes

Project folders now expand inline as a hierarchy. Click the disclosure arrow to fold a folder, click its name to choose where a new folder will be created, or right-click it for New folder inside. Shift/Cmd-click selects source/composition items; Cmd+A selects visible items when Project has focus. Drag a selection to a folder, the timeline, or the canvas as one undoable operation. Canvas group drops offset each item by 24 pixels. Removing Project items is limited to unused sources. Folder deletion/renaming are not implemented. Folder reparenting is available starting in 0.11.1.

The Effects System dropdown is available in the toolbar and native menu. It lists the implemented Exposure, Grayscale and Invert effects and applies them to selected visual layers. Effect Controls now floats by default. Panel headings have a broad drag area and an explicit ⋯ placement menu. Side panels have width limits and float when there is insufficient room for Composition. Split Item viewing preserves the Composition viewer when opening Project assets; the split control is visible in the toolbar. These paths have automated interaction/layout coverage; native visual review remains pending because the native inspection tool previously stalled.

The timeline's Modes / Mattes switch exposes per-layer transfer modes and explicit matte-source connections. Implemented modes: Normal, Multiply, Screen, Overlay, Add, Subtract, Difference, Darken and Lighten. Matte modes: Alpha, Alpha Inverted, Luma and Luma Inverted. A matte can reference another layer anywhere in the same composition and may be reused. Connecting a source hides its normal output; its visibility switch can be re-enabled independently. Effects, opacity, masks and transforms are evaluated before matte sampling. Matte cycles and chains longer than eight layers are refused atomically. These features require blend-mattes.v1; nested folders require project-folders.v2, so older readers refuse rather than flattening or misrendering them.

Blending occurs in the existing linear-sRGB SDR space. Luma uses Rec.709 coefficients on the premultiplied matte image (straight luminance times alpha). New blend/matte compositions use the CPU compositor for both preview and export; no Metal implementation or full After Effects parity is claimed. Shared depth is retained within contiguous normal 3D groups; non-normal or matted 3D layers composite separately. Alpha/channel transfer modes, displacement, color dodge/burn and additional effects are not yet implemented.

There are no global expand/collapse buttons in the timeline: use a selected layer's disclosure control to expand or collapse the whole selection. Use Modes / Mattes to show or hide the connection controls independently.

Open the included Mattes and modes sample and use the composition selector to compare Alpha, Luma, Inverted Alpha and Screen blending. The animated mask changes position while the source stays hidden. Validation: 91 Rust tests, format/lint/release build and CPU pixel oracle passed; original Metal validation is recorded separately.


The 0.10.0 authoring pass adds reusable shape Project items with distinct type icons; Folder and Project Settings buttons in the Project footer; a native Layer menu; multi-selection with Shift/Cmd click and Cmd+A; atomic group duplicate, delete, stack movement and position movement; broader timeline drops; an Effects panel; temporary Space-to-Hand navigation; application preferences and editable single-letter shortcuts.

Project, Timeline, Properties, Composition, Effects and Item viewer panels can dock left, right or bottom, or float. Drag a panel's inner heading to an edge, or right-click its heading for placement. Composition also docks in the center. Use the toolbar workspace menu to split Composition and Item views, reset the layout, or save the workspace. Preferences persist shortcuts, interface scale, docking locations, floating geometry, and split/effects visibility locally. Docked panel widths are session-local; tab stacks and multiple named workspace presets are not implemented.

Project Settings reports the actual pipeline: linear sRGB/D65, 32-bit float processing, 8-bit sRGB PNG output. Selectable color profiles, 16-bit PNG and 32-bit output are not implemented. This is informational rather than a simulated depth switch.

Shortcut defaults follow Adobe's reference for V/H/Z/Q/C and P/S/R/T/A/U. Tool/property letter bindings can be edited in Preferences (Cmd+,); native menu shortcuts currently remain fixed. Hold Space while hovering the Composition viewer to pan; release restores the previous tool. Outside the viewer, Space plays. Page Up/Down steps frames (Shift: ten frames). Single-property editing and clip trimming still address the active layer; group timeline sliding is not implemented. The final layer cannot be deleted in the current document model.

Shape source geometry persists with project-shapes.v1. New instances copy that geometry and retain independent layer properties. Existing older builds refuse this feature rather than opening it incorrectly. Rendering remains the existing alpha CPU/Metal pipeline.


The 0.9.2 interaction pass adds a canvas placement outline, timeline insertion marker, and drag target badge. Escape or loss of window focus cancels a Project drag. Timeline transport and disclosure actions now use icons and a compact frame field; creation actions remain in the menus. Validation: 79 tests plus format, lint, release build and CPU render checks; prior Metal/media evidence is retained, not rerun for this UI pass.

A native Apple Silicon motion editor with reusable project items, multiple and
nested compositions, indexed expandable layers, animated transforms, basic color
effects, media imports, native macOS menus, undo/redo and PNG/MP4 export with audio.
Editing runs offline without an account, Python or development tools.

## Alpha workspace in 0.9

The top toolbar uses compact, drawn icons with tooltips and accessibility labels:
selection, hand/pan, zoom, rectangle, ellipse, rectangle/ellipse masks, 3D orbit,
fit, save, render queue and workspace layout. Transform properties use framed,
compact modules with labeled axes. Timeline cards have smaller padding and tighter
spacing; duration bars and the master playhead remain visible when collapsed.

Use the Workspace icon to float Project, Properties or Timeline. Drag a floating
panel title to move it and its lower-right grip to resize. Reset layout docks the
panels again. Docked panels resize at their dividers. These are movable panels
inside the application, not separate macOS document windows or tab docking.

Select an item and choose Item viewer, or double-click a source. The viewer has
its own source-frame scrubber. Workspace can open a separate floating Item viewer.
Audio items currently show metadata; composition playback provides audio preview.

The Project panel is a compact asset browser with 22-point rows and aligned columns.
Narrow panels show Name and Type; wider panels add Size and Duration. Hover a row
for its full name, dimensions and instance count. Click column headings to sort.
Search and type filtering remain above the list.

File contains New Project, New Folder, New Solid Source and Import Assets.
Composition contains New Composition, Composition Settings and Add Selected Project
Item. Double-click a Project composition or source to open its viewer. Source
properties and removal of unused sources are available from the row context menu.
The Project panel has no Import, New, Add to composition, Open composition, Move to
folder or Make source action buttons.

Drag Project items onto the composition canvas to create instances centered at the
drop point and starting at the current playhead. Canvas coordinates account for pan
and zoom. Timeline drops choose the start frame from the drop position. Composition
items can be dropped too; self-reference and other invalid cycles are refused.
Drag an item onto a folder row to organize it; Project root moves it out of a folder.
Click a folder to view its contents, or All folders to see all sources. Folder
assignments save and undo with the project. Alpha folders remain one level deep.

Queue render adds a document snapshot to the serial render queue. Choose PNG
frames with optional MP4/audio. The queue supports pause after the active job,
reordering/removing pending jobs, cancellation, and saving/loading pending jobs.
Saved queues retain local media paths; source files are collected when rendering
starts. Save and clear pending jobs before closing. Outputs use new folders.

New OBJ instances default to 3D composition space. Existing OBJ layers can enable
it in Properties. XYZ position, rotation and scale can be keyed independently;
the Orbit tool changes X/Y rotation at the playhead. Adjacent 3D layers share a
fixed perspective camera and depth buffer; a 2D layer separates depth groups.
The Alpha workspace sample contains a rotating cube and imported media.

Alpha limits: OBJ geometry has basic shading and a fixed camera, without material
imports or transform gizmos. Opaque shared depth is supported; translucent 3D
surfaces do not yet sort through each other. Near-plane-crossing faces are omitted.
3D selection bounds and masking remain approximate. Rectangle/ellipse fills and
intersecting/inverted hard masks work; no strokes, feathering or Bézier editing.
Shape geometry uses local coordinates; resizing the layer bounds does not rescale
its path. Use Scale to resize the shape. Layout is session-local. This is an alpha,
not the completed production editor.

## Timeline foundations from 0.8

Each layer has a colored duration bar, visible while collapsed. Drag its center
to move it in time; drag either edge to trim. The displayed out frame is exclusive.
Sliding moves source timing and animation keys together; trimming preserves them.
Edits snap to whole frames and undo as one gesture. Bars stay within the composition.

Click or drag the shared ruler to scrub all layers. The master playhead spans the
whole timeline. Space updates the viewer during playback; complex media previews
may skip frames to follow the clock. Paused rendering resolves the exact frame.

Drag a Project item onto the timeline to create an instance beginning at the drop
frame. Right-click a file-backed Project item and choose Reveal in Finder to show
the referenced file (the managed copy for imported media).

Select an OBJ layer for XYZ Position, Rotation and Scale in Properties. These
controls transform mesh geometry with perspective and depth-tested faces. Old OBJ
layers offer Enable 3D controls to preserve their previous appearance until enabled.
Legacy mode renders each object into a 512×512 surface. Enable 3D composition
space for the shared camera and depth behavior described above. Object units are normalized
around the mesh center; positive Z approaches the camera.

Samples/Timeline playground.aetherflow.json demonstrates staggered media clips.

## Start editing

For the current application, build the local test app with
`python3 tools/build_local_test.py`; see
[Local implementation status](docs/LOCAL-IMPLEMENTATION-STATUS-1.02.33.md).
The historical sample bundle described in this guide contained
`Samples/Media playground.aetherflow.json` and its media folder: use
File → Open to try video, audio, an image, SVG, OBJ and a nested composition.
Composition → Example: Color Rhythms opens the earlier animated solids example.
The launch example remains the two-layer motion study.

- **Project Item → Import Assets…** (Shift+Cmd+I), or Project → Import, opens a
  native multi-file chooser. New managed sources are copied into AetherFlow Assets beside the
  working project. Versioned project files in that folder share recorded assets.
  Legacy AetherFlow Media and collected Media links continue to open. Save As
  elsewhere retains original links; Collect Project copies media into a new folder. Select a source and **Add to composition** to create a layer.
- **Composition → New Composition** (Cmd+N) creates a composition item. Double-click
  a composition in Project to open it, or use the timeline composition selector.
  Select another composition and Add to composition to nest it; cycles are refused.
- **New Solid Source** creates a reusable solid. Double-click a source to rename it
  and edit a solid's dimensions/color. All its instances see shared source edits.
  Each instance keeps its own transform, animation, opacity and effects.
- Timeline **index 1 is frontmost**. Drag a name or grip to reorder, type an index, or use Move up/down in the layer menu.
  Expand a layer for position, anchor, scale, rotation, opacity and effects.
  Colored cards separate layers. Click a label swatch for eight persistent colors;
  labels do not affect rendering. Collapse all/Expand selected controls keep the stack manageable. Layer menus
  offer duplication and deletion. At least one layer remains; hide it for an empty canvas.
- Drag visual layers in the viewer, nudge with arrows (Shift = 10 pixels), or edit
  Properties and Apply changes. Center and Fill canvas operate on the instance;
  Center anchor preserves its current-frame placement. Positive rotation is clockwise.
- A property edit updates a key when its track is animated. The hollow/filled circle adds or removes
  a key at the playhead, and its adjacent arrows seek previous/next keys. Linear, Smooth and Hold interpolation work on all five
  transform/opacity properties. Double-click a timeline diamond or use Keyframe
  list to edit its frame/value. Key dragging retimes to whole frames; precise
  editing admits thousandths of a frame. Collisions are refused. Navigation arrows
  seek whole display frames; fractional and end-of-composition keys open in the precise editor.
- Properties → Effects adds invert, grayscale or exposure. Effects are ordered,
  editable and bypassable, but their amounts are not animated yet.

**Space** plays/pauses, **Cmd+D** duplicates, **Cmd+Z** undoes, **Shift+Cmd+Z**
redoes, and **Cmd+S** saves. Inspector drafts apply on Save and before navigation;
invalid values stay visible for correction. Native text-field editing retains its
own clipboard/undo behavior. Finish open editing dialogs before document actions.

## Files, media and portability

| Kind | Imported formats | Current behavior |
|---|---|---|
| Images | PNG, JPEG, GIF, TIFF, BMP, WebP | First image/frame; bounded raster preview |
| Video | MP4, MOV, M4V | Native frame decoding; available audio participates in playback/export |
| Audio | WAV, AIFF, MP3, M4A, AAC | Native playback and movie mix; visibility mutes, opacity controls gain |
| Vector | SVG | Rasterized shapes; external file references excluded; outline text before importing |
| 3D | OBJ | Per-instance XYZ position, rotation and scale; perspective and face depth |
| Composition | Project composition | Nested output with independent instance transforms |

Formats depend on the system decoder actually supporting the file's codec.
Unsupported or invalid files report an error. OBJ does not yet provide editable
cameras, lights, materials or a 3D scene; GLB/FBX are not supported. SVG font discovery
is not enabled. Image ICC/EXIF handling, HDR and animated GIF playback are deferred.
Raster previews are normalized to at most 1920×1080 and sampled with nearest filtering.
Video uses its display orientation. No masks, native editable paths or text tool yet.

**Save/Open** use native choosers and protect unsaved changes. Save As cancellation
retains the old target. Observed external edits are refused before replacing a file.
Relative source paths resolve against the project file. **File → Collect Project
and Media…** copies the project and sources into a new portable folder. Move or
share that entire folder. Save As alone may retain references outside its folder.
Import and Collect currently run synchronously; large files can pause the UI.

## Workspace and system menus

File, Edit, Composition, Project Item, View, Window and Help are native macOS menus.
Composition contains settings and layer duplication/order/delete actions. About,
Hide, Minimize, Zoom and Full Screen use platform actions. Quit protects unsaved
changes and active exports. Drag panel edges to resize. View → Hide Project
(Shift+Cmd+L), Hide Properties (Cmd+I), Fit Composition (Cmd+0), and Reset Workspace
control layout. Arrangement is session-local. Detailed curves and diagnostics are
optional; curve plots illustrate interpolation rather than edit Bézier tangents.

## Export

Export animation accepts an inclusive frame range and creates a fresh output folder.
It contains RGBA8 sRGB PNGs, the frozen Source.aetherflow.json, copied Media sources,
and a manifest marking complete/cancelled/failed. Optional Preview.mp4 contains
H.264 video and available audio. Rendering runs in the background; edits do not
alter the export snapshot. Cancellation/failure preserves completed frames.

MP4 is an opaque lossy preview; transparency is composited over black in linear
light. Even dimensions are required. Explicit rational frame times preserve
23.976/29.97 rates. Audio mix gain uses per-frame ramps through nested opacity;
this is not sample-accurate audio editing. A crash or killed encoder can leave an
incomplete temporary file. PNG remains the transparency-preserving output.
The macOS 15+ sRGB video path is exercised; macOS 13/14 Rec.709 fallback is untested.
File → Export Current Frame writes a single PNG with a native destination chooser.

## Evidence and limits

- **66 Rust tests**, formatting, lint and optimized build pass. Independent tests
  cover rotated/anchored coverage, generic keys, shared sources, layer order,
  nested cycles, effects, SVG/OBJ/image pixels, portable collection and export staging.
- **163 real Metal pixel cases** and the full GPU benchmark/soak pass. Independent
  90-degree coverage and 27 transformed/effect cases extend the original oracle.
  No actual driver crash was induced. Media and nested composition previews use CPU
  compositing; Metal currently handles solid sources and their transforms/effects.
- Native media checks verify video frame changes, audio/video track probing, mixed
  movie exports at full/quarter/zero volume by decoding and measuring PCM, and
  exact 30-frame NTSC presentation timestamps over 1.001 seconds. Device audibility
  and long-run audio/video synchronization are not inferred from these measurements.
- The existing native movie oracle still verifies asymmetric orientation and
  linear-light alpha flattening: half-white decodes to 187/188/187 near expected 188.
- Native workspace observations are recorded separately from automated tests.
  Earlier 0.3–0.6 evidence remains historical; full accessibility and professional
  artist acceptance are not claimed.

[Media checks](out/prototype/media-validation.json),
[workspace checks](out/prototype/project-ui.json),
[workspace screenshot](out/prototype/project-screenshot.jpg),
[codec checks](out/prototype/movie-validation.json),
[full GPU checks](out/gpu/validation-report.json),
[build manifest](out/prototype/manifest.json).

Bounds: 1 MiB JSON, 1..32 compositions, up to 256 project sources, 1..256 layers
per composition, 4,096 keys total, 8 nested levels and 4,096 expanded layers per
composition. Canvas maximum is 2,073,600 pixels. Desktop timing is 1..240 fps,
at most one hour and 216,000 frames; each export allows 3,600 frames. Source files
are limited to 512 MiB each, SVG/OBJ to 16 MiB, collected/exported media to 4 GiB.
Media helper calls have a 30-second deadline. Disk errors preserve owned partial output.

Time remapping, parenting, multi-key transforms, masks, a full curve editor, recovery
journals and Windows support remain unfinished. Complete IME/VoiceOver and HiDPI
transition testing are outstanding. The app is locally ad-hoc signed, not Developer
ID signed or notarized. No remote release or system Python environment was changed.

0.8 native checks confirmed collapsed ruler scrubbing, playback changing the viewer
while running, both clip-edge trims, bar movement and mesh Y rotation. The final
quick-drop correction passed direct egui input tests (a complete drag within one
input frame, exact insertion time, single undo, and no delayed insertion after a
click). Native window inspection became unavailable before its final GUI rerun
and the Finder reveal click; these two live checks remain outstanding.

## Headless scripting and rebuild

The bundled afs-bridge owns a separate headless document, with validated atomic
commands, immutable snapshots and revision checks. It does not remotely mutate an
open GUI. [PROTOCOL.md](PROTOCOL.md) and [CONTRACT.md](CONTRACT.md) define exact
semantics and feature gates; older readers refuse unsupported required features.
Python is optional. The included Examples/build_animation.py constructs a project
through that bridge. Project opening never executes a script or installs a plugin.

With the task-local pinned toolchain and cached dependencies provisioned:

```sh
python3 tools/validate.py
python3 tools/validate_gpu.py
python3 tools/validate_bridge.py
python3 tools/validate_authoring.py
sh tools/build_movie.sh
python3 tools/validate_movie.py
python3 tools/validate_media.py
python3 tools/package_prototype.py
```

GPU/codec checks need device access. The source archive excludes toolchains/cache.
[DEPENDENCIES.md](DEPENDENCIES.md) lists declared package licenses; copied license
files ship inside the app. Native APIs follow [muda](https://docs.rs/muda/0.19.3/muda/),
[resvg](https://docs.rs/resvg/0.48.1/resvg/) and Apple's
[AVFoundation adaptor](https://developer.apple.com/documentation/avfoundation/avassetwriterinputpixelbufferadaptor).
Only the available Apple M4 host was exercised.
# Historical prototype guide

This guide records early alpha behavior and launch paths; it is not the current
1.02.33 user guide. For the local build, current features, limits, and verified
status, see [Local implementation status](docs/LOCAL-IMPLEMENTATION-STATUS-1.02.33.md)
and the [feature documentation index](docs/FEATURE-INDEX.md).
