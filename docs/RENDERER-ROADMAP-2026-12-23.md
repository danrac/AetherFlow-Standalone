# Native scene renderer: foundation and physically based lighting roadmap

This is an evidence-based development plan, not a claim of support for full path tracing. Preserve the editable layer/timeline model, node-material bindings, linear premultiplied image semantics, camera/preview, current 2D compositing and volume caches. Continue on the consolidated integration branch; the artist's running Review 3 is not replaced until separately approved.

## Current native capability audit

| Capability | Implemented or exposed now | Gap / qualification |
|---|---|---|
| Geometry/camera | Custom OBJ/primitive/extruded text; UVs/imported normals, transforms and keyframes, native camera/projection/Pilot. CPU plans geometry and GPU tile rasterization in WGSL (Metal through wgpu, backend abstraction). | Near-plane crossing rejects entire existing triangle rather than clipping; original furniture floor vanishes. 65,536 raster triangle cap; exact atlas indexing ≤16,777,216 texels; device/resource limits (8192 max axis, 16.78M canvas pixels, 1GiB transient reservation). Windows GPU execution must be separately qualified. |
| Material response | Conventional Blinn-Phong option; physically based GGX metallic/roughness/Fresnel/IOR; independent mapped albedo/normal/roughness/metallic/occlusion/height; emission, UV transforms, text regions, editable material UI | Direct BRDF is not a full light transport solution. Prior strict material GPU parity fixed in d77c15c. Generated or scanned albedo may contain baked lighting; de-lighting/texture authoring are separate. |
| Scene lighting | Up to 8 directional/point lights, color/intensity, point falloff, bias/softness and 1/4/8/16 shadow samples; GPU and CPU oracle tests for hard/soft opaque shadows. | No physically sampled rectangle/disk/mesh area emitter, spot-light model, physical units/exposure contract. Softness is approximate source angle/radius. |
| Shadow casting/receiving | Material-shaded objects receive direct-light attenuation; untextured opaque geometry cast tested; alpha-aware direct photo planes cast/receive tested. Colored transmissive untextured geometry attenuates light. | Existing textured geometry exclusion caused zero shadow response for 3 real RGB-textured OBJ props. Foundation patch admits raw decoder-proven opaque still base maps to the opaque transport, preserves conservative alpha/video/workflow treatment. Existing GPU tree-based triangle visibility, but packed counts cap opaque shadow tris at 65,535 and untextured transmissive at 4,096. General alpha-UV and layer-mask caster transport and artist cast/receive controls need added. |
| IBL + reflection | Linear lat-long environment source, diffuse 9-coefficient spherical harmonics, mip-chain environment reflections controlled by roughness/intensity/yaw; editable material/light controls. | Reflection cannot see other scene objects or off-camera geometry. No real parallax-local probes/ray hit surface sampling and secondary reflection bounces. |
| Transmission/refraction | Surface IOR/transmission; current screen-space displaced sample of previously composited background outside this 3D group and environment fallback. Colored transparent direct shadows approximate attenuation. | No same-group secondary refraction, thickness/entry/exit Snell tracing or absorption, no actual refracted light onto receiver, no caustics. Same-group layered alpha still limited. |
| Ambient/indirect | Ambient scalar, authored occlusion map, SH diffuse environment, direct emission appearance. | No geometry-derived ambient occlusion, diffuse bounce, emissive geometry lighting, scene GI or path-traced final renderer. |
| Atmosphere | Existing GPU particles and density simulation/volume raymarch, self shadows, blockers/shafts, separate caches and editable instances. | Surface↔volume transport must be unified and tested: receive scene lighting, volume attenuates direct/secondary rays, cast realistic shadows onto solid receiver; existing volume-to-solid behavior not qualified. |
| Color/depth | Linear float compositor, export/display transfer and exposure/effect controls, data maps independent of color. | Dedicated selectable scene exposure + filmic display transform, thermal/variance convergence and advanced physically based camera controls need explicit end-to-end color contract. Do not bake display transforms into scene linear buffers. |

## Phase 1: geometry/visibility foundation (active)

1. Preserve original actual furniture failure unchanged. Confirm direct RGB textured OBJ casting and receiving on a controlled small fixture; alpha-capable textures not promoted to opaque. Re-run dense GPU shadow CPU parity and photo-plane alpha regression. Demonstrate unchanged textures, geometry/camera and alpha for shadow on/off; require visible receiver darkening on same fixture. If floor geometry unavailable due clipping, explicitly separate tiled receiver diagnostic from general near clipping fix.
2. General camera-near plane polygon clipping: use affine edge interpolation of camera/world position, normals, UVs and source coordinates before perspective division, triangulate clipped polygon without changing the existing fully-visible path. Keep caster world geometry independent of view. Establish deterministic CPU/GPU coverage and texture continuity for moving camera crossing a large floor/mesh triangle; compare against tessellated reference. GPU-displaced geometry must be clipped after displacement, not faked. Preserve 2D precomp, scene output alpha, shadow catcher, material/parallax regressions.
3. Replace packed counts and f32 atlas offset dependence with bounded typed storage records (u32 indexing), retain shared native scene acceleration. Existing GPU shadow tree is an initial implementation, not a generalized ray-query engine. Design reusable per-mesh BLAS + instance TLAS, cached static geometry and animated transform refit. Confirm >65k and then 100k/500k/1M triangle multi-mesh scenes within measured memory and frame budget on M4, not arbitrary cap widening; GL/DX/Metal backend validation separate. Measure near clips, visible surface/triangle counts, memory, cold/warm GPU time and preview/final frame parity. Preserve graceful budget rejection and no silent CPU fallback.
4. Add explicit cast/receive flags and reliable per-hit material opacity semantics (UV-aware cutout/alpha masking, no opaque shadow in holes). Test imported textured furniture and thin opaque/alpha glass, reflected visible geometry versus shadow-only assets and contact at all camera samples. Geometry/display visibility must be distinct from cast/receive. Improve shadow bias calibration and contact shadows without baking a fixed vignette. Use measured opaque/alpha masks and CPU oracle, not just shape-review descriptions.

## Phase 2: physically useful light rig and preview

- Add directional/point/spot plus rectangle/disk area emitter with position/orientation, inverse-square radiometric behavior and bounded shadow sampling. Keep existing legacy lights rendering unchanged in legacy mode. Benchmark analytic inverse-square falloff, penumbra growth with blocker elevation/source size and identical 2D output.
- Integrate HDRI specular prefilter and local probes or actual scene ray hits; explicit real-time geometry AO/contact (short-range acceleration), preserve separate material AO. Validate neutral sphere/gray card and colored Cornell-box direct-only controls; shadows near contact read without excessive ambient flattening. Expose camera exposure and optional filmic display mapping on output only, preserve linear HDR EXR peaks and premultiplied alpha.

## Phase 3: geometry reflections, transmission and secondary light

- Use common acceleration plus hit/material/UV pipeline; reflection rays must see scene meshes including offscreen objects; roughness-aware sampling, Fresnel/specular energy accounting, self-intersection bias and temporal accumulation. Mirror planar scene fixture with object behind camera visible only in mirror, moving camera/roughness sequence, preserve alpha and no offscreen clipping artifact. Preview may use bounded number of rays/probes, final higher samples; no environment-only substitute silently labeled real reflection.
- Dielectric entry/exit refraction via Snell law and total internal reflection, thickness/absorption (Beer–Lambert), rough transmission, correct render ordering/depth. Transparent nested solid and colored glass checkerboard benchmark against analytical angles and reference render. Refracted light striking receivers and caustics are a later higher-quality integration, not equivalent to tinted shadow or background warp; validate physically coherent optical caustic only after reflection/transmission.
- Integrate indirect irradiance/bounce (initially cached probes/one bounce or ray-traced diffuse) and emission; verify black-room/unlit, white diffuse, colored Cornell-box bounce physically and separately. Prevent double-counting environment/direct/indirect. Test surface↔volume attenuation, self shadows and cast shadows with known density and light path lengths; preserve disk cache invalidation contracts.

