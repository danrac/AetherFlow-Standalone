# Live extruded text — local 0.43.0 baseline

Create a normal text layer, select it, and open Properties → Text Geometry →
**Extrude text**. The layer becomes spatial 3D, retaining its editable text source.
Set depth in source pixels and side color. Front color follows the Font panel's
fill, unless you enable Material & Scene Lighting → Use authored material. The
existing camera, XYZ animation and editor navigation work with the title.

For extruded text, edit content directly in the Font panel. Font, size, spacing,
alignment and fill use the existing font editor. Double-click/edit routes there
rather than putting an incorrect flat text-edit rectangle over a rotated object.
A font edit forks a shared source when necessary, so unselected instances stay
unchanged. Disabling extrusion returns to the normal text plane; the 3D switch
can separately return it to 2D. Existing transforms and keys are not discarded.

## Geometry and document contract

Optional `Layer.extrusion` has `{version:1, depth, side_color:[r,g,b]}`, gated by
`text-extrusion.v1`. Depth is finite 0.1–1000 source pixels, extending into negative
local Z from the original text plane. XY remains source-pixel coordinates with
the existing spatial anchor and Y-down convention. Side colors are linear RGB.
`textExtrusion` is an atomic Session command and is exposed by capability
`layer.textExtrusion`. Duplication/undo/serialization use the authoritative Layer.

`text::outlined_text` is the same usvg font-shaping/portable-outline function used
by the existing UI, now shared with the headless generator. Rendering never reads
the original font: it reads the saved outlined SVG. Font files are required for
edits and are not bundled. The outline is an existing collected project resource,
not an independent baked OBJ or a second text document.

`text3d.rs` adaptively flattens quadratic/cubic outlines, then tessellates horizontal
slabs using the path's nonzero/even-odd fill rule. This preserves counters/holes.
Front/back caps and correctly oriented side walls are genuine triangles. Curves
use a 0.2-source-pixel flatness/control-length threshold and bounded recursion.
The derived mesh uses a four-entry disposable cache keyed by exact outline bytes
and depth. Outline reads are bounded to 2 MiB, flattened points to 2048 per path,
and complete geometry to 65,536 triangles. Rendering an existing track/frame does
not change text, generate project objects, or require model inference.

CPU and GPU use the same preparation and material semantics. GPU coverage/depth
and lighting run in the existing mesh path; mixed/unsupported groups use the CPU
reference. Font alpha multiplies layer opacity. The normal precision/export path
is unchanged. Selection cages include actual source dimensions and extrusion
length; framing follows those cages.

## Explicit limits

- No bevel, animated extrusion depth, separate back material, textured PBR,
  or general mesh modeling yet. Opaque extruded text can now cast the bounded hard shadows described in [Scene lights](SCENE-LIGHTS.md). Front override and side color are
  the implemented material controls.
- Stroke width must be zero. Masks and spatial effects are rejected explicitly
  on extruded text; pre-compose the title before those effects. Stroke expansion,
  spatial mesh-effect compositing and bevel geometry remain roadmap work.
- Self-intersections requiring polygon booleans are refused. Distinct overlapping
  glyph paths are not unioned into one modeling-quality manifold. Triangles use
  duplicated vertices and can have tessellation T-junctions; this is a render mesh,
  not a watertight manufacturing/export guarantee.
- Layout/shaping remains the existing usvg pipeline. Latin glyphs, counters and
  changed text/size are tested here. Complex scripts/RTL/fallback behavior have not
  been newly validated; no universal shaping claim is made.
- Enable four-sample 3D antialiasing in Composition Settings (0.44.0) for smoother edges. Current near-plane clipping and renderer transparency
  limitations still apply. Native interaction and Windows checks are NOT RUN.

## Reproduce and validate

```
sh tools/cargo.sh test --offline --locked --test text3d
sh tools/cargo.sh test --offline --locked --bin aetherflow-studio live_font_edits_rebuild_extrusion_without_baking_text
sh tools/cargo.sh run --release --offline --locked --example live_text3d -- out/prototype/live-text3d
python3 tools/validate.py
python3 tools/validate_gpu.py
```

The example's optional second argument is an installed font path; default is
macOS Arial. `AFS_TEST_FONT` selects an installed font for the GPU suite. If that
font is absent, that suite reports the text demo as NOT RUN, never simulated.
The example produces a normal editable AFP, outlined source and rendered PNG,
checks actual GPU use, and compares CPU pixels before PNG conversion. The declared
mesh limits are ≤0.1% silhouette disagreement, ≤0.002 maximum covered channel
error and ≤0.00005 mean channel error. Initial Apple M4 Metal result: zero coverage
disagreement, maximum channel error 4.77e-7; save/reopen and purge produced exact
pixels. Initial GPU call including context setup was about 29 ms, not a warmed
playback benchmark. The generated title image was visually inspected.

Synthetic tests independently require area 7500 and volume 150000 for a rectangular
counter at depth 20, verify cubic-circle area within 0.5%, empty text, bounds,
cache reuse, font fill updates, and invalid command atomicity. Live UI handler
tests edit font content/size, preserve an unselected shared instance and retain
extrusion through reopen. No new dependency, model, font bundle or license is added.

The current generator enables four-sample antialiasing and writes native AFP with relative outline paths. See SCENE-ANTIALIASING.md.
