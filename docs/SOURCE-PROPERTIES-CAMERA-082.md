# Source properties and camera piloting — 0.82

## Artist workflow

Select a native cube, sphere, or cylinder in Project to open **3D source** in Properties. No composition layer needs to be selected or even exist. Edit its name, primitive type, segment count (sphere/cylinder), XYZ source scale, and source color. The same source controls appear beneath a selected native 3D layer's transform controls.

Source scale multiplies each instance's local geometry before its own animated transform. Source edits update every reference; instance positions, rotations, scale animation, timing, and modifiers stay independent. Matching source/material colors follow a shared color edit. Independently colored materials remain unchanged. Matching is by previous RGB value, not an explicit inheritance flag: an intentionally identical local color follows the source too. New instances use the source color. These geometry controls cover native primitives; imported OBJ geometry editing remains outside this increment.

Material, main/fill light, animated light, Tint, Gradient, and Chroma Key colors use visual swatches. Animated light and screen-color controls retain grouped RGB keyframe buttons. Individual animated channels remain available in the timeline/graph. Material/light colors are linear RGB; the Chroma Key swatch explicitly converts its sRGB screen values for correct display. Floating-point values are only rewritten when a picker changes.

## Active-camera viewport

While four-up is enabled, create a camera using Layer → Create → Camera, or create one from Editor Perspective. The camera viewport expands to fill the composition canvas and **Pilot camera** is enabled. The other workspace panels remain in place; the existing tilde command can maximize the Composition panel itself.

- Option/Alt + left-drag: orbit.
- Option/Alt + middle-drag: pan.
- Option/Alt + right-drag: dolly (move the camera, preserving its lens).
- Wheel: dolly; Space-drag/middle-drag: pan; unmodified right-drag also orbits.
- F / Shift+F: frame selected / all.
- Escape: cancel the current gesture.
- Click **Pilot camera** to lock the render camera. Enable it again to edit the active camera.
- The small viewport layout icon restores four-up or expands an individual view.

The mappings follow [Autodesk's Maya camera navigation](https://help.autodesk.com/cloudhelp/2023/ENU/Maya-Basics/files/GUID-941480C1-9BDA-4DB3-8EA8-113A0D6FAF1F.htm). This is an orbit/pan/dolly baseline, not Maya feature compatibility.

Editor Perspective remains separate from the render camera. Pilot is explicit document authoring. Drags preview through disposable snapshots and commit six transform channels in one normal undo transaction on release. Existing keyed channels use the standard property-edit behavior at the playhead; other keys and camera lens settings remain intact. Wheel edits debounce for 180 ms. Revision/session/frame changes invalidate in-progress gestures; focus loss and Escape discard uncommitted motion. Saved workspaces retain expanded viewport layout, but do not restore camera-piloting authorization.

Orbit currently admits existing camera pitch between -89° and 89°; an out-of-range camera produces an explicit diagnostic. Camera roll and focal distance are preserved. No walk/fly, collision navigation, or arbitrary-pole orbit is claimed.

## Data and validation

Optional `Primitive.source = {scale:[x,y,z], color:[r,g,b]}` is guarded by `primitive-source-properties.v1`; older projects omit it and render unchanged. The native primitive remains version 1; old readers reject the new required feature. Scale is finite 0.001–1000; color is finite 0–1. The shared source edit validates atomically. Renderer and selection cages use the same source-space scale before instance transforms; normal transforms use the resulting basis. Native GPU preview and export use this geometry path.

Navigation accepts optional focal length in image pixels and roll in degrees. Existing navigation defaults remain unchanged. Capability metadata includes the optional fields. Camera pilot uses the existing revision-tagged preview and property commands, not a second document owner.

Tests cover root selection without layers, source-scale/instance-scale render equivalence, cage placement, source color propagation and local overrides, new instances, invalid input/feature admission, save/reopen, undo/redo, actual egui navigation gestures, cancellation, camera roll/lens preservation, and GPU/CPU agreement for nonuniform source scale on modifier arrays.

Validation results and platform limits are recorded in NEXT-VERSION-HANDOFF.md. Physical mouse/trackpad acceptance and Windows require separate testing; synthetic egui events are not physical UI acceptance.

The resized-array fixture exposed a CPU/GPU AA boundary discrepancy. Both paths now consume matching f32 projected vertices before coverage/depth evaluation; shader tolerances were not relaxed. The targeted six-frame/setting comparisons pass with zero coverage mismatches and maximum channel error 3.58e-7.
