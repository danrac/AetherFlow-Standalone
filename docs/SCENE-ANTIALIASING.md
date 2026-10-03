# Native 3D antialiasing — current 0.96

Open Composition Settings and set **3D antialiasing → Smooth · 4 samples**. The
same control appears when a composition is selected in the Project inspector.
It affects the composition's native 3D groups in preview and export, including
extruded text, native primitives and existing textured planes. Other image/2D
coverage is unchanged. Existing projects default to Off (one center sample).

The optional serialized `Composition.sceneSamples` is 1, 4, 16 or 64; value 1 is
omitted from saves. Values 4+ require `scene-antialias.v1`, while 16 and 64 also
require `scene-quality.v1`. Composition duplication retains
the setting. The `sceneSamples` command and `composition.sceneSamples` capability
apply the change atomically with ordinary revision checks and undo. Nested
compositions retain their own setting.

Four samples evaluate coverage, reciprocal depth, perspective interpolation and
shading independently at (.25,.25), (.75,.25), (.25,.75) and (.75,.75) inside each
output pixel. Fine uses the corresponding 4×4 grid and Ultra uses an 8×8 grid.
Premultiplied linear colors are averaged before compositing the group. This is
spatial supersampling, not a post-process blur. Mesh and plane occlusion is
resolved at each sample. The CPU reference and WGSL implementation use the same
sample pattern. Single-sample behavior is retained for old projects.
The 64-sample mode uses an 8×8 grid and is intended for final-quality stills or
short renders rather than interactive navigation.

GPU storage still contains one resolved output pixel plus its final readback.
The CPU fallback stores one depth/color sample per requested sample: about 190 MiB
of explicit depth and fragment buffers at 1080p for Fine, and proportionally more
for Ultra, in addition to output, textures and other renderer memory. Processing
work increases. This is not a claim of fourfold speed or fixed
playback latency. The existing composition pixel cap still excludes 4K.

A deterministic fixture positions a glyph's straight edge at half a pixel:
coverage must be exactly 0, .5 and 1 in the neighboring tested pixels, while the
legacy center sample remains 1 at the edge. Tests cover persistence, required
feature refusal, invalid sample count and undo. Actual GPU checks include a
four-sample native primitive scene and a four-sample editable title. The same
predeclared CPU/GPU tolerances apply; they were not relaxed for this feature.
The title's measured peak covered channel difference was 4.77e-7 with zero
silhouette disagreements. Images were visually inspected. Native input/Windows:
NOT RUN. GPU timestamp/profile and full production-scene performance acceptance
remain outstanding.

Reproduce:

```
sh tools/cargo.sh test --offline --locked --test text3d
sh tools/cargo.sh run --release --offline --locked --example live_text3d -- out/prototype/live-text3d-aa
python3 tools/validate.py
python3 tools/validate_gpu.py
```

The generated title now enables four samples and saves native AFP bytes with
relative outline paths. Bevels, continuous pilot camera control, smooth normals,
PBR textures, shadows, general transparency sorting and higher-quality tracing
remain roadmap work. This setting does not resolve those separate limitations.
