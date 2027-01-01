# Static binary glTF (.glb) import

The existing OBJ workflow remains the geometry-only source importer. In this
milestone, File > Import and file drop share the existing background worker
and accept a bounded static subset of binary glTF 2.0 as well. The GLB adapter
converts validated triangle geometry into AetherFlow's managed OBJ backing
format, copies decoded image data into managed PNG assets, and creates an
editable shared material. No external viewer, downloaded model, or runtime
dependency is required. Add the mesh item to a composition to get an editable
native 3D instance; it receives the shared material automatically. The managed
geometry and texture files participate in existing project Save/Collect. The
source GLB on disk is never modified. Import is one document Undo operation;
instances and subsequent material edits are separate Undo operations.

## Admitted subset

- One active static scene, up to 256 nodes in one acyclic hierarchy, one mesh
  node, one mesh and one triangle primitive/material. Empty ancestor nodes may
  express static TRS or affine matrix transforms; the importer evaluates the
  hierarchy, applying inverse-transpose normals and winding reversal for
  negative determinant. As with the native OBJ path, the renderer normalizes
  and centers imported mesh geometry; the original absolute scene translation,
  unit scale, and exact source hierarchy are not editable GLB scene data.
- A single embedded binary buffer; bounded accessors with FLOAT position and
  normals, FLOAT or normalized unsigned-byte/short UV0, unsigned byte/short/int
  index accessors (or sequential nonindexed vertices). Strided attributes are
  supported. UV V is converted from glTF image orientation to native OBJ
  bottom-left coordinates.
- Opaque metallic/roughness base-color, roughness, metallic, constant emissive
  factors; embedded PNG or JPEG base-color / combined metallic-roughness /
  occlusion textures. Base-color alpha is ignored for OPAQUE. Numeric channels
  G (roughness), B (metallic) and R (occlusion) are decoded to native scalar
  image assets with source factors baked at import precision. Shared material
  remains editable; changing its imported scalar factor does not retroactively
  reconstruct the original packed texture. Maps use one common sampler:
  Clamp, Repeat or Mirror addressing per axis, and linear / trilinear filter.
  The existing renderer's native lighting and surface conventions govern final
  appearance; import is not an external glTF shader renderer or a color
  appearance match. GLB double-sided/culling flags are not represented as a
  separate material setting in the current native renderer.
- The native raster group limit controls admission: up to 65,536 triangles per
  imported source and 100,000 vertices, 128 MiB GLB file, 4 MiB JSON, 4096 px
  maximum image dimension, and converted OBJ must fit its existing 16 MiB
  input cap. Multiple objects together still share the scene geometry budget.

## Explicit boundaries

This is **not full glTF parity**. Unsupported source geometry/material forms
produce clear refusals and no partially added project items. Export the
desired prop as one mesh, triangle primitive and material to use this version.

- No JSON .gltf or external URI / data-URI resources; no remote file access.
- No multi-mesh or multi-material scenes, skins/skeletons, animations, cameras,
  morph targets, sparse accessors, compressed/extension data, additional
  vertex attributes, unsupported texture filters, separate samplers, normal /
  emissive texture slots, or alpha Mask/Blend semantics in this first adapter.
  Scene geometry that needs multiple material slots and retained assembly
  transforms is a separate importer/scene representation milestone.
- OBJ positions, normals and UV remain available in the existing importer;
  automatic OBJ MTL and sidecar texture mapping is not added here.

Reference: [Khronos glTF 2.0 specification](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html),
particularly binary GLB layout, buffers/accessors, transformations, texture
coordinates/sampling and metallic-roughness materials. Implementation uses
existing pinned Rust serde_json and image codec dependencies; no new library
dependency or network loader.
