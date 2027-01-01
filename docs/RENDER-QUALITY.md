# Soft shadows, metallic materials, transmission and fine sampling

Validated for local build 0.86; native interaction acceptance remains pending.

## Artist controls

- Select a native light layer in Properties. Enable **Opaque shadows**, increase **Shadow spread**, and choose 4, 8 or 16 shadow samples. Point-light spread is a world-pixel radius; directional spread is an angular radius in degrees. Zero spread preserves hard shadows. These are static settings; existing animated light controls remain available.
- In a mesh layer's material or a named text material, choose **Metallic / Roughness**. Metallic blends dielectric and metallic response; IOR sets dielectric reflectance, and Roughness controls the highlight. Existing materials remain **Conventional**. Named text materials apply through the front/back/side/bevel assignments already present.
- When **Emission** is above zero, **Emission color** tints the emitted linear-light contribution independently of the base color. This is useful for colored signs, screens, and neon materials without changing their lit surface color. The value is saved with the material and is shared by CPU preview, Metal preview, and export.
- **Transmission** mixes a material with the active environment irradiance and a bounded reflection contribution. Newly authored transmissive materials also use a deterministic screen-space background refraction sample from the composited input behind the contiguous 3D group. They attenuate direct light through newly authored transmissive occluders using bounded scalar transport plus a linear-light per-channel tint. This is useful for glass-like plates and previews, but it does not trace through same-group scene geometry or produce sample-varying colored shadow edges. With no opaque background, it falls back to the environment contribution.
- In composition settings choose **Fine · 16 samples** or **Ultra · 64 samples** for scene antialiasing. These are independent of viewport resolution. They affect preview and export, so prefer fewer samples while navigating; Ultra is intended for final-quality stills or short renders.

## Processing and limits

The shared CPU reference and GPU scene shader use fixed 4×4 and 8×8 pixel grids for fine and Ultra sampling. Samples resolve into premultiplied linear floating-point color. This is raster quality, not a path tracer. CPU memory grows with the number of samples; scene resolution remains capped at 2,073,600 pixels.

Soft shadows average deterministic rays over a projected disc using a fixed golden-angle pattern. CPU and GPU share precomputed disc directions; soft-ray origins are quantized to 1/64 world pixel and directions to 1/4096 and intersections use a small conservative barycentric edge tolerance. Soft shadows reject triangles within the origin-plane bias to prevent surface acne; excessive bias can lose nearby contact shadows. Opaque occluders use the existing triangle visibility path and its bias/bounds; newly authored transmissive occluders multiply direct-light visibility by their scalar transmission, then apply their clamped linear RGB tint to the surviving direct light. The light's central direction still determines illumination and highlights: this is a shadow-spread approximation, not a finite area-light BRDF. Tint is evaluated on the deterministic central transport factor for soft shadows, so this is not a colored area-light model. More samples reduce visible steps at additional cost. No temporal jitter or accumulation is used, so arbitrary frame order is deterministic.

**Dense opaque casters.** Turning on opaque shadows previously rejected a
3D group above 4,096 opaque triangles even if the unshadowed scene rendered.
Up to 65,535 opaque caster triangles per 3D group are now admitted. Above
4,096, the scene packet adds a bounded hierarchy of world-space bounds; the
GPU skips branches a ray cannot hit and tests the original triangles at
the leaves. Geometry, light settings, bias, and soft-shadow samples remain
unchanged. Transparent transport retains its separate 4,096-triangle limit
and original traversal order. Existing texture, mask, and raster-resource
limits still apply.

The `opaque_shadows` native-device test uses the same LightSettings edit
and strict GPU preview path as Studio. Its two native 64-segment spheres
and receiver reproduce the former failure, then verify visible shadows,
Full and Quarter rendering, and Undo. The GPU hierarchy is built from
geometry metadata on CPU; production shadow shading and compositing stay
on GPU.


