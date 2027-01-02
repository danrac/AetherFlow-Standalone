# Video Generation node

Add **Node Library → Generation → Video Generation**. There is one video node;
its **Workflow / Model** dropdown selects the backend without replacing the node.
New nodes select FastMetal WAN. The selected workflow determines the input names and requirements, available resolutions, frame rates,
length bounds, and Generate readiness. Unsupported or unavailable workflows do
not launch a worker or manufacture an output.

| Workflow / Model | Generation inputs | Availability |
| --- | --- | --- |
| WAN 2.1 VACE 1.3B | Optional Text; authored prompt otherwise | Local legacy text-to-video worker |
| FastMetal WAN 2.2 5B | Optional Image and Text; authored prompt otherwise | Experimental local Metal workflow |
| One-to-All Animation 1.3B v1 · body motion pilot | Required Character Image and Motion Video; optional Text | Bounded experimental pilot in the isolated candidate; full node run and visual review pending |

One-to-All's character reference supplies identity and style; there is no separate
Style Image port. The isolated candidate exposes an experimental body-motion
pilot at 384×512, 25 output frames and 24 fps. A verified local native GPU runtime,
model package and valid original inputs are required. Full node execution and
visual review remain pending; successful tensor or pose checks do not establish
character identity, usable digging motion or hand-to-tool contact.

Connect a generated node's **Layer** output to **Composition Input → Timeline
Layers** to use the selected saved clip in the actual composition. Its **Video**
output supplies a typed motion reference to another Video Generation node's
**Motion Video** input. An Object bound to a video asset also supplies Video.
Connecting a reference does not establish visual quality or enable an unsupported
runtime or recipe.

## One-to-All source and reference controls

Connect **Character Image** directly to an Object bound to the original image,
and **Motion Video** directly to an Object bound to the original video. Effect,
transform and generated intermediary branches cannot supply the original source
file and timing required for this workflow. The inspector reports unsupported
connections; no decoded still is substituted for a motion video.

**Source frames** are an inclusive interval displayed with the first source
frame numbered 1. Choose First and Last, then **Apply source range** when using
the initial defaults. The saved range uses original source frame ordinals;
output sampling preserves source presentation times, including variable-rate
footage, rather than reinterpreting frames at the output frame rate. Keep the
range within the clip and long enough for the selected output preset.

**Motion crop** and **Reference crop** use Left, Top, Right and Bottom fractions
of their original images, from 0 to 1. Include the full subject with margin.
Extraction must preserve aspect ratio before pose prediction and carry that
coordinate transform into alignment; mapping a widescreen skeleton directly to
a portrait canvas would distort its proportions.

The body-motion alignment policy chooses an observed driving anchor whose
pixel-space neck-to-hip direction best matches the reference torso. Equivalent
directions prefer the longer projected torso to avoid deriving limb ratios from
a foreshortened bent pose. The chosen frame and comparison scores are recorded.
Each visible limb can additionally be capped by its guide length divided by the
maximum confidently observed source length over the selected interval. These
independent two-dimensional caps do not infer 3D anatomy or reapply bilateral
maximum scaling. Witness frames and used ratios are recorded. This deterministic
body-alignment policy is a documented adaptation, not a claim of bit-identical
full-face retargeting by the upstream author pipeline.

**Reference pose → Automatic** is the default. The initial body-motion policy
requires genuinely predicted neck and twelve limb joints and omits the five head
joints and facial motion, whose human-pose predictions can be misleading on a
stylized character. Low-confidence body predictions refuse this route rather than
silently adopting imported controls. For a stylized character whose body-pose
prediction is unreliable, **Import reference pose…** accepts at most
32 KiB of strict JSON containing an original-image SHA-256 and exactly 18 BODY18
joints. Each joint has normalized `position: [x, y]`, `visible`, and `confidence`.
Visible joints require a positive confidence up to 1. Missing joints use
`position: [0, 0]`, `visible: false`, `confidence: 0`; absent facial or hand anatomy
must not be invented. The imported points are tied to the original image bytes,
not merely a similarly named asset. **Imported BODY18 points** shows the stored
positions and absence markers for review.

A successful import explicitly selects **Imported BODY18**. Choosing Automatic
keeps the imported data for a later explicit switch; it does not use that data as
a hidden fallback. **Clear imported pose** removes the payload and returns to
Automatic. An invalid import leaves the existing settings untouched. Imported
rig or manual controls must remain labelled as such; they are not neural detector
results. This remains a bounded experimental body-motion pilot; full node and
visual acceptance are separate checks.

## Saved WAN projects and model changes

