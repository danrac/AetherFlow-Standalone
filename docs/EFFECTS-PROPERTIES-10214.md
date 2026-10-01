# Layer effects in Properties (1.02.14)

Select a layer in the composition timeline and open **Properties → Effects**.
The section is available for footage, audio, camera, and other selected layers.
Effects added through the Effects menu are shown here as individual modules.

Each module's header controls its disclosure state and enabled state. The
chevron points down while open and right while closed. Click an effect name to
select it; Shift-click or Command-click to extend the selection. Drag the
header to reorder selected effects. Hovering a module highlights its border.
The existing timeline effect stack and the Properties section edit the same
layer data.

To use the 3D Camera Tracker, select a video footage layer and choose **Effects
System → 3D Camera Tracker**. In its Properties module, set **Min inliers /
frame** and **Initial focal length (px)**, then choose **Open 3D Camera Solver**.
Those two values are stored on the effect and copied into the solver controls;
the selected footage and its source pixels remain unchanged. Run analysis and
create the camera from the Tracking panel.

The solver currently uses OpenMVG sequential SfM with a pinhole lens model.
Minimum point support and focal length are configurable, and solve diagnostics
remain in Tracking. Lens-distortion correction, rolling-shutter compensation,
point exclusion/correction, and zoom-lens solving are not provided by this
increment.

## Validation

- `sh tools/cargo.sh test --offline --locked --bin aetherflow-studio camera_tracker_effect_is_added_to_video_layer_and_opens_tracking_panel`: verifies adding the effect to a footage layer and rendering the Properties Effects section.
- `sh tools/cargo.sh test --offline --locked camera_tracker_quality_controls_are_serializable_and_validated`: verifies setting defaults, persistence schema validity, and bounds.
- Full offline Rust tests and Clippy with warnings denied passed before packaging. Native app interaction should still be checked in the local 1.02.14 test bundle.
