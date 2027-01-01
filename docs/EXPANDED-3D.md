# Expanded 3D workstream

Isolated source candidate against frozen Integrated Review24. This checkpoint includes Spotlight, sampled rectangular Area lights and bounded homogeneous single scattering. See AREA-CANDIDATE.md and SUBSURFACE.md for scope. Reconcile mesh-space changes and retest the combined source before integration.

## Architecture and boundaries

The document owns typed layer sources, tracks and required features. Session validates atomic edits and undo. The creative command schema and capability registry must agree with serde. Keep the existing unparented eight-light limit. Evaluate at composition time with the existing retime convention and object transform. The inspector, timeline and editor projection should show that evaluated state. Leave the legacy key, fill, environment, gray Layout and adaptive preview contracts intact.

scene_render_settings::effective selects Preview or Final passes. scene3d resolves surfaces and geometry, then gpu_scene packs a resident raster plan with interned light/material records and separate shadow and ray geometry. scene.wgsl shades visible fragments and secondary surfaces. ray_scene and scene_lights provide CPU comparison math. Opaque/transparent blockers, image casters, AO, sampled rough reflection, closed dielectric refraction and background transmission have distinct limits. AO is local visibility and supplies no bounce energy. Keep existing closed dielectric eligibility until topology and texture support are tested.

lighting::Surface, shared Material, per-layer material and Material node edits must converge on the same resolved parameters. Extend shader_panel, node_canvas, typed edits, serialization and swatches together for new properties. Respect region assignments, texture channel interpretation and existing gpu_material_maps processing. A detached sphere swatch needs explicit geometry and illumination for transport. It cannot certify scene interactions.

## Delivery sequence

1. Spot. Add spotlight.v1 and kind spot. Local −Z emission uses evaluated XYZ rotation, with position and falloff distance in world units. Full cone angle 1–179 degrees, feather 0–100 percent of half angle, smooth cubic interpolation between the outer and inner cosines, zero feather means a hard cutoff. Retain capped inverse square falloff and separate shadow softness. Use the same mask at primary, reflected and refracted hit positions and for shadow catchers. Put the optional eight-slot cone table immediately before triangle records, after tile lists, in the always uploaded section. Keep the previous packet when absent. Project the authored aperture as world-space rings and rays, editor only. Refuse the separate atmospheric particle packet until its own shader and fixtures support cones.
2. Area. Begin with a one-sided rectangle, two positive world dimensions, local frame and linear radiance. Deterministically stratify points on its surface. For each sample integrate BRDF × emitted radiance × receiver cosine × emitter cosine × area / distance² with finite visibility to that point. Apply at secondary hits too. Check backface darkness, equal-radiance area scaling, blocker-distance penumbra and glossy highlights against independent quadrature. Then consider disk sampling. Existing shadow spread remains a separate approximation.
3. Optional ambient layer only if animated additive diffuse fill is needed beyond current ambient and environment. No position, shadows or specular. Define how first-layer key replacement works before exposing it. Test stacking without double-counting environment or AO.
4. Rough dielectric. Add independent transmission roughness defaulting to exact existing behavior. Sample a matched dielectric microfacet reflection/transmission pair with Fresnel, refraction Jacobian, bounded exit tracing and total internal reflection. Start on qualified closed solids. Test energy, thickness, textured backgrounds, oblique rays and convergence against a high-sample reference. Reject unsupported media explicitly.
5. Subsurface. Add material weight (default zero), RGB scattering radius in world units and scattering albedo. Start with homogeneous closed meshes and a bounded random walk with free flight, absorption and boundary Fresnel. Replace the corresponding diffuse fraction. Preserve specular, forbid cross-object leakage and track terminated energy. Validate thin backlit slabs, thick blocks, RGB radius changes and separated silhouettes. Defer maps and heterogeneous media. Never blur the framebuffer.
6. GI. Start with one diffuse bounce from cosine-weighted directions, evaluate direct radiance and emission at the first eligible hit and avoid double-counting environment. Separate the pass from AO. Test a colored wall, blocked corner and light-off conservation. Add multiple bounces and sampling improvements only against measured noise and time.
7. Optical DOF. Camera aperture zero must preserve pinhole results. Sample a lens disk and converge rays on the animated world focus plane with per-sample visibility, stable alpha and correct occlusion. Test focus racks, foreground disocclusion, reflections and transparent boundaries before aperture shapes.

## Acceptance gates per slice

Use independent Preview and Final settings, feature-gated defaults and deterministic sample sequences. Interactive navigation may reduce display resolution and sample count within an explicit preview budget. Restore parked quality and invalidate accumulation on camera, material, light, time or geometry changes. Never rewrite authored values, silently drop a pass or reuse a preview buffer for export. Establish budgets from Review24 comparisons before enabling defaults.

Measure cold setup, warm camera motion and parked/export timings, p50/p95, GPU memory, packet upload and readback, linear HDR error and variance across sample counts. Require old scene pixel parity in Shaded and Final, unchanged Layout, invalid-input rejection, save/reopen, undo and independent still/animation exports. Run source validation, native ignored tests in opaque_shadows, scene_lights and render_quality suites, real GPU validation and live editor checks under a validation lease. Check mixed eight lights, near-plane clipping, four-view and perspective overlays, animated rotated cone on a mirror and through glass, cache reuse and particle errors. The Review24 Layer → Lighting shared menu registry covers native and fallback creation.

## Spotlight qualification scope

