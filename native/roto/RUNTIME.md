# Offline Roto runtime

## 1.02.34 model-free preview

Release preview helpers can be built with `tools/roto/package_sandbox_helper.py
--without-model`. They include the frozen Python/Torch runtime and enrolled model
manifest, with `model_included=false` and
`external_model_transport=stdio-checkpoint-v1`; no checkpoint is packaged.
Runtime Manager downloads the pinned SAM 2.1 Small checkpoint into the selected
model library (default `~/Library/Application Support/AetherFlow/Models`) and
automatically binds it. The host opens and verifies the bound file, then sends
its exact bounded bytes through the helper's fixed `--external-model` mode.
The sandboxed worker checks its exact size and SHA-256 again before inference
and removes its private temporary checkpoint when the job exits. The helper
receives no arbitrary user filesystem path or network permission.

The MPS capability probe tests the runtime independently of model presence. A
model-free helper alone is insufficient for Roto readiness. The GPU analysis and
refinement pipeline is unchanged; CPU work here is file/transport/codec work.
The following original installation/residency description is historical; the
production signed broker is a per-job process rather than the older resident
worker, and its model can now come from the managed external library.

## Earlier local baseline

The app stays Rust/egui. `src/roto_runtime.rs` manages a private resident child process with bounded JSON control messages and job-owned PNG files. It does not listen on a port, load project scripts, upload footage, or download models. SAM tensors/state stay in `worker.py`. The app owns authored state and immutable result assets.

## Selected components

