# Converted solids as lit ground planes

A plain solid converted to 3D now receives native scene lighting and shadows.
Previously it took the image-plane rendering path, bypassing surface lighting.
The GPU admission check also excluded it, forcing the shared scene onto the CPU.

With a point or directional light in the composition, a plain 3D solid defaults
to a diffuse surface using its source RGB and alpha. Material & Scene Lighting
is exposed in Properties; an explicit disabled material keeps it unlit. Source
color edits continue to propagate when no material override has been authored.
Fully opaque plain solids can also cast shadows. Light shadows still need to be
enabled on the light itself, and geometry must lie in its illumination path.

This fix covers plain solids, including source-backed solid items, with no shape,
mask or enabled effect. Textured/image planes and masked/effected planes retain
the existing image rendering path; general textured-plane lighting is not claimed.
The same scene renderer handles preview and export. Partial incoming alpha is
multiplied once. Existing material commands provide persistence and undo.

The GPU regression `native-point-solid-shadow` replaces the mesh receiver with
an ordinary solid, removes its authored material, checks CPU/GPU agreement,
checks visible shadow darkening and movement, and checks save/reopen/cache purge.
370 standard tests and the full Metal GPU suite PASS. The converted-solid case
has zero coverage disagreement, max channel error 5.37e-7, and 1182 visibly
shadow-darkened pixels; moving the caster changes the render. Actual PNG inspected.
Native interaction and Windows checks NOT RUN.

Commands: `python3 tools/validate.py`, `python3 tools/validate_gpu.py`.
Logs: `out/prototype/validate-solid-lighting.log`,
`out/prototype/gpu-solid-ground-suite.log`. Editable test project:
`out/gpu/solid-lighting/native-point-solid-shadow.afp`.
Local package: `out/prototype/AetherFlow Solid Lighting 0.86.1.app`.
