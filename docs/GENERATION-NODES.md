# Image and HDRI generator nodes

## Current provider workflow (local 2026-12-07, unpublished)

Image Generator has an explicit application-level provider choice: the legacy
selected package or **FLUX.2 Klein 4B / MFLUX**. Existing Z-Image package admission
is unchanged; a FLUX selection never marks the Z-Image operation accepted.
FLUX requires the pinned model revision, verified MFLUX/MLX/Metal wheel payloads,
the worker and its three bundled adapter sources, and exact 128×128/512×512
Metal qualification. Actual normal-provider jobs at both sizes passed GPU
conversion/output-hash checks. An independent public-API probe retained both
versions, saved/reopened and connected/rendered the result through the GPU.
The original ignored test initially cleared its history between results; the
fixture was subsequently corrected and explicitly passed both real jobs,
two-version acceptance and save/reopen. The root-aware sources were requalified
at both sizes using the same output witnesses. See the
[model/provider evidence](RUNTIME-MODEL-CATALOG.md) for dated boundaries.
A later live opening of the saved FLUX smoke project showed its composition
image and Timeline layer. Native Generate-button interaction remains unverified.

For the FLUX path:

1. In Runtime Manager, set the **Model library → Folder**, then expand
   **Components and providers**.
2. Bind the existing FLUX model folder and its MFLUX virtual-environment folder.
   Bind the environment directory containing `pyvenv.cfg`, not a resolved system
   Python executable. Files are neither downloaded nor moved by binding.
3. Verify both components, then explicitly choose **Use FLUX Image Generator**.
4. Add Image Generator, enter a prompt/seed and choose 128×128 or 512×512.
   Generate explicitly; progress and Cancel use the existing job lifecycle.
5. Bind a Composition Input to your target project comp, then connect the
   generator's **Image** output directly to a **Timeline Layers** socket. The
   connection creates an editable layer; a Viewer is optional.
6. Select the generator and choose **Output version** to change the retained image
   sent through that connection. Connected comp layers follow the selected version
   without reconnecting or rerunning inference. The selected asset's name/type
   follow the selection too; existing layer placement, timing, and order remain
   attached to the same layer.

Each Image Generator owns its own prompt, seed, retained versions, and selected
output. Several generators can feed separate Timeline Layers sockets of one
Composition Input. Changing Generator A's output version updates A's connected
layer(s); it does not change Generator B's selected version. Multiple connections
from A all follow A's selected output. This is live source selection, not a version
pinned separately by each destination comp. New generation retains another
version and selects it as the generator's latest output. Existing projects use
the same stored selected-asset field; no project format migration is required.

The provider/model/runtime choices are profile data; project prompts and retained
versions remain unchanged. Selected-library generation scratch is stored under
`.aetherflow/cache/jobs` in the library. Supported component enablement controls
new-job admission; enabling does not pre-load a model or start generation. Generation never runs during rendering. HDRI uses its
separate legacy package path and remains a 256×128 research model. A newly rebuilt
HDRI-only package passed the production Studio import/GPU EXR readback check;
this does not establish production panorama quality or Z-Image acceptance.
See [Runtime model locations](RUNTIME-MODEL-CATALOG.md) for stores, model trust,
caption/Roto boundaries, exact receipts and the version-unchanged local launcher.

The current Runtime Library Bounds launcher uses a separate marked profile with
qualified FLUX, verified captions and the selected research HDRI runtime under
`/Volumes/FrameFusion_C/AetherFlow-Local-AI`. The original HDRI package remains
retained, but the new profile no longer depends on its source-tree `out` path.
The storage migration and current build are recorded in
[model-library management](MODEL-LIBRARY-MANAGEMENT.md) and
[storage locations](STORAGE-LOCATIONS.md). See the dated smoke project below for
the later bounded native opening; full control acceptance remains incomplete.

## If Image Generator reports a package refusal

“Generation operation is not accepted by this package” means the selected legacy
package does not declare the requested operation. Moving model files or opening a
saved project does not select FLUX: provider and component bindings belong to the
application profile. Use **Components and providers → Use FLUX Image Generator**
after binding and verifying the existing model and runtime. HDRI remains a separate
package selection; accepting HDRI does not accept image generation.

