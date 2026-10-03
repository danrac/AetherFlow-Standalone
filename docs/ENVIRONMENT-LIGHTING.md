# Diffuse environment lighting — 0.56.0 tested baseline

In Properties → Material & Scene Lighting → Diffuse environment, select an imported latitude/longitude image. EXR preserves linear HDR input; ordinary images use the existing sRGB decode. Intensity scales the lighting; Yaw rotates the image about world Y. None bypasses the effect. These settings are shared by the active composition and use the existing undoable Material command. Import a 2:1 panorama for conventional latitude/longitude layout. The image illuminates authored materials; it does not replace the composition background.

This is low-frequency diffuse image-based illumination. It does not implement reflections, specular image lighting, environment shadows, PBR or an HDRI generator. Ambient is independently additive, so set the existing Ambient to zero to inspect environment-only illumination. Native direct lights and their opaque shadows continue to work alongside the environment.

## Data and rendering

Optional Light.environment stores {source: image item ID, intensity: 0–100, rotation: ±36000 degrees}, with environment-lighting.v1 admission. Missing/wrong-type image references are rejected; clear the environment before deleting its item. Save, relink and collection use ordinary project image assets. Settings are not keyframeable in this increment.

Decode uses existing bounded media resources. Per scene preparation, 64×32 bilinear latitude/longitude samples are integrated with exact latitude-band solid-angle weights into nine real spherical harmonics. The diffuse convolution divided by π applies band multipliers 1, 2/3, 1/4. This independently implemented approximation follows the mathematical approach in [Ramamoorthi and Hanrahan, 2001](https://graphics.stanford.edu/papers/envmap/); no source code or example light probes are copied. No dependency or model is added.

The panorama center faces +Z, quarter-right faces +X, top faces −Y (composition Y is down); the horizontal seam wraps at −Z. Positive yaw rotates +Z toward +X. Source RGB is straight linear sRGB, multiplied by source alpha for emitted radiance; negative radiance is clamped during analysis. Positive HDR values are preserved. The evaluated low-order irradiance is clamped only at zero to bound ringing, multiplied by material/base-texture color, and added before the existing single premultiplication. Image alpha does not replace surface alpha.

Nine RGB coefficients are passed to both CPU and GPU; GPU scene packets now contain 57 vec4 records. Existing source decoding is cached; coefficients are recomputed from 2048 samples per preparation, so there is no independent stale coefficient cache or project-owned derived asset. Sharp/small light sources may be poorly represented and should use direct lights. No maximum-resolution real-time claim is made.

## Validation

`tests/environment.rs` compares constant HDR and analytically integrable directional radiance against independent expected diffuse values (absolute tolerances 0.004 HDR and 0.002 directional), and checks binding/save/undo/refusal/cache purge. `verify_scene_gpu` includes white, directional-gradient, rotated, HDR and bypass EXR scenes. CPU/GPU tolerances remain max 0.002, mean 0.00005, silhouette fraction 0.001. Final CPU and Metal regressions passed; see NEXT-VERSION-HANDOFF.md for evidence. Native input and Windows remain NOT RUN.
