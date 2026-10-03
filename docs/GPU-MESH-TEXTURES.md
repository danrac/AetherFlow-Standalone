# GPU mesh image sampling — 0.48

The existing Base image material control now uses the native GPU mesh renderer
for supported scenes. No project conversion or new setting is required. CPU and
GPU use the same decoded image, OBJ UVs, base color and opacity semantics.

The compute shader perspective-interpolates corner UVs and samples a packed
FP32 premultiplied linear image atlas with explicit clamp-to-edge bilinear
filtering. RGB is safely unpremultiplied after filtering, modulates material
base color, and is premultiplied once with texture alpha × layer opacity.
Zero-alpha samples do not write depth. HDR texture highlights remain available
through the existing 32-bpc pipeline. Four-sample scene antialiasing samples the
texture independently at each subpixel position.

Textures shared by several layers reuse one atlas entry per image-item ID in a
render group. The atlas is bounded to 4,194,304 RGBA pixels (64 MiB logical data).
Triangle packets now contain 76 FP32 words. Dimensions, offsets and finite
samples are checked before upload; device storage bounds are also checked.
Persistent GPU buffer allocations are reused, but packed texture/scene data is
uploaded each render; this does not claim a persistent decoded-texture GPU cache.
CPU decode, atlas/packing copies and the existing final group readback remain.
The atlas bound is not a total application/process-memory bound.

A group that exceeds the atlas/device limit, or includes unsupported masks,
effects or planes, uses the existing CPU evaluator without changing the document.
No partial GPU image is committed before fallback. The usual group depth and
nearest-transparent-fragment limits remain; this is not transparency sorting,
PBR, shadows, repeat/mirror filtering, mipmapping or a UV editor.

Validation requires actual GPU execution: CPU fallback fails the texture example.
Opaque, fractional/zero alpha, HDR, separate images, shared images and a 512×512
texture in a 1080p output are compared against the CPU reference. Predeclared
bounds remain .002 peak channel error, .00005 mean and .001 coverage-disagreement
fraction. Save/reopen and cache clearing must retain exact GPU pixels. Synthetic
chart/EXR generation is reproducible in `examples/textured_mesh.rs` and
`examples/mesh-texture/generate_chart.py`. Numerical results and timings are in
`out/gpu/mesh-textures.json`; first-call costs are separate from later calls.
Native mouse/trackpad, Windows and 4K remain NOT RUN. The composition pixel limit
still excludes 4K. Full-scene production performance is not established.

Measured Apple M4 Metal result: all six cases passed with zero coverage
disagreement; peak error 1.44e-6 in the HDR case. The 1080p output/512×512 image
fixture took 46.20 ms on CPU and 11.62/8.82/8.88 ms on three later GPU calls
(first GPU call 15.61 ms), including preparation, upload and readback. Geometry
is small; this is not evidence of arbitrary 1080p playback speed. PNG inspected
visually and reopened/cache-cleared GPU output retained exact pixels.