The optional material uses GGX distribution, separable Smith masking and Schlick Fresnel with Lambert diffuse attenuated by Fresnel and metallic. Roughness has an internal minimum of 0.08 to bound sharp specular highlights. IOR is bounded to 1–3 and metallic to 0–1. Emission is additive and now has an independent linear RGB tint. Colored emission intentionally uses the validated CPU reference path until its device shader packet contract is validated; legacy white emission remains GPU-eligible. Environment reflections still use the existing spatial mip-blur approximation; they are not GGX-prefiltered image-based lighting or scene reflections. `screen-refraction.v1`, `transparent-shadows.v1` and `colored-transparent-shadows.v1` keep newly edited transmission on the CPU reference path until the device shader has equivalent background, colored-transport and shadow contracts. Subsurface scattering and traced reflections remain unimplemented.

Mathematical background: [Filament's physically based shading reference](https://google.github.io/filament/main/filament.html). This implementation uses separable Smith masking, not the height-correlated variant in that reference. No renderer dependency or third-party shader source was added.

## Data and automation

Optional fields preserve old defaults. Admission features are `soft-shadows.v1`, `pbr-materials.v1`, `emission-color.v1`, `transmission-material.v1`, `screen-refraction.v1`, `transparent-shadows.v1`, `colored-transparent-shadows.v1`, and `scene-quality.v1`. Settings use existing LightSettings, Material, TextMaterial and SceneSamples transactions and capability metadata. Save/reopen preserves them; undo restores the previous document atomically. The current scene packet reserves displacement metadata records and uses a 72-record stride; transmission occupies the previously unused fourth component of record 69. The device light-occluder packet keeps the established header and stores opaque count in the low 16 bits and transparent count in the high 16 bits; each transparent record is three padded positions followed by `[transmission, red, green, blue]`. When present, the opaque hierarchy follows those caster records. An inline pre-group background follows the hierarchy as packed premultiplied RGBA pixels; the WGSL path has bounded bilinear refraction sampling and per-channel shadow transport. Colored emission and screen refraction, plus transmissive groups that need device/CPU parity, still fall back to the CPU reference until end-to-end device admission is enabled.

## Validation

Independent tests in `tests/render_quality.rs` cover closed-form normal-incidence BRDF values, finite extremes, backfaces, fractional shadow visibility, determinism, feature admission, atomic undo/redo and serialization. `tests/text3d.rs` checks independently known 12/16 coverage on a translated edge. `examples/verify_scene_gpu.rs` includes directional/point soft-shadow, dielectric/metal and fine-sampling cases using the standard CPU/GPU tolerances.

The scene GPU regression passed on Apple M4 / Metal, with zero coverage disagreement in the new cases. At 640×360, four completed timings including planning/upload/readback measured: directional 16-ray soft shadows 184.6–194.4 ms; point soft shadows 168.4–182.8 ms; metallic materials 1.65–1.77 ms; fine 16-sample raster 3.82–4.02 ms. These are distinct fixtures, not additive timings or universal throughput. Soft-shadow CPU references took approximately 14.6–14.9 seconds; shadow cost is substantial with the current triangle traversal. They are not yet suitable for fluid full-resolution navigation at high sample counts. Use lower shadow samples and viewport resolution while working. No new memory or 1080p soft-shadow benchmark is claimed.

New-case maximum CPU/GPU channel error was 1.2e-5 (limit .002), with mean error below 2.2e-8 (limit .00005). The independent 16-sample coverage and settings persistence checks passed. All 370 standard tests and the full Metal GPU suite pass. The local 0.86 package includes these changes. Native gesture testing and Windows are NOT RUN; 4K is NOT RUN because of the document pixel cap. Do not infer production readiness from these fixtures.


Exact checks: `python3 tools/validate.py` and `python3 tools/validate_gpu.py`.
When run inside the restricted Codex process sandbox, adapter enumeration can
fail even though the Mac has a supported GPU; in that case the validator writes
`out/gpu/validation-report.json` with `status: "not_run"` and records the
reason. Run the same command with native host GPU access for actual device
coverage. This Mac mini's native run passed the complete suite on Apple M4 / Metal
on 2026-09-23; see `docs/NEXT-VERSION-HANDOFF.md`. A genuinely headless host
without Metal/DX12 hardware still cannot provide GPU comparison evidence.
Reports: `out/prototype/validate-render-quality-release.log`,
`out/prototype/gpu-render-quality-suite.log`, and `out/gpu/mesh-scene.json`.
Generated editable examples: `out/gpu/mesh-scenes/native-soft-shadow.afp`,
`native-point-soft-shadow.afp`, `pbr-metal.afp`, and `fine16.afp`.
