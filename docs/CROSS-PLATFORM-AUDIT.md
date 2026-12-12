# Cross-platform source audit and roadmap

Audit: 2026-12-11. Application: `danrac/AetherFlow-Standalone`, canonical checkout
`/Volumes/FrameFusion_C/AetherFlow-Standalone`, existing branch
`agent/core/afs-001-headless`, base HEAD `8cd4b1075312603d8d9025c3009989eadde15e96`.
This audit includes pre-existing uncommitted native-agent/generation/UI work;
HEAD alone is not a source inventory. See [progress](CROSS-PLATFORM-PROGRESS.md)
for exact verification and the first milestone. No Windows hardware was available.
`storytold/effectcraft/crates/ui-egui/src/panels` is a UI reference, not this
application's engine; no EffectCraft source is changed or imported here.

## Findings and compatibility matrix

Classification: **C** already cross-platform; **M** minor compatibility changes;
**A** platform abstraction; **I** alternative implementation; **W** native Windows
validation. C describes source structure, not acceptance on an untested platform.
Complexity estimates are engineering effort ranges for one experienced engineer,
excluding hardware procurement, model downloads and open-ended quality tuning.

| Subsystem / source evidence | Class | Findings / required work | Complexity |
| --- | --- | --- | --- |
| Cargo dependencies (`Cargo.toml`, `Cargo.lock`) | C, W | Exact wgpu 30.0.1: std, parking_lot, metal, dx12, wgsl; eframe 0.36.2: wgpu/accesskit; rfd 0.17.2. Rust minimum 1.95. Unix libc and macOS objc2/Foundation/arboard/muda correctly target-scoped. Compile every bin, example and test on MSVC before claiming closure. | S: 1–3 days initial |
| GPU selection (`gpu.rs`, `gpu_context.rs`, Studio main) | M, W | Headless already selects Metal/macOS and DX12/Windows. Studio uses eframe's default selection; share policy and explicit override. Both reject CPU adapters for production. eframe/wgpu enables egui-wgpu defaults, transitively compiling wgpu Vulkan/GLES as well; application policy admits Metal/DX12 only. | S: 1–3 days |
| Shared rendering (`render.rs`, `gpu_compositor.rs`, `node_graph.rs`, `gpu_scene.rs`, `evaluate.rs`) | C, W | Shared Rust evaluation, WGSL and device/queue; Studio adopts eframe's device. Preserve queue submission lock in local egui-wgpu patch. No second renderer needed. GPU resident frame/scene/effect paths and explicit CPU reference oracles exist. Historical docs describe earlier CPU paths; those are not proof of current GPU coverage. Audit remaining `at_time`/raster callsites individually. | M: 1–2 weeks qualification |
| Device capabilities (`gpu_context.rs`) | M, W | Adapter info/features/limits and RGBA32F storage/copy checks exist. Requested storage buffers bounded at 512 MiB; scratch cap 1 GiB. Optional FP32 blending/timestamps requested only when present. Need richer export, bind/workgroup/dimension diagnostics and preallocation checks across all operations. Precision is per algorithm, not a universal device quality flag. | M: 3–7 days |
| Shaders (`shaders/`, `src/shaders/`, builtin/effect packages) | C, W | Common WGSL, compute effect ABI 8×8×1, padded uniform/layout admission in `tests/gpu_shader_admission.rs`. Naga parse/validate exists for enrolled packages; it does not prove HLSL lowering, DXC compilation, driver behavior or every embedded/generated shader. | M: 1–2 weeks |
| Textures/resources (`gpu_frame.rs`, `gpu_media.rs`, `gpu_output.rs`, `gpu_mask_pages.rs`) | C, W | RGBA32F working data, bounded caches, GPU output conversion, explicit readback boundaries. Validate row pitch, array/layer dimensions, storage usages, FP32 blending and unfilterable float sampling on DX12. | M: 3–7 days |
| Windowing, dialogs, shortcuts (`studio.rs`, `studio_support/ux.rs`) | C, M, W | eframe/winit and rfd provide native Windows paths; shortcuts already distinguish command/control. `menus.rs`, `open_documents.rs`, application icon and storyboard module are macOS gated. Windows has in-app menus; native shell file association/taskbar/icon work remains. | M: 3–7 days |
| Clipboard (`studio.rs`, `ux.rs`) | C, M, W | egui text clipboard and session key/layer/effect copy are shared. macOS direct arboard paths are scoped. Validate actual OS clipboard, keyboard focus, DPI and non-ASCII filenames. | S: 1–3 days |
| App directories/logging/recovery (`app_profile.rs`, `recovery.rs`, `crash_report.rs`, `runtime_locations.rs`, `ux.rs`) | M, A, W | Windows LOCALAPPDATA support already exists in multiple places. Consolidate without moving existing macOS data. Local profile compares canonical paths: Windows extended-length prefixes require care. Panic reporting is local; `.ips` matching macOS-only; non-Unix PID liveness unknown. Add Windows process status/minidump adapter later. | M: 3–7 days |
| Files/transactions (`storage.rs`, `particle_bake.rs`, Runtime Manager) | M, A, W | Native PathBuf and project-relative collect exist. Audit Windows rename/replace of existing files, file sharing, case folding, drive/UNC prefixes, reserved names and slash normalization. Unix nofollow/FD identity checks cannot be replaced with weaker path-only checks. | M/L: 1–2 weeks |
| Media decode/metadata (`media.rs`, `gpu_media.rs`) | M, A, W | AVFoundation helper plus existing bounded FFmpeg/ffprobe paths and GPU YUV conversion. Tool discovery searches PATH but originally omitted `.exe`. Preserve PTS/frame identity, rational timing, range/matrix/chroma metadata; avoid assuming all video decode is exclusively Apple. | M/L: 1–3 weeks |
| Media encode/audio (`movie.rs`, `native/Movie.swift`, `export.rs`) | I, W | Movie helper explicitly macOS-only; Swift AVFoundation/CoreGraphics/CoreImage/CoreVideo/ImageIO/Metal functionality cannot be built on Windows. Image sequence export shared. Windows movie/audio provider needed, with explicit codec availability and alpha semantics. | L: 3–6 weeks |
| Artwork helpers (`artwork_import.rs`, `native/VectorArtwork.swift`) | I, W | Shared raster/PSD/SVG/OBJ support exists; Apple vector/artwork helper requires Windows replacement or explicit unsupported-format diagnostics. Preserve outlined-text rendering. | M: 1–2 weeks |
| Text/font discovery (`text.rs`, UI text authoring) | M, A, W | Default font points to macOS Arial. Stored outlines portable; edit-time font paths are not. Resolve fonts by family/style plus user relink; do not silently substitute during editable text regeneration. Font redistribution requires its own permissions. | M: 3–7 days |
| Trusted Python (`scripting.rs`, `scripts_ui.rs`) | C, M, W | Typed proposals, revision/session checks, owner-thread commit and one undo entry shared. UI defaults to python3; Windows needs interpreter/venv Scripts/python.exe discovery. `-I` is not a sandbox; child.kill is not process-tree containment. | M: 3–7 days |
| Plugins (`plugin_api.rs`, native/sandbox) | C, I, W | GPU WGSL manifest/ABI shared; workers run via registered protocols. macOS signatures/App Sandbox, sandbox-exec, C helpers and entitlements are OS-specific. Windows requires verified executable closure + Job Object/restricted process isolation. Keep unimplemented sandbox modes fail-closed. No general native DLL ABI to duplicate. | L: 2–4 weeks |
| Tracking / camera solve (`gpu_sift.rs`, `gpu_vl_sift*`, `camera_solve/openmvg.rs`, `camera_broker.rs`) | C, I, W | Shared GPU feature extraction and Rust solve/control logic; OpenMVG executable naming already has a Windows branch. The verified OpenMVG package and strict Camera App Sandbox broker are macOS implementations. Build/qualify a Windows runtime and isolation closure; retain native dependency notices. | L: 2–4 weeks |
| Runtime Manager/model library (`runtime_locations.rs`, `model_library.rs`, runtime_catalog.rs) | A, I, W | Binding/receipt/status framework reusable. Runtime/catalog embeds /Volumes, /opt/homebrew, venv/bin/python and MLX assumptions; Unix package cleanup deliberately unavailable elsewhere. Presence != inference. Split provider qualification from weight inventory. | L: 2–4 weeks |
| AI providers (matrix below) | A, I, W | Current image/video/refinement pipelines are largely MPS/MLX/Metal specific; CUDA strings alone are not validated integrations. Production GPU pixel/inference paths must never silently fall back to CPU. | L/XL: 4–10+ weeks per model family |
| Native agents (`capabilities/`, `session/`, native-agent docs) | C, A, W | Current local work adds scoped dispatch/live owner queue and scratch previews. Reuse Invocation/Grant/revision rules. Native Qwen tool loop and shared inference scheduler remain planned. Do not infer production readiness from planner envelope tests. | L: coordinate separate agent roadmap |
| Packaging/update (`build.rs`, tools/build_movie.sh, build_local_test.py, package_release.py, release_updates.rs) | I, W | Disabled Sparkle build is portable; configured Sparkle invokes clang/codesign/PlistBuddy, only on macOS. Existing .app/.pkg/DMG/signing/provenance closure is Apple-specific. Windows ZIP first, installer/signature/update later. Keep models outside archives. | L: 2–4 weeks |
| CI/tests (`.github/workflows`, tools/validate*.py, tests/) | M, W | Baseline CI only release-tooling on macos-15. Rust and shaders lacked Windows gates. Full validators include macOS commands, fixed toolchain locations, fonts and helper assumptions. Build test binaries before executing portable groups; report GPU-required/ignored cases honestly. | M: 3–7 days initial |
| Vendor (`vendor/egui-wgpu`) | C, W | Patched shared queue submission/surface lock is architectural and must remain. Uses target gates for Cocoa specifics; test DX12 resize/presentation/device-loss rather than reverting patch. Third-party notices retained. | S/M: 2–5 days validation |

