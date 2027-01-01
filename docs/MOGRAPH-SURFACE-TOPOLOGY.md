# Native Instance Surface topology and alignment

The existing unified **Instance** stage's Surface placement now has a Distribution selector. Area-weighted is the same deterministic world-triangle placement as Review 62, with its original authored sample count and seed. On an unmodified native Cube only, choose **Vertices** (exactly eight topological corners) or **Face Centers** (exactly six authored quad faces). The face order is the same native Cube root order as the face-material feature: Back, Front, Bottom, Top, Left, Right. Renderer triangles and duplicated UV corners are not face or vertex IDs.

Face Centers exposes a root-face checklist, including All and None. Unselected roots stay in the bounded candidate stream with zero opacity so their occurrence IDs, modifier ranks and other downstream deterministic effects stay stable. A mode change is one native Inspector transaction; selection, alignment, and authored source/target identity are undoable. Non-Cube targets (including modeled meshes whose individual face identity is not certified) are refused in Vertices/Face Centers. They continue to support existing Area-weighted placement if otherwise eligible.

Optional **Align +Z to surface normal** provides an orthonormal right-handed frame. Native world geometric normals are corrected for the handedness of the actual reflected/rotated/scaled target affine; target-local reference axis projected into the tangent plane sets the deterministic roll. Vertex normals on the raw Cube are incident face bisectors; each Cube root center has its actual quad normal. The existing source's local rotation is an editable offset to that frame; disabling alignment preserves the existing source orientation. Area mode keeps the exact original point positions and reports the sampled triangle and barycentric coordinate; Face Centers reports one certified diagonal triangle witness, and Vertices intentionally has no single UV witness at the shared chart seams.

The optional surfacePlacement requires mograph-surface-placement.v1. Existing omitted metadata and Area placement with alignment off retain the old document representation; no migration rewrites Array, Matrix, or old area scatter. Switching away from Surface explicitly clears these native placement options (Undo restores), while changing sample count or seed in a different mode does not shift vertex/face identities. This does not invent generic polygon lineage, per-render-triangle face centers, or per-UV duplicate vertices.

## Image Density map

Import a static 8- or 16-bit PNG as a project asset (black/white or
grayscale painted density data). In the Surface stage inspector choose
**Density map**. Numeric red 0 excludes and 1 retains; intermediate values
are deterministic candidate probabilities. Alpha and display/working color
conversion are intentionally not used. Sampling uses actual evaluated native
triangle UVs, bilinear filtering with clamp, and the existing seed/candidate
index, so editing/relinking the bound asset does not reshuffle survivors on
unchanged topology. The visible candidate count is separate from authored
sample count.

Area and certified native Cube Face Centers are supported. The Cube faces
have the existing per-face texture projection, so each face center uses the
same local UV center with a different stable sample index. Face selection
and density multiply; field transforms retain their own controls. Vertices
have multiple possible UVs at seams and are explicitly incompatible: unlink
Density map before selecting Vertices. No internal painting tool or
material-projection override is supplied by this feature. Existing material
map offsets/triplanar do not redefine the density asset's raw UV placement.

## Live procedural Density Image wire

From the normal MoGraph Workflow, select the existing 3D controller's
**Object Layer**. Its inspector exposes **Expose Density Image input** when an
eligible native Surface stage exists. Choose that actual Surface stage, add a
source-free **Voronoi Noise** or **Turbulence Noise**, and connect its **Image**
output to the Object Layer **Density** socket. Editing the source parameters
changes the live placement mask; no PNG asset, baked texture, duplicated
controller or source mesh is created. Disconnect the wire before changing the
Surface target or switching placement to Array/Grid/Vertices. Imported PNG
Density and a live graph wire are mutually exclusive.

This initial branch supports an enabled exact shipped stock generator with no
incoming Image, external source, animation keys, expressions or custom shader
dependencies. The source uses the workflow's actual dimensions (up to Full HD),
time and the legacy scene-linear project's working precision, including the
generator's native Evolution parameter. Density is its opaque numeric red
output sampled against the target's real native UV and existing deterministic
candidate index. A graph mask is evaluated on the GPU only within the resident
scene preflight, and the bounded readback is cached by exact source parameters,
workflow extent/time, precision, registry generation and shader identity.
The cold Inspector shows that the graph awaits native render; it does not
dispatch GPU work itself. Unsupported branches are rejected, not silently baked.

## Cube face operations: optional Select Faces override

For new native **Extrude Faces** and **Inset Faces** nodes, connect the
same native Cube Geometry branch to Select Faces and the operation's Geometry
socket, then connect **Face Selection** to its optional Face Selection socket.
The inclusive Select Faces root interval (0 Back, 1 Front, 2 Bottom, 3 Top,
4 Left, 5 Right) is authoritative while connected. The operation's built-in
face checkboxes stay saved and visibly disabled; disconnect to restore them
without reauthoring their values. A compatible archived one-port operation
has an explicit **Expose Face Selection override** inspector button; its
serialized graph is never silently rewritten on open.

A selection must reference the actual incoming Geometry or its earlier
certified native Cube ancestor. Profile Regions and other independent
branches do not qualify. This is the native stable Cube root-face range,
not arbitrary render triangles, individual generated quad sides or imported
mesh face indices. Existing topology/operation ordering constraints continue
to apply (Inset/Extrude before Bevel and Smooth).
