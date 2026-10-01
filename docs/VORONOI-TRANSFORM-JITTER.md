# Voronoi transform and jitter controls

The Voronoi generator keeps its existing `scale`, `speed`, and `seed` parameter IDs. Its external package is now version 1.1.0 and adds `offset_x`, `offset_y`, `rotation`, `phase`, and `jitter`.

`Offset X` and `Offset Y` translate the pattern in image pixels, `Rotation` rotates around the canvas center in degrees, and `Scale` remains the cell size in pixels. `Phase` adds a horizontal translation in cell units. It composes with the existing `Evolution` (`speed`) motion and does not imply a looping animation. `Jitter` controls how far each feature point is displaced from its cell center: 1 retains fully randomized locations, while 0 places points at cell centers.

The new values default to zero translation/rotation/phase and full jitter. Those defaults preserve the original sampling expression and exact old-project output. Bounds are ±100,000 pixels for offsets, ±360 degrees for rotation, ±1,000 cells for phase, and 0–1 for jitter. Malformed non-finite values fall back to those defaults; finite out-of-range values clamp to the documented limits. The host renderer and external worker use the same coordinate convention and deterministic feature-point hash.

`python3 tools/render_voronoi_controls_review.py` regenerates the control preview in `out/voronoi-transform-jitter-review/`. It uses the checked-in external worker's Voronoi function and labels each panel's settings. This is a texture comparison, not an application UI screenshot.

Focused checks: `sh tools/cargo.sh test --offline --locked --test voronoi_transform_controls` and `python3 -m py_compile examples/plugins/external-builtin-voronoi/generator_worker.py tools/render_voronoi_controls_review.py`.
