# Runtime Manager visual evidence

The [CEP reference](runtime-manager-cep-reference.png) comes from the original AetherFlow CEP source documentation. Its CSS defines the graphite surfaces, muted labels, teal actions, 6-pixel card corners, summary tiles, and two-column component grid used by the native Runtime Manager.

The [wide preview](runtime-manager-preview.png) and [narrow preview](runtime-manager-preview-narrow.png) render the production native Runtime Manager widgets through egui and the native Metal renderer, with the shared Studio theme. The [wide installation preview](runtime-manager-installing-preview.png) and [narrow installation preview](runtime-manager-installing-preview-narrow.png) show progress and cancellation inside the active component card. Narrow layouts stack cards and summary tiles without clipping the primary actions.

These are offscreen UI captures using illustrative missing component bindings and a synthetic installation progress snapshot. They do not download models or establish live desktop, clean-machine, or inference acceptance. The reported file-storage tile can include legacy files detected on the development machine independently of the fixture's missing bindings.

The regular `runtime_manager_install_clicks_dispatch_async_progress_completion_and_cancel` regression sends actual pointer events through the production card controls and an injected asynchronous installer. It verifies all four install actions, byte progress, duplicate-action blocking, cancellation, and completion/receipt refresh without external network requests.

To regenerate the four captures from source, set `AFS_PROPERTY_CAPTURE_DIR` to an absolute output directory and run the ignored Studio test `roto_ui::tests::capture_runtime_manager_cep_layout`. On macOS use `tools/macos_test_runner.py` as the Cargo target runner, as shown in `tools/validate.py`, to avoid scanning the crowded build dependency directory during CoreFoundation initialization.
