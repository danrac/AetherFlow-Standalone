# AetherFlow Standalone — development status and roadmap

Updated 2026-12-24. This report describes **local developer review** milestones and planned work, not the feature set of a published binary. The latest published preview is [1.02.36](https://github.com/danrac/AetherFlow-Standalone/releases/tag/v1.02.36). The local review checkpoints have focused native macOS qualification; they have not been merged into the public repository or issued as new releases. Windows requalification and distribution acceptance remain separate gates.

## Verified development milestones

| Checkpoint | Evidence-backed progress |
| --- | --- |
| Reviews 10–11 | Optimized release compilation, real proxy raster resolution, GPU projection for eligible geometry, shared data and texture residency; editable render settings, profiler, camera gesture, material assignment and default fallback. Native renderer benchmark crossed ~30 FPS on a selected dense motion workload; this was not a physical display FPS measurement. |
| Reviews 12–14 | Native Shape contents and ordered modifiers; per-key interpolation and Value Graph; composition text editing, bounded pair kerning, keyboard shortcuts, independent All Caps/faux bold/faux italic, Character/Paragraph typography controls, held Source Text keys and typed string expressions; editable 2D/3D primitives, import and composition/tab workflow refinements. Focused native render and reopening checks. |
| Review 15 | Keyframeable 2D video Source Time, Freeze and Reverse, verified adjacent-sample Frame Mix (not optical flow), and explicit muted retimed source audio. Point-driven editable masks, bounded stabilization and occlusion, packaged strict camera helper with synthetic solve evidence. Real artist footage approval remains open. |
| Review 16 | Bounded static multipart GLB and opaque diffuse OBJ/MTL assembly import, including per-part materials and transforms, safety checks; identity-aware relink and Collect portability. |
| Review 17 | Editable 2D spatial Bézier Position, independent temporal/spatial controls and compatible separate axes, bounded scalar overshoot, Compare Curves. |
| Reviews 18–19 | Material thumbnail generation at full project capacity, independent Shape layers and true open-path edit overlay, safer composition settings and project navigation, restrained viewport chrome; native glass ray tests through supported opaque direct planes/solids/geometry. Corrected near-clipped floor world interpolation and reflection discontinuity, light icons, timeline key alignment, text synthesis switch visibility/selection. |
| Review 20 | Shared static-face raster memory optimization: dense furniture native quarter-resolution warm camera median ~28–29 ms to ~21 ms on two matched optimized runs; 180/180 raw float32 comparison renders exact. No raised geometry cap or physical display-FPS claim. |
| Review 21 | Continuous Pilot Camera gesture scheduling with coalesced newest pose and monotonic texture commits. Native held-orbit tests showed 28–32.5 commits/s on the dense fixture, and live artist camera orbit was accepted as smooth. Parked renders unchanged against the qualified baseline. |
| Review 22 | Signed local candidate, not launched: adaptive quality is always active during 3D motion, chosen resolution is parked cap; direct object and Inspector transform drafts now display intermediate shaded poses with one Undo on release. 36 targeted native passes, 85 exact acceptance/diagnostic samples. Dense 57,300-triangle transform fixture is still ~8–9 actual texture commits/s; no claim of smooth live object manipulation or 30 FPS for moving geometry. Live artist review pending. |

Cumulative local engine scope includes direct shadows, geometry-based ambient occlusion, true scene/UV-textured reflections, bounded rough reflection sampling and guided denoising, closed dielectric Snell/Fresnel transmission with mapped interface normals, separate preview/final quality controls, authored composition rendering and render provenance metadata/open-source-project workflow within supported formats. These are bounded tested paths, not a complete path tracer. Color profiles/output, mask feathering, adjustment layering, source metadata and native export are similarly limited to qualified routes. Public release qualification and broad cross-platform validation are still required.

## Active and next milestones

Use the evidence ladder: proposed → source implemented → targeted native tests → signed local review → live artist accepted → published and release-qualified. A rejected optimization stays out; no box is marked done solely because it compiles.

| Priority | Work | Completion gate |
| --- | --- | --- |
| Now | Review 23 Layout refinement | Actual native gray Layout output, zero ray work and atlas parity checks passed. Performance A/B and remaining qualification are ongoing; not yet signed or live accepted. |
| 1 | Local-space geometry instances and acceleration | Keep each mesh in local coordinates; shared bottom-level acceleration structures (BLAS), lightweight per-instance transforms, top-level acceleration (TLAS), refit/rebuild thresholds. Compare camera and actual object-motion median/p95, memory, cache invalidation, editing and exact final image behavior. Reject fake wins from dropped ray participation or smaller geometry. |
| 2 | On-demand cached level-of-detail (LOD) | Create reusable mesh LODs on demand, keyed by immutable source identity/hash and settings, shared by instances. Preserve full source meshes and editable materials; use quality-dependent LOD with stable switching and explicit final-quality behavior. Measure both preparation and rendering; validate shadows/reflections/refraction and silhouette retention rather than silently reducing authored fidelity. |
| 3 | Motion graphics geometry / MoGraph | One shared editable 2D/3D MoGraph layer/item model with an ordered, non-destructive modifier stack and equivalent node inputs/operators. Start Array/Matrix/Grid repetition and instancing; then field-driven transforms, selection and weights (spatial/falloff and procedural field inputs). Animate native properties, preserve source and independent instances, integrate source-keyed cached LOD for 3D, and benchmark large repeat counts after the instancing foundation. This is planned, not implemented. |
| 4 | Lighting and physically based materials | Spotlight and area-light authoring with validated shadow response; rough transmission/refraction and physically sensible material energy response; optional subsurface scattering (SSS), global illumination (GI) and caustics as separate passes; per-preview/final controls and actual render/performance proof. Explicit procedural Noise/Grid/Tile/Checker/Voronoi inputs to material channels remain candidates. |
| 5 | Geometry and camera | Geometry deformation/modifier evaluation compatible with shared instances and refit; camera depth-of-field with explicit focus, aperture and quality controls. Verify actual geometry/light/image effects, not a fake overlay. |
| 6 | Typography and animation polish | Complete remaining live text/Font artist feedback and bounded typography behavior; refine Value Graph and visual spatial paths. Keep normal Value Graph with weighted tangents, not a separate Speed Graph. |
| 7 | Tracking, masks and Roto Brush | Real-footage tracking/stabilization and strict camera solve, editable mask workflows/robust edge cases, Roto Brush interaction and propagation/freeze performance. Keep optional local runtime/model management and safe broker boundaries. |
| 8 | Audio | Audio authoring/preview/export and retimed audio/pitch policy, with timing and sync validation. Deliberately later than native motion, geometry and rendering foundations. |

## Release gates

- Preserve editable native project/data, cancellation, Undo/Redo and save/reopen.
- Record real native device tests, reference comparisons, performance measurements and live interaction acceptance separately.
- Keep local-first editing independent of model downloads, optional cloud services or accounts.
- Requalify exact distributable binaries and dependencies on supported platforms; resolve licensing and signing/notarization as applicable.
- Update public release notes/downloads only when a release is actually published.