The 2026-12-07 configuration inspection found that the normal profile still selected
an older package without `image_generate`, while the Runtime Library Bounds test
profile explicitly selected qualified FLUX. There was no running Studio process at
inspection, so the app/profile that originally displayed the error could not be
attributed. Launching a `.app` directly can omit the isolated profile configured by
its `.command` launcher. Use the matching launcher when testing isolated settings.

The Runtime Manager's **managed ready** total counts three groups: Captions,
Roto Brush, and Image & HDRI generation. Generation requires both image and HDRI
readiness for that group to count as fully ready. This total is neither the number
of image models nor an inference result. Caption bindings, component enablement,
and the signed Roto helper's capability probe can affect the other groups.

## Saved FLUX-to-composition smoke project (local 2026-12-07)

The local artifact folder `out/local-test/flux-image-generator-comp-20261207`
contains `Generated Images.afp`, its copied image asset, the marked test profile,
and `Open Generated Images.command`. The launcher selects that profile and opens
the saved project with the existing Runtime Library Bounds 1.02.33 app; no new
application build or model download was needed. These are local development
artifacts, not published release files.

The graph is **Image Generator → Composition Input (Generated Images) → Viewer**.
The Image output connects to the first **Timeline Layers** input; no intermediate
conversion node is required. A real normal-provider 512×512 job completed on
MLX Metal in 19.569 seconds after 8 ms admission, with reported peak MLX allocation
of 4,772,862,804 bytes. This is one job, not a general performance guarantee.
Public-API acceptance, generated-layer connection, project save/reopen, retained
version and editable layer identity passed. `project-smoke-summary.json` and
`diagnosis.json` in that folder record the run and profile diagnosis. This evidence
is not a native Generate-button acceptance claim. A subsequent frame-0 production
headless GPU render passed at 512×512 / 32 bpc; independent decoded RGB comparison
against the retained PNG found zero changed pixels (see
`headless-gpu-preview-receipt.json`). A native launch through the dedicated launcher
then showed “Generated Images,” its generated image in the Composition viewer,
and its single generated Timeline layer. The startup About overlay remained
visible; the remaining click/Node Editor/Runtime Manager checks could not be
completed because desktop control timed out. This does not establish a native
Generate-button result or the live Roto readiness count. The profile's
`readiness-receipt.json` verifies Captions and Image/HDRI (2/3 groups before the
app-side Roto helper probe).

## Historical legacy-package migration status

Current local migration status (2026-10-27, unpublished): generation launch requires an accepted
per-operation GPU capability. The previously installed 0.88 CPU package is not
accepted by that path; existing projects, generated assets, prompts, and retained
versions remain readable. The source default builder now produces an HDRI-only
GPU package without copying model weights; its exact package passed the named MPS
Studio result and GPU readback gate, and its Image operation refused before worker
launch. The installed and development packages were not replaced or selected, so
they still need an explicit update to use the new worker. Legacy Z-Image generation remains
GPU-unaccepted. Hands-on artist acceptance is still pending.
The local inspector now offers explicit 128×128 and 512×512 image sizes. Other
saved dimensions remain intact until the user chooses a supported size; they
cannot start an image job. The package must declare both exact validated shapes
and an accepted macOS MPS operation before image launch is admitted. These
controls do not enable an unaccepted package. Private packaged-CLI runs at both
sizes completed on MPS with exact retained GPU-baseline PNGs; independent model
correctness and real Studio acceptance remain separate open gates. See the
[GPU migration audit](GPU-MIGRATION-AUDIT.md) for the run scope and evidence.
Evidence: [three-prompt MPS comparison](../out/perf-audit-2026-10-08/preview-workers/generation-hdri-mps-v9-20261010/RESULT.md)
(SHA-256 `1a47ded2722f3a89493d2f5259bef64697e8d20983451b46a67fed37b7405423`)
and [packaged HDRI Studio v2 gate](../out/perf-audit-2026-10-08/preview-workers/generation-gpu-worker-v2-integration-20261010/RESULT.md)
(SHA-256 `66ffb7e820590698b30427963d11428ec75b916f767a21f1b42b01904bf8c858`).

## Artist workflow

