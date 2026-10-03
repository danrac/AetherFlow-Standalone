# Tangent-space normal maps

On a UV-mapped mesh layer, enable Material & Scene Lighting and choose a project
image in **Normal map (+Y)**. This selects Metallic/Roughness shading. Base color,
roughness, metallic and occlusion images are optional and remain independent.
Clearing the normal slot restores the original shading normals. Normal mapping
changes lighting, not geometry, silhouettes or the shadow-casting mesh.

RGB is numeric XYZ encoded from -1..1 to 0..1. +Y follows increasing texture V;
neutral is (0.5,0.5,1). Alpha is ignored. DirectX/-Y maps need their green channel
inverted before import. No strength or green-flip control is exposed in this baseline.
Clamp and Repeat addressing, UV scaling/offset and bilinear/trilinear filtering are
supported. Mirror addressing is explicitly rejected rather than shading incorrectly.

Tangent derivatives use transformed triangle positions and mapped UVs. They are
orthogonalized against the interpolated normal and retain mirrored UV handedness.
Degenerate UVs retain the original normal. Smooth primitive and imported normals
remain the basis for the perturbation. This derivative basis is not advertised as
MikkTSpace; authored baking conventions may differ at seams. Text-region materials,
displacement and tangent import remain unsupported.

The normal image is decoded as numeric data using the existing bounded cache,
stored in a separate GPU atlas entry and sampled without a frame readback.
`normal-maps.v1` guards persistence; ordinary Material commands provide undo and
reference validation. Pixel limits and atlas fallbacks match the scalar map path.

Validation: three independent basis tests cover neutral/zero strength, tilted and
mirrored coordinates, invalid samples and degenerate UVs. PNG16 document tests
cover numeric channels, feature admission, missing references and undo/redo.
`examples/normal_maps.rs` exercises actual CPU/Metal renders with scalar maps,
without base color, normal only, and no maps, plus save/reopen and cache clearing.
Normal-only output must visibly differ from the no-map control. Tolerances declared
before evaluation match the scalar fixture: normalized max <0.004, mean absolute
<5e-5. Observed normal-only max error 3.59e-6; combined-map normalized max 0.001190,
absolute max 0.011203 in HDR highlights, mean 8.47e-8. Hands-on UI and Windows
verification remain separate from these checks.
