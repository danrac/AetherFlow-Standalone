# Shared Material nodes

The Node Editor now includes a typed **Material** node under Materials. Its
authored surface controls are reusable: connect its `Material` output to the
`Material` input on Mesh Material, then connect Geometry and any image/data-map
branches as usual. Mesh Material keeps its local surface as a fallback, so old
workflows remain valid.

Material values remain workflow-local and are serialized with the workflow.
Building or scrubbing a graph materializes only the selected mesh image and
does not edit the source item or create a project asset. The existing lighting,
texture-map and undo/save paths remain authoritative.

This is the first typed scene/material boundary. It still renders one selected
mesh to an Image; multiple geometry inputs, shared depth/occlusion between
branches, and height/displacement are separate follow-up work.
