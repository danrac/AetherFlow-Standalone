# Gradient positioning and ramp controls

The built-in linear Gradient adds normalized **Center X** and **Center Y** controls (0–1 fractions of the canvas width and height), **Spread** (0.25–2 times the existing canvas-spanning extent), and **Midpoint** (0.1–0.9 ramp position). The midpoint maps to an equal blend of the two endpoint colors; 0.5 is linear. Angle remains in degrees. This slice deliberately keeps gradient mode linear.

Projects with these fields omitted, and projects with all four defaults (0.5, 0.5, 1, 0.5), use the prior projection expression directly, preserving the old pixels. The external package manifest is version 1.1.0 and its worker follows the same equations. Missing legacy fields default to the new controls' neutral values.

Validation: `tests/gradient_controls.rs` compares the host to an independent reference and the packaged worker on a non-square image at multiple angles, validates defaults/bounds, transparent pixels, and shifted-center direction. Review scene: `examples/gradient-controls-review.json`; render with `sh tools/cargo.sh run --offline --locked --release --bin afs -- render examples/gradient-controls-review.json --frames 0 --output out/gradient-controls-review/render`.

## Effect-upgrade backlog

This is a ranked, code-audited backlog, not a claim that all catalog effects are upgraded:

1. **Voronoi Noise** — expose cell size, feature-point jitter, and edge/cell mode; its current controls are the generic scale/evolution/seed trio.
2. **Distortion family** (Turbulent Displace, Fractal Displace, Wave) — expose displacement direction and edge handling; current controls are generic scale/evolution/seed.
3. **Particles** — expose count/density, lifetime or trail, and size variation; current controls are size/speed/seed.
4. **Blur and Glow** — add blur shape/edge mode and glow compositing/quality controls; Glow currently has radius/threshold/softness.
5. **Color finishing** (Curves, Tint, Hue, Contrast, Saturation) — add per-channel or curve-point editing where current controls are numeric scalar rows.

Each family needs its own legacy-render branch, schema/package compatibility, parity tests, and visible fixture before it is considered upgraded.
