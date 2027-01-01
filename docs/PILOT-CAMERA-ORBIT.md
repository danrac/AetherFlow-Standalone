# Pilot Camera orbit interaction

The Pilot toolbar now explicitly offers **Orbit** and **Select**. Entering
Pilot Camera selects Orbit; ordinary primary-button dragging in the active
camera viewport rotates the actual view around its pivot. Select returns
primary input to the existing object selection and gizmos. Legacy plain
secondary orbit and Option/Alt+primary orbit still work, middle pans,
Alt+secondary dollies, and wheel dollies. Orbit does not reinterpret
ordinary primary clicks in non-pilot Editor Perspective or orthographic views.

The captured button owns the gesture until its matching release. A release
at a new position updates the last movement even if the platform coalesced
intermediate move events. A press pauses playback before an authored camera
gesture can be interrupted by a playhead advance. Escape cancels uncommitted
motion and returns to Select without changing the selected object. Focus loss
cancels a dirty gesture. During a drag, timeline shortcuts cannot steal its
input.

The preview keeps its authored camera immutable until release, then commits
six transform channels in one existing Undo transaction. Rotation values
are written nearest the previous authored angle (e.g. -12° rather than
348°), preserving the intended direction of keyed rotations.

Pilot initializes an optical-axis pivot at the measured scene-center depth
when that depth is in front of the camera. It preserves the incoming position,
orientation, roll and focal length. The transient preview camera identity
selects the actual piloted camera and retains that camera's calibrated
projection offset even in multi-camera compositions. The prior frame-fit
distance remains a bounded fallback if no usable forward depth exists.
The existing F/Shift+F framing navigation remains available.

Auto quality requests remain native reduced Quarter during the orbit, followed
by parked Half and Full. Pose changes trigger immediate repaint; stale
completions are rejected by the established request scope. Headless UI
fixtures exercise actual egui input and the real native worker, but do not
claim presentation FPS from a missing graphics window or that external
remote-input tools can reliably send modifier combinations.

## Verified Review11 native test
The exact 960×540 portable furniture fixture (57,300 projected faces) was
submitted through the actual four-view UI and native optimized preview
worker for ten warm unmodified-primary orbit updates. Quarter images are
240×135; 20,925 of 32,400 pixels changed as yaw moved -15° → -27° and pitch
10° → 14.5°. The chair, table, and spindle chair remain visible at the start,
end, and parked Full frame. All twelve Quarter requests used 135 tiles and
57,300 GPU-projected source faces. Ten motion steps: median worker 38.74ms
(range 34.05–40.58ms), median request-to-worker completion 38.76ms. Cold
first Quarter 212ms; parked Half 93.87ms; Full 128.66ms. These are actual GPU
worker receipts from the native headless UI test, not physical display FPS.
The earlier adaptive transport/gizmo/manual and stale completion GPU
regression also passes. The native test produces real before/after and Full
PNG evidence plus the unmodified local Profiler JSON.