## Phase 4: higher-quality final renderer and cross-platform qualification

Separate fast production preview (primary visibility rasterization + bounded ray queries, temporal accumulation or probes) from a final rendering tier (higher samples, adaptive sampling/denoise, true multi-bounce transport when qualified). Same scene definition/materials, camera and color semantics. Avoid forcing all timeline interaction through path tracing. Measure temporal convergence/no flicker, switching resolution/quality, deterministic seeded output, cancel/progress, memory and save/reopen. Use actual M4 device and Windows/NVIDIA when available. Model generation is independent from renderer construction or proof. Keep a frozen benchmark family (textured imported props, large room with clipping, mirror/offscreen geometry, transparent dielectric/caustic, colored bounce, atmosphere, 2D composite). Record independent native render evidence, known unsupported routes, and performance before promotion of feature tiers.

### Adaptive interactive quality and measured M4 acceptance

Use a frame-time controller rather than one always-expensive mode: target 24/30 fps for a low-cost viewport tier where achievable (41.7/33.3 ms frame budget; report actual p50/p95 and missed budget). Preserve interactive camera response through dynamic resolution and explicit per-mesh screen-error LOD while dragging; increase ray/volume/AA sampling and resolution progressively once camera/editor settles. Reproject valid temporal history with depth/normal/object-motion disocclusion rejection; reset history on scene/material/light/simulation changes. Quality floor must preserve object silhouettes, contact and readable text; visibly label adaptive resolution/approximate lighting so an artist can lock a fixed tier. Track cold/warm build/refit, per-pass GPU time, memory high-water, cache/readback, input latency and frame-time variance for small actor scene, full room geometry, animated camera, glass/reflection and atmosphere. Qualify 1/2/4/8 preview divisors and full deterministic export (fixed seeds, no history-dependent final frame). Start with actual M4 32GB profiling, budget-linked quality reductions and repeatable regression thresholds, not a claim every scene meets fps. Keep raster plus secondary-ray hybrid optional, scene-linear/alpha interoperable with 2D precomp and effects. Use common wgpu/WGSL scene records and backend capability admission: Metal current verified; Vulkan and DX12 on compatible native hosts, WebGPU where capability/resource constraints truly support it. Never silently swap paths or advertise unsupported GPU devices as qualified.

### Independent composition and render quality controls (required)

Add a versioned, editable per-composition scene-render settings record, separate preview and final overrides, with explicit independent toggles for direct shadows, geometry AO, scene reflections, transmission/refraction, indirect/bounce, and caustics only once physically implemented. Existing material/light settings remain independent and continue to govern local response; composition toggles are master admission guards, not destructive edits to artist parameters. Persist/Undo/Redo, enforce supported quality options by backend, optionally animate appropriate exposure/intensity/material parameters rather than arbitrary mode jumps. Legacy documents preserve original render behavior (new advanced features disabled unless explicitly opted in); UI must distinguish off from unavailable/not implemented, never pretend a checkbox does something unsupported. Individual pass/sample/resolution/LOD/cache/denoise limits belong in both Preview and Final profiles. Off must prevent its ray/pass setup and cost, not merely zero its color after work. Test each independent toggle on a fixed actual room, including off→on→off identical baseline pixels, unchanged unrelated passes/alpha, saved profile reopen/undo and GPU timing/counter evidence. User can select fast raster-only or incrementally enable physically based transport and lock export quality.

### Geometry v2 specific migration analysis

The pre-table resident packet stored 72 vec4 words per visible triangle (1,152 bytes), duplicating world points, normals, UVs, material parameters, all light records and environment harmonics. At 65,536 triangles that is ~75.5 MB of triangle metadata alone; a million-triangle scene would need 1.152 GB before bins, textures, BVH or output, already larger than the application's 1GiB transient budget. The 16×16 raster bin planner independently caps references at 2,097,152. `gpu_scene::pack_opaque_bvh` is real pre-order stackless BVH (8-triangle leaves); small scenes below 4,096 casters use linear traversal, large ones rebuild/reorder flattened caster triangles and pack the tree every frame. `data[7]` multiplexes 16-bit opaque and 13-bit transparent count plus flags, so simply increasing constants would corrupt transport. The v2 target is separate typed geometry/index buffers, shared material/light/environment records, per-instance BLAS references, TLAS refit and explicitly checked u32 offsets, plus bounded adaptive bin/LOD planning. Measure resident bytes/triangle and scene upload/cold/warm refit; the first migration gate is a frozen ordinary-scene output pixel match and reduced metadata transfer, before lifting mesh counts. Existing alpha-photo shadow record currently has fixed quad UV correspondence; arbitrary per-hit textured mesh opacity needs explicit UV, mapping and material ID in the new ray-query representation. This is why the immediate opaque RGB fix doesn't falsely enable alpha-mesh shadow transport.

### Phase 1 verified checkpoint

- Imported RGB custom OBJ caster: 6,120 receiver pixels visibly darkened after shadow toggle; corresponding alpha-capable texture is *not* promoted to opaque (zero opaque-shadow delta). Preserve alpha-aware direct photo support and conservatively defer arbitrary alpha-textured mesh caster until ray-hit UV path.
- Original 57,300-triangle furniture scene: before patch zero shadow delta. Opaque caster fix alone 4,339 changed/1,331 visibly darkened while giant floor still clipped; tiled same-footprint receiver diagnostic produced 18,076 changed/15,068 visibly darkened. Generic near plane clipping now renders the original untiled 2400×2400 floor, original props/texture transforms and camera unchanged: 18,078 changed/15,070 visibly darkened; all alpha samples unchanged. Shadow-off original versus 64-tile same plane comparison has zero differing pixels beyond 0.01 linear intensity. The affine clipping helper test verifies winding, UVs, interpolation, identity in-front, discarded behind and one/two triangle cases. Legacy GPU-only dynamic displacement still uses conservative margin; no claim of complete clipping of not-yet-materialized displacement.
- Saved actual project rendered through the native CLI at five original camera samples, including first/middle/last. Every frame retained visible floor and full opaque alpha; middle reopened frame exactly matched direct native test image pixels. Actual visual comparison proves direct shadows/contact only; quality remains plain direct light, not physically traced complete lighting.
- Focused native compatibility regressions after both fixes: alpha photo plane, dense directional and point soft shadow CPU/Metal oracle, unchanged two strict material-node comparisons, displaced smooth caster, separated-group/background transmission, unlit alpha/source plane and unlit solid, affine clipping/perspective unit tests all passed. Existing test thresholds and budgets unchanged. Evidence held outside tracked source; original project/app unchanged.

### Render Engine Properties migration (in development)

Composition properties and Advanced settings share the same UI and native
document transaction. The optional versioned composition field
`renderEngine` stores two independent sets of pass flags (Preview and Final).
All default to true and are omitted from legacy serialization. This preserves
individual per-light/material settings and legacy pixel output. Disabling
direct lights disables the authored direct contribution (not ambient and IBL);
disabling direct shadows prevents caster collection entirely. Environment
diffuse projection and environment-map reflection preparation are independently
gated. Disabling surface transmission makes the effective rendering material
opaque in its transmission term but preserves ordinary alpha. The source
material itself is not changed. These controls operate on native surface
rendering: volume simulation/scattering and effect-specific shadow controls
continue to use their authored settings. Preview/final cache domains differ
when the configured profiles differ.

Geometry AO, scene-geometry reflections, traced dielectric refraction,
indirect/bounce lighting and caustics remain explicitly unavailable until
native render tests qualify them. The existing background transmission and
environment-map reflections are not those capabilities.

### Shared transient packet tables (implementation)

The initial packed-scene migration interns exact immutable attributes by IEEE
float bits, independent of material name or object identity. A 112-word
(448-byte) geometry record holds two integer pointers and all per-face
projection/normal/UV/tangent/perspective/other varying data. Ten material and
texture records and 35 light/environment records move into separately typed
tables. This does not alter authored assets or the shader BRDF. The shader
resolves legacy semantic slots from the typed records and the diagnostic trace
reads the same values. A 4-word local section header records triangle and
table counts; texture, shadow, BVH and background sections retain their
existing offsets and semantics. Extremely heterogeneous records remain valid,
with measured table cost, not a promised compression ratio.

