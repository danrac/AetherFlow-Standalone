# Post-Chip local custom Edge Bevel profile
Adds `mesh-local-edge-bevel-profile.v1` on the bounded actual native Cube
Chip local bevel. Accepts the existing live open native 2D Curve Profile
or static open planar local-XY 3D Curve (Resolution 2–5). Uses exactly the
established normalized monotone convex profile sampler; maps each sampled
section into actual signed face tangent coordinates, preserving its shape
and authored local geometry. No circular substitution, hidden baking or
new profile types.

The cache includes actual resolved Profile sample coordinates as well as
the source mesh and operation values; profile edits change live geometry
without a new output layer. Native MCP scope traverses the additional
profile asset and rejects an independently unauthorized curve. Optional
Smooth is admitted on the actual native welded quad cage only when the
full shell certificate passes; arbitrary transformed/imported geometry
and unsupported face arrangements still refuse.

Proof: recovered tapered adjacent extrusion→native chip seed22 count1
depth12→custom four-section width1.5→one Smooth (.7,.2), live editable 2D
and planar 3D source, 2644→10576 triangles, same owner, Undo/reopen and
actual native GPU edit/restore.
