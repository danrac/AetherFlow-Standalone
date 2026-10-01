# Interface refinements · 0.78

- Generated modifier instances now use explicit vector bounds with the existing supersampled coverage path. This fixes binary, stair-stepped edges in modifier instances in preview and export. Legacy plain-solid CPU and GPU pixel-center rendering retain matching behavior. Zoomed vector preview uses the same coverage.
- Drag a modifier by its wide dotted name header onto another modifier section (including its controls) to change order. A purple insertion line shows the destination. Release commits one reorder; normal Undo restores the previous stack. Dragging between different layers does not transfer a modifier. Up/down buttons have been removed.
- The Project panel starts with the selected item's thumbnail and name/type, dimensions, duration, format, and frame rate when available. Composition FPS is authoritative; video FPS is the media helper's nominal rate, not a claim of constant-rate footage. Stills display no FPS. Audio/null items have a placeholder icon. Click the thumbnail to open Item Viewer.
- Thumbnails are disposable, revision/selection-tagged, generated on one background worker, and uploaded at no more than 96×64. They do not move the playhead or alter the project. Unavailable media displays a tooltip diagnostic. Source decoding uses existing media/cache limits; full 3D composition rendering precedes thumbnail reduction.
- Node Library and Inspector use unboxed chevrons midway down their respective side boundaries. The same side rail remains available when collapsed; restore controls do not move to the top. Tooltips identify each control. Existing node-library category disclosure groups remain.

Reference: [Adobe Project panel footage information](https://helpx.adobe.com/after-effects/desktop/work-with-footage-items/manage-footage-items/footage-items.html).

Validation includes fractional-edge alpha and independent area tolerance (4×4 rotated rectangle: area error <0.25 pixel²), premultiplied-color checks, a real pointer-event modifier drag and undo test, existing node-panel interaction tests, and the standard/GPU suites. Rendered frame 24 was visually inspected. A synthetic video probe reports 24 fps and 4 seconds. Physical UI and Windows testing remain NOT RUN.

This update addresses these specific UI areas; it does not claim a completed application-wide redesign. Existing 2D modifier limitations remain documented in LAYER-MODIFIERS-077.md.

0.78.1 preserves the 96×64 Project thumbnail placeholder when nothing is selected. A pointer-event regression now drops a modifier into the controls body, rather than requiring a text-label hit.

0.78.1 also narrows the edge fix to modifier instances: the broad 0.78 change mismatched legacy solid GPU coverage. GPU validation must run after the standard suite builds fresh binaries; it does not rebuild them itself.

0.78.2 presents each modifier as a bordered, rounded module with a shaded full-width header and compact spacing. The header is painter-rendered over a dedicated drag hit region, not selectable Label text; hovering gives Grab and dragging gives Grabbing. The interaction regression verifies the hover cursor, dropping into another module, and undo. Parameter fields remain editable.