This improves GPU storage/bandwidth, not the existing source mesh import,
CPU-side triangle packet or acceleration structure limits. Next, preserve
source indexed topology and instance transforms as reusable geometry;
BLAS/TLAS can then be built/refit on those records and eliminate redundant
flattening. Rays for geometry AO and subsequent reflection queries should
reuse bounded scene acceleration, while maintaining independent user
switches and material/visibility contracts. Actual scene reflection hit
shading will require a typed hit geometry/material/UV binding, not merely
the direct-shadow boolean hit API.

Measured on the exact saved 57,303-visible-triangle furniture room: legacy
66,013,056 bytes of triangle records; shared packet (including typed tables)
25,672,960 bytes, a 40,340,096-byte / 61.109% reduction. All four native
shadow/preview/final output PNGs are byte-identical to the previous renderer.
Synthetic 1,000-triangle fixture with four materials and two lighting records
reconstructs all 72 legacy semantic slots bit-exactly, reducing 1,152,000 to
449,776 bytes (60.96%). These are scene packet bytes, not total VRAM or a claim
that the whole room now renders at interactive frame rates.

### Opaque geometry AO and next ray-query contract

The finite-radius geometry AO implementation uses unprojected world
triangles from the existing opaque collector/BVH, even with all direct lights
and direct shadows disabled. A deterministic cosine-weighted hemisphere
(4/8/16/32 rays, radius in scene units, separate Preview/Final selection)
multiplies ambient and diffuse environment terms, not direct or environment
specular terms. It is disabled by default for legacy scenes. The initial
eligibility is deliberately the current conservative opaque caster contract:
solid geometry and verified opaque RGB mesh maps, not arbitrary alpha images,
transmissive surfaces or procedural silhouettes. It is not full global
illumination. The existing geometry cap still applies. The bounded native AO milestone passed off/on, contact-radius, serialization,
Undo/Redo and prior strict GPU regressions. It remains an early quality tier,
not production GI.

For scene reflections, raster packets alone are insufficient because they
exclude off-screen and near-clipped geometry. Refactor unprojected collector
records into a typed ray-scene table preserving instance/source face identity,
world or local points, UVs/normals, material reference and separate light,
AO, reflection visibility flags. Build a deterministic BVH over face indices
(not destructively sorting geometry away from material IDs). Reuse this in
direct and AO queries and extend nearest-hit traversal to return distance,
barycentric coordinates, triangle/material ID. The first honest reflection
tier is single bounce on an opaque mirror, nearest real object color/shading
with no recursive bounce, explicit limitations for unsupported alpha and
transmission. Test moving a second object, including outside camera view,
nearest-hit occlusion, independent environment/scene reflection switches,
Undo/reopen, no effects on alpha and pixel parity when disabled. Subsequent
rough specular rays and mapped materials follow; dielectric traced refraction
requires entry/exit and transmittance, then indirect light and caustics are
separate milestones. Maintain legacy raster path and bounded Metal/wgpu
preview; only qualify quality/performance limits with measured frame times.


AO validation on M4: initial deterministic directions and inward-facing
surface normals produced near-global self-shadowing and geometric spokes.
The validated implementation uses oriented visible geometric normals, nearest
intersection distance with smooth quadratic falloff, and deterministic
world-cell angular rotation to reduce structured banding. Small native
256×144 test: 7,661 nearby receiver pixels darkened, zero changed farfield,
alpha exact, warm approximately 10–12 ms; CPU independent triangle traversal
max delta 1.073e-6, mean 2.147e-8. Real saved 57k source-triangle furniture
scene: 4-ray quarter Preview darkens 1,671 pixels, 16-ray 960×540 Final
darkens 28,708; alpha exact. AO OFF final PNG is byte-identical to the
pre-AO shared packet renderer. Full Final approximately 1.93 s vs 1.49 s off
including CPU planning/readback in the unoptimized build. Interactive
performance on this dense scene is not yet qualified; low-radius/sample
options are explicit. Texture-aware alpha occlusion and temporal convergence
remain future work.

### Sharp scene reflection: initial material-aware ray-query implementation

The first scene-reflection tier is a separate Preview/Final pass, off by
default, and applies to opaque sharp receivers with roughness at most 0.15.
It builds unprojected world-space ray triangles before camera clipping,
associates each with an opaque hit material, and uses the same generic
stackless BVH builder without losing material associations during sorting.
An integer section pointer in the typed raster header addresses the
transient ray geometry; disabled reflection allocates no ray section.
The closest-hit query uses actual world triangles, including objects outside
camera view. Supported hit radiance is diffuse/emissive with native direct
lights, direct shadow transport, ambient and environment diffuse light.
Fresnel/specular response on the visible receiver weights the hit radiance;
a hit replaces, rather than adds on top of, environment reflection. Unknown
mapped hit material stops the ray from seeing farther geometry and uses
the existing environment fallback. This is a bounded sharp single-bounce
surface tier in the same 3D group, not rough glossy, texture-aware secondary
shading, traced dielectric transmission, recursive reflection, or GI.

This first implementation still uses a separate ray-geometry record section
when reflections and shadows/AO are enabled together; it is a step toward
common indexed geometry and per-instance BLAS/TLAS, not the finished shared
acceleration architecture. Native acceptance includes an untextured colored
object completely outside camera view, its mirror reflection and movement,
master pass independence from environment maps, nearest-hit material ID,
alpha, save/reopen, Undo and strict independent CPU reference.

Native qualification: a completely off-camera red cube produces 1,430
reflected pixels on the mirror, centered at (205.6,71.5); moving that actual
object moves its reflection, while turning the pass off restores exact
pixels despite off-screen object motion. CPU nearest-hit reference max delta
0; alpha, preview/final profiles, Undo and reopen all pass. Separate native
640×360 mirror/sphere demo changes 1,159 reflected pixels, with an editable
saved project; ~60–96 ms warm on the introductory scene (unoptimized build,
not a realtime dense-scene guarantee). All 14 packet tests, native AO CPU
max 1.073e-6, native transmission/environment, directional/point direct
shadow oracle and RGB/alpha caster regressions pass. Next immediate extension
is retaining triangle barycentrics/UV and shared texture-atlas bindings for
real textured mesh hits, then roughness-dependent rays and temporal/adaptive
quality.

Texture hit extension: the native main packet now captures the actual
pre-clip world faces with OBJ UVs, texture atlas offset and authored
mapping. The same resident base image is sampled at world-ray hit
barycentrics with its existing bilinear/addressing rules. Supported direct
RGB opaque mesh maps do not need a second GPU decode/upload. The independent
CPU renderer explicitly gathers a complete ray geometry/texture set before
layer-by-layer shading; an initial CPU mismatch was caused by a later layer
not yet being in its ray scene, rather than a tolerance issue. The corrected
off-camera two-color RGB mesh produced 2,265 red and 2,257 cyan reflected
pixels, CPU max delta 4.567e-6, alpha exact. Untextured reflection, geometry
AO, direct RGB/alpha shadow, packet and transmission regressions remain
passing. Reflected textures use mip 0 in this sharp first tier; texture-aware
secondary normal/roughness/metallic data maps and rough-ray footprint
filtering are not yet implemented. Ray-enabled displacement uses the actual
materialized geometry path rather than the legacy GPU-only displacement
packet whose unprojected ray positions could otherwise disagree.

### Rough scene reflections and material response

Opaque PBR receivers now integrate the same GGX distribution/separable Smith
masking and Schlick Fresnel used by the local BRDF, with visible-normal
importance sampling. For a sampled outgoing reflection ray, the BRDF/pdf
ratio simplifies to F(VoH) × G1(NoL) (bounded per-ray specular energy for
physically bounded reflectance; invalid/back-facing directions contribute
zero). The actual receiver's sampled normal, roughness, metallic, base
color and IOR determine ray direction/energy; no post-image blur. The actual
secondary hit uses its own PBR or conventional BSDF for direct light,
ambient/diffuse IBL and emission (one bounce, no recursive specular).
Environment maps remain separate on misses; when no real hit participates
retain the established environment fallback. Ideal sharp metal and legacy
conventional sharp reflection retain deterministic single-ray paths.