Old WAN and FastMetal node kinds migrate in memory to Video Generation with their
original workflow selection. Prompt, seed, dimensions, frame settings, links,
retained versions and the selected output are preserved. Existing projects with
no WAN sockets gain unconnected Image/Text slots; their saved text-to-video recipe
remains available. The legacy worker remains text-only: an old connected Image
slot stays visible as unsupported so it can be repaired explicitly, and Generate
is disabled while that incompatible connection remains.

A model change preserves compatible links and the complete authored recipe and
version history. If the target workflow cannot accept an occupied input, the
whole change is refused with an explanation; the previous selection, links and
settings stay intact. Disconnect that input explicitly before retrying. Switching
to a model with different size or length limits preserves the current values and
disables Generate until a supported recipe is selected.

## WAN Image and Text inputs

Connect the **Text** output of a Text Input node (or an Object bound to an editable text asset) to supply the prompt. Connected text overrides the prompt box for that request and is recorded in the retained version; disconnecting restores the authored fallback. Text is data here, not a rasterized title.

The **Image** socket is available for generation with **FastMetal WAN 2.2 5B (experimental)**. It captures the upstream picture branch at frame zero, using the selected video output extent and the branch's normal transforms/composition. It does not infer an automatic crop or fit policy; frame your input branch at the desired video dimensions. Transparency is composited over black on Metal. The graph render, pixel packing, full learned Wan VAE image encoder, first-frame conditioning, denoising and full VAE decoder run on the local GPU. PNG codec/file I/O stays on CPU. No new model or package download is required for the provisioned runtime.

The encoded image is the first latent frame, with zero timestep for that frame's patch tokens; it is restored after every denoising/re-noise update. This is actual model conditioning, not insertion of a still after generation. Missing text content, wrong input types, unsupported model/image combinations, corrupt or redirected PNG references, and invalid dimensions fail explicitly. Running jobs retain the existing revision/session cancellation rule. Sampling never occurs during graph evaluation.

**Support boundary:** the upstream FastMetal Mac example and model card are text-to-video. Wan 2.2's per-token architecture permits this image-conditioning experiment, but upstream does not qualify this Mac path as I2V. Local sailboat tests preserve the supplied scene into later frames; this does not establish general I2V quality or prompt compliance. Original WAN 2.1 remains text-only in this integration. Native GUI button acceptance and Windows are separate checks.

