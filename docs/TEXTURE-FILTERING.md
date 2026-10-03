# Distance filtering for 3D image materials

Select the mesh layer, open Properties → Material & Scene Lighting, choose a
Base image, then set Filtering to Trilinear. Bilinear retains the previous
appearance. Trilinear reduces high-frequency texture aliasing as a surface
shrinks or is viewed at an angle. It works on native primitives and imported UV
meshes with the existing Clamp/Repeat/Mirror and UV placement controls.

The material's serializable `filter` is `bilinear` by default and `trilinear`
when enabled. The ordinary Material command owns this setting with normal
undo/redo; `texture-mips.v1` prevents old readers from silently changing output.
No new dependencies or downloaded assets are required.

Processing uses area-weighted image reduction in premultiplied linear FP32 RGBA,
including non-power-of-two and one-pixel-wide images. Fractional alpha and HDR
values are preserved. Smaller levels occupy the same bounded GPU atlas, and
unchanged complete atlases use the existing upload cache. CPU generation and
comparison still run; the source decoder's existing size limit remains.

Both render paths derive perspective-correct UV derivatives per covered sample,
apply UV scale, choose log2 of the larger screen-axis texture footprint, and
blend two neighboring bilinear mip levels before safely unpremultiplying once.
This is isotropic trilinear filtering, not anisotropic filtering: grazing-angle
surfaces can look softer than with an anisotropic sampler. It reduces texture
aliasing; it does not replace silhouette antialiasing or remove seams in source
artwork. No temporal accumulation or dependence on frame render order.

The GPU atlas limit remains 4,194,304 texels including mip levels. Over-limit or
unsupported groups use the established CPU path. A usual 2D chain adds roughly
one-third texel storage; very thin images can approach twice their base size.

## Measured validation

Apple M4/Metal: full validate_gpu.py passed, plus the extended textured_mesh
example with 15 cases. Maximum mip-fixture channel error was 1.812e-5, with
zero coverage disagreements (predeclared limits peak 0.002, mean 0.00005,
coverage fraction 0.001). Independent reduced checker/HDR-alpha means passed
0.0002 tolerance. Final tests: 290 passed overall; six focused texture tests
passed after the added fractional-level assertion. No frame-rate claim is made:
mip construction remains CPU work on each evaluation. Native UI/Windows/4K
are NOT RUN. Exact logs and commands are in NEXT-VERSION-HANDOFF.md.