Separately selected Preview and Final sample counts are 4, 8, 16, 32 with
optional 64/128/256 Final references. Artist dielectric Reflectivity (F0)
is an exact inverse of existing IOR, not an independent intensity hack;
metal reflectance is spectral base color. CPU GGX energy fixture: mean
angular displacement 0.00071 polished vs 0.2631 rough; rough metal red
integrated specular 0.635 vs IOR1.5 dielectric 0.0306 vs IOR2.1 0.0963;
metallic diffuse is zero. Native imported RGB texture proof: roughness
0.42 broadens actual reflectance into 14,454 pixels outside the polished
footprint; peak 0.7016→0.1235; IOR1.5 0.03118 vs IOR2 0.08662 with
polished metal 0.7016. Mapped roughness spread 14,527; mapped normal moves
centroid 204.5→223.0; mapped metallic zero gives dielectric peak 0.03118.
CPU rough sampled mean 1.624e-7 (max 0.01785 isolated sample boundary),
sharp textured max 4.567e-6. Preview 4/32 rays change output independently
of Final. 32→256 raw ray grain proxy 389.30→89.21; this is a high-cost
reference, not a denoiser. Low-cost guided specular-only variance reduction
is the next artist-quality milestone. Secondary data/normal/metallic maps,
rough ray-footprint mip selection, actual diffuse bounce and dielectric ray
transport remain separate unqualified features.

### Guided rough-reflection sampling (native GPU)

Optional independent Preview/Final reflection denoise is default off and
operates on the sampled scene-specular residual only, not the final
composite. The same opaque winner is tagged with depth, geometric normal,
material/instance identity, effective roughness and estimated ray variance.
A bounded 3×3 (moderately rough) or 5×5 (rough) kernel rejects incompatible
guides and weights compatible radiance by estimator variance. Sharp,
mixed-coverage, transparent, transmitting, and otherwise ineligible pixels
retain their original output. The exact base lighting, direct shadow
contribution and alpha are not filtered. Two extra 16-byte-per-pixel
buffers are admitted only when enabled, and the disabled route binds two
dummy 16-byte buffers. The output kernel shares the normal GPU resident
texture copy; no whole-composite blur or extra CPU readback. The CPU
reference remains the independent raw BRDF estimator, not a second
denoiser. Temporal history/reprojection is not implemented.

Native 256×144 UV-textured reflection fixture (same geometry/material,
same native render path): 8 raw adjacent chroma variation 865.50 → 117.80
guided (−86.4%); raw32 389.30; raw256 89.21. Sum error versus raw256
1622.83 → 423.87 (−73.9%), reflected energy 2563.99 → 2559.07
(reference 2571.32), measured warm 8.19 ms each in this fixture.
Alpha, polished path, and reflection-disabled outputs remain exact.
Separate 640×360 native mirror fixture raw8 81.19 ms, guided8 82.27 ms,
raw32 129.84 ms, raw256 482.07 ms; crop error against raw256 0.003052
→ 0.000881 guided8, raw32 0.001219. Timing includes native readback
and is fixture/hardware dependent, not a realtime guarantee.
Native transmission and environment oracle, prior sharp geometry and
geometry AO, RGB versus alpha mesh shadows, dense direct/point shadow
CPU/GPU checks all pass; narrow/wide scrollable Render Engine inspector
also passes. True reflective dielectric transport, temporal accumulation,
rough mip footprint, secondary material maps and indirect transport
remain separate milestones.

### True scene refraction — first bounded closed dielectric tier

New independent Preview/Final `sceneRefraction` pass is default off.
The existing background/environment transmission switch retains its old
meaning; a qualifying native closed dielectric may enable traced
transmission even when legacy background transmission is off. Nonqualifying
surfaces retain their old route. First admission is unmapped, unmodified,
opaque-coverage native cube/sphere/cylinder, enabled metallic-roughness
dielectric (metallic zero) with positive transmission. No imported-medium
topology assumption or flat plane pretending to be a physical volume.
A nonzero per-instance shell ID travels with actual unprojected faces
through the shared BVH. Existing ordinary secondary rays preserve their
opaque-hit set. The camera ray refracts at the actual front face, finds the
same shell's nearest second interface, applies Snell and exact unpolarized
Fresnel, then shades its real opaque/UV-textured secondary geometry hit.
Up to three internal boundary intersections allow total internal reflection
or partial internal Fresnel paths. Missing scene radiance can use enabled
environment radiance, never a hidden screen-space replacement. The current
material's transmission blends this physical path with the direct surface
response. Geometry and alpha compositing retain established behavior.

Explicit limitations: camera outside one simple known closed dielectric,
no overlapping or nested refractive media, no rough transmission lobe,
spectral dispersion, absorption distance/Beer–Lambert tinting, refracted
light transport/caustics, or diffuse indirect bounce. Geometry supplies
interfaces, not a screen distortion hack. Near-zero thickness and unknown
topology are beyond this initial qualification. Optical interface Fresnel
is integral to this refraction pass; independent general opaque-scene
reflection setting is not required.

The native 256×144 rotated-cube test, legacy background transmission off:
glass ROI red/cyan 0/0 when refraction disabled, 1,216/3,584 when enabled.
IOR 1.0 versus 1.5 materially displaces 1,760 ROI pixels. CPU oracle
max delta 1.04e-5, mean 2.13e-7 on initial geometric-normal implementation;
alpha exact, Preview/Final independent, reopen/Undo verified. Independent
Snell/Fresnel/TIR analytic checks and original native transmission,
environment, reflection and denoise, AO, opaque/alpha mesh shadow, and
narrow/wide composition controls passed. The artist fixture uses native
glass sphere, actual RGB texture and separate opaque object behind it.

Smooth entry/exit refinement uses the native primitive's authored corner
normals. Octahedral packed normals occupy the existing three position
padding words in the ray record, no stride growth. Exit normals are
interpolated at the actual hit barycentrics, with geometric origin offsets
and consistent hemisphere guards. Verified cube CPU max 1.31e-5 / mean
2.12e-7 after refinement; 32-segment smooth sphere affects 17,029 pixels
versus faceted and CPU/GPU mean difference 1.25e-5, alpha exact. Native
720×480 actual sphere and colored studio mesh/object with off-camera light
wall show continuous bent/inverted lines rather than faceted artifacts;
smooth IOR1.5 184ms vs faceted 179ms in that readback-inclusive fixture
(no realtime claim). Art fixture and strict test kept separate.

### Artist-authored procedural shader texture backlog

Provide reusable native material node outputs (not a flat 2D bake
substitute): Noise, Grid, Tile/Checker, Voronoi; explicit UV, object and
world-coordinate domains; scale, offset, seed, octave/detail, tile repeat,
grout width, variation and deterministic GPU evaluation. Compose the
same typed scalar/vector/color output into color, roughness, metallic,
height and normal-conversion inputs, with non-destructive material graph
editing, Shader/Properties and render preview parity and legacy projects
unchanged. Acceptance: fixed-seed CPU/GPU parity, camera-independent
UV/object/world placement, actual normal/height disruption of reflection
and light, texture/material reuse, and editable reopen/Undo. Mapped
closed-glass entry and exit perturbation (including real scratch map
normals) is separate from the existing smooth dielectric admission;
the present traced path deliberately rejects mapped media until qualified.

### Adaptive 3D viewport request scheduling

