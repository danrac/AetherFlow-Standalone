## Connected material baseline

[Mesh Material](MESH-MATERIAL-NODE.md) now connects mesh Geometry, source images and
Texture Maps outputs into a rendered image for Viewer/Render. The node is local to
its branch; source items remain unchanged. General processing branches, shared
scene/material values and displacement remain incomplete. The historical audit
below is retained as implementation context.

## Material map progress

Roughness, metallic and occlusion image slots are now implemented in mesh materials,
with CPU/GPU rendering and numeric-data sampling. See [Material data maps](MATERIAL-DATA-MAPS.md).
Normal maps, height/displacement and direct graph Material connections remain open.
The following audit retains historical implementation steps.

# Generative material nodes — integration audit

Requested next, after the solid-ground lighting fix: Image Generate, HDRI Generate,
image-to-PBR map generation, and a PBR material node consuming those maps.
The native Generate Texture Maps node is integrated in the node library and
inspector. Image Generate, HDRI Generate and the material-map consumer remain
unimplemented. This distinction is deliberate: the current tool derives maps
from an input image without an AI model.

## Verified CEP reference (read-only)

Installed AetherFlow_CEP sources:
- `source/html/js/node-sdk-definitions.js`: `generatePBR`, one image input and
  Normal/Roughness/Metallic/Height/AO outputs; material type, normal strength,
  roughness/variation, height strength/inversion and AO strength.
- `source/AetherFlow_Assets/pbr_map_generator.py`: deterministic luminance/detail
  derivation with image gradients and local blur. This is not learned recovery of
  physically correct material properties. No separate neural model is used here.
- `knowledge-base/architecture/hdri-generate-node.md`: prompt-conditioned 256×128
  scene-linear EXR, versioned results and exact managed bundle. The described model
  is explicitly internal-research-only and productionAccepted=false. Its runtime,
  weights and licensing cannot be treated as a production-ready app dependency.
- `source/html/js/image-generation-history.js` and the image history schema:
  versioned image-generation output contract located; actual inference adapter and
  exact image-model dependency still need tracing before implementation.
- Shader definition schema and runtime manager architecture are available.

No CEP files, runtime caches, models or settings were modified or copied.

## Standalone integration

`src/workflows.rs` owns persistent workflow nodes, port validation and compilation
into the composition image graph. `src/node_graph.rs` evaluates image graphs;
`src/bin/studio_support/workflows_ui.rs` owns library and inspector presentation.
Native material rendering is in `src/lighting.rs`, `src/pbr.rs`, `src/mesh_texture.rs`,
`src/scene3d.rs` and `shaders/scene.wgsl`. Current mesh material textures are base
color; normal/roughness/metallic/AO texture slots are not implemented. Height maps
must not be advertised as displacement before geometry support exists.

## Use the texture-map node

Open the Node Editor, expand **Materials**, and add **Generate Texture Maps**.
Connect an Object image output to its Image input. Connect Normal, Roughness,
Metallic, Height or Occlusion directly to Viewer or a named Render output.
The inspector exposes normal strength, roughness, roughness variation, height
strength/inversion, metallic level and occlusion strength. Parameters and links
are saved in the project and use normal document undo.

Generate a connected example with:

```sh
sh tools/cargo.sh run --offline --locked --example texture_maps -- out/prototype/texture-maps
```

Open `out/prototype/texture-maps/texture-maps.afp`. It includes five outputs and
exports each as 16-bit PNG and 32-bit EXR. The source is a reproducible checker
composition; replace the Object reference with your image or composition.

## Processing and data contract

`src/texture_maps.rs` uses straight, scene-linear Rec.709 luminance, clamped only
inside map analysis. Finite differences generate normalized tangent-space
normals: +X right, +Y up, encoded as (normal + 1)/2. Roughness is a base value
plus inverted brightness variation; metallic is a user-selected constant.
Height is luminance contrast, and Occlusion estimates local height valleys with
a 3×3 neighborhood. These are image-detail heuristics, not measured physical
materials, neural reconstruction, geometry displacement or scene occlusion.
Borders use one-sided gradients and bounded neighborhoods. Outputs are opaque
normalized data images; transparent source pixels contribute zero luminance.

