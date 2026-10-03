# Texture tiling and placement — 0.49

With an imported mesh's **Base image** assigned, Properties → Material & Scene
Lighting now exposes **Edges**, **UV scale U/V**, and **UV offset U/V**.

- Clamp retains the image's edge pixels outside its bounds (the old default).
- Repeat tiles the image, including bilinear filtering across opposite edges.
- Mirror alternates reflected tiles and filters correctly at mirrored boundaries.

Scale multiplies source OBJ UVs, then offset is added. A U scale of 2 shows two
horizontal repetitions in Repeat mode. Negative scale flips that axis; zero
scale samples a constant coordinate on that axis. Values are bounded to ±64 for
scale and ±1024 UV units for offset. Positive V follows OBJ's upward UV axis.
These are static material controls; mapping keyframe animation is not included.

The optional `Surface.mapping` contains `address` (clamp/repeat/mirror), `scale`
and `offset`. Default mapping is omitted from saves; nondefault values require
`texture-mapping.v1`. Ordinary `material` transactions, capability schemas,
undo/redo, duplication and save/reopen retain per-instance settings. Clearing a
texture keeps its mapping available for reassignment. Invalid/nonfinite settings
are refused without a partial document edit.

CPU and GPU wrap or reflect texel indices around each bilinear neighborhood.
This preserves linear premultiplied filtering and avoids artificial repeat
seams from clamping after a modulo operation. Both paths retain perspective
interpolation, decoded source color, image/layer alpha and HDR behavior. Mapping
is per layer; shared-image atlas reuse does not share mapping settings. GPU
packets are now 80 FP32 words with a per-material scale/offset vector; atlas,
triangle and device bounds are unchanged. No dependencies were added.

Independent two-color tests verify repeat seams, negative coordinates, mirror
turns, flipped/constant axes and validation. The material workflow tests include
nondefault mapping, persistence, feature refusal, cache clearing and undo. Real
Metal comparisons add Repeat/Mirror with scale [2.5,-1.5] and offset [-.3,.25],
including separate mappings on layers sharing an image. Existing .002 peak,
.00005 mean channel and .001 coverage tolerances remain unchanged.

Large UV coordinates can lose fractional precision on the GPU. This is not
mipmapping or anisotropic filtering; minified repeated images can still alias.
Native primitive UVs, a UV editor, animated mapping, PBR and shadows remain
unfinished. Native mouse/trackpad, Windows and 4K are NOT RUN. The generated
Repeat/Mirror example projects and PNGs are under out/prototype/textured-mesh.
