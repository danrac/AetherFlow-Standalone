# Renderer engineering: object-motion performance and material roadmap

## Review11 measured baseline
Frozen 960×540 furniture fixture, 57,300 raster faces, normal optimized release from f11e9ad. Quarter uses native 240×135 adaptive raster with the real preview AO/reflection/shadow quality reductions. Ten consecutive motions through native composition transforms (including interpolated animation), no GPU readback included in the primary time. The exact same camera pose, geometry, and maps are reused in the post-change benchmark. These are native renderer wall times, not presentation FPS.

| Quarter path | p50 ms | p95 ms |
| --- | ---: | ---: |
| stationary | 36.08 | 39.30 |
| camera only | 33.11 | 43.66 |
| single chair translate | 96.42 | 101.53 |
| single chair rotate | 98.04 | 102.62 |
| single chair scale | 99.98 | 110.82 |
| animated translate/rotate/scale | 99.49 | 105.91 |

Process peak footprint 1.87GB (includes renderer, assets, harness and saved output), maximum RSS 1.59GB. Native Full/Final cold parity and edited/Undo/Redo/reopen Quarter parity passed. Transform frames retain the immutable OBJ cache and unaffected indexed world vertices and face templates; a single changed object misses its world positions and face template and invalidates both global BVHs. Host packet planning rises from about 9ms to 56–60ms, including 23–25ms for reflection/refraction BVH and 13–14ms for opaque shadow/AO BVH. Approximately 40MB metadata is re-uploaded per changed transform; atlas copy is zero. These nested scopes are inclusive and should not be summed indiscriminately.

## Current architecture / limitations
- Immutable indexed local OBJ/primitive geometry, per-corner normals and UVs, Arc-cached decoded geometry/images. Evaluated object transforms map indexed vertices into world space; GPU projected adaptive raster reuses camera-independent face records where possible. Actual GPU surface/material/light tables are interned and native texture atlas can remain resident. Existing preview is not a local indexed GPU mesh + per-instance BLAS system yet.
- Opaque shadow/AO and reflection/refraction use world-space triangle BVHs. Transparent/image casters retain their own transport ordering. Secondary geometry is not clipped away simply because it is offscreen. Current raster group limit 65,536 triangles; opaque and ray geometry 65,535, transparent/image casters 4,096, plus real bounded buffer/atlas limits. Raising these constants alone would not solve the measured costs.
- Independent composition Preview/Final switches for direct lights, shadows, environment diffuse/specular, geometry AO, true scene reflections with GGX roughness/denoise, background transmission and mapped closed-dielectric scene refraction. Shared metallic-roughness materials support base color, roughness, metallic, IOR, emission, texture/normal/height/occlusion maps and UV mapping. No verified diffuse GI, rough BTDF, transmitted caustics, or subsurface scattering yet.

## Prioritized milestones
1. **Measured adaptive BVH refit:** preserve all ordered current eligible faces, update conservative bounds bottom-up, enforce bounded topology quality/periodic rebuild, retain exact existing build for Full/Final and dielectric transport. Validate native image bytes against Review11; if acceleration ordering changes a render, fall back rather than accept altered output. Test transform/material edits, same-count eligibility changes, offscreen blockers, Undo/Reopen, refinement and cold exact rendering.
2. **True resident local indexed geometry and instances:** reuse immutable source positions, normals, UVs, material/texture IDs in GPU-resident blocks, supply only current instance transforms; normals inverse-transpose, nonuniform scaling and displacement semantics explicit. Stable source-face/instance IDs with mesh-local BLAS and TLAS or equivalent conservative instance index, exact ray identity across layers; local ray transform and correct world-distance ordering, conservative world bounds, refit/topology quality and offscreen secondary visibility. Compose GPU packets incrementally rather than copying all static geometry on every object transform. Profile geometry, pack/upload, wait and memory across animated transforms and large meshes.
3. **Scale beyond fixed group count:** versioned transient packet/index ranges and paged/segmented BVH/material records (not cap-only), real memory and capability budgets; raster visibility/LOD separate from secondary geometry, no silent face truncation. Keep Full/Final reference exact and preview responsive.
4. **Material and light transport:** keep a common real BSDF and independent per-composition quality switches. Add energy-conserving indirect diffuse bounce with bounded ray counts and edge-aware/temporal sampling; rough transmission is genuine BTDF sampling, not surface blur. Optional final caustics are light-focused transport, separate from camera-ray refraction.
5. **Genuine subsurface scattering:** explicit material scattering color/coefficients, absorption/mean free path (scene units), weight and thickness/medium support. Begin with closed, qualified geometry and actual light-to-medium thickness plus extinction/scatter distribution; a bounded physically anchored diffusion/transport preview may complement a higher-quality random-walk or multi-scatter final solver. Respect boundaries, self-shadow/occlusion, material maps, scale and energy; no generic screen blur masquerading as SSS. Validate same scene SSS on/off, front and backlit wax/skin-like test objects of measured thickness, color absorption/density variation, scaling behavior, independent disabled-path exactness, serialization and Undo; cost budget before enabling on large scenes. Add procedural Noise/Grid/Tile/Checker/Voronoi shader nodes only against this shared material evaluator.
6. Preserve native 2D/3D composition interoperability, realtime adaptive controls and a common backend-neutral scene/material contract; Metal first, then qualify Vulkan/DX12 independently. Each pass requires independently measured preview and deterministic final quality rather than a blanket realtime promise.

