# GPU mesh rendering — current 0.96.2

The 0.96.2 renderer update also hardens the bounded live 3D text geometry
cache (32 entries) so concurrent viewer and render requests do not evict active
outlines. The signed test bundle is `out/prototype/AetherFlow Renderer Update 0.96.2.app`.

## Current renderer contract

The shared CPU scene preparation now refines connected height-displaced source
triangles in UV space before packets reach this rasterizer. Generated UV corners
keep base, normal and scalar maps aligned, and smooth materials rebuild normals
across coincident displaced positions without crossing seams. This remains a
bounded shared-geometry path; it is not continuous screen-space tessellation.
The first GPU packet path applies height samples and reprojects vertices on the
device for shared mappings without smooth normals or shadow casters. The source
mesh is never mutated.

Composition scene antialiasing accepts 1, 4, 16 and 64 samples. The CPU reference
and WGSL shader use matching center, 2×2, 4×4 and 8×8 coverage grids. The GPU
path resolves one output pixel and reads it back; the CPU fallback stores the
requested per-sample depth/color data. Use `AFS_SCENE_CASE=ultra64` with the
scene verifier to exercise the 64-sample GPU case when a Metal or DX12 adapter
is available. The sandboxed probe may report no adapter when native host access
is withheld; the native-permission run on the Apple M4 completed the scene
suite successfully.

The GPU displacement path must preserve the current CPU fallback and match its
coordinate, UV, alpha and color contracts on the Apple M4 Metal adapter. Smooth
or shadowed displacement still uses the CPU reference until those contracts are
implemented and validated. Higher-quality scene rendering remains the following
increment.

The current packet reserves five records for this first displacement stage and
uses a 72-record stride. This is a deliberately versioned internal boundary;
older GPU evidence reports describe earlier packet sizes and do not validate the
new displacement records.

Native primitives and imported OBJ meshes now use the existing wgpu Metal/DX12 abstraction for rasterization and conventional surface lighting when a contiguous 3D group contains only unmasked meshes with no enabled effects. The normal Composition viewer and normal render/export evaluator call the same path automatically. The preview backend label identifies GPU mesh use; no project conversion or separate scene editor is required. Open `examples/native-primitives.afp`, or use Layer → New 3D Cube/Sphere/Cylinder and the existing material/editor-camera controls.

## Contract and boundaries

`scene3d.rs` prepares the same world/camera vertices and perspective projection for both rasterizers. `gpu_scene.rs` bins triangles into 16×16 tiles; the compute shader evaluates pixel-center coverage, nearest reciprocal depth, perspective-correct world position and the existing two-sided Blinn–Phong lighting. Straight lit RGB is multiplied once by layer alpha, then the group is composited over the previous image. HDR values are preserved; the usual project precision conversion runs afterward. No document schema changes, extra authored state, model or native dependency.

This preserves current limitations: depth is shared within contiguous 3D groups, 2D layers split those groups, and only the nearest transparent mesh surface contributes. It is not order-independent transparent 3D rendering. Entire triangles crossing the current near cutoff are still omitted, as in the CPU renderer. No new AA, smooth normals, physically based materials, shadows, environment, textures or tracing is claimed. A mixed group containing textured planes, masks or enabled effects uses the CPU reference. GPU initialization/device/resource errors also fall back; `gpu_scene::last_error()` exposes the failure on the render thread.

Planning is bounded to 65,536 visible triangles and 2,097,152 tile references; larger groups use the reference. The existing 2,073,600-pixel composition limit is unchanged, so 4K is unavailable. The context/pipeline and dimension-compatible storage/readback buffers are reused; cache purge releases buffers, never project geometry/materials. Input/upload, GPU rasterization and a single final group readback form a boundary with the existing CPU compositor. This is not yet an entirely GPU-resident composition pipeline. The scene context uses the existing `Gpu` device setup, separately from the existing keyer and solid-preview contexts.

## Validation and reproduction

- `python3 tools/validate.py`: format, clippy, Rust tests, release build and deterministic existing image checks.
- `sh tools/cargo.sh run --release --offline --locked --example verify_scene_gpu -- out/gpu-scene-release`: requires a real Metal/DX12 device, refuses fallback as evidence. Produces images, a portable depth-check project and JSON results. This run passed with native host access on Apple M4 Metal; the sandbox-only invocation remains NOT RUN.
- `python3 tools/validate_gpu.py`: existing compositor/keyer correctness and benchmark/soak gates, plus that mesh verifier.

Declared fixture tolerances: ≤0.1% silhouette disagreement, ≤0.002 maximum covered channel difference, ≤0.00005 mean channel difference. Initial optimized Apple M4 Metal measurements on six cases showed zero silhouette disagreement; greatest covered difference was about 0.0000332 on the sharp-specular/highlight case. The ordinary 640×360 scene took about 1.1–1.7 ms warm versus 6.4 ms CPU; the small-object 1080p fixture took 6–9 ms warm versus 10.1 ms CPU. Initial device/pipeline creation cost about 102 ms. These measurements include CPU scene preparation, transfer, GPU completion and readback; they are not GPU timestamp measurements or a representative full-screen production scene benchmark. There is no media decode in these procedural fixtures. Exact repeated measurements are in the generated reports; system load changes timings.

The depth test independently requires a red foreground cube at the center, unchanged by swapping the two mesh rows. Save/reopen and cache purge must preserve pixels. Normal render entry is checked for actual acceleration. Default generated image inspected visually. Native interactive input, Windows/DX12 and 4K: NOT RUN. The wider native 3D roadmap remains incomplete.

Since 0.44.0, Composition.sceneSamples optionally selects four-sample coverage on
the same rasterizer; one-sample projects preserve their previous behavior. See
SCENE-ANTIALIASING.md for resolve, cost and validation.

### 0.45 smooth native primitives
Triangle packets now contain 60 FP32 words with three corner normals; perspective-correct per-sample interpolation supports analytic sphere/cylinder lighting. Caps/cubes stay flat. This is an optional version-gated material setting, default off, and does not import OBJ normals/UVs or introduce PBR/shadows. See SMOOTH-PRIMITIVES.md.
