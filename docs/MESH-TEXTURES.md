# Imported mesh image textures — 0.47 baseline, accelerated in 0.48

Import an OBJ with UV coordinates and a supported still image into the project.
Add the model to a composition and select its 3D layer. In Properties → Material
& Scene Lighting, enable the authored material and select **Base image**. Set
Color to white for the image's untinted color. The image modulates base color;
the existing ambient, directional diffuse/specular and emission controls apply.
Texture alpha multiplies layer opacity. This is not a PBR material.

The setting references the image's stable project-item ID, not a second file
path. Renaming the item preserves the link. Collection/save/reopen retain the
image, OBJ and material settings. Clear the texture before deleting a referenced
image; validation gives an actionable missing-texture error. Each instance has
its own assignment. UI and scripts use the normal atomic `material` command.
Assignments preflight UV completeness and image decoding; failures do not commit.

`Surface.texture` is optional/null by default and requires `mesh-textures.v1`.
Only imported mesh sources and still-image items are supported. OBJ `vt` values
are retained per corner through fan triangulation, including seams and negative
indices. Every textured triangle must have complete UVs. Malformed references,
nonfinite coordinates and existing geometry limits are rejected. OBJ UV origin
is bottom-left, decoded image origin top-left. UVs interpolate perspective
correctly; out-of-range values clamp to edges. Bilinear sampling uses premultiplied
linear RGB and unpremultiplies only after filtering. SDR image transfer is sRGB;
high-depth linear samples retain highlights through the existing media path.
The source raster keeps the existing bounded decode/proxy resolution limits.

**Processing:** supported textured groups now use GPU sampling with a bounded
image atlas. Groups outside GPU support/storage limits retain the CPU path.
Both paths share depth and optional four-sample antialiasing; general multilayer
transparent 3D sorting remains unsupported. See GPU-MESH-TEXTURES.md for resource
bounds, transfers and actual CPU/GPU validation.

Not included: native primitive UV generation, UV editor, repeat/mirror modes,
MTL materials, normal/roughness/metallic maps, mipmaps/anisotropic filtering,
PBR, shadows, or image effects on the texture input. The assigned image is its
decoded project source, not a screenshot or composited layer.

Validation: independently specified 2×2 chart tests UV orientation, clamping,
linear filtering, transparent edge colors and HDR preservation. A real material
assignment tests render changes, persistence/cache clearing, undo/redo, missing
references and incomplete UV refusal. `examples/textured_mesh.rs` creates a
portable editable project and PNG, requires actual GPU group evaluation and
exact pixels after reopen/cache clearing. Native mouse/trackpad, Windows and
4K are NOT RUN. Current results are in NEXT-VERSION-HANDOFF.md.

Reproduce:
```
sh tools/cargo.sh test --offline --locked --test mesh_texture
sh tools/cargo.sh run --release --offline --locked --example textured_mesh -- out/prototype/textured-mesh
python3 tools/validate.py
python3 tools/validate_gpu.py
```
