# Ordered local signed-dihedral Edge Bevel (R67)

Adds `ordered-local-dihedral-bevel.v1` for genuine transformed native cube
caps with adjacent extrusions or authored roll. Source and result must be
closed outward shells with positive volume, manifold topology and no
non-authored triangle contacts. Arbitrary imported/Boolean meshes are not
admitted by this native cage evaluator.

Each physical edge uses the actual signed dihedral and radius-reference
tangent distance. Planar distorted faces retain each original affine triangle
UV chart after clipping; nonplanar rolled strips retain their actual renderer
triangle crease as authored geometry. Built-in circular and certified custom
2D/planar-3D sections generate actual local edge strips with welded corner
disks, not a global convex hull. Convex planar chart polygons directly split
into welded quads; nonplanar or concave corner disks triangulate their actual
3D boundary only, with a full shell certificate. Optional terminal Smooth uses
the established Catmull–Clark algorithm and its unchanged controls. No
automatic width reduction, silent smoothing changes or geometry guard bypass.

Native scope exercised: recovered Top scale 0.7090341001749039, depth
96.73854064941406, adjacent Left depth 113.74275207519531, original width204.8,
bevel radius1.5; all 1–5 circular sections, optional Smooth, and editable 2D/3D
custom four-section chains. Same with 12° authored adjacent roll. A single
12° rolled cap with scale .68 and depth120 admits terminal 1–5 and Smooth
1–3; higher combinations remain subject to actual fold/triangle budget guard.
Existing R66 identity and convex taper evaluator bytes are preserved.
