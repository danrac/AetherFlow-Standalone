# Atmosphere Lab

This experimental Studio build adds two native effects under Effects System → Generate. They replace the incoming frame with transparent, premultiplied linear color. Add one to a full-composition solid at the origin, then use the normal layer blend and opacity controls. The old Particles effect and its bake format remain independent.

## Artist controls

Double-click an existing effect name in Properties or the expanded Timeline to reveal its editor. Window → Effects restores the panel. Use All layer effects to return to the stack. Stable IDs follow reordering. For a legacy effect without an ID, focus is valid only for the current revision. Editing an effect uses the same document and undo path as the layer inspector.

**Particles 3D** has eight starting points. The menu replaces static settings on the current instance and leaves its animation tracks in place. Start with a fresh effect to avoid overriding keys. All values are editable. Origin X and Y and emitter width and height use percentages. Z and radius use canvas pixels. Positive Y is down. Positive Z points toward the default camera. Spread is random velocity per axis. Drag is exponential. Turbulence is bounded sinusoidal displacement. Birth and death values interpolate over normalized age with separate fade-in and fade-out. Shutter creates a velocity streak. Use composition motion blur for temporal sampling.

| Control | Values in order from zero |
|---|---|
| Shape | Point, box, ellipsoid, XZ plane |
| Sprite | Disc, glow, star, input texture, distant cloud |
| Material | Unlit, scene-lit, emissive |
| World oriented | Camera-facing, world-aligned |

Use an image or precomp as the incoming frame for sprite mode 3. The entire input is sampled for every particle. Child compositions can contain editable generators, including multiple layers. A nested result is a rendered RGBA plane. Lights and camera come from the generator's own composition. Native layer blending handles Add and Screen. Particles draw in birth order. Scene occlusion tests rays through particle centers against a bounded set of opaque, unmasked, untextured caster triangles. Particle intersections, transparency sorting, depth-map sprites and mesh collisions are outside this build.

**Density 3D · Preview** is a separate voxel field. Grid 0, 1 and 2 select 32³, 64³ and 96³. Start at 40 ray steps for layout and 120 for inspection. The solver uses 24 ticks per second and accepts up to 480 ticks including pre-roll. Use a directional or point light. Ambient remains visible without one. Self shadow integrates density toward each light. Solid light blockers use the same opaque caster subset, capped at 32 triangles. The field does not cast onto scene surfaces. Fire adds an artistic, height-dependent emissive term. Use a warm native point light for motivated spill, as in the hearth example. There is no combustion, pressure projection, multiple scattering or global illumination.

## Baking and freezing

Open Atmosphere cache in the layer or Effects panel. Choose inclusive frames and click Bake beside Simulation or Composition. Enable Use bake for the corresponding row after the job finishes. Disable it for live rendering. Rebuild overwrites matching cache entries. Each job uses a snapshot, shows progress and supports cancellation between frames. Completed frames remain reusable. The current frame may finish on the GPU after cancellation. No project layer is flattened.

The host chooses a dedicated absolute directory with AETHERFLOW_ATMOS_CACHE. The isolated test app has a local cache path in its bundle configuration. The CLI accepts bake-state, rebuild-state, bake-frame or rebuild-frame followed by project, first frame and last frame. A CANCEL file in the cache directory stops CLI jobs. Remove that marker to resume. Do not place other files in the cache directory.

Simulation stores position, age, velocity and ID per live particle, or the RGBA16F velocity and density field per tick. Keys include evaluated simulation controls and birth window or tick. Lighting, camera and material changes can reuse this state. Changing simulation values gives a new key. Controls are evaluated at the requested time, so animating simulation inputs re-evaluates history with the current values. There is no integration of arbitrary time-varying drivers.

Composition bakes store full-resolution, premultiplied RGBA32F, row-aligned to 256 bytes, with a checksum. The content key includes the serialized project, active composition, time, preview divisor and viewport. Thus unrelated project edits can also invalidate it. Freeze flags are excluded. Each time sample is independently keyed and intervals can overlap. The frame cache accepts up to 4,194,304 pixels and excludes projects with file-backed media. Reduced-resolution preview requests fall back to live rendering on a miss. The disk cache has no automatic eviction. One 960 × 540 RGBA frame uses about 7.91 MiB. Cache checks and GPU upload have measurable cost in debug builds.

## Integration

Use effects.inspect with kind particles3d or density3d for typed defaults, ranges, discrete controls and runtime metadata. Use the existing creative effects operation to replace a layer stack, preserving unrelated effects. The two representations have separate IDs and no prompt-specific dependency. Simulation and frame freeze flags are freeze_state and freeze_frame. The host controls disk writes. The inspector and CLI initiate bake jobs.

The review examples run from the checkout root with a review directory. Run atmosphere and density_review first, then atmos_check, atmos_light and atmos_reel. For cache-hit evidence bake frame 24 for both snow and preview with both bake modes before running atmos_check and enable AF_DENSITY_PROFILE. The panel regression test filter is atmosphere_ on the aetherflow-studio binary.
