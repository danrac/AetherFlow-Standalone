# Editor refinements — 0.70

## Timeline 3D switch

The cube button next to visibility in the Switches column (0.71 layout) toggles selected visual layers into 3D. Click a different layer's switch to select and toggle that layer; a selected group is handled together. Text enables live extrusion using the existing text geometry/material pipeline. Other visual layers become 3D planes. Cameras are already 3D; audio-only items have no visual 3D toggle.

Turning the switch off retains 3D settings and extrusion, so switching back preserves them. This is one undoable document change. Text remains editable in Font; existing extrusion depth/material controls still apply. Existing extrusion limitations, including masks/spatial effects and font outlines, are validated before the change commits.

## Node connections

Click a wire to select it (white highlight). Shift-click adds or removes wires from selection. Drag a rectangle in empty node-canvas space to select intersecting wires; Shift-drag adds. Delete or Backspace in the Node Editor disconnects selected wires in one undo step while preserving nodes. Clicking empty space clears selection. Existing socket Disconnect remains available. Space-drag and middle-button panning do not select wires. Selection is local UI state; stored connections remain document-owned.

This applies to the main workflow editor. The older layer-effect graph retains its existing controls. Wire hit testing uses a 64-segment approximation in screen coordinates with a six-point picking tolerance. Selection records the original connection so a subsequently changed input cannot be disconnected by a stale selection.

## Toolbar

Order: Selection, Pen tools, Hand, Zoom, Rectangle, Ellipse, Text, Orbit 3D, Roto Brush. Rectangle/Ellipse draw a mask on the selected 2D visual layer or create a project shape item and layer if deselected. Successful shape drawing returns to Selection. Separate mask icons were removed. Mask placement on a 3D layer is explicitly refused; disable its 3D switch first.

## Runtime Manager

The read-only reference was AetherFlow_CEP/source/html/index.html (runtimeManagerPanel) and html/js/main.js (renderRuntimeManager). Standalone now follows its summary tiles, component search, grouped bordered sections and local component actions. Paths live in expandable details. The implemented Roto import/remove/unload and Captions entry remain available. No unsupported CEP model installers or custom-model builder controls were copied into standalone.

Model storage describes model file sizes, not process memory. Bundled runtimes remain available offline. Opening or searching the manager starts neither downloads nor inference and does not edit the project.

## Validation

Interaction regressions cover wire click/Shift-click, marquee, deletion without deleting nodes, single undo; live-text 3D on/off/on and undo; and automatic shape-versus-mask drawing. Full standard and Metal commands/results are in the implementation handoff. Native UI checks are separate from the egui input harness; Windows remains NOT RUN.