The typed command and serialized light source use kind spot, cone_angle in degrees and cone_feather in percent. Their animated properties are lightConeAngle and lightConeFeather. The default beam has a 60° full angle and a hard edge. The displayed cone uses the smaller of the falloff distance and 300 world units for its slant length. This bounds editor chrome and does not truncate lighting. Remove cone keyframes before changing to another type. Particle and density rendering with active Spotlights returns GPU_UNSUPPORTED.

On Apple M4 Metal, the bounded native panel gave red-channel samples of 0.61243, 0.26117 and 0.0 across the center, feather and exterior. Tested native shadows, the eighth light in a mixed scene, animated aim, mirrored and transmitted panels, independent Preview and Final controls and editor events. All 46 frozen Review24 Final samples and 25 additional mode comparisons matched their reference RGBA float hashes. The signed-zero depth tie assertion in native_depth_pairs_preserve_f64_near_ties_and_first_hit_ties fails on both untouched Review24 and this candidate. No app launch or live desktop acceptance. The subsequent checkpoints have separate qualification receipts.

## Feature references

[Adobe light and camera controls](https://helpx.adobe.com/after-effects/desktop/work-with-layers/camera-layer/cameras-lights-points-interest.html) and [Adobe shadow controls](https://helpx.adobe.com/after-effects/desktop/work-with-3d-composition/cast-and-accept-shadows/enable-lights-to-cast-shadows.html) inform the separation of beam, falloff and shadows. [EffectCraft project overview](https://github.com/storytold/effectcraft#3d) informs feature coverage only. No implementation or parity inferred.

### Alpha / Holdout (native geometry, first tier)

Choose **Alpha / Holdout** as the shader model for an enabled, unmapped
material. Assign the same named material or standalone Material provider to
one or more opaque native 3D meshes/plain 3D solids. The camera rasterizer
takes the nearest actual geometry per antialias sample. If that geometry has
the Holdout shader, that sample contributes transparent black instead of a
surface color. Farther surfaces in the same 3D depth group are cut out; nearer
surfaces remain visible. Layer ordering does not turn it into a 2D mask.

A regular 2D layer separates 3D groups. Underlying independently composited
2D artwork remains visible through the cutout. It is not an eraser for the
entire composition. Alpha-capable PNG/EXR can retain the transparent area
when no independently composited layer fills it.

A Holdout neither casts nor receives a shadow, and is excluded from ambient
occlusion, reflection/refraction and indirect-light ray geometry. Layout
viewport displays its ordinary neutral geometry for selection/editing; Shaded
and final output use Holdout. No texture/opacity-driven matte, masked or
effect-bearing layer, text face-region, MoGraph or separate graph Scene/image
output is supported in this tier. Invalid combinations are rejected.

Creative Assistant/MCP: use scoped `graphMaterial` with `holdout:true`,
`channels:[]`, `projection:"uv"`, and displacement zero on authorized
native 3D geometry layers. The standalone Material node remains editable in
Shader and Node Editor; no new graph image socket routes are implied.

### Twist and Bend native procedural geometry
First tier: connect a native primitive Object (cube, sphere, cylinder), or
a connected native profile/cage recipe, into **Twist** and/or **Bend**,
then Geometry Output. The ordered stack is non-destructive; source IDs,
welded vertices, UV seams, surface regions and authored corner-normal
orientation remain meaningful. No baked OBJ is produced.

Each modifier has an independent object-local locator Position/Rotation
(Y is its axis, source coordinates in scene pixels), lower and upper limits,
signed angle, anchor end and explicit refinement 0–4. Bend follows a circular
arc with straight rigid continuation past the unanchored limit. Twist is
signed rotation around the local axis. Input scale optionally shapes a tall
or narrow input before that modifier (for a bent pole, try [0.15,1.25,0.15]).
The two exact limit planes are inserted into the welded triangle stream
before refinement. Normals follow the analytic deformation Jacobian;
UVs remain interpolated in their original corner charts.

Bend ±180°, Twist ±360°, 1–8 steps, 65,535 faces max. Reject a bend radius
that crosses the source cross-section or a face spanning more than 30°
of deformation. Increase subdivisions or enlarge the affected range.
Self-intersection of arbitrary concave/nonlocal geometry is not solved.
Imported meshes, arbitrary node chains after deformation, shader displacement
on deformed recipe geometry, and animated modifier controls are outside this
first slice. Existing source recipe animation continues to evaluate.

Scoped MCP object3d geometry kind `deform` takes a granted native primitive
source asset ID and ordered steps. `editDeformation` takes layer, fresh
assetId and steps; it forks the current native source to preserve other
instances and authenticates both source and base asset. Graph-derived
profile/cage stacks are edited in Node Editor or the native source inspector.

In a Composition 3D view select a native deformed mesh instance, then choose
its step from **Modifier locator…**. The independent colored source-axis
Move handles, rotation rings and cyan lower/upper limit handles edit that
source recipe, not the layer transform. The viewport uses the same
coalesced native motion-proxy preview lane; one validated shared-source
edit commits on release. Cancel with Escape. Object controls restores
ordinary object manipulation. Shared source changes affect its instances;
use scoped fork edit if only one instance should change.

This interactive locator tier supports direct spatial, unparented,
unmodified native deformed mesh instances in the Composition viewport.
Workflow/Node Editor image preview does not yet expose this 3D locator
interaction; its modifier fields remain editable numerically. A selected
step's frame is shown in its upstream coordinate domain, not warped by
later deformer steps.
