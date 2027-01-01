# Dedicated Shape items and geometry Contents

This is an initial native source-level increment, separate from the existing
layer-level Array/Transform/Drift/Wiggle modifiers and the existing legacy
per-instance path stroke's trim/taper animation. It uses the same project item
identity, document validation, Undo/Redo, native vector renderer, and Object /
Item Input instancing as the rest of AetherFlow.

## Authoring

- The top **Shapes** dropdown groups 2D Rectangle and Ellipse drawing; 3D Cube,
  Sphere, Cylinder creation; and the legacy Rectangle Mask / Ellipse Mask
  tools. Choosing a 2D Shape and dragging in the composition makes an independent
  Shape source at the dragged bounds, even with another layer selected. The
  existing Q tool cycle retains its previous mask-or-shape behavior.
- Layer > New Rectangle/Ellipse Shape Layer creates a centered editable Shape
  item and instance in one transaction. The Pen toolbar's **Draw as new Shape
  Item** mode creates a dedicated source for an open or closed cubic drawing.
- Project Properties includes the shared Shape source and its **Shape Contents**
  stack. Select a Shape layer to reach the same stack in the layer's shape
  controls / Timeline **Shape Properties**. Every layer and Item Input that
  references that source sees the same geometry stack. Source color is shared;
  instance fill enable, stroke, legacy stroke trim/taper and layer transforms
  remain independently editable. The source point editor can rebase path points
  and forks shared geometry under its established per-instance editing contract;
  the fork retains the geometry stack.
- The Contents Add Modifier menu has **Geometry Transform** (anchor, offset,
  independent XY scale, rotation) and **Trim Path** (start, end, offset). Enable
  or disable each one, move it up or down, or remove it. Operators evaluate in
  top-down order, non-destructively, before fill and stroke. A Trim Path measures
  incoming arc length, so nonuniform scaling before Trim genuinely changes the
  result compared to scaling after Trim. A fully trimmed path renders empty.
  Fill implicitly closes an open Shape contour with a straight chord; stroke
  still follows the open path, with no closing stroke. Legacy stroke trim
  remains stroke-only and is separate from these geometry operations.
- Legacy solid-backed editable paths are unchanged unless the artist chooses
  **Convert to Shape Item**. Conversion forks a dedicated Shape source for that
  layer and preserves the original item and its graph/instance users. No project
  is auto-migrated on open.

## Format and execution

The explicit project item type is `shape` with required feature
`shape-contents.v1` and native `pathGeometry` (canonical single cubic contour).
The optional `geometryModifiers` list is stored on that geometry source, with
stable IDs, enabled flags, and an extensible typed operation; it is omitted
for an empty list. Legacy documents retain the same serialized shape/path
representation. An older application refuses the newly required feature
instead of silently ignoring the stack. There is no new parallel node format.
Bounds: at most 16 modifiers, finite bounded parameters and evaluated contour
complexity. Geometry is evaluated on CPU, not pixel rendering. Preview/final
use the existing resident native GPU vector fill and stroke coverage; the CPU
reference renderer is a separate oracle. Shape source edits participate in
ordinary project revision invalidation. A fully disabled/identity stack
reuses the authored contour.

This increment deliberately supports one contour and 2D Shape sources. It is
not complete EffectCraft shape parity. Parameter animation of new geometry
operators, nested groups/multiple contours, parametric path parameters,
separate ordered paint items, offset, rounded corners, zig-zag, twist,
merge/boolean, repeaters and gradient strokes are further work. The existing
3D primitive constructors are separate parametric mesh items and do not
pretend to support these 2D geometry operators. Existing legacy 3D paths
remain unchanged. A native Shape layer's direct 3D switch refuses this initial
version; a composition containing a 2D shape can already contain native mesh
layers (and the existing composition instance workflow remains independent).

## Behavioral reference

EffectCraft's installed Nightly README and public source at commit
`113f2115cfff1aa0c8dac61e6298f40e0193eced` were inspected:
[`render/shapes.rs`](https://github.com/storytold/effectcraft/blob/113f2115cfff1aa0c8dac61e6298f40e0193eced/crates/render/src/shapes.rs)
describes a Contents tree where ordered path operators act on paths above
them in a group and paint uses the modified path slots;
[the native timeline shape tests](https://github.com/storytold/effectcraft/blob/113f2115cfff1aa0c8dac61e6298f40e0193eced/crates/ui-egui/tests/it/ui_timeline_shapes.rs)
exercise Add, reorder, enabled state, nested groups and Merge. These are
behavioral references only. No EffectCraft source, dependencies, assets, or
runtime were imported.

## Evidence

The focused tests distinguish exact geometry order, source/instance and
workflow identity, save/reopen and Undo/Redo, native controls, actual GPU
pixel changes, and the existing GPU-only production path. Exact results and
build status must be recorded after executing each targeted test; compilation
does not establish live desktop acceptance.
