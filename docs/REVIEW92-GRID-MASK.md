# Review 92 — Grid material masks (candidate)

Grid remains the existing stock `com.aetherflow.builtin.grid` effect, ABI `rgba32f-effect.v1`; stock package revision 1.1.0 appends controls to uniform slots 16–30. Existing authored settings, old parameter order, host domain slots 32–39, and original legacy kernel arithmetic are unchanged. The shader chooses the exact old branch when the new controls are unused. Existing saved projects are not migrated or rewritten.

## Grid 1.2 follow-on: random cell values

Enable Random Cell Values to produce one seeded grayscale scalar per cell instead of line coverage. Cell Value Minimum/Maximum are 0–1, sorted if crossed; inversion reverses the seeded value within the interval. Grid spacing, anchor, seamless counts and optional edge distortion determine boundaries. Line visibility, width, opacity randomness, thickness randomness, feather, color, blend and global opacity do not affect the cell value. Positive seamless row/column counts wrap cell identities across tile periods, including negative anchors; zero preserves pixel-space spacing (not guaranteed image-extent seamless). Alpha is always one. It uses the same static certified numeric material role as the Grid mask and still refuses direct Normal. Existing line/Grid defaults and original shader paths remain unchanged.

Grid 1.2 retains manifest indices 0–30, appends Cell Values at 31 and endpoint controls at 32–33, and explicitly relocates the endpoints to GPU words 40–41 before host geometry occupies 32–39. Rebuild stock enrollment and signed package before qualification, never modify live app.

## Artist controls

- Vertical Lines / Horizontal Lines independently enable either axis. Both can be disabled.
- Vertical/Horizontal Thickness and Softness are in local texture pixels; `-1` inherits the old shared Border or per-axis Feather. Legacy Width and Height continue to work with Size From. Set Seamless Columns and Rows to positive integer counts to fit exact line periods within the local texture extent; `0` preserves legacy pixel spacing.
- Line Opacity Randomness and Line Thickness Randomness independently vary line coverage and thickness using a stable integer hash and Random Seed. Grid intersections use maximum coverage.
- Fractal Edge Distortion warps the stroke path using periodic value-noise, with Edge Noise Cells and bounded 1–6 octaves. Warp is limited to 45% of local line spacing so detail cannot overwhelm the pattern. Explicit positive row/column counts create mathematical periodicity in that dimension. Arbitrary nonintegral pixel spacing is not promised seamless. The noise repeats over the texture extent; its shape follows local layer coordinates.
- Opaque Grayscale Mask switches to linear grayscale RGB coverage (black background, white lines, alpha always one), independent of source alpha, color and blend mode. Invert and Opacity still affect the scalar. Ordinary visual Grid retains its existing color/compositing/alpha options.
- Use `Opaque Grayscale Mask` for editable shader graph materials: Grid Image → Roughness/Height/Occlusion, or Grid Image → Texture Maps → Normal. Grid is scalar, not an encoded tangent-space normal. Do not route scalar Grid RGB directly to Normal. The first certified Grid material tier is static; time-varying or expression-bound Grid material inputs refuse. Regular 2D Grid retains ordinary animation support for applicable controls.
- For slabs or wood, use a material UV mapping scale to repeat the tile physically on the model. The material keeps normal, roughness, base color and mask controls separate; Grid alone does not generate a complete paving/wood material or arbitrary UV unwrap.

## Qualification and provenance

New nondefault controls and associated animation/expressions require `grid-material-mask.v1`; the marker is enrolled via normal timeline, node graph, workflow and scalar-edit transactions. Material admission is restricted to the exact shipped and enabled stock package bytes plus explicitly opaque mask mode, not arbitrary plugins. The source-free provider is allowed only in this mode. Native GPU maps reject direct scalar Normal role, and the static-cache witness includes exact authored state and stock registry generation.

The original source branch (including blending arithmetic) and first 16 manifest records are byte-exact against sealed R91. The CPU reference demonstrates period seams, seeded variation, axis behavior and opacity/inversion. `tests/grid_material_native.rs` stages native scope/Undo/reopen/invalid guard tests and two explicitly ignored exclusive GPU probes. Run the CPU test first against the combined R92 core; then run the GPU tests single-threaded under an isolated exact current-source stock fixture (`AF_TEST_STOCK_EFFECTS`). GPU qualification must include actual native stock Grid texture, mask seam, separate directions, disabled axes, legacy omitted controls, real 3D Material/Texture Maps rendering and Undo/reopen. The CPU mathematical witness alone does not qualify shader pixels.

Regenerate stock enrollment from combined source via repository `build.rs` (using current source `CARGO_MANIFEST_DIR`, never stale path-baked R91 enrollment). Rebuild the signed stock bundle with exact current manifest and WGSL; verify package hashes and native render. There is no registry ID or package count change. Do not overwrite signed R91 or live city.

## Shutdown diagnostic terminology

The observed R91 startup report was a dead marker from an earlier PID that had logged a scoped MCP permission refusal; normal startup code reports that refusal as status rather than exits, and no native crash report was present. A stale marker only proves an incomplete prior shutdown sequence. The dialog now says “Previous shutdown diagnostic” and explicitly distinguishes interrupted launch/force quit/restart from verified crash. The actual crash-detection and marker-ownership logic is unchanged.