- [Official SAM 2](https://github.com/facebookresearch/sam2), commit `2b90b9f5ceec907a1c18123530e92e794ad901a4`, SAM 2.1 **small**. Exact config, checkpoint URL and SHA-256: `model-manifest.json`. Upstream's README License section explicitly covers code **and checkpoints** under Apache 2.0. License and optional cc_torch BSD notice are included; CUDA extensions are disabled in this macOS build.
- [PyMatting](https://github.com/pymatting/pymatting) 1.1.13, MIT, closed-form alpha solve. No learned matting checkpoint or proprietary keying/roto code.
- Python 3.12, torch 2.5.1, torchvision 0.20.1, NumPy 1.26.4, SciPy 1.14.1, Numba 0.61.0. All resolved versions are pinned in `requirements.lock`; installed dependency/provenance inventory is `dependencies.json`. Supplied license and third-party notices are in `notices/`.
- PyInstaller 6.11.1 freezes the private worker with its Python runtime; its distribution exception is included. Artists do not need system Python, pip, Homebrew, Conda, Docker or a compiler. Development uses an isolated virtual environment only.

This is a local alpha package, not an external binary release. The bundled NumPy/SciPy wheels include libquadmath (LGPL) and compiler runtimes. Their notices are included. Exact corresponding-source/relink distribution materials for these bundled native components remain a requirement before external publication; no external publication is performed by this task. Do not describe the package as fully audited for public redistribution merely because top-level Python licenses are permissive.

## Installation and discovery

The macOS bundle places `afs-roto/afs-roto` and its private `_internal` runtime under `Contents/Resources`, with `Contents/Resources/roto-model/sam2.1_hiera_small.pt`. There is no automatic model update. The model is verified by SHA-256 before loading, and official `torch.load(weights_only=True)` is used.

For offline replacement/import, choose **Import offline model package…** in Roto Brush and select a folder containing the exact `model-manifest.json` and checkpoint. The app bounds input sizes, copies the bytes to a private location, verifies that immutable copy against its built-in allowlist, then atomically installs those same bytes in `~/Library/Application Support/AetherFlow/roto-model`. Windows uses `%LOCALAPPDATA%/AetherFlow/roto-model`; the worker name is `afs-roto.exe`. Windows packaging/CUDA are NOT RUN here. Arbitrary manifests, architectures and checkpoint scripts are rejected.

Model files are installed resources. Predictor state is reconstructed after corrections, while model weights stay resident between requests. “Unload model” explicitly terminates the worker. Cancellation is checked while decoding, between predictions and inside the iterative matting solve; a nonresponsive job is terminated after the bounded cancellation deadline. Runtime initialization also observes cancellation. PyInstaller multiprocessing freeze support is initialized before importing Torch, preventing resource-tracker children from recursively starting inference workers.

## Rebuilding

Use Python 3.12 and an isolated environment at `.tooling/roto/venv`. Install `native/roto/requirements.lock`, then the official SAM source at the manifest commit with `SAM2_BUILD_CUDA=0`, `--no-deps --no-build-isolation`. The source archive SHA-256 used here is `1f2fbfad3ffa38110368abac76c6ef9df9c282a66d5c2807bc94abf4d2fb30f8`. Obtain the official checkpoint URL in the manifest and verify its hash. These are developer provisioning steps, not artist installation steps.

Run `.tooling/roto/venv/bin/python tools/roto/build_runtime.py`. It freezes the worker and collects installed notices. Run the real worker/native tests before `python3 tools/package_alpha.py`. Development discovery requires the explicit `AETHERFLOW_ROTO_DEVELOPMENT_ROOT` environment variable; packaged artists use sibling resources. The NumPy/Numba compilation cache is disposable in the user's temporary directory, outside the signed application bundle.

## Processing contract

Source coordinates use the oriented full-resolution image: origin at the top-left edge, X right, Y down; pixel centers at half-integers. Source to preview/refinement mapping is explicit scaling. Stored brush radius is in source pixels. Proxy/display zoom never changes the authored stroke. Square-pixel analysis is enforced rather than silently approximating nonsquare pixels.

The inherited decoder supplies an 8-bit oriented sRGB analysis raster and rational requested/actual PTS. The model consumes resized RGB JPEGs using the official predictor's preprocessing; matting reads a separate lossless resized RGB PNG, not that JPEG. This does not analyze a display LUT or composited background. Original layer colors stay in the existing renderer pipeline; this milestone does not add HDR video decoding.

Semantic strokes become ordered, bounded positive/negative prompts (16 per class); complete strokes remain durable. New strokes erase conflicting earlier prompt samples by geometric distance to the stroke. Unpainted areas do not become negative labels. Mask prompts are existing segmentation estimates, never sparse scribbles. All conditioning anchors replay on a fresh temporal state for each corrected span.

The signed macOS helper accepts only the MPS device for strict broker jobs. Its capability check executes matrix multiplication, convolution, and the Hiera positional-embedding resize with `PYTORCH_ENABLE_MPS_FALLBACK=0`, and verifies the observed output device and pinned Torch version before reporting ready. SAM model parameters and prediction logits stay on MPS; the Hiera resize workaround uses MPS `index_select` and the pinned ATen bicubic `A=-0.75` weights because this Torch/MPS build lacks `upsample_bicubic2d`. Source image decoding and PNG/JPEG encoding remain CPU codec work. This does not claim OS-level preemption or a general-purpose GPU shader sandbox.

In the current local Studio route, `src/roto_runtime.rs` prepares frames through the GPU analysis path and requests deferred refinement from the helper. `broker_main` in `native/roto/worker.py` requires MPS and sets `defer_refinement=True`; it returns the coarse selection only. Studio rejects a helper response with `alpha_ready=true`, validates source identity, and invokes `src/gpu_roto_refine.rs::refine_alpha` for the native GPU matte solve using the retained RGB and ordered constraints. The final GPU-packed alpha bytes are transferred explicitly for PNG encoding. The worker's older direct-refinement implementation remains separate from this production broker route; its performance numbers below do not measure Studio's current native GPU solver. Real-footage quality, long spans, and full-resolution end-to-end performance still require their own acceptance evidence.

Binary selection is distinct from alpha. Eroded foreground/dilated background define an unknown band; ordered explicit Unknown/Known constraints override it. Refinement failure or non-convergence reports an error; it cannot Freeze a missing alpha frame. Constraint strokes are frame-local. No temporal alpha averaging or unsupported edge-color recovery is used. The older direct worker MPS path solves the image-conditioned closed-form system in float32 with bounded conjugate gradients; its explicit CPU reference uses PyMatting's float64 solver. A historical matched synthetic benchmark on Apple M4 (Torch 2.5.1, fallback disabled) measured warm median 256×256 refinement at 0.959 s on that MPS path versus 7.24 ms on the CPU reference, and 512×512 at 3.709 s versus 24.6 ms; maximum alpha differences were 0.0056 and 0.0065. The first MPS refinement took 1.142 s and 3.983 s respectively. These are solver/preparation measurements on identical generated RGB, mask, strokes and band, not full SAM job timings or measurements of the current Studio native GPU refinement route; model load/inference and frame codecs are not included. That eager PyTorch MPS solver was much slower than the CPU reference. GPU execution alone is not evidence of a speedup. Reproduce the historical worker comparison with `PYTORCH_ENABLE_MPS_FALLBACK=0 .tooling/roto/venv/bin/python tools/roto/benchmark_refinement_mps.py` on an MPS host.

Base alpha is stored as **linear 16-bit scalar coverage**. Finishing order: separable square shrink/grow → separable box feather → contrast → gamma → inversion → amount. The production resident renderer loads and finishes the matte through `src/gpu_roto_matte.rs`, then calls `gpu_compositor::apply_roto_matte_resident` before downstream processing. Coverage applies `alpha_out = alpha_in * matte`, with premultiplication once. The CPU layer renderer remains an explicit reference path, not a fallback from the production GPU route. Named finishing/matte fixtures have scoped native GPU evidence in [the GPU migration audit](../../docs/GPU-MIGRATION-AUDIT.md); they do not establish every finishing combination, real-footage quality, or live performance.

Freeze validates full declared coverage and asset hashes; frozen render never calls SAM. Export preflights active spans, nested comps and unsupported subframes. Authored absence is explicit and durable; uncertainty/cancellation never generates absence. Output assets use ordinary project assets and relative paths, so Save As/Collect/cache purge retain them. FNV-1a detects accidental sidecar corruption; it is not a security signature. Model import uses SHA-256 instead.

## Layer effect integration (0.32)

`roto-effect.v1` makes the layer's `roto_brush` Effect entry authoritative for enable, amount, stack order and deletion. Durable source-specific authoring/results remain keyed by composition/layer ID in `org.aetherflow.roto-brush`; they are not copied when an effect is pasted to another layer. At most one Roto Brush entry is admitted per layer. Removing it retains data for undo/reapplication but stops rendering it. Legacy source-stage subjects migrate to the first effect slot on file open, preserving enabled state and assets; migration does not recreate an intentionally deleted effect on subsequent opens.

The renderer evaluates the matte at the actual effect-stack position in the existing composition-space image-effect path, mapping pixel centers through the layer's inverse parent/world transform into normalized source coordinates. Multiplication applies to premultiplied RGB and alpha together. Analysis continues to use original decoded imagery, independent of upstream effects. Standalone workflow image-effect nodes do not advertise Roto Brush because they lack a layer-authoring context; composition/layer source nodes render the already-applied layer effect normally.

Layer Item Viewer context includes composition and layer IDs plus an independent composition-frame cursor. Source Project-item viewing clears that instance context. Painting, navigation, status, cached coverage and Freeze live in that viewer; advanced controls live in Effects. Deferred brush analysis captures object, frame, session and revision and runs independently of panel visibility; changing creative state rejects stale requests/results.

## Adaptive seed gate (broker protocol 3)

The strict macOS broker requires `mps-only-stdio-broker-v3`; host and signed helper must be rebuilt together. Before propagation, the helper sends one bounded binary seed selection over stdio and keeps the predictor state resident. The host runs its unchanged native GPU closed-form alpha solver against the retained analysis RGB and frame-local strokes. It accepts and caches the exact selection/alpha pair, or requests one alternate prompt only for `ROTO_SOLVER_DID_NOT_CONVERGE`. Other failures, cancellation and a failed second solve stop the job. The solver tolerance and iteration limit remain unchanged. The accepted seed bytes must match the final result before assets can be staged.

The alternate prompt derives its bounding box with MPS reductions over the refused selection. Only four extent scalars are read back; padding and sampling up to three authored geometry points per class are scalar control work. There is no CPU image cut or per-frame graph cut in this route. A successful initial seed retains the original prompting behavior.

An empty propagated selection is admitted only with a finite, nonpositive model presence logit and no foreground constraint on that frame. The area-change guard skips transitions across these confirmed empty frames; the scene-cut guard still applies. The host validates all empty selection bytes and generates transparent Luma16 coverage on the native GPU. Refinement of an existing empty result requires an exact immutable cached selection match. Uncertain/positive-presence empty predictions, nonempty absence payloads and conflicting foreground constraints are refused.

Automatically inferred empty frames use ordinary zero-alpha assets (`Frame.absent=false`), so they can be saved, frozen and reopened without turning an inferred disappearance into an artist-authored propagation boundary. The existing authored Subject absent action retains its boundary semantics. Production transfers remain explicit: decoded RGB to GPU preparation, packed bounded analysis RGB to the isolated helper, seed/final binary selections back to the host, and packed GPU alpha bytes for asset encoding. This does not establish an entirely resident workflow.

Local evidence is recorded separately under `diagnostics/rotobrush-gpu-integration-20261209` in the working workspace. The GPU retry experiment passed the prior bounded lamp, analytic motion, disappearance/recovery and fine-boundary cases. These are 512×288 analysis cases; they do not establish natural hair, severe blur, long-span or native-4K quality, or general superiority over EffectCraft. Timings from direct inference experiments must not be presented as signed-helper host timings.
