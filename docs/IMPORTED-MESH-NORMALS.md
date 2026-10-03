# Imported OBJ normals — 0.46 increment

Import an OBJ, add it to a composition, select its 3D layer, and open Properties
→ Material & Scene Lighting. Enable the authored material and **Use imported
normals**. Existing projects leave this off and retain faceted appearance.

OBJ `vn` values and `v/vt/vn` or `v//vn` corner references are retained through
fan triangulation. Positive and negative references to already declared data
work. Shared positions can have different normals per face, preserving authored
hard edges. A triangle with incomplete normal references uses its flat face
normal. This does not generate missing normals or claim that a file without
normal data can become smooth. The Item Viewer remains its existing geometry
preview; authored materials are evaluated in the composition and render paths.

Optional `Surface.imported_normals` defaults to false and requires
`mesh-normals.v1` plus an imported mesh source. The existing `material` command,
capability and normal undo transactions carry the edit. The parser shares one
bounded geometry/normal cache, invalidated by file identity and cache clearing.
Project collection keeps the OBJ source; the material setting is document data.

Normals are normalized on read, transformed by the complete mesh-to-world affine
cofactor and perspective-interpolated through the same CPU/GPU normal path used
by smooth primitives. Nonuniform/negative scaling is supported. Singular
transforms stay finite. Shader packet layout and GPU memory bounds are unchanged
from 0.45. No dependency was added.

The bounded UTF-8 OBJ reader rejects malformed/nonfinite/zero normal data,
out-of-range references and geometry exceeding existing limits (16 MiB source,
100,000 vertices/normals, 200,000 triangles). Individual faces are also bounded.
Concave polygons still use the existing fan triangulation: triangulate such
artwork before import. UVs, MTL materials, smoothing-group generation, textures,
PBR and shadows are NOT implemented by this increment.

Tests cover negative indices, hard-edge corner identity, quad triangulation,
missing normals, malformed indices, finite affine mapping, material changes,
cache clearing, save/reopen and undo/redo. A synthetic octahedron has independently
specified radial normals. The real GPU verifier uses it with a nonuniform scale
under the unchanged .002 peak/.00005 mean/.001 silhouette tolerances. Native
mouse/trackpad and Windows remain NOT RUN; see the handoff for actual results.

Measured Apple M4 Metal fixture (640×360): zero silhouette disagreement, peak
covered-channel difference 3.16e-6, mean 8.59e-9. Three warm end-to-end mesh
calls were 1.00–1.03 ms including preparation/upload/readback; CPU reference
was 6.02 ms. These small-fixture results do not establish 1080p/4K throughput.
The rendered geometry was visually inspected; normal interpolation changes its
lighting while the intentionally coarse octahedron silhouette stays unchanged.
