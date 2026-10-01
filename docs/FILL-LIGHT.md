# Directional fill light

Select a 3D layer with an authored material. In Properties → Material & Scene
Lighting, enable Fill light and expand Fill light settings. Adjust its color,
intensity and direction independently of the existing key light. These lights
are shared by the composition, so changing them affects all authored materials
in that composition. Material emission and ambient remain separate controls.

The direction points from the surface toward the light in composition world
coordinates. Its magnitude does not affect brightness. A zero vector is rejected
without changing the document. Color channels are linear RGB in [0,1], intensity
is a dimensionless multiplier in [0,100]. The initial fill is white, intensity
0.5, direction [-0.7,0.2,0.5]. It is absent by default, preserving existing
projects. Disabling removes the fill setting; undo restores it.

The current material shader is conventional Blinn–Phong. The fill contributes
its own diffuse/specular terms; emission and ambient are applied once. CPU and
GPU use the same material parameters, normal orientation, texture color and
alpha rules. All existing material texture/filter options remain available.

The existing Material command serializes optional `light.fill` and adds the
`fill-light.v1` requirement. UI, scripts, undo/redo and project persistence share
that command. No dependency or external asset is required.

This increment supports two shared directional lights, not an arbitrary scene
light list. Lights are static world-space settings, not separately keyable layer
objects; point/spot/area lights, shadows, environment lighting and physically
based shading remain outstanding work. Native interaction and Windows acceptance
must be tested separately from offscreen rendered results.

## Validation

292 automated tests passed. Actual Apple M4 Metal fill-cool/only/alpha/roughness
fixtures had maximum channel differences 5.812e-6, 2.563e-6, 2.891e-6 and
5.663e-6, with zero coverage disagreements. Tolerances were declared before
measurement: maximum 0.002, mean 0.00005, coverage fraction 0.001.
All four scenes reopened with exact rendered pixels after cache purge. Cool-fill
and fill-only PNGs were visually inspected; this is not native gesture testing.
Native UI, Windows and 4K remain NOT RUN. See NEXT-VERSION-HANDOFF.md for final
suite logs, packaging and remaining roadmap work.
