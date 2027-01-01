# Ordered Mesh Chip → Edge Bevel (R67)
Adds `mesh-local-edge-bevel.v1` on actual native Cube-derived Chip recipes.
The local bevel walks the welded index topology and partitions connected,
coplanar triangles with the same original authored lineage into genuine
planar face regions. It keeps every source triangle's independent UV chart
as a clipped chart and treats only the resulting physical region boundaries
as edges. Coplanar subdivision diagonals are never bevel edges.

Supported: certified closed native Cube → Extrude/Inset (including bounded
transformed adjacent caps) → native Chip → one built-in circular Edge Bevel
(1–5 sections, .1–100 source-local width, actual per-input limits apply),
optionally one terminal Smooth on the actual welded quad cage. This native
branch preserves same output asset identity, source root/cap/chip/bevel
lineage and material regions. Bypass returns prior native geometry exactly.
Unknown/uncertified face region topology, nonplanar or branching loops,
consumed or intersecting faces, folded Smooth and geometry budgets explicitly
refuse. Imported meshes and custom Profile after Chip are not admitted here.

Proof: recovered tapered adjacent cap parameters (Top scale .7090341001749039,
depth96.73854064941406, Left depth113.74275207519531), native Chip seed22
count1 depth12, bevel width1.5 four sections, Smooth one level/.7/.2:
36 → 2644 → 10576 actual triangles. Original UV affine charts, same layer,
Undo/Redo, mute/restore, project re-opened exact.
