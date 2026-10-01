# Image and HDRI generator nodes

Local alpha **0.88** (2026-09-15). Both packaged models passed actual inference
through the editor generation handlers. Hands-on artist acceptance is still pending.

## Artist workflow

In **Node Editor → Library → Generation**, add **Image Generator** or **HDRI Generator**.
Select the node, enter a prompt in its inspector, and choose **Generate**. Connect
its **Image** output to the workflow Viewer, Render, or Generate Texture Maps node.
The Node Canvas Viewer displays the connected result. Generated results are also
ordinary image items in the Project panel, so they can be used in compositions or
chosen as environment images by the existing 3D material controls.

The Image Generator offers dimensions (128–1024 pixels, multiples of 16) and a seed.
HDRI generation is an explicitly labeled **internal research** baseline at 256×128,
with limited English semantic vocabulary. Its deterministic network does not use
an image-generation seed. It is not a high-resolution production panorama model.

**Runtime Manager → Image & HDRI generation** lists the installed models, storage,
and locations. **Use installed generation package…** selects a trusted, separately
installed standalone package. This baseline supports local package selection;
Internet downloads, independent component updates, and a public package feed are
not implemented. Missing dependencies give an actionable error, never a simulated
result. Projects do not install or execute model code when opened.

Generation is explicit, one job at a time, with progress and Cancel. Models unload
when the worker exits. Editing the document, undoing, opening a different project,
or exceeding 30 minutes cancels an outstanding job. This conservative rule also
cancels on unrelated document edits; viewport navigation alone does not.

Each successful generation adds a retained version and switches the node to it.
Click an earlier version to use it again. Results and prompts survive project save,
reopen, undo/redo, and preview-cache clearing. Rendering never invokes a model.
Use the existing **Collect** workflow to move the project and its generated media;
Save As alone is not media collection. Workflow presets carry the generation recipe,
not a package of generated media or stale version IDs from another project.

## Contracts and implementation

- `src/generation.rs`: authored settings, retained asset IDs/provenance, package
  discovery, normal job launch, atomic document proposal for importing a result.
- `src/workflows.rs`: schema-gated `generation-nodes.v1`, source evaluation using
  the selected ordinary image asset, explicit Image output.
- `src/bin/studio_support/generation_ui.rs`: inspector and live editor commits,
  session/revision checks, cancellation, bounded scratch lifecycle.
- `src/language.rs`: existing process worker lifecycle reused. It has bounded
  request/response channels, Unix process-group cancellation, and Windows child
  termination. No inference runs on the editor thread.
- `native/generation/worker.py`: offline inference adapter. It checks model file
  hashes before use and returns only a fixed PNG/EXR output and provider identity.
  `panorama.py` ports the user-owned CEP network architecture without CEP coupling.

Image output is sRGB PNG, interpreted by the normal image/color pipeline. HDRI
output is scene-linear float32 RGB EXR, decoded from the model's 16-stop logarithmic
representation. It is not a display PNG relabeled HDR. Existing environment
orientation/reflection conventions apply. Texture-data export behavior remains
separate from color-image output.

Raw generation is not keyframe evaluation. Authored prompts/seed and retained
versions are document data; weights/runtime are application dependencies; temporary
output is disposable. Only a current job may propose a normal undoable document
replacement. Future renderer evaluations consume the retained file.

## Dependencies and packaging

