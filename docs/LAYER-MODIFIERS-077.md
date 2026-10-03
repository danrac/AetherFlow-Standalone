# Layer modifiers · first 2D increment

Expand a 2D visual layer in the **Timeline → Modifiers → + Modifier**. The same stack is also available under **Properties → Modifiers**. Both edit the same layer-owned settings, with independently collapsible UI sections. Add Array / Repeater, Transform, Drift or Wiggle. Each row can be disabled, collapsed, moved earlier/later, or removed. Multiple copies of each modifier are allowed. The stack evaluates top to bottom and is saved on the layer. Project items and the Timeline's layer count stay unchanged.

- **Array / Repeater:** count includes the original. X/Y is spacing in composition pixels; rotation and scale accumulate per copy, and opacity is a ratio per copy. Stack two arrays with different spacing to form a grid.
- **Transform:** additive X/Y and rotation, multiplicative uniform scale and opacity.
- **Drift:** X/Y pixels per second and rotation degrees per second from composition time zero.
- **Wiggle:** bounded smooth seeded noise for X/Y and rotation. Frequency is noise intervals per second, not a physical oscillation rate.
- **Per Instance:** rotate/scale around each instance's current anchor; independent wiggle; delay each instance's controls by its index.
- **Whole Group:** rotate/scale around the original layer's evaluated world anchor; all instances receive the same drift/wiggle. This is this layer's group, not the whole composition.
- **Shuffle delay order:** reproducibly permutes instance delays using Seed. It does not reorder compositing or shuffle source items.

Use the circle beside a value to add/remove a key at the composition playhead. Editing a value with an existing channel creates or updates its key. These scalar channels use the normal deterministic linear key sampler. Unkeyed values edit the baseline; removing the last key keeps the currently displayed value. Normal document undo groups pointer gestures. Modifier keys currently live in this inspector; graph-editor and timeline key selection integration remains open.

Example: Array → Per-instance Transform with rotation keys and 0.12-second delay → Whole-group Wiggle. Open `examples/modifier-stack.json` to try it. Change the order to see the result change. Source layer transforms/keyframes/effects remain editable.

## Data and rendering

`Layer.modifiers` stores schema-versioned ordered settings and scalar Track/Key data. Projects declare `layer-modifiers.v1`; older software rejects the required feature instead of ignoring the stack. Settings and keys are creative data and survive save/reopen and cache clearing.

Evaluation expands disposable instances, applying exact 2D affine matrices through the existing parenting renderer. Preview and export share this evaluation. Full-resolution and zoomed viewport rendering use the same matrices. Pure-solid compute rendering falls back to CPU compositing for a modified composition; this increment is not GPU instancing. Existing effect GPU paths are unchanged. No model or new dependency is needed.

Evaluation is bounded to 16 modifiers per layer, 64 copies per Array, and 256 total expanded layers per composition. Source time is unchanged; instance delay offsets modifier-control/procedural time only. Unshifted controls use the original rational time; delayed controls quantize to microseconds. Wiggle is a deterministic smooth value-noise function, without temporal caches or accumulated frame stepping. Negative delayed time holds zero. Invalid or singular transforms produce an explicit error.

## Explicit remaining work

This first working increment supports **2D visual layers**. Native 3D, cameras/lights, Roto, and track-matte layers/sources are rejected rather than flattened or approximated. The UI explains this restriction. Audio is not repeated. Drag a modifier name header to reorder (0.78). Per-instance viewport picking, arbitrary instance overrides, custom group pivots, nonuniform scale, and modifier-channel timeline/graph editing remain open. The normal viewer handles still edit the source layer, not individual generated instances. No claim of complete every-layer modifier support is made.

Validation details and build status are recorded in NEXT-VERSION-HANDOFF.md. Physical UI and Windows validation remain separate from automated tests.