The historical Auto/Manual toolbar was removed after Review21 artist
acceptance of responsive adaptive camera motion. Full/Half/Quarter
selects maximum idle quality (default Full); legacy false preferences
are ignored. Eligible interactive 3D uses Quarter, 1 AA sample, at most 4 reflection/AO
rays and 1 soft-shadow sample while the camera pose, editor/pilot
navigation, time, zoom, playback, scrub, transform or document revision
is moving. After 180ms motion-free and the current proxy is actually
presented, asynchronously request Half (4 AA / 8 rays / 4 shadow
samples) when Full is the cap, then authored quality. Actual source
preview render is a private document copy, not edits to authored
composition settings or Final settings. Timer-driven idle progression
uses existing repaint and async render worker; the stage and pose are
part of scope/epoch and resident render identity. A new demand cancels
superseded queued/in-flight refinement and does not publish older pose
results; during transport the established labelled non-editable
last-completed-frame hold remains possible to avoid starvation.
Keep the last valid texture displayed through refinement; a failed
refine keeps the previous preview. The authored RAM cache accepts only
authored-quality images, is not purged by quality stages or editor-camera
movement, and real display-size invalidation is deferred until parked
authored resolution. Explicit RAM-fill/play and manual modes preserve
existing authored behavior. Draft 3D transform previews use the same
actual Preview scene-settings domain and proxy budget.

Real native Studio request evaluation (Apple M4, readback-inclusive
single samples, not a realtime claim): simple 640×360 native geometry
Quarter 160×90 28.14ms, Half 320×180 34.29ms, authored 640×360 55.52ms.
Dense ~57,300 triangle furniture fixture Quarter 240×135 1.847s, Half
480×270 2.157s, authored 960×540 2.486s. Dense is emphatically not
interactive-rate; CPU geometry/packet and BVH preparation must be
cached/accelerated before claiming that. Actual native full-quality
preview equals authored preview pixel-for-pixel; final render before
and after also exact, cache retention, document and preference
roundtrip verified. Studio request regression exercises editor orbit,
reverse stale-result rejection, current-state refinement, old-frame
hold and explicit authored RAM fallback; separate Pilot transport regression tests
play/pause frames and parked refinement without changing the document.

### Scratch normal maps on traced closed dielectrics

Qualified closed native dielectric solids now admit actual tangent-space
normal and local roughness maps (including their existing Normal/Roughness
texture recipes). True refraction applies the numeric normal at the actual
raster entry point and actual ray-hit exit barycentrics. Exit uses the
authored smooth/geometric boundary normal, world geometry and transformed
UV tangent/bitangent handedness; material normal data is carried in the
otherwise unused secondary texture slots of the dielectric ray record,
reusing its native atlas and CPU texture without duplicate upload or
larger ray stride. Coverage, mapping scale/offset/rotation and mirrored
handedness match material sampling. Uncovered/degenerate tangent cases
retain the original normal. Geometric offsets and hemisphere guards
remain in force. Secondary normal samples currently use mip0. Local
roughness affects surface highlights, not a sampled rough transmission
lobe; displaced, metallic-mapped, open/imported and nested media remain
unqualified, as do optical absorption and actual light caustics.

Strict native same-scene rotated cube with 100% transmission, actual RGB
target and deterministic normal/roughness scratch data: 448 ROI pixels
changed versus clear surface, 1,236 red and 3,550 cyan actual hit pixels
retained (off traced route loses those hits). CPU/GPU mean difference
2.45e-6, alpha identical, save/reopen identical. Independent analytic
exit-only normal test holds entry normal, shell geometry and target
fixed; changing the actual exit map diverts a ray from a red opaque
target to cyan. Existing cube and smooth sphere native CPU oracles still
pass, and Snell/Fresnel/TIR unit checks pass. This is perturbed interface
transport, not a screen overlay or newly claimed rough BTDF.

### Native profiling baseline before geometry optimization

Dockable Window → Profiler explicit capture runs on the real preview
worker. Host stages are inclusive and overlap (do not sum them), numeric
observations expose sum/count/max, optional GPU timestamps are actual
pass-query results, not invented utilization; cache/job and process/OS
memory are separate from driver VRAM. Profiling disabled does not
allocate dynamic labels or add GPU waits. Native scene scopes separate
source mesh cache lookup, material/texture preparation, world geometry
and normals, visible projection/clipping, ray/caster collection, packet
validation and tile binning, material sharing, shadow/AO BVH, reflected
ray BVH, allocation/upload, encode/submit and completion. GPU raster
and denoise/output compute passes are timestamped separately.

Dense ~57,300-triangle source, native development build on M4: 28,638
source vertices, 57,303 raster triangle records, 57,302 opaque
shadow/AO and 57,302 reflection/refraction faces; two separately built
16,383-node BVHs. Source mesh lookup hit the existing immutable OBJ
cache, but derived per-frame geometry and ray packets still rebuild.
Warm Quarter output 1.833s native / 1.837s readback-inclusive, CPU
packet 1.469s inclusive, shared material/triangle records 504ms, two
BVHs ~201+200ms and bin validation131ms, visible camera projection/
clipping252ms, GPU raster60.2ms, GPU denoise/output0.47ms. Repeated
Quarter 1.824s native, packet1.461s, records500ms, BVHs202+196ms,
GPU raster62.5ms. Warm Full2.335s native; packet1.452s, GPU raster586ms.
Actual CPU metadata upload ~39.49MB, GPU atlas copy ~59.00MB per group.

**Measured caveat:** current Auto reduces preview output, AA and ray
budgets; this existing 3D fallback still rasterizes the full authored
960×540 target before box resampling (2,040 tiles even on Quarter).
Adaptive request/cancellation and quality isolation are real, but
full native reduced 3D raster admission is not yet implemented for
this route. Next after baseline review: opt-in effective reduced
native projection and safe mixed-composition fallback, record/byte
packing efficiency, and cached/reused world geometry and ray BVHs
with camera-only motion excluded from invalidation. Preserve authored
full render parity, actual raster dimensions/tile counters, offscreen
ray contributors, effects/alpha/2D compatibility, cache hit/miss and
scene edits/Undo/reopen. No hard-cap-only increase. Long-term immutable
indexed geometry, mesh-local BLAS plus top-level instance BVH/refit
and separate raster frustum/LOD are needed for much larger scenes.

### Native reduced proxy and packet/geometry reuse

Auto's eligible 3D route now projects onto the actual effective
raster extent (not an authored-size render followed by a downsample).
The disposable work document marker is transient and never changes
the final or manual authored settings. Unsupported active graph,
adjustment, motion blur, and special volume/rain paths retain a labeled
compatibility fallback. Native mixed 3D + inverted 2D overlay test
preserves transparency, actual alpha 0.55 and empty alpha 0, camera
motion, final bytes, and 920 to 60 raster tile reduction.

The actual 57,300-face furniture fixture warm Quarter now uses 135 tiles
(240x135), down from 2,040 (960x540). The packet shares material/light
tables using exact IEEE bit ranges and contiguous little-endian bytes.
The two-entry, worker-local, world-position acceleration cache excludes
camera inputs; preserves the actual legacy sort and tie order per
record type, rejects coincident-vertex ambiguous caches, and repacks
all fresh materials, UVs, textures and atlas addresses. Geometry
changes invalidate via exact ordered positions, and cache epoch clears
derived records. Retained max about 10.7 MB on the dense fixture; the
sum of two observations is not a live allocation. Cache hits cannot
reuse stale material references.

Native development build measurements on the same furniture and camera:
baseline warm Quarter 1,833 ms, repeated 1,824 ms, Full 2,335 ms; exact
packet/BVH cache warm Quarter 509 ms, repeated 532 ms, Full 1,153 ms.
Warm CPU packet scope drops ~1,469 to 194 ms, shared record scope
504 to 21 ms. Full comparison identical at every RGBA pixel; first
faster indexed-sort cache changed 23 RGB pixels by one LSB and was
rejected in favor of legacy actual-record tie-sort. Subsequent indexed
camera projection reuses projected vertices for unclipped faces,
clips new near-plane corners with the original arithmetic, borrows
material references, and reuses per-layer invariant lighting packet.
Warm Quarter 438 ms, repeated 438 ms, Full 1,018 ms; projection scope
249 to 184 ms. Full and Quarter images both pixel-identical to the
exact cache revision. These are not realtime rates; CPU packet,
projection, transfer and raster remain substantive.