Image model: **Tongyi-MAI/Z-Image-Turbo**, Diffusers ZImagePipeline, 9 inference steps,
guidance 0. Official model license: Apache-2.0. Full installed checkpoint content
is pinned by the local `files.json` SHA-256 inventory (not a guessed upstream commit).
[Model card](https://huggingface.co/Tongyi-MAI/Z-Image-Turbo),
[Diffusers API](https://huggingface.co/docs/diffusers/api/pipelines/z_image).

HDRI: the audited CEP `hdr-prompt-panorama-v0.3.0-candidate` checkpoint,
SHA-256 `ec432dab1831f14d9a34becdcb1ed0806ad181ac54a5c26cb7e0087b8bd9bb76`.
Its receipt explicitly says **internal-research-diagnostic-only** and
`productionAccepted:false`. No public redistribution or production acceptance is
claimed. Newer CEP HDRI candidates are not silently substituted.

Local build environment: Python 3.12.13, PyTorch 2.5.1, Diffusers 0.38.0,
Transformers 4.57.6, NumPy 1.26.4, OpenCV 4.11.0.86, PyInstaller 6.11.1.
`tools/generation/build_runtime.py` builds an isolated onedir worker with Python,
native libraries, and the source files required by Transformers' lazy imports.
`import_models.py` clones/copies explicit local sources into the standalone package;
source directories remain untouched, symlink-dependent packages are rejected.
`notices.py` retains installed license files. The package includes exact dependency
and notice inventories, plus model receipts. It is a local test package, not a
license-cleared public distribution; the complete transitive inventory still needs
release review and trimming. Windows packaging/inference is **NOT RUN**.

## Validation

`tests/generation.rs`: ungenerated output refusal, real image-file import,
PNG/EXR contracts, repeat generation with retained IDs, schema gate, standard
render evaluation, save/reopen and undo/redo. These are contract fixtures,
not simulated model quality claims.

`generation_ui::tests::changed_document_cancels_generation_and_preserves_newer_edit`:
live editor revision change terminates a controlled waiting worker and removes
scratch without changing the newer document. It tests lifecycle, not inference.

`examples/generated_nodes.rs` takes actual worker PNG and EXR outputs plus their
sibling worker logs. It writes a connected two-workflow project and verifies that
Viewer and Render agree after save/reopen and undo/redo. The observed HDRI render
maximum is 11.754267; highlights survive EXR output. No claim of physically accurate
lighting recovery or seamless high-resolution panorama quality is made.

Actual packaged inference through `generation_ui::tests::real_models_commit_through_live_editor_handlers`
passed for both nodes (`out/prototype/generation-live-editor.log`). On Apple M4,
32 GB/macOS 26.5.2: Z-Image-Turbo on MPS, 256×256, seed 42, nine steps took
**147.75 seconds end to end**; HDRI on CPU, 256×128 took **13.51 seconds**.
These include startup, model hash checks/loading, inference, import and test render;
they are single observations, not steady-state throughput benchmarks. Peak memory
and individual transfer timings were **NOT MEASURED**. Larger image sizes are
available but were not benchmarked. Generation is offline and no model stays loaded
for cached playback.

The saved real-model editor fixture is `out/prototype/generation-editor/generation-editor.afp`.
The separate reproducible file-based fixture is `out/prototype/generated-nodes/generated-nodes.afp`.
A native linkage scan checked 582 worker/library files, finding no external
Homebrew/CEP/developer library dependencies (`generation-package-linkage.json`).
The earlier frozen-worker import/subprocess failures were fixed by source-file
collection, Jinja2 packaging and multiprocessing freeze support; they are not
counted as successful runs.

Final standard regression run: **378 tests PASS**, including formatting, all-target
lint, release build and independent/repeated render checks
(`validate-generation-final.log`). The full Metal suite also passed
(`gpu-generation-suite.log`). No skipped model test is used as evidence: the ignored
real-model test was separately and explicitly executed successfully.

The app is packaged separately from the optional generation package. For this
local test launch, `AETHERFLOW_GENERATION_DEVELOPMENT_ROOT` points to this checkout.
The verified `out/generation-package` selection has also been saved in the local
application profile for future launches. It can be changed in Runtime Manager. No model weights are
embedded in the project. The real 0.88 app opened the generated `.afp` through its native Open handler
(`generation-native-open.json`, status Project opened, pending false). Interactive
mouse/keyboard acceptance and Windows execution are **NOT RUN**.