Sources: [support matrix](https://github.com/hao-ai-lab/FastVideo/blob/main/docs/inference/support_matrix.md#apple-silicon-native-runtime), [FastMetal model](https://huggingface.co/FastVideo/FastMetal-5B-QAD), [Wan22 architecture](https://haoailab.com/FastVideo/api/fastvideo/mlx_runtime/wan22/).

# Local WAN model choice

Choose **WAN 2.1 VACE 1.3B** or **FastMetal WAN 2.2 5B** in the Video Generation node's **Workflow / Model** dropdown. FastMetal is marked experimental. The backend details and measurements below describe these local WAN providers; they do not qualify One-to-All.

FastMetal uses the trained INT8 QAT checkpoint from [FastVideo](https://huggingface.co/FastVideo/FastMetal-5B-QAD), three prescribed flow-shift-5 timesteps, FP16 activations, FP32-sensitive normalization/update, dense attention, and the complete learned Wan 2.2 VAE decoder. Sampling and decoding run on this Mac's Metal GPU; network access is denied for the worker. No frame interpolation, smaller intermediate render or spatial upscale is used. The original 30-step model remains available because different trained models produce different results; the sailboat comparison does not establish universal quality equivalence.

On this M4 / 32 GB Mac, a fresh prompt at **832×480, 9 frames, 12 fps** completed in **81.87 seconds**, including dependency hashing, UMT5 text encoding, sampling and full-frame decoding (previous original-model run: 656.99 seconds). Model download is a separate one-time setup cost. Larger or longer clips have not been timed or visually qualified. FastMetal native presets are 416×256 (up to 65 frames), 640×384 (49 frames), and 832×480 (33 frames), at 12 or 24 fps, in increments of four frames starting at nine. Memory guards can refuse a request when other apps use too much RAM.

The model library requires `models/fastmetal-5b-qad-pilot` and `runtime/wan-fastmetal-mlx/venv`, plus the pinned local UMT5 encoder and sd-cli. Every job verifies exact model sizes/hashes and runtime versions. Bundled worker files and the licensed source archive are authenticated by the application. Missing or changed dependencies fail explicitly. This provisioned runtime reuses the already installed local Python package stores; moving or deleting those stores requires reprovisioning.

The FastMetal core derives from FastVideo commit `4c41c999980f4597d768342d5be3dd7dcd5d25b9` under Apache 2.0; reviewable sources, provenance and license are beside the deterministic runtime archive. Contract and small independent GPU numerical checks are included in validation. These checks do not constitute a full-model independent oracle. Native Generate-button acceptance, Windows and broader artist acceptance remain separate checks.

# WAN video generator · local quality pipeline

Selecting **WAN 2.1 VACE 1.3B** in Video Generation uses the legacy quality
pipeline. Its standard recipe is **832×480**, 9 frames at 12 fps (0.75 seconds),
with **30 UniPC steps, CFG 5 and flow shift 3**. These sampling constants are
worker settings, not additional inspector controls.
Enter the prompt as you want it interpreted; it is not silently rewritten. Seed,
resolution, video length and frame rate are authored per node and survive project
save/reopen. Length is shown in seconds and frames. Rendering consumes the saved
MP4 and never invokes a model. Retained output versions, selected output, timeline
Layer connections, undo/redo and cancellation use the existing generation lifecycle.

| Resolution | Supported frame counts | Maximum at 12 fps | Maximum at 24 fps |
| --- | --- | --- | --- |
| 416×240 | 9 through 65, in increments of 4 | 5.42 s | 2.71 s |
| 640×368 | 9 through 49, in increments of 4 | 4.08 s | 2.04 s |
| 832×480 | 9 through 33, in increments of 4 | 2.75 s | 1.38 s |

An old 128×128 recipe remains readable and is not silently resized. All supported
sizes now use the quality pipeline. If a resolution change makes the current
length too large, choose a shorter length before Generate becomes available;
the previous length is preserved while editing. The bounds limit the local
workload, not a guarantee that every preset will fit every machine or finish at
the same speed. A memory refusal advises a smaller resolution or shorter clip.

## Native MPS sampling acceleration

Sampling now uses the isolated `runtime/wan-quality-fast-mps/venv` environment
with PyTorch 2.15.0 and the same Diffusers 0.38.0 / Transformers 4.57.6 sources.
The existing PyTorch 2.5.1 runtime still performs VAE control encoding, initial
noise generation and full-frame VAE decoding. Saved initial-noise data is passed
to the newer sampler, preserving the established seed stream exactly. Weights,
resolution, frame count, 30-step UniPC schedule, CFG 5 and flow shift 3 are retained.
No quantization, approximate inference cache, skipped model steps or frame
interpolation is enabled. Optional MPS fast-math flags are cleared before import.

The new environment reuses already-installed, read-only local packages. It does
not replace the working VAE environment or the FLUX runtime and is not a
self-contained distribution. Both runtime versions are checked before generation.
If the fast runtime is missing, the node reports the missing dependency rather
than silently changing its execution backend. The prior test app remains usable
with the original environment.

Cold/warm tests at WAN's actual attention and projection sizes, plus real
transformer calls, identified native attention as the useful speedup. QKV fusion,
forced Metal matmul selection and batched CFG did not provide enough extra gain
to justify enabling their additional complexity or memory use. Floating-point
kernels can produce small numerical differences; acceleration is not a claim of
bit-identical videos or universal perceptual equivalence. Paired video checks use
the same prompt, seed, conditioning, initial noise and quality settings.

The matched-input 832×480 / 9-frame / 12 fps sailboat sampling pass took
563.2 seconds (9.4 minutes), down from 993.5 seconds (16.6 minutes). Text
embeddings, VAE conditioning and initial noise were bit-identical at the sampler
input; only the sampling runtime changed. The complete job took 657.0 seconds (10.9 minutes), versus
1084.3 seconds (18.1 minutes): 39.4% less time. The 30-step schedule and
original full-frame decoder were retained. This is one measured local comparison, not a
latency guarantee for every prompt, machine or clip length.

## Further local acceleration of the default 480p short clip

The default 832×480 / 9-frame preset regionally compiles the repeated transformer
blocks with the existing PyTorch 2.15.0 MPS backend. Optional fast math remains
disabled. Compilation and its caches belong to the cancellable private job;
no compiler state or model tensors are shared between jobs. Other resolutions
and frame counts keep the preceding native sampling path pending separate qualification.
The model, precision, UniPC schedule, step count, CFG and decoder are unchanged.

Within that frozen model, exact text projections and the fixed control-input
projection are reused for identical, immutable pipeline-owned tensor objects.
The bounded cache holds strong input references and evaluates unseen inputs
normally. No timestep-dependent transformer hidden states or previous denoising
steps are reused or estimated.

An optional, SHA-pinned reference encoding of the blank control video is stored at
`runtime/wan-quality-fast-mps/control-cache/832x480-f9.npy` in the selected model
library. Its bytes match repeated full-frame FP32 VAE encodes exactly. Reusing this
GPU-produced data is file I/O, with no CPU inference. The worker preserves the
original PyTorch 2.5.1 MPS seed stream. Missing data uses the existing VAE encoder;
corruption or redirection is refused. Other geometries encode normally. This
cache is not a prompt, result or approximate denoising cache. No download occurs.

The second paired default-preset run took **605.3 seconds (10:05)** through the worker pipeline,
versus **657.0 seconds (10:57)** for the preceding native sampler: **7.9% less time**.
Sampling alone fell from 563.2 to 512.0 seconds. Text, control and initial-noise
arrays were bit-identical. Inspected frames 0/4/8 retained comparable boat,
reflection and mountain detail; floating-point differences and temporal shimmer
remain. SSIM 0.9420 is a difference diagnostic, not a perceptual-quality score or
proof of universal equivalence. Source validation compiled concurrently, so this
is an observed local job time, not a dedicated idle-machine latency guarantee.

At the actual WAN projection and attention sizes, the installed MLX backend did
not outperform native MPS. Regional compilation reduced an isolated real-model
warm call from 8.94 to 7.76 seconds, with a 12.04-second first call including
compilation. That isolated gain does not translate directly into end-to-end
latency. This modest improvement does not make the local model interactive.
Job times use coordinator receipts after dependency verification: initial hashing
and app/OS launch are additional. Stage startup, compilation, loading and final
MP4 checks are included. No cloud resource, transfer or paid job is part of this
qualification.

The quality route was derived from the inspected 832×480 sailboat experiment:
FP32 full-frame VAE control encoding, a BF16 transformer with FP32 sensitive
modules, and a separate-process full-frame BF16 VAE decode with FP32 normalization.
There are no tiny spatial VAE tiles. Each stage exits to release Metal graph and
workspace allocations. Long token sequences use full-key/value query chunking;
each query still attends to all key/value tokens. Independent FP32 and BF16 GPU
checks cover the chunking math and unsupported-input refusal. Default 480p / 9
frames uses the original tested full-attention route.

Models and runtime come from the selected Runtime Manager model library. Required
files are fingerprinted before loading. The installed Q8 GGUF is not used; the
FP16 WAN 2.1 VACE 1.3B checkpoint, UMT5 Q4_K_M encoder and WAN VAE are required,
plus the existing `runtime/wan-lora-mps-pilot/venv` Python 3.12 environment and
`runtime/stable-diffusion.cpp-f036d77/bin/sd-cli`. The pilot environment currently
links to the compatible installed Python wheel store recorded in its
`Environment.json`; this is not a newly self-contained runtime distribution.
Dependency versions are checked before inference. FFmpeg/FFprobe must be installed
in `/opt/homebrew/bin` or `/usr/local/bin`. No model or runtime is downloaded.

The coordinator and stage worker are bundled and checked against the app's embedded
source digests. The network-denied sandbox and cancellable process group cover all
stages. Inference, VAE processing and long-clip attention run on Metal/MPS, with
implicit CPU fallback disabled. Explicit CPU work is limited to bounded 1×1/2×2
UniPC timestep coefficient solves, process control, hashing, weight/file I/O and
codec I/O. This local provider remains experimental: temporal shimmer is visible
in the short sailboat test, and independent full-model math, production quality,
Windows and a redistributable runtime are not qualified.

The original measured 480p / 0.75-second reference sampling pass took about 17 minutes on
the test Mac, plus roughly 40 seconds for BF16 decode and preparation. Larger and
longer requests cost more. WAN has an 89-minute worker deadline and 90-minute
Studio deadline; image/HDRI jobs keep their existing 30-minute limit. Cancel,
document edits and project/session changes terminate the worker process group
before scratch removal and preserve prior saved versions.

# Image and HDRI generator nodes

## Earlier provider qualification (local 2026-12-07, unpublished)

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
4. Add Image Generator, choose its Workflow / Model, enter a prompt/seed, and
   type Width/Height or choose a preset within that model's displayed limits.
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
`<local path omitted>`. The original HDRI package remains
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
The inspector at that October checkpoint offered explicit 128×128 and 512×512 image sizes. Other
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

Image Generator offers a per-node model choice, a seed, and editable pixel
dimensions with optional presets. The selected workflow supplies its resolution
rules and readiness; unsupported dimensions remain visible and block Generate.
See the December 11 model/size table below for current local workload limits.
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

## Model selection and typed pixel dimensions (2026-12-11)

Image Generator stores an optional model workflow on each node. The Model dropdown
shows FLUX.2 Klein, the selected legacy package, and Z-Image Turbo, with readiness
from Runtime Manager's background snapshot. An installed checkpoint alone does
not supply an executable adapter. Z-Image remains unavailable until an image
workflow is implemented and qualified; the legacy option requires a package that
accepts image generation. Choosing a model on one node does not change Runtime
Manager's default or another node. Existing projects without this field inherit
the application default. Switching models preserves dimensions and saved versions;
unsupported settings remain visible and block Generate.

Image and Video Generator expose editable Width (px) and Height (px), with size
presets for convenience. Values are validated before launch and again by the
worker. Invalid alignment is refused rather than rounded down by the backend.
The limits below are bounded local application workloads, not upstream maxima.

| Workflow | Pixel dimensions | Video length |
| --- | --- | --- |
| FLUX.2 Klein 4B, Q4 MLX | Each side 128–1024, multiples of 16; at most 1,048,576 pixels | Still image |
| Legacy image package | 128×128 or 512×512, only if its image operation is accepted | Still image |
| WAN 2.1 VACE 1.3B | Each side 128–832, multiples of 16; at most 399,360 pixels | 9–65 frames, `4n+1`, 12 or 24 fps; area tiers below |
| FastMetal WAN 2.2 5B | Each side 128–832, multiples of 32; at most 399,360 pixels | 9–65 frames, `4n+1`, 12 or 24 fps; area tiers below |
| One-to-All Animation 1.3B v1 | Fixed 384×512 in the current local motion pilot | Fixed 25 frames at 24 fps |

WAN 2.1 allows up to 65 frames at ≤99,840 pixels, 49 at ≤235,520,
and 33 at larger admitted sizes. FastMetal uses thresholds 106,496 and
245,760 pixels. Changing dimensions does not silently shorten an authored clip;
choose a supported length when the current duration exceeds the new limit.
One-to-All shows disabled width/height controls and its fixed-size reason.

The installed mflux 0.24 Config rounds dimensions down to multiples of 16;
AetherFlow validates first to preserve the authored dimensions. WAN's stride and
patching require multiples of 16; the local FastMetal VAE and patching require
multiples of 32. Sources: [mflux Config](https://github.com/mflux-community/mflux/blob/main/src/mflux/models/common/config/config.py),
[FLUX.2 Klein 4B](https://huggingface.co/black-forest-labs/FLUX.2-klein-4B),
[WAN 1.3B configuration](https://github.com/Wan-Video/Wan2.1/blob/main/wan/configs/wan_t2v_1_3B.py),
[FastMetal 5B](https://huggingface.co/FastVideo/FastMetal-5B-QAD), and
[pinned One-to-All inference](https://github.com/ssj9596/One-to-All-Animation/blob/b3c9d886c93c43e767b995e93968708ee2d410cb/video-generation/inference_1.3b.py).

### Native application generation acceptance

Local test builds support an explicit developer acceptance run, separate from
project content and normal startup. It requires `AFS_LOCAL_GENERATION_ACCEPTANCE=1`,
a validated marked `AETHERFLOW_LOCAL_TEST_PROFILE`, and a saved project inside
that profile's `AetherFlow` directory. A create-only request file there,
`generation-acceptance-request.json`, contains `{"cases":[{"workflow":"id","node":"id"}]}`
with 1–16 existing image/video generator nodes. It cannot execute scripts,
change settings, or select another project. The actual native window invokes its
production Generate and completion handlers, imports each result, saves and
reopens the project, and records `generation-acceptance-result.json`. It requests
a real native framebuffer capture after completion. An existing result file
refuses a second run. Normal launches do not read this request or generate anything.
This is automated native-window acceptance, not a claim of manual mouse testing.

### Local HDRI research discovery

The selected local model library is checked for the active AetherFlow HDRI
prompt research bundle and its matching installed macOS MPS runtime. Discovery
runs asynchronously; it never downloads weights or executes a model. The
existing Select Legacy Package route remains explicit and independent of
the selected Image Generator/FLUX provider. When the library's active approved
v0.3.0 research bundle and matching runtime/hdri-research-20261207 package both
exist, the exact enrolled worker, its runtime dependency tree, model inventory
and active selection are verified. Generation rechecks these identities and
is cancellable before process launch. A model without the matching runtime is
shown as installed but unavailable. Other active versions (including
v0.4.2-L candidate) are not silently substituted. Generation output remains
the native 256×128 scene-linear EXR and is not production-quality or
public-distribution qualified. No model weights or runtime binaries are shipped
in this source patch.