Real live artist capture from Review4 (seven completed requests, four
Quarter/two Half/one Full) corroborated the original 2,040 tiles at
every quality setting and median Quarter scene wall 1,820 ms, CPU
packet 1,480 ms inclusive, material records 501 ms, shadow and ray
BVHs 206/200 ms, projection 253 ms. GPU timestamps were not opted in
for that capture; GPU host setup/wait 46 ms is not pure GPU time.
Process physical footprint 1.07–1.73 GB and system free+inactive estimate
14.4–15.3 GB showed no exhausted memory. The separate controlled dense
test used actual GPU pass measurements. The new geometry work is
still a bounded world-space cache; it is not a mesh-local BLAS/TLAS or
fully GPU-resident indexed scene. Next measure atlas transfer/residency,
world and camera packet costs, raster visibility and GPU projection
while retaining offscreen ray geometry.

### Independent GPU texture atlas and exact raster visibility

The resident scene compute now binds texture texels separately from
camera-dependent triangle/bin metadata, retaining exact immutable
source texture/offset identities using bounded weak references.
CPU segments are rewritten each render; a CPU segment that overlaps a
GPU segment forces the original recopy ordering. The original packed
diagnostic/CPU compatibility route still reads its inline atlas. Buffer
replacement, cache purge, changed source or layout and failed dispatch
invalidate the appropriate retained state. On the same dense fixture,
warm Quarter, Full and Quarter repeated copied zero GPU atlas bytes
instead of 59,002,880 bytes per dispatch, with every RGBA pixel
unchanged. Quarter measured 442–445ms and Full1,022ms: an important
transfer reduction but no demonstrated extra wall-time gain in this
fixture. Native textured-mesh regression verifies a transform changes
the actual image, warm zero GPU texture copy, fresh cold result exactly
matches, swapped source forces recopy and cold source match, and prior
CPU material oracle remains within its original limit.

Raster visibility conservatively skips only triangles whose exact
post-clip clamped raster bounds are empty. Legacy displacement keeps
its established conservative full-canvas bound. Offscreen world
caster/AO/ray geometry is collected before raster visibility; native
mirror test still sees 1,430 reflected red pixels from offscreen
geometry, all 24 ray faces retained, CPU oracle max1.79e-7, same Undo,
reopen and disabled pixels. Dense baseline has all major objects
visible: only one empty raster record removed, 57,302 world ray faces
retained, no pixel changes at Full or Quarter. The fixture shows no
meaningful extra performance gain from this particular camera angle.
Native exact furniture shadow regression remains 18,078 changed pixels
and 15,070 visibly darkened, near-clipped floor and tessellated
reference agree. Full GPU visibility/mesh-local acceleration and
distance-adaptive LOD are separate future work.

### Review5 live capture and next packet optimization

The signed Review5 live capture must not conflate redisplayed cached
frames with render latency. The first exported report contained 120
display-only records, all Full/frame0/revision23, with zero render
wall time and no host stages; 641 older detailed samples were evicted.
Median 1.168ms worker was display transfer only, not 3D raster speed.
The second exported report retained 90 completed requests, 89 pure
cached displays and exactly one actual Full render (frame0/rev34):
520.696ms total worker, 519.681ms render, 522.684ms request including
1.970ms queue; CPU packet201.065ms, camera project/clip/records187.703ms,
GPU completion host wait82.467ms (GPU timestamps disabled). Actual
2,040 native raster tiles, 57,300 source mesh faces, 28,642 indexed
projected vertices, 57,302 world ray faces; two BVH hits, independent
atlas hit and zero GPU texture-copy bytes despite planned 59,002,880
texture bytes. CPU metadata upload39.47MB. It confirms live optimized
paths; a single Full request is not an orbit performance median or a
Quarter comparison. Preserve both reports verbatim outside source.

The post-Review5 exact secondary-ray packet cache (bounded single
32.4MB key+packed records at this dense fixture) reuses camera-invariant
GPU ray geometry/material/UV/texture/normal fields, relocating only the
absolute tree pointer. All relevant authored values are compared by
exact bits; any change misses, and purge invalidates via epoch.
Native dense quarter394–402ms vs previous446–447ms, Full978ms; ray
geometry records ~70→22ms, inclusive packet ~194→147ms. Both Full and
Quarter RGBA images exactly match Review5 source revision. Exact
cache relocation, updated material and fresh cold data test passes
alongside 16 prior packet/ABI/budget tests. This next work is not in
the fixed signed Review5 app. Remaining costs still primarily CPU
projected triangle packet generation and report copying; no realtime
claim.

GPU native indexed projection is a separate architecture milestone,
not an isolated CPU-to-GPU readback. The existing CPU f64 projection
gives the strict near-plane and high/low perspective interpolation
guarantees that fixed previous near-depth ordering regressions. A
native compute route should start with resident indexed positions,
corner normals/UV and material/instance IDs, camera transform uniform,
near-plane clip up to two stable fragments per face, and conservative
raster bounds. Keep GPU output resident; a CPU readback of projected
vertices would retain the actual CPU packet-generation bottleneck.
GPU-produced bins must preserve triangle-ID ordering/exact tie
behavior, bound overflow, and retain offscreen ray/caster geometry.
First qualify preview-only admission against the established CPU
oracle on large-coordinate and near-plane fixtures, then expand the
supported graph/material routes. Authored Full/Final remain the
verified precise path until native equivalence is demonstrated.

### Indexed source/world cache and native GPU projection feasibility

With Review5 closed and no active model, two sequential frozen runs
per version (four warm Quarter and two Full samples) yielded median
Quarter398.86→360.42→343.62ms and Full987.56→962.30→928.84ms for
ray-packet→resident lit-face shade/camera precompute→indexed world
vertices. Projected record preparation187.26→145.96ms, world vertices
22.52→1.85ms, residual packet ~150ms and projected records ~148ms.
Every RGBA pixel matches across exact Full and Quarter frames.
Actual camera move changes 11,931 pixels while all six prepass/visible
source-world lookups hit, ray packet and GPU atlas hit. Actual armchair
move changes 6,049 pixels, precisely one indexed source-pose miss,
five hits, necessary ray/BVH misses, and purged cold output exactly
matches warm edited output. Cold first ~1.4s, camera-only340–341ms,
instance edit/rebuild845ms. Source cache bounded eight entries/32MiB,
weak immutable source identity plus exact evaluated object, 2D,
source-scale/modifier/parent transforms; camera excluded and height
refinement still evaluated downstream. No cap increase.

The feasibility projection shader now runs actual native compute with
28,800 resident indexed positions and 56,914 source faces, updating
only a 96-byte camera uniform. Stable two fragment slots per source
face, deterministic original winding and near-clip attribute weights,
conservative screen bounds. Five warm camera updates: median host
submit+completion1.182ms; actual GPU indexed vertex project median
0.019375ms, near clip/bounds0.369334ms. CPU-oracle 51,221 screen-visible
fragments, max screen coordinate error0.0000174 pixel, dense weight
delta zero; explicit small near-plane crossing 0/1/2-fragment fixtures
passed with strict error bounds. Diagnostic readback excluded from
dispatch timing. This kernel is test-only and does not yet replace
the production CPU packet preparation. Next consume its resident
fragment output in deterministic ordered GPU tile binning, then native
raster with shared corner/material attributes and bounded overflow
handling. Keep exact authored Final on CPU projection until full
precision parity and mixed-path admission are qualified.

The idle scheduler fix preserves exact resident source/view/frame/
quality/display dimensions: parked identical GPU display no request,
resize does request, camera/stage/revision/time changes do request.
Profiler schema2 retains actual work records and separately aggregates
pure source-reuse display-only requests by divisor. Actual native
preview worker plus 641 synthetic idle redisplays retains the real
render, zero evictions, separate count641 and clear resets; adaptive/
pilot/stale-scope/menu and exact parked guard tests pass. Review5 is
not replaced; live idle CPU validation is a next review candidate.

### Review6 live capture confirms real raster visibility and idle history

