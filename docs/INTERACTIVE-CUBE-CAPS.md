# Independent native cube extrusion caps

The existing **Extrude Faces** node still accepts an optional typed root Face
Selection override. Its original common extrusion is unchanged until an artist
enables **Independent cap controls**, or deliberately edits its projected cap
handle. The separate enabled checkboxes and one active root face are not the
same thing: changing the active selection does not edit geometry. Inactive
face values are preserved across selection connection/disconnection.

Each independent cap carries outward distance (source-local pixels), uniform
in-plane scale and roll about the outward cap normal. Current safe domain is
0.1–1000 px, uniform scale 0.05–4 (5–400%), roll ±45°.
The original contained-footprint path remains exact. Expanded footprints
(including rotation) require the actual renderer triangle shell to pass
positive volume, closed winding and nonintersecting embedding tests after
each affected ring. Valid adjacent or opposite flares may coexist;
intersecting adjacent flares are explicitly refused, not silently clamped. The local ring construction preserves the
original root-cap lineage and native UVs, creates four genuinely connected
side quads and checks the side-trajectory wedge across its depth. Tapered or
rolled caps can feed terminal Smooth Subdivision when the actual refined
triangle shell passes an embedding certificate: positive enclosed volume,
closed consistent winding, and no intersections except authored shared
vertices or edges. Ambiguous or excessive proof work is refused. Bevel still
requires its own certified convex or local signed-dihedral geometry; a
failed corner construction is refused, not replaced by a hull. Uncertified non-square
or intersecting topology is explicitly refused rather than silently altered.
This is uniform cap expansion about its own center, not arbitrary face indexing or tilt.

The native Geometry Node Viewer projects the actual evaluated root-cap
triangles using its own accepted 512px inspection camera. Only one active
enabled cap draws distance, scale and roll handles. A pointer gesture stages
its value locally and commits one transaction on release (Escape/lost focus
cancels; rejected geometry leaves the existing graph and mesh unchanged).
The same linked output asset/layer is updated; no duplicate output or manual
mesh is authored. A paced native draft updates the mesh while held, then full-quality
preview settles on successful release. This design is scoped to
unparented rigid spatial native inspection layers.

## Live native handle draft

During a held cap handle, the viewer now prepares the edited native graph and
synchronizes its real output owners in an isolated document. A single paced
worker renders the changed mesh at half inspection resolution and keeps the
accepted camera framing fixed. Completed intermediate samples remain visible
while the worker proceeds to the latest pointer sample; pointer input does
not repeatedly cancel in-flight compatible work. The handle is projected
from the actual displayed native mesh, not a cosmetic screen displacement.

No authored session changes or Undo entries occur during pointer movement.
On release the exact accepted draft is reused when available; otherwise the
final value is validated through the normal native graph transaction. The
final authored state renders at normal quality, and one Undo restores the
previous graph and native output. Escape, lost focus, route or source changes
cancel pending drafts and restore the authored preview. Invalid geometry
keeps the most recent valid sample and reports the refusal. The renderer
still must finish each native sample, so this is paced live preview rather
than an unconditional real-time frame-rate guarantee.
