# Smooth native primitive lighting — 0.45 increment

Select a native sphere or cylinder and open Properties → Material & Scene
Lighting. Enable the authored material, then **Smooth curved surfaces**. Sphere
lighting becomes continuous across triangle edges; cylinder side walls become
smooth while caps stay sharp. Cubes retain flat faces. This changes normals,
not the geometry silhouette: increase primitive segments or enable composition
3D antialiasing separately when needed.

Existing materials default to faceted rendering. The optional `Surface.smooth`
flag requires `smooth-primitives.v1`; unsupported source kinds are rejected.
The setting belongs to each layer's material, so instances can differ. Ordinary
undo/redo, duplication, project saves, cache clearing, preview and export retain
the setting. Imported mesh normals and text-edge smoothing are not implemented.

The material inspector now uses the same `material` Session command and
`layer.material` capability as live scripting. It edits the selected surface and
the composition's shared directional light atomically at an expected revision.
Missing layers and invalid parameters leave the document unchanged.

Sphere normals are analytic radial vectors; cylinder side normals are radial in
XZ and caps use face normals. The full mesh-to-world affine cofactor transforms
normals correctly under nonuniform scale, rotation and the existing Y inversion.
Zero/singular transforms produce finite zero normals. Normalized corner normals
are perspective-interpolated and renormalized at each shading sample on CPU and
GPU. These remain conventional diffuse/specular materials, not PBR or shadows.
GPU triangle packets now have 60 FP32 words, up from 52; triangle/bin bounds stay
unchanged. No dependencies, model downloads, or new scene ownership were added.

Validation uses independent ellipsoid-gradient expectations, cylinder cap
normals, cube/degenerate geometry, render change without topology change,
save/reopen/cache clearing, feature refusal, atomic failure and undo/redo.
`verify_scene_gpu` includes smooth and nonuniformly scaled four-sample scenes
under the existing CPU/GPU tolerance (.002 peak, .00005 mean channel error,
.001 silhouette fraction). Native mouse/trackpad and Windows acceptance are
NOT RUN until separately exercised. See the handoff for measured results.

Measured on Apple M4 Metal: the 640×360 four-sample smooth fixture completed
in 1.76–1.87 ms on three warm calls, including scene planning, upload and
readback (first call 2.44 ms; this is not isolated GPU timestamp timing).
CPU reference took 23.71 ms for that fixture. Zero silhouette disagreement;
peak covered channel error 4.61e-6, mean 1.20e-8. The scaled fixture also had
zero silhouette disagreement and peak error 1.44e-6. These are small-scene
measurements, not a 1080p/4K playback guarantee.
