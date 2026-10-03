# Evaluated texture branches

The 0.92 Mesh Material node can consume an image produced by another workflow
node directly. Connect an effect, composite, generated image, or Texture Maps
`Image`, `Normal`, `Roughness`, `Metallic`, or `Occlusion` output to the matching
Mesh Material input, then connect Mesh Material `Image` to Viewer or Render.

The connection is stored as a workflow reference (`workflow:<node>:<port>`), not
as a newly baked project item. During evaluation the renderer makes a bounded
snapshot of the workflow, evaluates the requested branch at the current time,
and passes the returned pixels into the material texture path. Authored source
items and the original graph remain unchanged while scrubbing or rendering.

Color outputs use the project's image color pipeline. Data-map outputs retain
their numeric representation: normal maps use the existing tangent-space +Y
convention, while roughness, metallic, and occlusion sample numeric red values.
The same branch is available to CPU preview and the Metal path through the
existing material texture upload/cache boundary.

This increment deliberately keeps one mesh-to-image boundary. It does not yet
provide a shared scene/depth graph, material-to-material chaining, or height /
displacement. Evaluated branch results are deterministic but do not have a
cross-frame analysis cache; the normal render cache still applies to completed
frames. Unsupported non-image ports are rejected during workflow validation.

## Validation

The focused `processed_image_branch_feeds_material_without_baking` test checks
an effect output connected to a material map, branch isolation, and the absence
of a baked blur asset. The direct material GPU comparison remains available as
an ignored real-GPU test. Full standard and Metal reports are recorded under
`out/prototype` for the packaged build.