## Demonstrated Windows compilation and CI blockers

The first `cargo check --all-targets --target x86_64-pc-windows-msvc` on macOS
compiled the dependency tree and found five lib-test errors: Roto process-group
cleanup test helpers referenced Unix-only libc signal types/constants, and the
persistent plugin timeout test called a Unix-only descendant-liveness assertion.
The application library itself reached checking, with target-specific unused
imports/dead code that would block strict Clippy. These are real compiler findings,
not an assumption that every Apple runtime needs a Rust engine replacement.

The first milestone gates these native process helpers/tests to their actual
platform, retains portable protocol/manifest tests, narrows unused helper imports
and definitions, and keeps unsupported Windows sandbox entrypoints fail-closed.
It also fixes a Unix-absolute-path assumption in a portable profile test. It does
not replace process-group cleanup with child-only termination and call it equivalent.
The initial log is under `out/cross-platform-20261211/windows-initial-check.log`;
final compilation and strict-Clippy outcomes are recorded in the progress document.
MSVC linking/test execution remains a Windows runner gate, separate from target
checking on macOS. Functional blockers in the compatibility matrix remain even
when those compiler gates pass.

## Rendering and shader assessment

No engine replacement is justified. `GpuContext` already owns the portable
capability boundary; Studio must use the same native backend policy as headless
creation. Overrides are process settings, never project fields. Invalid/unsupported
backends should fail with a diagnostic, not select a lower quality renderer.
Vulkan remains a future application-policy opt-in requiring capability/refusal
review and native acceptance tests; it is already compiled transitively via
`eframe/wgpu → egui-wgpu/default → wgpu/default`, despite the direct dependency
using default-features=false. Do not mistake direct Cargo features for the resolved
feature graph.

