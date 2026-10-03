# Turbulence Noise detail controls

Turbulence Noise now exposes three bounded fractal-noise controls:

| Control | Default | Range | Meaning |
| --- | ---: | ---: | --- |
| Octaves | 4 | 1–8, integer | Number of deterministic detail layers |
| Lacunarity | 2.0 | 1.0–4.0 | Frequency multiplier between layers |
| Persistence | 0.50 | 0.0–1.0 | Amplitude multiplier between layers |

Each octave samples the existing seeded smooth value-noise field. The renderer
multiplies frequency by lacunarity and amplitude by persistence, then divides
the sum by the sum of amplitudes. The fixed legacy expression remains the
default path, so older projects without these parameter keys preserve their
existing pixels. A legacy fractional octave value is rounded to the nearest
integer for evaluation; controls are clamped to their declared bounds, and
non-finite controls fall back to the defaults. The host fallback and external
worker use the same normalization and octave order.

The effect stays in linear premultiplied RGBA: generated grayscale is blended
into premultiplied RGB using the source alpha, while alpha itself is unchanged.
It does not clamp HDR source values.

The deterministic review project is
[`examples/turbulence-noise-octaves-review.json`](../examples/turbulence-noise-octaves-review.json).
The rendered comparison is
[`out/turbulence-noise-octaves-review/contact-sheet.png`](../out/turbulence-noise-octaves-review/contact-sheet.png),
with exact settings in the adjacent
[`comparison.html`](../out/turbulence-noise-octaves-review/comparison.html).
Both panels use scale 36 px, evolution 0, seed 17, amount 0.92, and the same
320×320 solid input; only octave, lacunarity, and persistence differ. The image
is a generated fixture, enlarged with nearest-neighbor sampling for review.

`tests/turbulence_noise_controls.rs` compares the host result against an
independent seeded reference and checks external-worker parity, including
default compatibility, fractional alpha, transparent pixels, HDR inputs,
bounded and non-finite controls. The external package is version 1.2.0; its
stable effect ID and worker protocol remain unchanged.

## Transform and phase controls

Scale is shared with Transform; Offset X and Offset Y translate the texture in
input-image pixels (each bounded to ±100,000), and Rotation rotates texture
coordinates around the input-image center (−360° to 360°). Pattern Phase is an
additive offset in noise-field coordinates (−1,000 to 1,000). It does not
promise a loop. Existing Evolution remains serialized as `speed` and continues
to animate as time × speed; old speed animation keys are unchanged. With zero
offsets, rotation, and phase, the evaluator takes the original sampling
expression directly.

The transformed reference test covers a non-square image, two rotations and
translations, animated legacy Evolution, alpha/HDR, and external-worker parity.
The generated review project and render live at
[`examples/turbulence-noise-transform-review.json`](../examples/turbulence-noise-transform-review.json)
and [`out/turbulence-noise-transform-review/contact-sheet.png`](../out/turbulence-noise-transform-review/contact-sheet.png).
