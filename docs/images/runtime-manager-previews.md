# Runtime Manager visual evidence

The [CEP reference](runtime-manager-cep-reference.png) comes from the original AetherFlow CEP source documentation. Its CSS defines the graphite surfaces, muted labels, teal actions, 6-pixel card corners, summary tiles, and two-column component grid used by the native Runtime Manager.

The [wide preview](runtime-manager-preview.png) and [narrow preview](runtime-manager-preview-narrow.png) render the production native Runtime Manager widgets through egui and the native Metal renderer, with the shared Studio theme. They use an isolated illustrative profile with no models installed. These are offscreen UI captures, not live desktop screenshots or evidence of model inference. The narrow layout stacks cards and summary tiles without clipping the component actions.

To regenerate from source, set `AFS_PROPERTY_CAPTURE_DIR` to an absolute output directory and run the ignored Studio test `roto_ui::tests::capture_runtime_manager_cep_layout`. On macOS use `tools/macos_test_runner.py` as the Cargo target runner, as shown in `tools/validate.py`, to avoid scanning the crowded build dependency directory during CoreFoundation initialization.