Audit focus for Windows: Rust/WGSL vec3/struct alignment and explicit padding;
textureLoad versus filtering RGBA32F; top-left coordinates and depth conventions;
linear premultiplied intermediate RGBA versus straight encoded output; YUV range,
matrix, chroma siting and transfer functions; derivative/interpolation behavior;
workgroup storage/barriers and dispatch-tail bounds; IEEE-sensitive turbulence
wide/Q53 arithmetic, fused operations and rounding. Common Naga validation catches
many binding/layout/control-flow errors, not cross-driver numerical equivalence.
The inventory contains 279 WGSL files including vendor/probe/fixture sources;
this is not 279 qualified production pipelines. No separate Metal/HLSL sources are proposed. Preserve existing precision refusal
and independent numerical oracles. FP16 is optional and requires qualification.

Add compile-only tests for all production embedded WGSL and generated variants,
then HLSL/MSL lowering with the repository's Naga version. Maintain a source
inventory distinguishing registered, embedded, generated, experimental and vendored
shaders; validating every file blindly can mistake probes for production paths.

### CPU/reference boundaries retained

Production callsites inspected in `studio.rs`'s preview worker, detail preview,
`alpha.rs`, `src/main.rs` and `src/bin/bridge.rs` use the GPU renderer/output
entrypoints. The CPU `render::at_frame` / `at_time`, `rgba8` / `png_bytes`, media
SVG rasterization with resvg/tiny-skia, and CPU mesh raster branches remain for
reference/oracle callers and compatibility utilities. The new `ci_reference`
example explicitly exercises that reference path. Codec decoding and PNG/file
encoding remain CPU I/O work; they are not evidence of CPU compositing fallback.
UI artwork rasterization is separate from authored compositor image rendering.

