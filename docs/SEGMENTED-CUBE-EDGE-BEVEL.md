# Edge Bevel resolution
The existing Edge Bevel node keeps the native convex one-segment chamfer as
its default. Its width is source-local pixels; existing projects omit
the new resolution field at 1 and continue to use the old evaluator.
For **standalone native raw Cube geometry**, 2–12 segments select an actual
rounded cuboid with six flat faces, twelve circular edge strips, and eight
welded spherical corner patches. This uses shared corner vertex identities,
analytical normals and explicit UV charts; not a normal-map effect. Width
is the rounded radius, equal to the tangent setback on each cube face.
The radius cannot consume a flat face, and generated f32 facets must pass
outward welded two-manifold certification.

Connect 3D Primitive (Cube) → Edge Bevel → 3D Output, or connect existing
unit-source-scale native Cube Object Layer Geometry through the bevel into
3D Output. Graph-owned rectangular cube dimensions are supported. Existing
single-segment ordered Cube stacks remain unchanged. Segmented bevel on
face-edited/ordered cages, chipped stones and profile extrusions is not
certified; those paths must use one segment. No custom Profile socket is
advertised until a genuine open cross-section and corner-closure solver are
qualified.

At the Default Cube's native 204.8px full local dimension, an amount of 1.5
px is deliberately subtle. Increase the amount to inspect the geometry;
smaller sources have proportionally stricter width limits.
