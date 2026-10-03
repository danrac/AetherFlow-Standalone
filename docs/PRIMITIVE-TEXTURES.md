# Images on native 3D primitives

Create a cube, sphere or cylinder, import an image, then select the layer and open
Properties → Material & Scene Lighting. Enable the authored material and choose
Base image. Color multiplies the image, so use white for its original colors.
Edges, UV scale and UV offset work as they do on imported meshes. Smooth curved
surfaces controls lighting independently of the texture.

Each cube face shows the whole image. Spheres use a longitude/latitude wrap;
cylinders wrap their sides and project the image onto each cap. Sphere poles
compress the image, as expected for this mapping. Longitude seams are split per
triangle corner, with pole coordinates centered on each adjacent wedge. For a
seamless image, Repeat blends the texture's opposite edges. Arbitrary images may
have a visible seam; this is not content-aware seam removal.

The same generated UVs feed the CPU and GPU preview/export paths. They are
recomputed from project-owned primitive settings without generated mesh files.
Assignment uses the normal material command, undo/redo, stable image references
and project collection. The primitive-textures.v1 feature prevents old readers
from silently misrendering this new combination. No new dependencies.

Limits: bilinear filtering only; no mipmaps, anisotropic filtering, UV editor,
PBR texture maps, environment lighting or shadows added by this increment.
All existing mesh rendering and transparency limits remain in effect.

## Validation

The 8/31/64 segment coordinate fixtures and command/serialization tests passed.
The actual Apple M4 Metal comparison passed for cube, sphere and cylinder with
maximum channel errors 4.77e-7, 2.54e-6 and 6.56e-7 respectively, and no
coverage disagreements. Declared tolerances remain peak 0.002, mean 0.00005
and coverage fraction 0.001; no CPU fallback is accepted by these tests.
The sphere and cylinder rendered PNGs were visually inspected. This is not native
mouse/keyboard validation, which remains NOT RUN, as do Windows and 4K.
Full CPU validation: 289 tests passed, 11 ignored; exact commands/results are in
NEXT-VERSION-HANDOFF.md.
