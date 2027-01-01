# Space-drag temporary hand

Over the actual Composition, image/footage Item Viewer, Layer/Roto,
Tracking, Key Matte, Node output or four-view canvas, hold plain Space
and start a primary drag. The displayed canvas follows the pointer,
using existing logical screen-point pan offsets; no transform, camera
pose, keyframe, source, selection or undo entry is authored. Zoom does
not scale the pointer delta. In Pilot Camera mode the rendered view
itself scrolls; camera movement still belongs to its explicit
orbit/middle-drag/dolly/other dedicated controls. Release Space or the
captured primary button to stop movement. A matching release is swallowed
if Space is released first; secondary button releases do not terminate
a primary drag. Focus loss or Escape clears captured movement.

A clean Space tap still toggles the relevant existing Timeline, Item
or Node transport, on **key release** in a canvas so the press does not
start playback before a pan. Timeline Space stays immediate. The
temporary hand preference governs the new gesture; the earlier
Option+Space shortcut remains available. Text editing, dialogs, popups
and unfocused input retain their own keyboard behavior. An already-down
authoring press is never repurposed. Hand capture takes priority over
other hit testing; it does not move objects, select layers, manipulate
gizmos, draw masks, pick track/key colors, or start marquees.

The router registers the actual visible clipped viewport, exact egui
layer and stable draw owner. Multiple four-view cells use independent
display pans; the image viewer and node viewer reuse their existing
navigation state. No new GPU work, renderer feature, project setting,
or authored data format is required.

Native tests (Studio):
- `space_hand_image_viewer_captures_primary_only_and_defers_tap`
- `composition_space_hand_pointer_moves_canvas_without_authoring_or_playback`
- `space_drag_in_piloted_camera_view_pans_display_without_authoring`
- existing `space_in_nodes_plays_graph_without_toggling_timeline`
- existing `hand_shortcut_returns_to_selection_without_starting_playback`
- existing Item/Layer viewer and native Pilot orbit regressions

Actual macOS AppKit interaction is part of later hands-on/installed app
acceptance, not asserted from source syntax checks.
