# Luma Key — native effect

Apply **Effects → Keying → Luma Key** to the selected layer. In Effect Controls, adjust Minimum/Maximum luminance and Transition width, invert the matte if needed, then refine Clip black/white, gamma, Grow/shrink and Feather. Every creative value uses the existing effect keyframe controls. The visibility icon bypasses the effect; Reset restores defaults and removes its animation. Mix blends original/keyed premultiplied pixels.

**Inspect matte** opens the shared Key Matte inspector (retaining the legacy Chroma Key panel identity for saved workspaces). Raw matte and Refined matte are viewer-only modes. They never change saved effect parameters or exported images. Chroma Key still has screen sampling/despill; Luma Key deliberately does not expose those controls.

## Color, units and limits

Analysis uses straight scene-linear sRGB luminance Y = 0.2126 R + 0.7152 G + 0.0722 B. Unit luminance is linear white, not display-encoded brightness. RGB is safely unpremultiplied; source alpha at/below 1e-8 yields zero raw matte. Lower and upper endpoints are sorted, so reversed endpoints remain deterministic. With zero transition width, values inside the inclusive range are kept. Positive width adds cubic smoothstep transitions below the lower endpoint and above the upper endpoint. Inversion (value >=0.5) follows raw generation.

| Control | Default | Range / units |
|---|---:|---|
| Minimum / maximum luminance | 0.1 / 16 | 0–64, scene-linear luminance |
| Transition width | 0.1 | 0–16, same luminance units |
| Invert | Off | Boolean threshold at 0.5 if animated |
| Clip black / white | 0 / 1 | 0–1 matte |
| Gamma | 1 | 0.1–10 |
| Grow / shrink | 0 | −16 to 16 input-image pixels, rounded |
| Feather | 0 | 0–16 input-image pixels, rounded box radius |
| Mix | 1 | 0–1 |

The existing keyer performs matte shaping, separable square min/max morphology, separable box feather, and compositing. This is not an edge-aware roto refinement or temporal denoiser. Output alpha is incoming alpha × refined matte; straight RGB is retained and premultiplied once. Positive working-space highlights are not globally clamped by keying, though values outside the selected luminance interval become transparent. Upstream masks/alpha remain authoritative. No despill, color reconstruction or automatic foreground segmentation is implied.

## Integration and evidence

`luma.rs` implements raw analysis; `chroma.rs`, `gpu_chroma.rs` and `shaders/chroma.wgsl` share the existing bounded refinement pipeline. The `luma_key` catalog entry uses image-effects.v1/color-effects.v1 admission, native parameter animation, normal effect-stack edits and undo. Compatible normal-over compositions use resident key/matte passes; unsupported stack arrangements use the existing per-effect GPU boundary/CPU fallback. No new dependency, model or download is needed.

`tests/luma.rs` covers independent mid-transition alpha, HDR/incoming alpha, inversion, degenerate clipping, borders/refinement, bypass, animation, save and undo. `examples/verify_luma.rs` requires a real GPU, compares four fixtures at maximum RGBA error <=0.00005 and composite error <=0.0001 over black/white/red backgrounds, and checks normal composition evaluation and exact save/reopen/cache purge. Its generated luma-key.afp/ramp.png are the portable demo. Native mouse acceptance and Windows remain NOT RUN; final commands and results are in NEXT-VERSION-HANDOFF.md.
