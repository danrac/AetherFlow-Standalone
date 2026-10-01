# Height displacement

Mesh Material now exposes a `Height` input and a bounded **Displacement** amount
in the Material controls. Connect the Height output from Generate Texture Maps
or an evaluated image branch, set the amount, and connect Mesh Material to
Viewer or Render. Height is sampled as numeric data and applied to refined mesh
vertices before normal preparation, lighting, and shadows; it is not multiplied
into the base color.

The amount is expressed in the native mesh display scale and is limited to
`-100..100`. Shared Material nodes carry the same amount, so a material can be
reused across scene pairs. The authored source mesh and image remain unchanged;
displacement exists only in the compiled workflow scene.

The compiler refines each connected source triangle in UV space before sampling
height. One subdivision level is used by default; detailed maps can use a
second level while a triangle budget prevents runaway geometry. Each generated
corner carries its interpolated UV, so base color, normal, roughness, and height
maps remain aligned. When Smooth is enabled, normals are rebuilt across
coincident displaced positions while preserving UV and geometric seams. The
authored source mesh is never changed.

This is bounded CPU/shared geometry refinement. It does not provide continuous
screen-space tessellation or a GPU compute tessellation stage. The shared GPU
rasterizer can consume the refined geometry, including smooth normals and
shadow occluders; for the flat/no-shadow mapping contract it can additionally
sample height in the shader and reproject the vertices. Production-quality
adaptive displacement remains future work.
## Reproducible demo

Open `out/prototype/displacement-demo/displacement-demo.afp` in the standalone
app to inspect the node graph. It contains a sphere, a source plate, Texture
Maps, and Mesh Material nodes wired so the Height output drives a 20-unit
displacement. The source mesh remains unchanged; the workflow-local material
owns the displacement.

For a direct Composition viewer example, open
`out/prototype/displacement-demo/displacement-composition.afp`. Its sphere
uses the source plate as a height map with a 2-unit displacement and renders
between the native cube and cylinder.

For the lighting/shadow path, run:

```text
sh tools/cargo.sh run --release --offline --locked --example augment_displacement_shadow
```

Then open `out/prototype/displacement-demo/displacement-shadow-composition.afp`.
It adds a broad 3D receiver and an opaque shadow-casting point light while
keeping the displaced sphere editable. The generated PNG sits beside the AFP
for a quick reference render. To compare the CPU reference against the native
GPU scene path, run:

```text
sh tools/cargo.sh run --release --offline --locked --example compare_displacement_shadow
```

On the Apple M4 Metal adapter this reports GPU use with maximum normalized error
`9.79e-7` and mean absolute error `1.96e-7`. Sandboxed runs without an adapter
fall back to the CPU reference and explicitly report `GPU used: false`.
