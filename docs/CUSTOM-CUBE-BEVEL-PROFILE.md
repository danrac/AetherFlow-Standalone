# Custom Edge Bevel Profile
On the existing native Edge Bevel node, enable **Use custom Profile socket**
to reveal an optional typed Bevel Profile input. Old graphs retain their
single Geometry input and same serialized one-segment chamfer. With the
socket unconnected, the built-in chamfer/circular resolution is unchanged.

The custom cross-section currently supports standalone native Cube
geometry, with width in source-local pixels and 2–5 actual section
segments. Use an editable open 2D Curve Profile (including a graph-owned
source) or a static, open 3D Curve in local XY (Z=0). The two section
endpoints must differ in both X and Y. They are normalized to the two face
tangencies; preserve strictly monotone convex outward curvature between
them. Native cubic control points certify monotonicity and quadratic
curvature, and actual authored cubic samples define the cut planes.
Straight lines use the existing one-segment chamfer. Closed contours,
inward/crossing curves, nonplanar or keyed 3D curves, and unsupported
resolution or width are explicitly refused.

Each sample segment is a real support plane along a native cube edge.
The twelve sets meet at certified convex clipped corners; the resulting
native mesh is welded, outward and textured. These custom profiles use
actual planar facets, not a spherical smoothing approximation. The
built-in 2–12 segment circular version retains its analytic normal/corner
behavior.

The authored wire identifies the profile in the saved live recipe. Editing
its actual control points reshapes the same linked geometry layer; source
identity, Undo and reopening are preserved. The cache includes the exact
resolved profile samples, not merely the asset ID. The ordinary closed
Profile inputs on Fill/Extrude/Sweep are not loosened. This first version
does not support arbitrary face-edited cages, inward/concave cross-sections
or animated profile controls.

Direct manually-created custom source graphs are reconstructable with a
real Profile wire. The native MCP dependency checks require an independent
read grant for the linked profile, but the new dynamic socket control is
not independently advertised as an MCP authoring command in this patch.