The signed Review6 artist capture (schema2, four completed actual
Full frames, zero evictions, zero aggregated display redisplays)
retained useful render records. Revisions1/2 had only two visible
raster triangles: 57,301 empty-bounds raster records skipped, 38/660
tile references, metadata13.51MB, worker154.23/160.77ms. All 57,302
world shadow/ray faces remained and caches hit. Revisions3/4 restored
the fully visible scene: 57,303/57,302 raster records, 73,004/73,422
references,39.47MB metadata, worker407.17/416.87ms (median412.02ms),
request616.29/489.49ms and queue209.11/72.60ms. Do not present the
mixed four-frame median283.97ms as dense fully visible performance;
the camera changed the number of raster records by four orders of
magnitude, even though world geometry was the same. All Full 960x540,
2,040 tiles; this capture says nothing about actual Quarter requests.

GPU queue interval is unsupported by this adapter, but separate pass
timestamps are enabled and valid: raster1.916/7.387/73.984/83.315ms,
denoise and copy0.308/0.769/0.484/0.509ms. Fully visible host projected
records149.8–150.4ms, packet152.3–152.8ms, shader raster about79ms;
CPU scene assembly remains dominant. All four six world indexed
vertex hits, exact secondary ray packet hit, shadow world BVH hit,
GPU atlas hit and zero repeated texture-copy bytes. Offscreen physical
contributors retained, consistent with native visibility design.

### Ordered-bin duplicate CPU record removal and resident bounds (native)
The explicitly requested transient adaptive proxy can omit CPU tile reference
headers and lists when exact integer count preflight proves sufficient GPU
capacity. The deliberately insufficient cap preserves complete CPU fallback;
an unexpected GPU-only overflow has a complete source-order scan fallback.
Native mixed alpha, camera, offscreen/near-clip and forced-cap tests remain
bit-identical; manual and Final ignore the diagnostic marker. 18 packet/unit
tests passed. The resident bounds/config/output buffers grow only when needed
and are included in working-set admission. On the same dense 57k-face Quarter
fixture, the median CPU-bin frame was 332.05 ms and the GPU-only resident-bin
frame was 336.44 ms (previous nonresident GPU-only 347.64 ms); actual ordered
GPU pass was ~0.7 ms. 61,911 reference words are omitted, but CPU-generated
bounds still upload 916,848 bytes. Retain the diagnostic opt-in, not a default
performance improvement. Evidence: Dense-GPU-Resident-Bins.json and
gpu-resident-bins-native.log; further projection/data residency is required.

The optional ordered-preview path can also retain ray/shadow bytes at stable
relocatable input-buffer offsets, exact byte comparison and pointer-only
relocation, with bounded padding and snapshot retention. Cold/warm and
instance-transformed native images are exact; camera-only moves skip
13,491,600 upload bytes (39.41 MB to 25.92 MB). The paired dense run did not
show a whole-frame win (341 vs 332 ms baseline median), so residency remains
diagnostic-only pending elimination of CPU per-face raster preparation.
Evidence: Dense-Resident-World-Bins.json, Dense-Resident-World-Motion.json and
resident-world-native.log. Preserve exact authored/manual/final upload path.

### First actual GPU-written raster geometry records (Auto Quarter/Half)
Native Auto reduced preview admits fully-front, authored lit mesh layers
(no enabled effect list, extrusion, shadow catcher or GPU displacement).
The transformed layer AABB must conservatively clear the near plane. Other
layers use their existing CPU clipping, projection and perspective planes.
Eligible source faces bypass CPU camera projection, per-face clip and bounds,
and high/low reciprocal/UV plane generation. The GPU compute pass writes
actual raster packet screen positions and integer bounds, ordered GPU tile
binning consumes those bounds and the native raster consumes the screen
records. No intermediate CPU readback. Preview-only barycentric interpolation
is qualified by tolerance, not bit-identical; Manual, Full and Final remain
exact existing CPU projection. GPU-only overflow takes complete source-order
scan; incompatible preparation retries exact native CPU packet path once.

Dense same frozen 57,300 mesh-face native proof, actual Auto marker:
Quarter median 348.75 → 276.63 ms (-20.7%, 3 paired draws), Half 361.73 →
299.20 ms (-17.3%, one pair); all Quarter max linear RGB Δ0.0000193,
Half Δ0.0000327, alpha exact, no pixels >0.02. Actual GPU projection pass
~0.29 ms, not total render time. Offscreen camera move 327.07 → 268.01 ms,
same useful offscreen ray visibility. Imported textured RGB and alpha,
cap-one complete scan, near-crossing card CPU fallback with front GPU floor,
and independent Final render all passed; evidence
Dense-Direct-GPU-Auto.json and review7-render-regressions.log. Static
source-face attributes, shared material/ray packet construction and exact
CPU validation remain dominant; this is not full indexed GPU residency
nor realtime. Next optimize persistent shared source attributes and GPU
camera uniforms, not sample reduction or raising the geometry cap.

### Immutable GPU source-face templates plus per-layer camera table
Source-only improvement after signed Review7. Each admitted fully-front
layer caches immutable CPU-prepared source-face attributes, keyed by exact
evaluated world positions, indices, normals, material, texture UV identity,
atlas metadata, lighting and opacity. Camera parameters no longer duplicate
in each face record; the GPU consumes one 96-byte table entry per layer and
writes actual camera position, screen records and bounds. Cache retention
bounded to 96 MiB (dense observed 70.6 MB peak), purge/epoch invalidated.
Three cached layers reuse all 57,300 source faces; 288 bytes of camera data.

Actual dense Quarter median 209.74 ms vs Review7 276.63 ms (-24.2% further);
Half 223.36 ms vs 299.20 ms. CPU projection/template stage 67.5 → ~12 ms.
Native Review7 Quarter and moved PNGs byte-identical, exact cold/warm results
after camera, instance and deliberate material edits; only affected layer
template invalidated for instance/material (2 hits, 1 miss). User-facing
native imported RGB/alpha, near/overflow/final, offscreen reflections, and
mixed translucent layer + cached sphere camera/material/Undo-purge oracle
passed. GPU static templates do not remove the remaining CPU shared packet
validation/serialization (~143 ms warm); that is the next target, not
additional camera math. Evidence Dense-Static-GPU-Templates.json,
Dense-Static-Template-Motion-Motion.json, static-gpu-template-native.log and
static-gpu-template-cache-native.log.

### Exact retained validated packed source-face blocks (Review8)
The immutable layer-template cache now emits process-local source tokens
for static contiguous ranges. Cache local compact 112-word source packets
with normalized material/light references, then preserve the exact shared
table first-use order and rebase references when composing mixed groups.
An unchanged token may skip prior finite/atlas/bounds validation only
while the actual atlas extent remains at least the previously validated
extent; a smaller atlas revalidates. Dynamic/unsupported ranges retain
the original planner. Packet cache is epoch-invalidated and capped at
48 MiB; trim spare Vec capacity on miss so three dense layers fit.
No GPU readback. Actual static primary bytes still upload; the GPU camera
table and resident world/atlas cache remain separate.

Same frozen dense native Auto Quarter 160.01 ms median vs 209.74 ms
previous (-23.7% further), 276.63 ms signed Review7 (-42.2%), 348.75 ms
CPU direct-projection oracle (-54.1%). Half 179.51 vs previous 223.36 ms.
57,300 validated source faces reused; exact validation/bin planning
39 → 1.6 ms, total packet planning ~143 → 94 ms. Warm moved camera
154.33 ms, previous comparison 211.35 ms. Image PNGs byte-exact to
previous native Auto, same near-exact tolerance against CPU oracle.
Memory retention is bounded; this is not realtime and changed-shape
global BVH rebuilds remain expensive. Detailed admission, caster record
and native-byte serialization scopes will identify the remaining packet
cost in the actual user Profiler capture. Evidence
Dense-Packed-Tight-Templates.json, dense-packed-tight-templates.log,
review8-render-regressions.log and review8-packet-unit.log.