Legacy pixel-worker implementations remain under `examples/plugins` and native
sandbox enrollment. Their availability under legacy execution policy must be
qualified per production callsite, rather than equating shader enrollment with
complete GPU migration. This audit does not certify every historical utility or
plugin workflow GPU-complete. No such fallback is introduced by this milestone.
FFmpeg plane fields named `legacy_fallback_*` can request compatible **GPU** color
math; those names alone do not prove CPU pixel execution.

DX12 shader compilation is a separate runtime concern. The pinned wgpu-types
30.0.1 `Dx12Compiler::Auto` chooses static DXC if compiled, dynamic DXC if found,
then FXC. Record actual compiler/DLL environment and shader-model capabilities
with NVIDIA driver evidence. No DXC DLL or shader-compiler distribution closure
is bundled by this milestone, and Naga admission does not qualify these compilers.

## AI model compatibility inventory

These are source/receipt findings, not newly executed inference. Memory figures
are observed historical receipts where specified, otherwise unknown. Windows
providers in the candidate column are proposed and unverified. Do not download or
convert weights as part of CI. Core ML and TensorRT are not existing interchangeable
implementations in this tree.

| Architecture / source | Weights and precision | Existing execution / evidence | Windows candidate and dependencies | Memory / availability |
| --- | --- | --- | --- | --- |
| FLUX.2 Klein 4B (`flux_node_worker.py`, runtime_locations) | MLX safetensors, 4-bit MLX layout | MFLUX/MLX Metal; six source-embedded receipts including 128², 512², 1024² and rectangular cases | CUDA port requires format/operator compatibility or separate pinned conversion; MLX quantized weights are not directly ONNX/CUDA weights | recorded MLX peaks 4,659,253,088–5,388,552,020 bytes across six cases; managed optional model |
| Z-Image (`native/generation/staged_*`, image_worker.py) | staged safetensors, provider-specific precision | staged MLX/MPS workers, runtime manifests; qualify exact package individually | PyTorch CUDA candidate; pin tokenizer/transformer/VAE/export parity before reuse | peak unknown; external optional weights |
| WAN image-to-video / Fast / FastMetal (`tools/generation/wan_*`) | safetensors and quantized packs; FP32/BF16/INT8 paths | MPS and custom MLX FastMetal; local acceptance is version/config-specific | CUDA PyTorch implementation or tested custom kernels; FastMetal kernels/packs require an alternative | memory varies by frames/resolution; do not equate 32 GB UMA with 32 GB VRAM |
| One-to-All motion (`one_to_all_worker.py`, core source ZIP) | safetensors/checkpoints, staged components | local provider/workflow adapters; per-mode evidence required | CUDA candidate; custom geometry/codec dependency audit | unknown; optional research runtime/model inventory |
| HDRI research (`native/generation/worker.py`, hdri_worker.py) | pinned model package / manifest | source requires MPS and checks output tensor residency | alternative CUDA provider; Rust request validation alone mentioning CUDA is insufficient | unknown; optional research weights |
| SAM 2.1 Hiera small (`native/roto/worker.py`, model-manifest.json) | PyTorch .pt | load_model accepts mps/cpu/cuda, but production resize/refinement/broker paths heavily MPS-specific | CUDA SAM weights likely reusable after exact architecture check; replace refinement and sandbox transport; no automatic CPU pixel fallback | peak unknown; Runtime Manager verified download/binding separate from inference |
| Whisper tiny (`native/language/worker.py`) | CTranslate2 model, INT8 | faster-whisper CPU, local_files_only | CPU first; CTranslate2 CUDA requires matched binary/dependencies and own quality receipt | unknown; optional caption package |
| OPUS en→es (`native/language/worker.py`) | CTranslate2 INT8 | offline CPU Translator | CPU first, separately qualified CUDA if useful | unknown; same managed package |
| Qwen2.5-Coder 7B (`storyboard_prompt.py`, NATIVE-AGENTS-PROGRESS) | Ollama blob/GGUF inventory; quantization must come from inspected manifest | existing local planner and historical 3-case structured envelope receipt, not native chat/tool agent acceptance | Windows Ollama/CUDA candidate; portable provider discovery and controlled local process lifecycle required | historical blob 4,683,074,048 bytes is file size, not peak residency |
| LTX/T5, RIFE, lineart/depth/other catalog rows (`runtime_catalog.rs`) | assorted safetensors / RIFE .rmw / Metal artifacts | status ranges from detected files to adapter wired; not uniformly verified | qualify individually; rife-metal/metallib requires replacement, not file copy | unknown until model-specific measurement |

