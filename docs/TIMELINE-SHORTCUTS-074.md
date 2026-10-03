# Timeline keyboard library — 0.74

Open application Preferences → Keyboard Commands to search and customize tools, property shortcuts, and the expanded timeline library. Bindings accept letters, named keys such as Home/PageUp, and Shift/Alt combinations. Option is accepted as an alias for Alt. Existing custom bindings are preserved; missing new commands use defaults. Duplicate or invalid bindings are reported when saving. Space, Delete, Escape, Tab, tilde, and native Command/Ctrl menu shortcuts remain reserved.

| Default | Action |
|---|---|
| Home / End | First / last composition frame |
| PageUp / PageDown | Previous / next frame |
| Shift+PageUp / Shift+PageDown | Back / forward ten frames |
| I / O | Earliest selected-layer in / latest selected-layer out |
| J / K | Previous / next keyframe in selected layers; all layers when nothing is selected |
| B / N | Set work-area beginning / end at playhead |
| [ / ] | Move selected layers so their in / out is at the playhead |
| Option+[ / Option+] (Alt on Windows) | Trim selected layers' in / out at the playhead |

These commands act only over Timeline, Composition, or Preview. Text fields, modal dialogs, source-analysis viewers and Node Editor do not route these commands to the composition timeline. Existing P/S/R/T/A/U property controls, V/H/Z/Q/C tools, native split/duplicate/copy/paste and tilde are retained. This is a compatible subset, not complete After Effects keyboard compatibility. Native keyboard-layout/Option-key acceptance and Windows remain separate testing requirements.

Timing uses the existing frame grid. Out points include the displayed playhead frame; the stored interval end is the following frame. Trimming preserves source offset and keys. Moving shifts source timing and keys together through the same handler as dragging a timeline bar. Multi-layer edits are atomic and undo once. An operation that would leave an empty range or place the layer outside the composition is rejected rather than silently clamped. Moving layers outside composition bounds, time-stretch shortcuts, double-tap property shortcuts and additive property filtering are not added here.

Reference checked: [Adobe keyboard shortcuts](https://helpx.adobe.com/my_en/after-effects/desktop/get-started/keyboard-shortcuts/keyboard-shortcuts-reference.html) and [selecting and arranging layers](https://helpx.adobe.com/after-effects/desktop/work-with-layers/select-and-arrange-layers/selecting-arranging-layers.html). The implementation reuses AetherFlow commands; no Adobe source code is copied.

Integration: `timeline_commands.rs`, shortcut routing/Preferences in `ux.rs`, existing `editor::set_clip` and `timeline_layout::set_work_area`. Tests cover actual Alt+] key routing, source/key preservation, undo, work-area edits, panel isolation, key-name parsing, reserved keys and default-binding uniqueness. Exact validation results are recorded in NEXT-VERSION-HANDOFF.md.
