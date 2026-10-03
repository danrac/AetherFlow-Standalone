# Scalar expressions — inline controls in 0.64.3

Select a layer and expand Transform in Properties or in the Timeline. Click **ƒx** beside a scalar channel to add an expression (initially `value`, preserving the current animation). Type directly into the inline formula field, then press Enter or click ✓ to apply. Click ƒx again to bypass without deleting the formula; × removes it without deleting keyframes. Escape discards the uncommitted text. Position and Scale expose separate X/Y expressions even when numeric controls are combined.

Draft text is not saved until Apply. Document edits/undo invalidate drafts from older revisions. Invalid expressions are refused and reported directly below the formula field and in the app status; the last valid authored expression stays active. Each applied edit is undoable. These controls support the six 2D scalar channels below; they do not advertise After Effects expression-language compatibility or 3D expression support.

Alternatively, select a layer and open Window → Expressions (File → Expressions on the non-macOS fallback menu). Choose a property, edit its expression, and Apply. Enabled is an authored bypass switch; Apply commits its state. Remove restores ordinary keyframe/base evaluation. Each edit goes through the normal atomic command/history path. Invalid syntax and cyclic links are refused without replacing the current expression. The window shows the evaluated value or runtime diagnostic.

Open bundled `Examples/expression-motion.afp` and scrub/play: the coral square moves and rotates through expressions. `examples/generate_expressions.py` reproduces this original fixture without external assets.

## Implemented scope

Version 1 supports six scalar **2D** channels: `positionX`, `positionY`, `scaleX`, `scaleY`, `rotation`, and `opacity`. Expressions evaluate after authored combined/separate keyframes. Position is in layer-position pixels; scale is a ratio; rotation is degrees; opacity is 0–1. The existing layer and parent transforms apply afterward. On a 3D layer, muted 2D transform channels remain muted; this does not add 3D expressions.

- `time`: composition seconds, including subframe samples. Source trim/start does not redefine expression time.
- `value`: this property's authored base/keyframe value at the current time, without expressions.
- `pi`: mathematical constant.
- A scalar property name links to that property on the **same layer**, including its enabled expression. Self-reference is a cycle; use `value` for authored values.
- Arithmetic: decimal numbers, parentheses, unary minus, `+ - * / %`. Conventional multiplication precedence; division/remainder by zero produces a diagnostic.
- Functions: `sin`, `cos` (radian arguments), `abs`, `floor`, `min(a,b)`, `max(a,b)`, `clamp(value,min,max)`.
- `loop(seconds)`: repeat this property's authored animation from composition time zero over the specified positive duration, up to one day. It wraps only authored values, not the expression itself. The wrapped sample uses a rational timestamp rounded to one microsecond; the renderer's input time is never accumulated frame-by-frame.
- `noise(seed)`: deterministic hashed scalar in [-1,1]. It is not smooth noise. Explicit seeds preserve arbitrary render-order determinism; use `floor(time*4)+17` for repeatable stepped variation.

Examples:

```
value + 100 * sin(2 * pi * time)
loop(2)
positionX + 40
clamp(value + 0.1 * noise(floor(time*4) + 17), 0, 1)
```

All values are scalars. Property output ranges are validated using the document contract. Unit conversion between named numeric channels is the author's responsibility; this baseline does not implement dimensional type inference. Runtime non-finite/out-of-range results fall back to the affected property's authored animation, with a diagnostic in Expressions. Dependency failures propagate to the dependent expression before that fallback. Preview and export use the same fallback; diagnostics do not alter output. Export does not currently aggregate expression warnings.

## Persistence, evaluation and safety

`Layer.expressions` is a serialized map of property to `{version:1, enabled, source}`. `scalar-expressions.v1` is required when the map is nonempty, so older readers reject unsupported behavior. Opening an expression does not execute Python or other project code. Empty maps are omitted and older projects retain their behavior.

`Command::Expression` sets/removes one entry using normal session validation, revision invalidation and undo. The command wire name is `expression`, with `layer`, `property` and nullable `value`. Scripts use the same command. `capabilities.rs` describes `layer.expression`, including parameter schemas, units, undo/preconditions and errors; full application capability coverage is still incomplete.

The parser admits at most 1024 ASCII bytes, 256 parse calls and 32 nested parse levels. The resolver allows at most six supported properties, checks cycles and has a 4096-node evaluation budget. Duplicate dependency edges are collapsed for validation. There are no assignments, loops, imports, filesystem/network calls, external language interpreters or nondeterministic random state. Expressions are parsed per evaluation; compiled/dependency caching is not yet implemented. A finite f64 result is not a promise of bit-identical transcendental math on every OS.

Integration is in `evaluate::layer_values`, `evaluate::transform` and `evaluate::value`; both native GPU solid planning and CPU compositing use those functions. Motion-blur time overrides are honored before expression evaluation, and loop sampling explicitly avoids overriding its wrapped time a second time.

## Validation and gaps

`tests/expressions.rs` covers known subframe sinusoidal values, same-layer links, rotation, authored-key looping including motion-blur time override, cycles, invalid syntax, unsafe/range-invalid results, deterministic noise, versioned serialization, bypass, undo/redo and capability property coverage. The Studio window test checks discoverability and nonmutation on draw.

`afs-gpu verify` includes an independent expression half-alpha fixture at a half-second sample: expected premultiplied `[0.5,0,0,0.5]` everywhere, plus CPU/GPU comparison under the existing 1e-6 raw tolerance and exact RGBA8 output check. Full results: `out/prototype/validate-expressions.log` and `gpu-expressions.log`.

Still incomplete: cross-layer/composition references, vector/text/effect/3D expressions, dimensional inference, editable expression dependency inspection, compiled caching, graph-editor plots of evaluated expressions, export warning aggregation, and native mouse/Windows acceptance. This language does not claim After Effects expression compatibility. No new dependency or runtime package is introduced.

## Editing regression evidence — 0.64.3

The native UI check was blocked by the locked Mac. An egui input regression reproduced Escape leaving uncommitted text visible in 0.64.2. The fix recognizes focus lost during the Escape event. The same test now covers typing, Apply, Enter committing once, invalid syntax leaving the document/revision unchanged with an inline diagnostic, Escape clearing the draft/error, bypass, and undo refreshing the field while preserving keys. Logs: `out/prototype/expression-editing-initial.log` (reproduced failure), `expression-editing-focused.log`, `validate-expression-editing.log`, and `gpu-expression-editing.log`. Native mouse/keyboard acceptance and Windows remain NOT RUN.

The first full standard run also hit an intermittent missing-file error in the EXR import fixture. Its isolated recheck passed. Concurrent fixture directory names used only process ID and wall-clock time; a counter now prevents timestamp collisions. This was a plausible test-isolation issue, not a reproduced EXR decoder defect. The original failure is retained in `validate-expression-editing-initial.log`; final results are in `validate-expression-editing.log`.