Provider contracts should expose capability/model ID, input/output schema,
precision policy, deadline/cancellation, peak host/device budgets and an exact
qualification receipt. Keep provider implementation out of nodes and agents.
Weight identity, runtime identity, capability probe and verified inference are
separate statuses. CPU is permitted for explicitly supported nonpixel tasks
(e.g. current caption text inference); GPU production image paths fail closed.
All execution remains local; model installation is an explicit provisioning action.

ONNX CUDA needs a matched CUDA/cuDNN/runtime matrix, rather than whatever DLLs
happen to be on PATH ([official CUDA EP requirements](https://onnxruntime.ai/docs/execution-providers/CUDA-ExecutionProvider.html)).
TensorRT covers compatible subgraphs, not every model; qualify any CUDA/CPU
partition explicitly ([official TensorRT EP](https://onnxruntime.ai/docs/execution-providers/TensorRT-ExecutionProvider.html)).
No such provider is claimed implemented by this milestone.

## Shared media boundary and licensing

Refine existing `media`/`movie` entry points around decode requests, timestamped
frames/planes, metadata, audio samples and encode jobs. Preserve AVFoundation as
one provider. Add Windows decode via the existing FFmpeg protocol first; evaluate
Media Foundation/D3D12/NVDEC interop after correctness. NVENC is an encoding
candidate, with explicit device/codec/alpha capabilities. Never advertise ProRes
4444 alpha where an encoder cannot preserve it. Convert color on the shared GPU
using explicit metadata, not platform display defaults. Measure decode/transfer,
render, readback and encode separately; zero-copy cannot be assumed across APIs.

`DEPENDENCIES.md` is a declared-license inventory, not distribution clearance.
Before bundling FFmpeg record exact build flags, source/notice obligations and
LGPL/GPL/nonfree components; audit codec patent/distribution obligations for the
selected package. NVIDIA SDK redistribution is governed by its
[license](https://docs.nvidia.com/video-technologies/video-codec-sdk/13.0/license/index.html).
CUDA/cuDNN/TensorRT, Python wheels, model weights, research repositories and fonts
all need versioned notices and redistribution review. Existing SAM/language notices
must remain. Do not bundle the developer's environment or model library.

## Resource manager and agent coordination (design, not implemented)

Extend existing transient reservations/cache accounting, not a second allocator.
Represent host RAM, device-local VRAM and shared/UMA budgets separately, with
unknown estimates explicitly marked. On macOS discover unified-memory pressure;
on Windows query DXGI budgets/usage, and optionally NVML for diagnostics. Reserve
render headroom, charge model weights + activations + staging/copy buffers before
load, and reconcile estimates with peaks. Track model/provider/precision residency,
leases, load/unload completion and device generation. Never free in-flight work.

One local scheduler should serve the native Qwen planner and generation providers.
Bound queues, prefer interactive render, admit inference in measured chunks,
cancel between safe steps, and unload idle models when needed. CPU priority alone
does not preempt a long GPU dispatch. Do not claim responsiveness until measuring
preview p50/p95/p99 under simultaneous inference on both UMA and discrete hardware.
Capabilities return busy/unsupported/insufficient-memory rather than mutating
project state or reducing quality. Agent outputs still pass existing typed native
commands, session/revision checks and owner-approved atomic transactions.

## Project and scripting compatibility

Schema-v1 JSON/native wrapper, rational times, stable IDs, required features and
GPU-independent authored state can remain unchanged. Assets are resolved relative
to the project and Collect stages Media; Save As alone does not collect external
files. Cross-OS absolute paths must become missing/relink diagnostics, not relative
paths beneath another OS's project directory. Check drive letters, UNC, backslashes,
case collisions and Unicode in platform-independent path tests. Model/cache/runtime
bindings belong to per-user configuration, never project GPU settings. Plugins
resolve by stable ID/version/ABI; unavailable dependencies must be visible.
Outlined text supports playback without the original font; editing requires relink.

Keep Python proposals and project command schemas identical. Discover the executable
without shell interpolation, support Windows venv layout, and preserve capability
registry/transaction/history/revision behavior. Future generated code needs an OS
sandbox plus process-tree, file, network and resource restrictions on each platform;
`python -I` is only the trusted-script path. Never enable arbitrary generated Python
by routing it through today's fixed enrolled-worker sandbox.

## Prioritized implementation backlog and acceptance

1. **P0 / phase 1 (this milestone):** pin existing Rust toolchain; add macOS ARM64
   and Windows x64 CI for fmt, Clippy, all-target compilation, portable tests,
   independent shader admission, headless protocol/oracle and executable artifacts;
   fix demonstrated cfg/compile blockers; retain complete failure logs. Add handoff
   and exportable diagnostics. CI configuration is distinct from a green run.
2. **P0 / phase 2:** shared explicit native backend policy; capability reports;
   executable discovery/font defaults/path normalization; Windows atomic replace
   and profile tests; runtime fail-closed diagnostics; preserve native macOS behavior.
3. **P1 / phase 3:** reference runner with common fixtures for outlined text, shapes,
   masks, alpha/blends/effects, transforms/keys/expressions, cameras/lights/3D,
   color/precision, UHD and compute. Use independent expected values where available;
   collect Metal baselines with inventory and declared per-case tolerances. Record
   linear-float max/RMS errors, encoded comparisons, diff images, timings, allocation
   peaks and device failures. Do not accept a universal loose threshold or regenerate
   goldens automatically after failures. Existing verify examples are starting points.
4. **P1 / phase 4 (Windows hardware):** run the same DX12 suite on NVIDIA, capture
   adapter/driver/VRAM; validate desktop launch, resize, DPI, clipboard/dialogs,
   file relink/save/reopen, Python cancellation and media timing/alpha/audio. Separate
   software WARP observations from native GPU evidence; production CPU refusal remains.
5. **P1 / phase 5:** provider interfaces + scheduler/residency coordinated with native
   Qwen work; CPU caption package first, CUDA SAM/generation individually; qualify
   weights, precision, dependency closure, memory, offline operation and responsiveness.
6. **P2 / phase 6:** model-free ZIP then signed installer, runtime closure/notices,
   updates/rollback, hardware support matrix and extended production soak.

**Entirely feasible on macOS:** source/cfg audit, Windows target cargo check, Naga
validation/HLSL generation, manifests/serialization/command tests, CI authoring,
portable interfaces, Metal regression/reference generation and handoff preparation.
MSVC linking/test execution needs a Windows CI runner; Windows NVIDIA DX12,
driver/performance/VRAM, desktop and CUDA qualification require collaborator hardware.
Software rendering and remote CI never substitute for those acceptance gates.

## Concurrent native-agent additions after the initial audit

After the audited baseline and the first passing Windows-target gate, another
active task added `src/agents.rs`, `src/agents/qwen.rs`, the fixed Python Qwen
adapter and `tests/agent_runtime.rs`. These are preserved, not authored or rewritten
by this portability milestone. The new provider's availability check is explicitly
macOS-only and uses the existing development venv; it does not establish Windows
Qwen inference support. The generic Rust runtime and deterministic provider-contract
tests can be checked cross-platform, so the portable CI subset includes them.
See `docs/NATIVE-AGENT-RUNTIME.md` and native-agent progress for that task's scope.
The resource coordinator and Windows inference qualification remain separate work.
Validation receipts distinguish the earlier full-suite inventory from these later
additions; a changing working tree must not inherit an earlier source hash's pass.

## Publication boundary

This audit inspected the canonical dirty checkout, including concurrent feature
work. The cross-platform milestone commit intentionally excludes that unrelated
native-agent, generation and UI work. In particular, later working-tree Qwen and
capability-dispatch contracts are not prerequisites of this commit's hosted CI.
The progress document distinguishes those local test inventories from validation
of the isolated publication source. CI artifact uploads require manual opt-in
and expire after one day; standard public-repository runner compute is free.
