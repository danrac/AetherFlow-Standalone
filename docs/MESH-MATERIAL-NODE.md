# Mesh Material node

In Node Editor → Library → Materials, add **Mesh Material**. Connect a mesh Object's
Geometry output to its Geometry input. Optionally connect a base image to Image,
and matching Normal, Roughness, Metallic and Occlusion outputs from Generate
Texture Maps. Raw image Objects can also connect to individual map inputs.
Connect the Mesh Material Image output to Viewer or Render.

The inspector provides base color, roughness, metallic, emission, smooth
primitive normals, and a bounded Height/Displacement control. Connected scalar
maps replace their scalar controls. Clearing an input restores its scalar. Each
node has its own settings; the project mesh, source images and other branches are
not edited. Image Generator and HDRI Generator can supply their selected,
already-generated image. Evaluating never invokes a model.

This node explicitly **renders one mesh into an image**. It does not claim a shared
3D scene/depth buffer across separate material-node outputs, or a generic Material
socket that can feed arbitrary geometry operations; the shared Material input is
limited to this mesh boundary. Imported UV-mapped OBJ and native primitive meshes
use the existing renderer. Height displacement refines
source triangles in bounded UV space without mutating the source mesh. Normal-map
conventions and limits are described in NORMAL-MAPS.md.

Direct image items and one Generate Texture Maps stage remain supported. In 0.92,
processed Image and texture-map outputs from effect, composite, and generated
workflow branches can also connect directly; see [Evaluated texture branches](EVALUATED-TEXTURE-BRANCHES.md).
Material chaining and text-region assignments are still not exposed. Image inputs
use native item pixels; derived map inputs preserve the
generator's workflow canvas and match its Viewer output exactly.

## Implementation and persistence

`workflows::Node.material` contains local authored controls. Normal workflow edits
handle connections, undo and serialization; `material-node.v1` gates documents.
Compilation builds an isolated mesh instance and captures connected map recipes in
`lighting::Maps.recipes`. Recipes refer to existing image assets and evaluated
Texture Maps settings. Nothing is written to disk or added to the open project by
scrubbing. Transient source isolation reuses the renderer's normal image evaluation
and color pipeline so derived maps match the existing map output, then feeds numeric
pixels into the existing bounded CPU/GPU texture path. A missing image or unsupported
source produces an error; no alternate asset is substituted.

The first implementation favors correctness over new caching. Recipe evaluation
clones a bounded render snapshot and evaluates source pixels; it does not yet cache
all intermediate map results across frames. No interactive throughput claim is made.

## Validation and example

`tests/material_node.rs` generates
`out/prototype/material-node/material-node.afp` and `viewer.png`.
It checks Viewer/Render equality, exact Normal output pixels, branch isolation,
wrong-port rejection, save/reopen, cache purge and document undo/redo.
The ignored real-GPU test must be explicitly run with GPU access; it requires real
mesh GPU execution and normalized error <0.004, mean absolute error <5e-5.
See NEXT-VERSION-HANDOFF.md for run results and native-open evidence. Windows and
hands-on artist interaction are separate from compilation and image tests.
