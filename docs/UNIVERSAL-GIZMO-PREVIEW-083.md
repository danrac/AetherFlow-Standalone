# Universal 3D handles and preview resolution — 0.83

## Artist workflow

Select a 3D layer and use the Selection tool. The same object handles are available in the single Composition view, Active Camera / Editor Perspective / Pilot view, and Front, Side and Top views, including expanded viewports.

The four small tool icons select Universal, Move, Rotate or Scale. Universal combines colored translation arrows, rotation rings and scale boxes. Drag an arrow tip to translate; drag a ring around its projected axis to rotate; drag a box to scale that axis. The white center square scales uniformly. Move mode's white center circle translates in the most stable visible coordinate plane. Axis colors are X red, Y green, Z blue. Handles maintain their screen size while zooming. Hold Shift before starting a drag for one-tenth sensitivity. Escape or loss of application focus cancels the edit; release commits one undoable edit, using existing animation channels.

Translation follows the layer's position coordinate basis; scale handles follow its rotated local axes. Rotation rings follow the existing XYZ Euler channels, including the later Euler rotations. This is not a separate arbitrary World/Local orientation switch. Legacy mesh coordinate conversion is retained. A projected axis too close to the viewing direction is hidden instead of inventing a screen direction. The primary selected object is manipulated; group-selection pivots and snapping are not implemented in this increment. Cameras retain their existing pilot/frustum controls.

The Composition bottom toolbar now has **Full / Half / Quarter**. These are full, half and quarter width/height, respectively (Quarter processes one-sixteenth as many output pixels for ordinary compositions). The setting persists in local preferences and never changes project or export dimensions. It applies to the perspective/pilot image and object-drag preview. Orthographic cages remain crisp vector overlays. Full retains the existing zoom-detail preview; reduced quality disables that high-resolution replacement.

While piloting, the latest completed camera image can now appear during movement. It is identified with the pose actually rendered; it is not cached as the newest pose. Object picking remains disabled while the displayed pose is catching up. Idle editor-camera views no longer warm an entire animation cache unnecessarily.

## Boundaries

Item Viewer source images and Node Canvas flattened image instances are not native scene-editing surfaces in the current data model. Their existing 2D/source controls remain; this change does not turn flattened node outputs into editable 3D scenes. Layer gizmos operate in the Composition's single and four-view surfaces.

Graph-backed composition previews preserve graph evaluation at full resolution and reduce the completed image, because graphs own their output coordinate systems. They do not gain the same processing-speed reduction. Source decoding and source-space effects may also retain their source resolution. Preview quality is distinct from the scene's existing 1/4-sample edge antialiasing setting.

No Blender code or runtime dependency is added. Visual/interaction reference: [Blender transform gizmos](https://docs.blender.org/manual/en/2.90/scene_layout/object/editing/transform/control/gizmos.html).

## Integration and validation

- `src/bin/studio_support/comp_gizmo.rs`: shared projected handles, gesture capture, draft preview, atomic animation edits.
- `src/bin/studio_support/four_views.rs`: perspective/orthographic integration and drag selection isolation.
- `src/bin/studio.rs`, `preview.rs`, `detail_preview.rs`, `ux.rs`: resolution selection, preference, bounded preview requests and camera-pose-aware result admission.
- `examples/preview_quality.rs`: reproducible native cube GPU resolution/timing fixture, integrated into `tools/validate_gpu.py`.

Checks and measurements are recorded in the handoff after the current validation run. Native mouse acceptance and Windows validation must be reported separately from synthetic egui input tests. 4K is not measured: the existing document pixel limit is 2,073,600; this change does not raise it.

### Measured resolution fixture

Apple M4 / Metal, native cube in a 1920×1080 composition, four coverage samples. Three warm renders per resolution: Full median 16.33 ms; Half 5.44 ms; Quarter 1.63 ms. First completed render at each resolution was 54.70 / 6.06 / 2.01 ms respectively (only the first Full render includes initial GPU startup). These measurements include scene setup, GPU work/readback and CPU composition, excluding decoding, UI display and PNG encoding. They are a small synthetic-fixture result, not a general pilot-frame-rate promise. Full and Quarter rendered images were visually inspected and retain framing and object proportions.

`python3 tools/validate.py`: PASS, 359 tests. Focused egui tests include orthographic drag mapping, axis/uniform scaling on each orthographic surface, projected-ring rotation, Escape cancellation, undo, camera-pose cache admission and quality-change invalidation. Four existing ignored tests remain skipped; they are not counted as passes. Full Metal GPU suite: PASS, including 164 correctness cases, mesh/text/source-scale coverage and the new preview-resolution fixture. Final UI-only camera toolbar/no-op cleanup was followed by another full standard validation/build; the GPU/render code did not change.

Packaging and launch: `python3 tools/package_manipulator.py` and bundle signature verification PASS. `open` of the 0.83 bundle with `examples/modifier-stack-3d.json` returned success. Native UI inspection was NOT RUN: the computer-use service reported the Mac locked and automatic unlock unsuccessful. Physical mouse/trackpad acceptance remains pending; no live-window verification is claimed.
