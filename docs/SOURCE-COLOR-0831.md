# Native primitive source-color fix — 0.83.1

Changing a cube, sphere or cylinder's **3D source → Source color** now updates all layers referencing that project item, across compositions. Modifier copies use the updated layer material too. Roughness, specular, texture, smooth normals and other material settings are preserved.

Previously, a source edit only changed a material if its RGB values exactly matched the old source swatch. Legacy/custom material colors and floating-point round trips could prevent the update. The source edit is now an explicit shared color assignment rather than an equality-based inference of inheritance.

Layer material colors can still be edited independently. A subsequent source-color change replaces those instance colors; editing only the source name, scale or geometry does not replace them. Existing project colors are not migrated on open. For a source already changed in an older version, change its swatch again to apply it to existing instances.

Implementation: `src/lighting.rs::update_source_color`, `src/primitives.rs::edit_source`, and the Properties panel hint. Regression coverage in `tests/primitive_sources.rs` checks distinct/rounded instance colors across compositions, preservation of other material settings, visible rendered changes, save/reopen and undo. Existing source geometry and future-instance tests remain.

Validation results are recorded in the current handoff. No project format, renderer or dependency changes. Native interaction and Windows checks are separate from automated tests.

`python3 tools/validate.py`: PASS, 360 tests. The new targeted source-property tests also pass independently with `sh tools/cargo.sh test --offline --locked --test primitive_sources`. `python3 tools/validate_gpu.py`: PASS, including 164 correctness cases and native 3D source-edit/modifier coverage. Native interaction and Windows checks NOT RUN.
