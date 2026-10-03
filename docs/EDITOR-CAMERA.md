# Editor perspective camera — local 0.40.0

Enable the Composition viewer's four-view layout. In its toolbar, choose **Editor Perspective** instead of **Active Camera**. The first view becomes an independent perspective navigation view. The front/side/top views continue showing the authored scene and camera.

- Right-button drag: orbit around the navigation target.
- Middle-button drag or Space + left drag: pan the target in camera space.
- Mouse wheel/trackpad vertical scroll: dolly toward/away from the target. This changes camera distance, not image magnification or lens zoom.
- F over the editor viewport: frame selected visible 3D objects. Shift+F, the viewport Fit button, or Frame all: frame all visible 3D objects.
- Active Camera returns to the authored/default rendering camera. Leaving four-view mode also returns preview to that camera.

The toolbar tooltip lists these controls. Click selection in the editor view uses the same preview projection. Picking/selection cages pause while a new navigation render is pending, avoiding use of a new camera against an old image. The last image remains visible while updating. The other viewports retain their existing navigation and transform tools.

Navigation does not create history entries, edit camera keys, or change saved creative content. Render Queue and current-frame export continue using the authoritative Session document. To edit an actual render camera, use its layer controls deliberately. Pilot/lock-to-camera and “copy editor view to render camera” are not implemented in this increment.

Named Saved Workspaces capture Editor Perspective mode and its target/yaw/pitch/distance. Old workspace files without that optional field remain readable. Invalid saved navigation falls back to the normal view. Switching project/composition resets the editor mode; restoring a named workspace explicitly reapplies its camera layout to the current composition.

## Implementation and validation

`editor_camera.rs` defines bounded navigation, framing from world-space selection geometry, and a preview-only document adapter. The adapter clones the document, overrides a camera only inside that copy (or adds a temporary one there), and uses the existing scene renderer. It does not publish the copy back to Session, save, history or Render Queue. The adapter affects only the active composition; nested composition flattening semantics are unchanged.

Camera rotation uses the existing XYZ world convention. Orbit clamps pitch to ±89°, wraps yaw, and bounds distance to 2–100000 composition units. Framing uses a bounding sphere and the smaller frame dimension to preserve perspective containment. Camera-space pan preserves orbit distance. No scene units are advertised as real-world meters. Extremely large scenes or full-capacity documents that cannot admit the preview camera return an explicit error rather than silently showing the authored camera as Editor Perspective.

`editor_camera_ui.rs` routes focused viewport input. `four_views.rs` projects overlays/picking through the preview copy; capture remains with the originating viewport during drags. `request_render` increments the existing preview generation when navigation changes, clears that view's cached frames and rejects old worker results. It preserves the last image while a replacement is pending. Navigation is rendered asynchronously. Since 0.41.0 supported mesh groups use the shared GPU scene path; unsupported groups retain CPU rendering. See GPU-SCENE.md.

Tests cover target centering after orbit, framing containment, bounds, unchanged source camera/document/render, workspace persistence, and actual preview request generation with stale-response rejection. Full checks are in `out/prototype/validate-editor-camera.log` and `gpu-editor-camera.log`; Metal validates the preserved compositor, not a GPU mesh renderer.

Reproduce the comparison images:

```
sh tools/cargo.sh run --offline --locked --example editor_camera_views -- examples/native-primitives.afp out/prototype/editor-camera-demo
```

The example renders Active Camera and Editor Perspective from the same unchanged project through the real rendering path. Mouse/trackpad native acceptance and Windows/Linux execution remain NOT RUN. Editor camera controls currently require four-view layout. Orthographic scene rendering, continuous pilot mode and improved clipping/FOV controls remain next-version work.

## Camera authoring (0.42.0)

In four-view mode, choose **Editor Perspective**, orbit/pan/frame your scene, then
click **Create camera from view**. This creates and activates a new camera and
returns the viewer to **Active Camera**. It is one undoable document action. Your
old cameras, transforms and keyframes remain intact; their visibility is disabled.
The new camera is static until you animate it with the usual 3D properties.

In **Active Camera**, use the adjacent camera dropdown to select any camera or
**Default camera**. Selection edits visibility and therefore affects exports.
Camera trims remain intact: outside a selected camera's range the default camera
is used, with a notice. Existing projects with multiple enabled cameras display
“Multiple enabled · automatic”; the first visible/time-active camera in the layer
collection remains the evaluator's choice until you explicitly select one.
The Layer menu's New Camera now actually creates an additional camera. Projects
admit up to 32 cameras with the versioned `multiple-cameras.v1` required feature.

The orthographic views show the selected camera's frustum, or the active camera
when no camera is selected. Select a different camera layer to edit its gizmo.
This is not simultaneous display of every camera. Free navigation still changes
no document data; there is no continuous pilot/record mode yet. Both new actions
are available through the shared command API. Tests cover live action dispatch,
image agreement with editor perspective, old animation preservation, whole-batch
failure, feature/version limits, undo/redo and serialization. Native mouse testing
remains NOT RUN.
