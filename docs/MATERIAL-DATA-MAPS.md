# Roughness, metallic and occlusion maps

The first material-map increment adds three numeric texture slots to an authored
mesh material. [Normal mapping](NORMAL-MAPS.md) is implemented in 0.90. Displacement/height and a
connected Material node remain unfinished; no placeholder controls are exposed.

## Use

Select a 3D mesh layer (native cube/sphere/cylinder or imported OBJ with complete
UVs). Open **Properties → Material & Scene Lighting**, enable the authored material,
and assign project images to **Roughness map**, **Metallic map**, and/or
**Occlusion map**. Assigning a map selects Metallic / Roughness shading. Clear maps
before returning to Conventional shading. A base-color image is optional.

Maps use their numeric **red** channel, ignoring alpha. Roughness and metallic maps
replace their scalar values; clearing a map restores the scalar. Occlusion affects
ambient lighting and diffuse environment illumination, not emission, direct lights
or environment reflections. This is a baked occlusion map, not screen-space AO.

The material's existing UV scale, offset, clamp/repeat/mirror and bilinear/trilinear
filtering apply to all its maps. Maps can have different resolutions. Use the
existing Texture Maps node and render/import the desired output images before
assigning them here. Direct graph-to-material connections/publication are next;
this increment does not pretend that exporting a map connects it automatically.

## Data and rendering contract

`lighting::Surface.maps` retains stable image asset IDs, guarded by
`material-data-maps.v1`. The normal Material command handles validation and undo.
Missing map references are reported rather than replaced silently. Named text-region
materials and flat 3D solid layers do not yet support these UV texture slots.

`mesh_texture::load_maps` reuses the existing bounded image decoder and UV mapping.
Eight-bit maps use byte values directly. High-depth PNG/TIFF values retain float
precision through an inverse of the existing color-decoder transfer (no intermediate
8-bit conversion); EXR uses its floating-point values directly. Shader parameters
are clamped to 0–1. The independent PNG16 fixture requires error below 2e-7 and checks
that partial image alpha does not attenuate a scalar parameter.

The three channels share a packed numeric atlas entry on the GPU; CPU shading uses
the same sampled values. Missing channels use roughness/metallic scalars and AO=1.
Mips average numeric data. Existing preview decode limits (1920×1080) and the shared
4,194,304-texel GPU atlas bound remain; oversized scenes use the existing CPU fallback.
There is no whole-frame GPU readback to apply these maps.

## Evidence

`tests/material_maps.rs` covers precision, normal command application, schema gating,
missing references, serialization and undo/redo.

`examples/material_maps.rs` renders a checker material with/without base color,
occlusion alone, and scalar-only controls through the real GPU and CPU. It checks
that data maps visibly change pixels, save/reopen and cache purge preserve output,
and records numerical differences. Tolerances: maximum normalized channel error
below 0.004, absolute mean below 5e-5. Normalized error divides by max(1, |CPU|, |GPU|).
The initial fixed 0.003 absolute bound failed on a bright GGX highlight: CPU 13.074
versus GPU 13.110. This is retained in the report, not described as exact agreement.
Observed mapped-case maximum absolute error 0.03579, normalized maximum 0.002731,
mean 1.59e-7. Occlusion-only/scalar-only maximum errors are below 1.4e-6.

The rendered sphere was visually inspected. Full regression results, final build
and native-open evidence are recorded in NEXT-VERSION-HANDOFF.md. Windows and
hands-on artist interaction are not validated by these automated checks.
