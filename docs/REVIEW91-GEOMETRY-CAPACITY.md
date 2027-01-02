# Review 91 — native geometry capacity (local Metal evaluation)

The legacy limit of 256 total evaluated layer instances is no longer the
admission rule for spatial native mesh rows and native mesh controllers.
Ordinary non-mesh artwork/modifier expansion still retains its independent
256-instance bound. No primitive- or opacity-specific exception is needed
for native spatial mesh authoring.

## Admission and remaining limits

- Up to 4,096 authored rows per composition and 4,096 project items including
  at most 256 non-mesh items. Project JSON size and per-feature limits remain
  independently enforced. Native per-layer material records have a separate
  bounded allowance; shared material texture/atlas memory has not increased.
- Native placements use an independent 2 MiB descriptor budget (16,384 128-byte
  descriptors). Each evaluated group charges its actual source triangles
  against 262,144 and transformed vertices against 524,288. In larger native
  groups this includes ordinary authored meshes and controller occurrences.
  This is conservative full-world geometry accounting, not camera-only culling.
- Existing device/host packet admission remains authoritative: up to 131,072
  visible raster triangles, 262,144 opaque caster/secondary world triangles,
  4,096 image/transparent caster records, actual buffer and dispatch maximums,
  and unchanged 1 GiB GPU transient memory. Per-source topology, volume blocker
  (32,768), volumetric light sample (32), texture, optical and modeler limits
  remain. This is not unlimited geometry, arbitrary heavy imported scenes,
  automatic LOD generation, or removal of the separate volume-specific limits.
- The same immutable native mesh source is held across placements and world,
  shadow and secondary passes. Qualified reduced-preview imported indexed
  geometry also shares actual uploaded GPU source buffers. Opaque, transparent,
  reflected and fog illumination paths retain their existing specialized
  admission rules. Lights are resolved by authored activity and world pose,
  never by camera-visible raster geometry.
- Native material lookup resolves one layer record instead of repeatedly
  deserializing the whole project material map. Native placement rank
  construction and GPU raster interval overlap checks avoid quadratic scans.

## Actual local evidence

On the M4 Mac, native 512×512 synthetic frames with 1,000 individually authored
cube rows/assets/scalar materials rendered; 1,000/5,000/10,000 generated cube
placements rendered. The 10,000 case produced 120,000 actual visible raster
triangles and 80,000 transformed vertices, exact warm repeat and Undo. Dense
high-tessellation spheres refused on the topology budget. This does not claim
that 10,000 independently authored unique high-poly meshes are supported.

The actual latest-at-test Tokyo city revision 8 was opened independently in
both R90 and R91. On a disposable copy R91 inserted 18 ordinary cube/cylinder
meshes in its existing contiguous 3D group (before the actual fog overlay),
raising authored rows 208→226, project items 256→274 and evaluated native
placements to 264. Full render had 5,044 opaque caster triangles, 5,028 secondary
triangles and unchanged peak logical atlas allocation 518,695,600 bytes. The
old R90 baseline and R91 baseline/Undo were byte-identical, as were the two
R91 edited frames. No live artist project was modified.

A remote 6,000-cube native group retained 72,012 world caster and 72,012
secondary reflection triangles with only 12 visible raster triangles;
the unrelated foreground remained bit-exact. A warm area emitter outside the
camera frame contributed visible fog in 12,096 pixels; an additional 1,000
remote cubes preserved the result. The actual reduced indexed producer rendered
1,000 imported 128-triangle source placements with one 9,488-byte immutable
source upload and no repeated source upload.

## Performance scope

Capacity itself is not an acceleration claim. The 64-cube 512×512 PBR fixture
with AO/shadows/reflections was rendered in two alternating processes per
version, five warm frames each. All 24 cold/warm raw frames matched exactly.
Warm medians (end to readback): R90 40.60 ms, R91 20.81 ms; observed ranges
34–121 ms and 19–42 ms. Material/texture preparation medians 6.91 ms→0.125 ms.
The live Viewer was parked; scheduling/GPU completion noise is present.
One matched warm city Full pair measured 10.875 s→10.316 s; do not generalize
a single pair to whole-product FPS. Native source, packaged-local application
and Windows/public distribution qualification are distinct gates.