In **Node Editor → Library → Generation**, add **Image Generator** or **HDRI Generator**.
Select the node and enter a prompt in its inspector. Image generation uses the explicitly selected provider: qualified FLUX bindings
or an accepted legacy GPU package. Legacy HDRI uses its separate accepted package;
an older CPU-only legacy package reports **GPU update required**. Connect a
successful node's **Image** output to the workflow Viewer, Render, Generate
Texture Maps, or Composition Input Timeline Layers socket. Generated results are ordinary image items in the Project
panel and remain usable in compositions and existing 3D material controls.

The Image Generator offers 128×128 or 512×512 and a seed. Projects can still
retain other valid saved dimensions; the inspector asks for an explicit size
choice rather than silently rewriting them. The controls are included in the
October 27 R8 local test app; live interaction acceptance remains incomplete.
HDRI generation is an explicitly labeled **internal research** baseline at 256×128,
with limited English semantic vocabulary. Its deterministic network does not use
an image-generation seed. It is not a high-resolution production panorama model.

**Runtime Manager → Image & HDRI generation** lists installed model files and
operation readiness separately. Installed files for an unaccepted operation are
shown as **Update required**, not missing. **Use installed generation package…**
selects a separately installed package; its per-operation GPU capability controls
whether work can launch. Internet downloads, independent component updates, and a
public package feed are not implemented. Missing dependencies give an actionable
error, never a simulated result. Projects do not install or execute model code
when opened.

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

The source default builder now emits an HDRI-only package that marks only
`hdri_generate` accepted on MPS, leaves `image_generate` false, records the
executable hash separately from source hashes, and does not copy model weights.
The exact package passed the Studio commit and GPU EXR readback test; image
generation was refused before worker launch. Build into a new empty destination
with `tools/generation/build_runtime.py --output <empty-directory>`. The app's
already-installed default and development packages remain unchanged and still
need an explicit package update. This is an interim capability, not completion of
GPU image generation.

The unpublished source also includes `tools/generation/build_image_runtime.py`
and the separate staged image worker/controller modules. This additive candidate
builder checks the reviewed source hashes and still marks image generation
unaccepted. It does not replace the default HDRI builder, provision models,
select a runtime, or establish independent image-model correctness. Its Main-path
checks passed 35 Python unit tests plus three direct manifest-function checks;
no new package was built by those checks. See the [source integration receipt](../out/gpu-development/20261027/generation-v7-main-integration-apply/POST-APPLY-VALIDATION-RECEIPT.json).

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
`tools/generation/build_runtime.py --output <empty-directory>` builds the current
HDRI-only worker and Python/native dependencies without copying model weights.
The earlier image-package builder can import explicit local model sources; that
path is not accepted for GPU image generation. The package records exact dependency
and notice inventories plus model receipts. It is a local test package, not a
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

The 0.88 CPU-package validation is historical: its one packaged editor test
reported Z-Image-Turbo on MPS at 256×256, seed 42, nine steps in 147.75 seconds,
and HDRI on CPU at 256×128 in 13.51 seconds. These were single end-to-end
observations, not current GPU acceptance or steady-state benchmarks. The newer
research HDRI MPS worker has separate named GPU math/model comparisons and a
packaged Studio result gate. A separate HDRI-only package profile used three
worker processes and measured 34.131 seconds cold, then 1.001 and 1.031 seconds
with warm OS/page cache; the EXR outputs were byte-identical. Its internal model
stage durations are asynchronous enqueue/aggregate measurements, not isolated
GPU execution times. The source default builder now builds this HDRI-only package;
the app's installed package remains unchanged.
Full Z-Image inference, Image GPU admission, hands-on artist acceptance, and
Windows execution remain unverified. A no-load staged preflight currently refuses
because host-available memory (16.09 GB) is below its 20.06 GB staged-phase floor;
no checkpoint tensors were opened. Tiny synthetic MPS probes passed Qwen3 but the
AutoencoderKL decoded-output comparison remains just outside its declared bound
(0.02108 normalized maximum versus 0.02). The consolidated private RGB8 ties-to-even gate passed on MPS with exact
Diffusers/PIL bytes for 16,257 BF16 unit-interval values and 24 FP32 tie/adjacent
values. It loaded no checkpoint and does not establish full-model inference.
See the [final staged bundle report](../out/perf-audit-2026-10-08/preview-workers/generation-zimage-staged-final-v1-20261010/RESULT.md)
and the [authorized-host MPS pack report](../out/perf-audit-2026-10-08/preview-workers/generation-zimage-final-pack-v1-20261010/RESULT.md).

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
