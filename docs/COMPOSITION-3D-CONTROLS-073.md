# Composition 3D controls and panel maximize — 0.73

Select a 3D layer and use the Selection arrow in the main Composition viewer. Small Move and Rotate icon controls appear at the upper left of the canvas. Red, green and blue handles control X, Y and Z. Drag an arrow to translate along its axis; in Rotate mode drag the corresponding colored ring horizontally (two screen pixels per degree). The rings control the existing XYZ rotation channels, not a free-orbit trackball. The camera remains separate; existing camera controls are unchanged.

A live outline follows the gesture immediately. A bounded background render updates the shaded draft while you drag. Release commits one normal property edit; Cmd+Z restores the previous pose. Escape, lost focus, a changed document/frame or switching away from Selection cancels the draft. Existing animation uses the normal property-edit behavior. One selected layer is manipulated at a time; this does not add group 3D transforms.

Translation handles use the actual camera projection and layer coordinate mapping. For an axis almost parallel to the view, a diagonal handle permits depth movement. The interaction is a local screen-distance mapping, not a ray-constrained surface snap. Rotation is in the renderer's existing Euler channels; legacy layers retain their established transform mapping. Rendering speed depends on scene complexity; no fixed real-time rate is claimed.

Hover a dockable panel and press **` / ~** (the backtick/tilde key) to expand that panel across the workspace area. Press it again to restore the previous arrangement. The command does not change the saved docking tree, panel sizes, floating-window placement or project. It is ignored while editing a text field and ignores held-key repeats. This maximizes a panel within the application; it does not change macOS full-screen mode. Floating editor panels can also be temporarily shown in the workspace area. Separate modal/settings windows are not dockable panels.

Implementation: `comp_gizmo.rs`, Composition integration in `studio.rs`, shortcut handling in `ux.rs`, transient rendering in `docking.rs`. No dependencies or model packages added. Validation and packaging results are recorded in NEXT-VERSION-HANDOFF.md.

## Layer deletion and composition from item

The final layer can now be deleted, including a lone native sphere. An empty composition is valid, renders transparent, and survives save/reopen; undo restores the deleted layer. The old alpha-only minimum-one-layer rule was removed from validation and the editor commands.

Right-click a Project item and choose **Make composition from item**. This creates and opens a composition containing one live instance. It uses source dimensions and stored duration; composition sources also retain their frame rate. Timed assets start at source time zero and end at their stored duration. Project items currently have no separate source in/out metadata: a custom marked subset is not inferred from an unrelated layer instance. Untimed sources inherit the current composition duration and frame rate; audio inherits its dimensions too. The original item and existing compositions remain unchanged.

Final checks: 329 tests, format/lint, release build, independent pixels/repeated rendering and full Metal suite PASS. New-control native artist acceptance and Windows NOT RUN.