### Exact qualified world ray and opaque caster packets
Exact signed Review8 native controlled Quarter median 157.20 ms; detailed
packet wall scopes identify finite secondary-ray validation 29.13 ms,
secondary-ray packet construction/identity 21.41 ms, shadow/AO BVH
14.25 ms, opaque/transparent caster records 11.30 ms, and finite opaque
validation 5.45 ms. A single exact bitwise secondary-ray packet probe
qualifies retained normalized records and prior atlas validation, only if
actual current atlas extent still qualifies. Opaque world caster records
and original stable sorted BVH are retained as exact separate packed
sections; dynamic transparent/image transport stays independently packed,
with exact source order and pixel behavior. Signed-zero changes invalidate.
No new approximation or cap increase.

Same dense Auto Quarter native median 79.17 ms (vs 157.20), Half 94.43 ms,
warm actual camera 75.41 ms; full packet planning 93.26 → 17.97 ms. All
57,302 world ray and caster records reuse exact prior validation. Native
normal/moved PNGs byte-identical to signed Review8, cold/warm camera,
instance and material motion tests exact. Instance/material edits that
invalidate global ray/BVH remain expensive (~700–800 ms in dense fixture).
21 packet/unit tests passed. Evidence Dense-Review8-ExactBuild.json,
Dense-World-Packet-Validated.json, Dense-World-Packet-Motion-Motion.json,
review9-world-packet-unit.log.

### Review9 actual adaptive viewport/transport and capture qualification
The first real Review8 artist receipt at frame 27 across revisions 1–8 had
only Full native renders; the isolated Auto preference was saved after the
receipt, so it did not establish that Auto was enabled during the capture or
that GPU projection regressed. Concrete additional route defects were fixed:
ordinary eligible Active Camera Space playback now uses interactive Auto
transport instead of authored cache-fill (explicit RAM preview retains its
route); Pilot/Editor camera takes Timeline focus only in Smart Viewer Auto
and cancels obsolete cache intent; changed revision resets obsolete cache
intent before quality admission. Auto parked Half/Quarter preserves authored
sampling budgets at actual reduced native extent, with independent resident
and authored cache identity; Manual and Final retain exact prior paths.
Live gizmo draft GPU renders previously bypassed Profiler and are now
captured on actual native worker route when capture is active. Profile receipt
includes real request mode, Timeline/Node/Item/gizmo route, effective stage,
idle divisor, native eligibility, interaction, reason; UI indicates Auto
inactive rather than quietly implying a proxy. Next isolated profile alone
starts Auto + Full idle cap; existing user and installed preferences unchanged.

Actual egui Pilot input on same dense fixture, real native Studio worker,
13 captured frames without evictions. Quarter camera drag/release/second
drag, Active Camera Space playback, discrete camera property edit, scrub,
and native gizmo draft: 135 tiles and 57,300 GPU-projected source faces.
Parked Half: 510 tiles; Full: 2,040 and zero GPU-projected faces. A genuinely
rendered obsolete Full completion was delivered after a newer native proxy,
rejected before presentation; headless test acknowledges real native frame
completion without an eframe surface. Auto authored Half 510 native tiles,
same-divisor Manual 2,040 legacy tiles. Warm gesture worker 66–70ms in this
fixture; cold and instance-edit/BVH rebuilds remain substantially slower.
Not a live artist frame-rate guarantee. Native receipt
Review9-Actual-UI-Profiler.json; actual renderer regressions
review9-render-regressions.log and Studio interaction tests
review9-studio-regressions.log. User Review8 first Profiler preserved
Profiler-Review8-Dan-first-2026-12-23.json.

### Review9 signed live app verification and next source-copy elimination
The signed Review9 artist application was driven through actual native GUI
transport with Auto active. A real local Profiler export retained 120 work
samples (4 oldest evicted). 118 eligible Quarter proxy renders all completed
current: native 240x135, 135 raster tiles, 57,300 GPU-projected source faces,
median worker 95.28 ms and request 95.32 ms. GPU pass timestamps were
available (median raster/shading/rays 15.13 ms). After actual pause, Half
refinement used 510 tiles and Full 2,040 tiles, returning authored quality.
Separate actual Pilot Camera wheel input changed the camera in the visible
furniture scene. Last four fully visible quarter poses: worker median 98.1ms
and request median 161.5ms, all 57,300 GPU-projected faces. Initial large
wheel input overshot the view and was undone; those low-geometry samples do
not qualify as performance evidence. CUA primary pointer drags did not
register a camera transform, so live wheel navigation and independently
qualified native egui drag events are explicitly separate. Evidence:
Profiler-Review9-Live-Playback.json and Profiler-Review9-Live-Camera.json.

The live residual host scopes identified repeated ray/caster face collection,
GPU static face-template lookup/copy and packed-table construction. Next
source patch retains immutable qualified GPU-only per-layer ray-face records
with exact geometry/topology, material, atlas mapping, UV identity and
dielectric interface identity/normals; CPU texture-index, refined displacement
and multi-region text retain prior paths. Direct append avoids the extra
72-vector static face-template copy. Both are bounded process-local caches,
invalidated by the existing world geometry epoch and precise input identity;
no fast-math or output-quality change.

Controlled same renderer scene, identical compiler dev profile (Rust 1.95,
opt-level 0), seven warm and seven moving-camera samples: Quarter warm
79.64 -> 69.44ms, Quarter motion 78.71 -> 66.85ms, Half warm
97.40 -> 79.93ms, Full 319.41 -> 294.92ms. Ray/caster collection
16.92 -> 5.21ms; static face-template lookup 8.03 -> 4.98ms. Counters
confirm reuse of all 57,300 source ray faces and elimination of one
67,843,200-byte copy. Every matching rendered PNG was byte-identical across
the two source revisions, including instance/material edits and cold rebuild.
Instance/material changed-geometry rebuild remains ~721–737ms. Both new
exact cache unit tests passed. Evidence: Review10-Compiler-Benchmark,
Review9-dev/report.json and Review10-dev/report.json. Normal release
packaging compiles optimized binaries; compiler profile qualification uses a
separate clean Review9 source worktree and external target for a fair comparison
rather than conflating compiler optimization with renderer source improvements.

Optimized qualification changed the choice of source optimization. The clean
Review9 source release build exposed an existing compile-only defect:
a private debug probe referenced a field compiled out in release. Identical
minimal cfg guard was applied to the detached baseline and consolidated
candidate; it does not affect renderer or debug behavior, and keeps the
private diagnostic disabled in release. This is explicitly not an untouched
baseline source compile. Rust 1.95.0, standard release opt-level 3; exact
compiler args and baseline patch preserved in Review10-Compiler-Benchmark.

Under release, the controlled Review9 renderer reached 36.96ms warm Quarter
and 33.60ms moving camera (first clean run), 46.61ms Half, 103.12ms Full;
instance/material edit about 91/110ms. The combined retained-ray-layer source
experiment was slower in repeated alternating order (pooled 21 motions
33.61 -> 37.94ms, warm 35.29 -> 40.08ms) despite being faster unoptimized.
It was rejected and its retention code removed. The simpler final candidate
keeps direct static-face append and returns an owned aligned word packet
with a borrowed immutable LE byte view to native upload instead of copying
the entire initialized allocation. Big-endian words normalize in place, and
header flags use typed bit updates; allocation/deallocation alignment
unchanged, no shader/quality or serialization format changes. 39,164,144
metadata bytes per dense Quarter avoid the duplicate byte allocation.

Same-machine contemporaneous alternating two baseline and two candidate runs
(14 warm/14 moving Quarter per side): warm 39.66 -> 37.31ms, moving
37.73 -> 36.51ms, Half 51.43 -> 49.92ms, Full 108.39 -> 92.90ms.
Pooled Quarter across wider elapsed-time trials was approximately equal,
so retained for lower peak copies and measurable Full benefit, not a claim
that the packet change alone achieved 30 FPS. Actual optimized native
instance/material rebuild still ~90–120ms. Across all release trial folders,
297 matching PNG frame comparisons byte-identical (27 per benchmark).
Compiler-mode gains dominate; further optimization requires production
release profiling, including resident resources and true viewport latency.