## First refit experiment and parity decision
Refitting both opaque and secondary ray BVHs reduced warm rotation frames to about 61–67ms, but two rotation frames differed in 15/32,400 pixels each (maximum linear channel error 0.00648). The cold-edit equality assertion correctly stopped the benchmark. This is not a qualified preview optimization. Secondary nearest-hit ties can depend on traversal order, so the ray/refraction BVH continues its legacy exact sort; dielectric traversal was never admitted to refit. The narrower candidate keeps conservative opaque any-hit refit only, and accelerates exact ray rebuild permutation recovery with compact fingerprints plus exact coordinate verification and collision/duplicate fallback. Retention requires raw float-pixel parity with Review11, including cold preview, Full/Final, Undo/Redo and reopening.

## Qualified bounded optimization
The retained direct-shadow adaptive refit preserves the entire current opaque
face set, reorders it only by the already-qualified cached leaf permutation,
and recomputes every conservative leaf/internal bound. Admission requires at
least 25% unchanged records, at most 1.30× initial hierarchy area, and at most
24 refits before rebuilding. It is intentionally disabled for AO: the legacy
AO nearest-distance predicate subtracts bias from its current limit and can be
order-dependent. Secondary reflection/refraction always keeps the exact
actual-record sort. Preview refit packets cannot flow into exact Full/Final or
AO mode after a toggle. Compact 64-bit position fingerprints accelerate the
exact permutation index, but compare all nine original coordinate bit patterns
after lookup; duplicate/collision fallback retains exact output uncached.

Final raw float readback parity: **180/180 frames exact**, 90 normal fixture
frames (direct shadows + reflections, authored AO off) and 90 separately
AO-on fixture frames, including all changed transforms, animated frames,
Full/Final, cold cache, undo, redo and reopen. Normal fixture admitted 46
opaque refits; AO-on fixture admitted zero. No tolerance expansion.

| Native Quarter path | Before p50/p95 ms | After p50/p95 ms |
| --- | ---: | ---: |
| stationary | 36.08 / 39.30 | 36.51 / 44.67 |
| camera | 33.11 / 43.66 | 31.49 / 38.20 |
| translate | 96.42 / 101.53 | 79.64 / 84.69 |
| rotate | 98.04 / 102.62 | 81.98 / 86.27 |
| scale | 99.98 / 110.82 | 77.86 / 86.39 |
| animated | 99.49 / 105.91 | 81.71 / 87.46 |
| AO-on translate | 115.05 / 122.42 | 108.68 / 129.22 |
| AO-on rotate | 120.37 / 125.03 | 107.87 / 112.81 |
| AO-on scale | 116.28 / 133.08 | 109.10 / 118.52 |
| AO-on animated | 121.09 / 129.49 | 106.23 / 109.91 |

The improvement is modest but measured and exact: about 16–22% on object
transforms in the original fixture, 6–12% on AO-on transform p50 from faster
exact rebuild. The stationary/camera path is not claimed improved; shared CPU
work creates run-to-run variation. Peak process footprint remains ~1.87GB.
Remaining dominant cost is the exact secondary BVH actual-record sort (~17–18ms)
and packet re-serialization/upload. A future local instance acceleration must
establish stable nearest-hit identity and traversal-independent AO semantics
before reusing secondary/AO topology. Do not enable the rejected wider refit.

Targeted qualification on the retained renderer change: seven direct native
GPU regressions passed (dense shadows, textured opaque custom caster and
alpha exclusion, geometry AO, off-camera geometry reflection, textured ray
hit, closed/mapped dielectric refraction, and native adaptive mixed-2D
projection). Seven host unit regressions passed (bounded refit containment,
refit isolation from final and AO modes, cached/duplicate face permutation,
qualified packet atlas bounds, and reflection material identity). These
results are model-free and are not an independent live artist UI test.
