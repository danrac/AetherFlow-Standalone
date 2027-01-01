# Timeline composition tab close

When the Timeline (including its composition tabs) is the last selected
panel, Cmd+W closes its active composition tab, not the project/window.
Pointer hover over a different panel does not change the selected panel's
keyboard ownership. Each tab has its own visible × close button, including
the last tab. A second Cmd+W when the Timeline has no open composition is
a no-op. When another panel is selected, Close retains the original
window-close pipeline, including the existing unsaved-project/export
checks. The native File menu label follows the context. Text editing,
modal dialogs, popups and unfocused app input do not close either target.

Composition tab closure is editor presentation state. The last close
keeps the native document's valid active composition as a serialization
fallback, but the Timeline and Composition canvas have no open editor.
This does not delete any composition or item, change the document or
dirty flag, or create an Undo action. Preview epochs invalidate in-flight
renders, playback and audio stop, old display state is cleared, and
composition-specific authoring controls and insertion/drop targets are
disabled until a composition is explicitly opened. Independent Project
asset browsing, selected Project item properties, history, save and render
queue remain available. Opening a Project item in its own viewer remains
independent of a Timeline tab.

Double-click a composition (or use Open composition in its Project
context menu) to restore that tab, with its remembered frame. Opening
explicitly restores authored Composition viewing instead of stale Node or
Item routes. Multiple tab closure selects the previous neighboring tab
(or next when the first is closed); inactive tab closure keeps the active
one. Project open/new-project resets tab state and explicit New
Composition opens its new tab. The native active-composition navigation
and existing dirty/Undo rules remain unchanged.

The source combines the text-repair composition-boundary routes with the
last-tab close behavior. **Apply this incremental patch after
text-repair-v3/v4**; the unified implementation has one actual activation
route and one shared transient-state reset.

Native Studio test filters:
- `composition_tabs_preserve_frames_close_without_deleting_and_reopen`
- `composition_tabs_reset_on_new_document_after_last_tab_closes`
- `last_composition_tab_close_button_and_project_double_click_reopen`
- `cmd_w_native_route_uses_selected_timeline_not_hover_and_protects_text_modal_focus`

The latter two inject actual egui pointer and keyboard/focus-state routing
events; OS native AppKit key equivalent and on-screen UX remain final live
artist acceptance, not asserted from unit tests alone.