`render::ImageRole` separates color from Normal/Roughness/Metallic/Height/Occlusion.
Workflow compilation preserves the chosen output port as a distinct map node.
PNG8/PNG16 data export skips the color transfer and sRGB declaration; EXR keeps
float values. Normal color-image exports retain their established behavior.
Use PNG or EXR for maps; movie compression does not promise numerical fidelity.
Generic re-import does not yet establish a material-map binding or role.

Maps currently connect directly to Viewer/Render. Ordinary color effects,
compositing and matte operations reject data maps rather than silently treating
vectors or roughness as color. The graph's existing image and node budgets apply.
Each map is computed on the CPU; this is not advertised as GPU model inference.

## Validation and remaining work

`tests/texture_maps.rs` covers known flat maps, independent gradient normals,
PNG8/16 and EXR values, independent output ports, persistence, undo/redo and
rejection of maps in color-composite/matte inputs. The generated normal image
has been visually inspected. Full regression status is recorded in the handoff;
hands-on node dragging and inspector interaction remain NOT RUN.

Next: add real normal/roughness/metallic/AO map slots to the shared material
renderer and an explicit undoable apply/bind command for the material node.
Height must not be advertised as displacement before geometry support exists.
Image/HDRI generation needs immutable jobs, retained outputs, cancellation and
stale-result rejection, plus Runtime Manager package selection. Audit exact
runtime and model redistribution terms first. CEP's HDRI research model is not
a production-approved dependency. No model downloads or copied runtimes were
introduced for the native texture-map node.

## Next increment integration notes: material texture data

- Surface currently has one base-color texture reference; mesh_texture::load always calls linear_pixels.
- Do not reuse that color conversion for data textures. PNG16 decoding must preserve data precision and EXR values directly.
- Scene packet/atlas shared by CPU/GPU supports only one base-color texture descriptor; add typed optional descriptors consistently.
- Normal maps require UV tangent/bitangent basis and explicit Y convention; generated maps encode +Y up.
- Text-region materials share Surface but do not currently expose usable per-region texture UVs; do not silently claim support.
- Material node application must resolve map outputs into project-owned durable assets, commit bindings atomically and preserve workflow instance locality.
- Height output has no displacement consumer yet.

## Generator audit continuation (2026-09-15)

The actual CEP image-generation route is now located:
`AetherFlow_Assets/aetherflow_workflow_runner.py::run_style_reference_image_generation`
calls `aetherflow_helper.py --mode generate`, with the managed
`Tongyi-MAI/Z-Image-Turbo` directory (and an Ollama fallback in the CEP helper).
The Runtime manifest calls its package `z-image-turbo-inpaint`; its name alone
therefore did not identify the text-to-image workflow. Use the actual ZImagePipeline
adapter for standalone, with explicit local files and no silent alternate provider.
Official model card: https://huggingface.co/Tongyi-MAI/Z-Image-Turbo
Official pipeline API: https://huggingface.co/docs/diffusers/api/pipelines/z_image
The model card identifies Apache-2.0 and ZImagePipeline. Exact snapshot pinning,
complete dependency licenses, packaged MPS/CPU execution and memory measurements
remain to be done; no performance claim follows from the model card.

HDRI route:
`hdri_dataset/prompt_generation.py::generate_managed_prompt_hdri` reads an active
version marker and verifies the immutable bundle before inference. v0.3 uses the
semantic-token panorama decoder; v0.4.2 uses `prompt_application_v042.generate`.
Do not mix their checkpoint architectures. The managed evidence and research-only
license boundary must accompany whichever exact version is selected.

Next implementation: one standalone managed-generation job adapter, distinct image
and HDRI package identities in Runtime Manager, then explicit Generate/Cancel UI
on persisted workflow nodes. Generated output must become a project-owned asset
through one revision-checked command; rendering only reads the selected saved result.
These generator nodes and their runtime package are now implemented and under final validation. See [Generation nodes](GENERATION-NODES.md) for scope, real-model evidence, and the internal-research-only HDRI limitation. No production generation release is claimed.
