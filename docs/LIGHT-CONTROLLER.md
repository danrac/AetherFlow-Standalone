# Animated key-light controller

Choose Layer → New Key Light Controller. This creates and selects a non-rendering
3D null, bound to the composition's existing key light. Expand its 3D transform
properties and animate Rotation X/Y/Z with the normal timeline key controls.
You can also rotate it with the existing 3D viewport tools. Calling the command
again selects the existing controller instead of duplicating it.

The controller rotates the authored key-light direction in XYZ Euler order.
Translation and scale do not affect a directional light. Keyframes use composition
time and normal subframe interpolation. Hiding or trimming the controller turns
off the directional key contribution; ambient and fill remain independent.

On an authored material, Rotation controller can select another unparented 3D
null or None. Parenting is explicitly unsupported for bound controllers and is
rejected. Deleting the helper clears its binding; undo restores both. Key direction,
color and intensity remain in Material & Scene Lighting. This is a rotation
controller for the existing key light, not an arbitrary scene light list or a
new point/spot/area-light type. Color and intensity are not animated in this slice.

Creation uses the AddLightController command and the same authoritative project,
null item, 3D transforms and keyframe model. light-controller.v1 gates the
serialized binding. CPU/GPU receive the same time-evaluated direction; the helper
never enters geometry or occludes other objects. Existing 3D null helpers also
remain non-rendering and no longer force mesh groups off the GPU path.

No dependencies or model packages added. Native interaction, Windows and 4K
checks remain separate from automated/offscreen validation.

## Validation

293 tests passed overall, with focused creation/reuse, known 90-degree direction,
hiding, deletion/undo, save/parse and feature-refusal coverage. Actual Metal
controller-start and controller-rotated cases had maximum channel error
4.769e-7 and zero coverage disagreements (declared limits 0.002 maximum,
0.00005 mean, 0.001 coverage fraction). Reopen/purge reproduced exact pixels.
Rendered before/after PNGs were inspected; native interaction remains NOT RUN.
Final suite/package evidence is in NEXT-VERSION-HANDOFF.md.
