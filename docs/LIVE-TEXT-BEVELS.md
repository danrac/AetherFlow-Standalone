# Editable text bevels and shared face materials

Select an extruded text layer. Properties → Text Geometry provides extrusion
Depth and an optional Bevel with Width, Bevel depth, Segments, Straight/Round
presets and a draggable two-handle curve. Horizontal curve position is axial
depth; vertical position is outward width. Both are normalized 0–1. The front
cap is inset by Width; the body retains the original outline. The same profile
is mirrored at the back. Edits commit at pointer release as one undo action;
Escape cancels a held gesture. The curve updates while dragging, while the
rendered geometry updates on release.

In Face materials, choose a named material for Front, Back, Sides or Bevel.
The + button creates a shared text material. Material settings edit its name,
visual color picker, roughness, specular and emission. Choosing the same name
on another region or text layer shares those settings. Inherit uses the
existing face material/font fill or default side color. Removing a referenced
material through the API is rejected until its references are removed.

Text remains a text source: this never replaces it with an imported mesh.
Face regions are regenerated from their geometric role on outline edits.
Materials use the existing native Surface shader, lighting, shadows and
image-reflection renderer. They are not a separate PBR renderer. Texture/UV
mapping and imported/smooth normals on these text-region materials are not
supported. No inactive controls advertise them.

## Geometry and persistence

Bevel width is 0.01–100 source pixels. Axial depth is at least 0.01 and at most
half extrusion depth. The profile is a monotone cubic between (0,0) and (1,1),
with two editable control points and 1–16 linear geometry subdivisions. More
segments improve profile smoothness but retain the existing 65,536-triangle
limit. Extremely sharp corners, crossing inset edges, reversed containment,
and collapsed strokes are rejected; reduce Width or simplify the outline.
This is a conservative inset, not a general polygon union/repair system.
Overlapping paths/complex joined script outlines have not been validated.
Existing limitations on text stroke, masks and spatial effects remain.
Bevel and material controls are static authored settings in this increment;
ordinary layer animation remains available.

`text-bevel.v1` gates optional `Extrusion.bevel`; absent means the old geometry.
`Extrusion.materials` contains four optional IDs into the version-1
`org.aetherflow.text-materials` library, gated by `text-materials.v1`. The
library is bounded to 64 named native surfaces. `TextExtrusion` and
`TextMaterial` are validated, revision-aware undoable session commands and
are described by the capability registry. No project-open script execution.

Outline bytes, extrusion depth and the complete bevel settings form the
bounded derived-geometry cache identity. Changing only material settings does
not rebuild geometry. Cache clearing leaves the authored curve and materials
in the project. Gesture drafts are keyed by layer, session and revision.

## Validation

Known rectangular-counter ground truth: with width 5, extrusion 20 and bevel
depth 2, front cap area is 90²−60² = 4,500 square pixels and closed volume is
144,000 cubic pixels. Tests check these independently, all four face regions,
invalid profiles/oversized insets, cache changes, shared material updates,
missing-reference refusal, save/reopen, cache purge and undo.

`examples/live_text3d.rs` accepts `--bevel` after its output folder and licensed
font path. It generates a live title with four materials and a rounded profile,
compares CPU/Metal geometry output using existing tolerances, checks graph
Viewer/Render outputs, edits extrusion, undoes and reopens. The GPU validation
script runs both the original title and this new case. Generated projects and
images go to `out/gpu/beveled-text3d`.

Standard validation PASS: 364 tests, formatting, clippy, release build and
reference export checks (`out/prototype/validate-text-bevels.log`; final rerun
`out/prototype/validate-text-bevels-final.log`). CPU real-font fixture PASS:
`sh tools/cargo.sh run --offline --locked --release --example beveled_text_cpu -- out/prototype/beveled-text-cpu /System/Library/Fonts/Supplemental/Arial.ttf --bevel`.
Its PNG was visually inspected; reopen/cache purge reproduced exact pixels.

GPU suite PASS after the approval service recovered. The real-font beveled
case has zero coverage disagreement and maximum channel error 1.08e-6 against
the CPU reference. It retains exact pixels after reopen/cache purge and matches
its workflow Viewer/Render outputs. PNG visually inspected. Evidence:
`out/prototype/gpu-text-bevels.log` and `out/gpu/beveled-text3d.json`.
Native interaction and Windows remain NOT RUN. Local bundle: 0.85.

No new dependencies or bundled fonts/models are introduced.
