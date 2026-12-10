# Runtime model locations, providers and local image startup

## Acceptance follow-up — small backups and native launch

The same Bounds executable was subsequently launched through its marked-profile
`.command` from Finder. The user confirmed that **Window → Runtime Manager opens
and responds**. A bounded process sample showed normal UI painting/Metal surface
acquisition and no AX-handler deadlock evidence; this is not a guarantee against
all hangs. Desktop automation returned one partial main-window accessibility
tree but repeated app attachment/screenshot calls timed out or reset their kernel.
Full Runtime Manager control/layout acceptance is therefore still unverified.

The production public backup API passed a separate **24 MiB synthetic** acceptance
run in a new marked profile. Two distinct 4.19 MB publications matched independent
source inventories, file hashes, directory modes, raw relative/external links and
manifest entries; the first publication was retained. A separate 20 MiB job was
cancelled after copying began and left no stage or publication. Source fixtures
were unchanged. The backup driver did not modify the real model library, normal
preferences or current Bounds profile; it used its separate fixture profile.
Native launch/user workspace changes are not claimed unchanged. No full-library
backup was run.

Evidence: `out/local-test/runtime-library-bounds-20261207-review/acceptance-followup.json`
and `backup-acceptance/acceptance-receipt.json` in that review directory. This
follow-up changes documentation/evidence only; application code, model weights,
version, signed app and the earlier CPU/Metal gate scope are unchanged.

Local 1.02.33 development snapshot, 2026-12-07. No release, new model download, dependency upgrade or version change. Storage relocation is a separately journaled operation; choosing a Library folder does not move files.

## Backup-capacity follow-up — final local test app (2026-12-07)

The current unpublished source and new **Runtime Library Bounds** candidate support
200,000 backup entries, a 128 MiB aggregate metadata budget and a bounded 64 MiB
manifest writer. The measured library has 129,994 entries, metadata accounting
87,954,116 bytes and estimated manifest size 29,000,097 bytes: all fit. Payload
copying remains streamed in 1 MiB chunks; manifest entries are moved instead of
cloned. Ten focused model-library tests pass. No full-size backup was performed.

Final checks passed: **1,491 tests, zero failed, 530 ignored** across 81 groups,
formatting, strict all-target Clippy, release and render/refusal/repeatability;
**164 Metal correctness cases, 6,510 soak frames, zero device errors**, Apple M4,
macOS 26.5.2. The complete 1,256-file maps match at
`149c9b4d0498afe17a3c8ead78a4b27ed30b65da18f80435c9fabd434b7ad4ea`.
These inventories predate final documentation closure; application code did not
change during closure. Reports: `out/local-test/runtime-library-bounds-20261207-review/`.

Use `out/local-test/AetherFlow Studio GPU Runtime Library Bounds 20261207 Test.command` to start
`AetherFlow Studio GPU Runtime Library Bounds 20261207 Test.app` with its separate marked profile.
Version remains 1.02.33; no DMG, release or normal-profile replacement occurred.
Executable SHA-256: `149e68e1e2023c5be1e1159f36e2a46fdb8545ea43328fa47e1d75bc04c89742`.
Code-tree SHA-256: `981619452cd7c0a50acf11acdae86abf4d83065f3c11dd55e788b4726a505ec3`.
Strict deep ad-hoc signatures/provenance passed for the app and Frame/Roto/fresh
Camera helpers; the bundle contains 29 effects and the caption install payload.

Public profile setup qualified FLUX and verified its runtime, reused verified
caption Transcribe/Translate under the library, and selected the byte-verified
HDRI package at `<library>/runtime/hdri-research-20261207`. HDRI remains the
previously accepted 256×128 research model; no new HDRI inference was run.
The Roto capability probe passed `mps:0`, Torch 2.5.1, fallback disabled; it uses
the sealed helper checkpoint, independently of the optional loose SAM reference.
Active profile paths and helper/package symlinks have zero CEP dependency hits.
No new model inference or native app launch was needed for the capacity fix.
**Full native control/layout acceptance and a full-library backup remain
unverified; the later user responsiveness report and small API backups are
recorded above.**

Storage migration/cleanup completed: nine internal roots moved with verified
compatibility links, 34 legacy aliases retargeted directly and eight direct
aliases preserved. The measured internal gain was **50.89 GiB**, leaving
**365.76 GiB free**. Both CEP Git states and user edits were preserved.
See [storage evidence](STORAGE-LOCATIONS.md) for exact scope and exclusions.

## Earlier c46 model-library baseline (2026-12-07)

The library controls, optional staged backup and new-job enablement policy are
implemented locally. New caption writes, Roto imports and binding changes require
a selected available library. See [model-library management](MODEL-LIBRARY-MANAGEMENT.md).

The changed root-aware FLUX sources were requalified offline at 128×128 and
512×512 using the existing pinned runtime. Exact PNG witnesses remain
`3dc74060f6665663cbc0e39df8f96540705a69d695be56d6677ba1f2cb227560` and
`bba112bb9dafb817e23edf4462032bdd310fb30a61918779d6201878741507e9`;
peak MLX allocation was 4,659,273,556 and 4,772,858,708 bytes respectively. Both
used Metal output conversion with the old CPU conversion forbidden. The normal
Image Generator test now preserves its prior result history and passed both
real jobs, two-version acceptance and save/reopen. The earlier failed fixture
remains recorded below as history. These checks do not establish native UI,
HD/4K generation, reference consistency or a performance distribution.

Full CPU validation passed: 1,490 tests, zero failures, 530 ignored across 81
groups, formatting, strict Clippy, release and render/refusal/repeatability.
Metal passed 164 correctness cases and 6,333 soak frames with zero device errors.
Both complete 1,256-file maps match inventory
`c46b6ff2e8dbe7d65dcd089dc3a64eb81809efe2d3a6884789e2d799b4b74291`.
Reports and earlier failed lint attempts are preserved under
`out/local-test/runtime-library-20261207-review/`. Documentation closure follows
that inventory; application code did not change during closure.

The signed non-DMG candidate is
`out/local-test/AetherFlow Studio GPU Runtime Library 20261207 Test.app`.
Use the same-name `.command` launcher for its isolated profile; no existing app
or normal preferences were replaced. Executable SHA-256 is
`97a9c1f855a0e5913d7b0de21537403bb04475f60bff2f3f96cc08971a295bd4`;
code-tree SHA-256 is
`ea7b5bd9ffc6205a99cfe6c4e49ec53efa49acec5a099acee54a26bbdcb93aaf`.
The manifest is `out/local-test/runtime-library-20261207.json`. It includes
29 effects, verified Frame/Roto/fresh Camera helpers, caption install payload
and all four FLUX sources. Strict deep ad-hoc signature checks passed.

Public profile setup qualified FLUX, verified both caption components under
`<library>/captions-runtime`, and selected the existing research HDRI package
through `generation::select` with a successful location round-trip. HDRI remains
accepted only for its 256×128 research scope; the package's Image operation is
refused. No new HDRI inference was run. The staged Roto capability probe passed
on `mps:0`, Torch 2.5.1, fallback disabled; this is not a new SAM inference test.
Main Roto readiness reflects the sealed helper; optional loose SAM binding may
remain unbound/Missing in Details. The app remains unlaunched, so current native
UI acceptance is unverified. The earlier Runtime Connections app below predates
these library changes.

## Model-location and node connection implementation (2026-12-07)

The current unpublished source uses an explicit **Library folder** and per-component
bindings. Runtime Manager examines at most 128 entries across known model and
imported-cache layouts in the background. Empty Hugging Face repository placeholders
are omitted. Without a selected root it requests a library; a disconnected explicit
root does not fall back to the internal store. Detection is not model admission.
Choosing the root does not install, move or automatically bind weights. Expand
**Model locations** to bind or unbind a component, verify its files, and explicitly
choose the Image Generator provider. Paths and diagnostic digests stay in Details.
Unbind changes configuration and does not delete the referenced files.

The model root, component paths and provider choice belong to the application
profile, not the project. Configuration writes are bounded and atomic. A changed,
missing, malformed or inaccessible explicit binding cannot silently select another
model. Provider/binding readers cache the small choices by configuration identity;
verification and discovery run off the UI thread. Model checks, cached readiness,
actual inference and artist acceptance remain separate evidence.

| Component | Supported scope and current boundary |
| --- | --- |
| FLUX.2 Klein 4B image model + MFLUX runtime | Explicit verified bindings and selected Image Generator provider; actual normal-provider 128×128/512×512 MLX Metal generation passed, with separate persistence/bridge/GPU readback evidence below. Pinned model revision and runtime payload checks are required, with no CPU inference fallback. |
| HDRI | A separate qualified legacy package; the rebuilt research worker passed the production Studio import and GPU EXR readback gate at 256×128. This is not a high-resolution production panorama model. |
| Captions | Bind a verified installed managed package. Transcribe and Translate are derived separately from its component receipt; an uninstalled payload or loose model folder is insufficient. Explicit missing/damaged bindings suppress fallback roots. |
| SAM 2.1 Small / GPU Roto | The required macOS GPU broker loads the checkpoint sealed inside its signed helper. Its capability check verifies that model and MPS operators. A loose external SAM binding is a legacy/reference path; it does not relocate the broker's GPU checkpoint. |
| Legacy Z-Image | Existing per-operation GPU package admission remains authoritative. Binding a weight folder alone cannot enable it; no new Z-Image inference acceptance is claimed. |
| Other detected models | Read-only discovery only, without assumed compatibility, loadability, licensing approval or inference acceptance. |

Generated Image/HDRI results can connect directly to a Composition Input's
**Timeline Layers** sockets after a retained result exists. Bound compositions
can feed another composition directly or through supported effect branches.
Connection/version refresh preserves bridge/layer identity, with atomic cycle
refusal and owned-layer disconnect behavior. See
[Node workflows](NATIVE-PROJECTS-WORKFLOWS.md#direct-generated-image-and-composition-layers-local-2026-12-07).
The compact layer Inspector uses grouped XY/XYZ Transform rows; its separate
source/UI checks are in the [EffectCraft follow-up](EFFECTCRAFT-WORKFLOW-PLAN.md).

Current focused evidence includes 16 workflow tests (three ignored), one simulated
Image-to-timeline socket route, three connected/authored/narrow node-Inspector
checks, eight explicit caption/Roto resolver tests (one ignored), compact 2D/3D
bounds/Tab/Undo checks, and Runtime Manager/catalog checks. These are not native
click-through acceptance. The exact final combined validation and test launcher
will be recorded below; earlier build receipts in this document remain history.

### GPU pixel-output boundary

Pinned MFLUX originally normalized on MLX but scaled, rounded and cast the final
8-bit image on CPU in `ImageUtil._numpy_to_pil`. The new node adapter scopes a
replacement of `ImageUtil.to_pil`: denormalization, layout conversion, FP32
scaling, round-to-even and uint8 casting use MLX Metal. Only final byte transfer
and Pillow PNG encoding remain on the host. It neither edits the installed
MFLUX package nor changes the older Storyboard worker's default behavior.
The node worker counts the GPU conversion call and rejects use of the old CPU
converters during its generation scope; complete normal-node evidence is
separate from the helper tests.

`tools/generation/test_flux_image_output.py` passed seven checks on the pinned
Metal runtime: full separate dense/random/tie-adjacent/boundary vectors,
BF16/FP32 byte parity against an independent NumPy quantization oracle, 5D
layout, literal RGB bytes, invalid/non-finite refusal, unavailable-GPU refusal
and scoped restoration. There were 37,969 scalar test values per dtype,
replicated across RGB (227,814 channel elements total). This is sampled
coverage, not an exhaustive proof over all floating-point values. The first
seven-test run accidentally truncated its random/tie vectors; its scope is
superseded by the corrected run. No model was loaded by those helper checks.

### Managed captions and normal-route timing

A new task-owned managed caption package on FrameFusion_C was installed from
the existing verified payload. Its receipt verifies Transcribe and Translate
separately. The existing `language::runtime_tests::real_packaged_job_and_cancellation`
probe passed against this explicit binding: English “Hello world” translated
to Spanish containing “hola”, and dropping a second job terminated it. That
probe did not test audio transcription or translation quality beyond the phrase.

The standard `generation::start` call returned a Pending job in 10.23 ms in the
instrumented debug integration test; deep receipt freshness and worker launch
run off-thread. Runtime payload verification measured 0.53 s and model-file
verification 1.73 s; caption inspection/verification took about 13 s each in that
debug test, and the final receipt snapshot took 31.9 ms. These are distinct
phases, not end-to-end generation or release-build timing. An attempted normal
job refused inference at 9.9 GiB available, preserving the 10 GiB admission
floor. No model loaded on that attempt and no retained result was overwritten.
Those early refusals are historical. A later admission check measured 11.555 GiB
available; actual four-source normal-provider results are recorded next.

### Final normal-provider generation and independent persistence probe

After storage cleanup, the prepared review profile first refused before inference
because 17 MFLUX **directory** stamps were stale. Earlier standalone Python helper
tests had created `__pycache__` directories; no runtime-file, model or adapter
hash mismatch was found. Public Runtime Manager verification refreshed receipts
from the actual pinned payload; neither qualification nor memory checks were
bypassed. Production verifier and worker launches already use Python `-I -B`,
and the worker disables bytecode writes before adapter imports.

Both four-source jobs then completed through `generation::start`, its background
admission, network-denied MLX Metal worker and `generation::accept`:

| Shape | Pending-job return | Worker phase | Result PNG SHA-256 |
| --- | ---: | ---: | --- |
| 128×128 | about 1.24 ms | 10.869 s | `3dc74060f6665663cbc0e39df8f96540705a69d695be56d6677ba1f2cb227560` |
| 512×512 | about 1.41 ms | 19.059 s | `bba112bb9dafb817e23edf4462032bdd310fb30a61918779d6201878741507e9` |

Each used seed 1707, four steps and the compiled qualification prompt. Both hashes
match the earlier independent witnesses. The returned backend was `mlx-metal`,
the scoped GPU conversion ran once, old CPU conversion was forbidden, and all
four adapter hashes matched. Runtime/model stamps remained current after both
jobs. These are two functional runs, not a statistically stable performance
benchmark, native UI acceptance, HD/4K generation or artist-quality approval.

At this earlier checkpoint, the original ignored test failed at its two-version assertion: its own
loop replaces the node settings with an empty `versions` list before accepting
the second result. That test did not reach serialization/reopen. No application
or test source was changed to hide the failure. A separate temporary SDK probe
used the same actual PNGs, accepted the first result, changed only dimensions
while retaining history, accepted the second, and verified both provenance
entries. It connected the generated image to a timeline composition, serialized
and reopened with both versions, and rendered/read back through the production
GPU path. Readback was 512×512, with all 262,144 pixels finite and covered and one
timeline bridge. This proves that scoped path, not every node/rendering workflow.

The independent summary is
`out/local-test/runtime-connect-review-20261207/acceptance-persistence-20261207/acceptance-gpu-readback-summary.json`,
SHA-256 `502cd3d616d5196c17ecde61ebaf81ba2c675e56e521ee5ef9c8bb569218fc53`.
Allowlisted logs, temporary driver source and final profile/staging receipt are
archived under `out/local-test/runtime-connect-review-20261207/final-flux-acceptance/`.
The ignored fixture was not a passing test at that checkpoint. No additional
inference or source change was needed for that independent probe. The subsequent
model-library follow-up corrected the fixture and explicitly reran both real jobs,
as recorded above; it does not retroactively turn this earlier failure into a pass.

## Earlier Runtime Connections validation and candidate (2026-12-07)

The frozen application code passed the full CPU suite: 1,462 tests passed, zero
failed, 530 ignored across 81 result groups, plus formatting, strict all-target
Clippy, release and reference/refusal/repeatability checks. The real Metal suite
passed 164 correctness cases and 6,569 soak frames with zero device errors.
Both captured identical complete 1,253-file maps, SHA-256
`f6f498074fe686864a1dd3aa11e366704c6fa3bf3331c39c781c9d9e81c1f607`.
Documentation closure follows those inventories; application code is unchanged.
Reports are archived in
`out/local-test/runtime-connect-review-20261207/validation-final/`.
The source-matched staging manifest is
`out/local-test/runtime-connections-20261207.json`.

The version-unchanged candidate for that earlier snapshot is
`out/local-test/AetherFlow Studio GPU Runtime Connections 20261207 Test.app`
(executable SHA-256
`20b4fb572babd26889817827ff181b2ba579afe793f9237adab79b423bf10930`).
Strict deep ad-hoc signing passed. It includes 29 effect packages, verified
Frame/Roto/Camera helpers, the caption install payload and all four enrolled
FLUX sources. Use its **same-name `.command` launcher**, which supplies the
marked isolated profile; direct Finder opening of the app does not select it.
The candidate remains unlaunched, so no current native interaction acceptance
is claimed. No existing app was replaced and normal preferences were not changed.

The isolated candidate profile selects the newly qualified research HDRI
package and explicitly verified caption package. FLUX model/runtime paths are
now Qualified/Verified through public APIs, with FLUX explicitly selected only
in this isolated profile. The 10 GiB memory guard remains unchanged. The HDRI
production Studio commit/GPU EXR readback probe passed at 256×128; the rebuilt
Roto helper passed signing/provenance checks, without a new SAM inference run.
Compilation, helper enrollment and file verification are not equivalent to
model inference, playback acceptance or artist quality approval.

## External model storage migration (2026-12-07)

The 38 selected legacy CEP model directories and eight physical App Support
model directories were copied to FrameFusion_C, fully verified, linked at their
original paths, and their verified internal backups removed. All 34 existing
legacy aliases remain valid. The observed internal free-space gain was about
197.8 GiB, leaving about 315.3 GiB free. The active checkout and newer AI store
were already external. See [storage locations and verification](STORAGE-LOCATIONS.md)
for exact paths, retained internal data and the pre-existing missing CEP ONNX
weight. This relocation does not increase RAM, qualify every discovered model,
change normal provider settings or itself establish inference acceptance. The
later FLUX evidence above is separate from storage verification.

## Historical catalog-only baseline (earlier 2026-12-07)

### Why models appeared missing

The mask-performance test app used a deliberately isolated profile with no generation-package selection. Its bundle also omitted optional Roto/Camera helpers and caption installation payloads. A zero managed-ready count in that app did not establish that the Mac had no model weights.

The main user profile's `generation-package.json` points through the migrated checkout path to the legacy `out/generation-package`. That package lacks the current per-operation GPU admission and worker-digest fields. Merely selecting its existing weights cannot qualify it for the current Image Generator node. This work does not turn on an acceptance flag or bypass that policy.

There are two distinct existing model stores:

- `~/Library/Application Support/AetherFlow/models` on the internal Mac drive. Many entries link to `~/Documents/AetherFlow_CEP_Source/AetherFlow_Assets/models`; others are real directories. Discovery follows those links read-only for display. It neither modifies CEP nor treats a detected folder as a compatible Standalone package.
- `/Volumes/FrameFusion_C/AetherFlow-Local-AI/models`, with the newer pilot weights and corresponding `runtime/` environments. The verified FLUX image workflow uses this store. Its caches and generated pilot assets remain on FrameFusion_C.

### Runtime Manager behavior

The existing managed Generation, Captions and Roto controls remain. The summary labels identify **Managed storage** and **Managed groups**; they do not pretend to sum all shared weights or measure GPU memory.

The Image & HDRI group now also lists FLUX.2 Klein and its explicit Storyboard entry point. The additional collapsed Storyboard & Video group lists the local planning workflow, Qwen model, LTX-Video, its separate T5 encoder, and RIFE. Discovery checks required known files and existing workflow/runtime paths. It does not hash weights, import ML libraries or run inference on the UI thread. **Open Storyboard** opens the existing pilot controls when that workflow's paths exist; it is not a new general-purpose model loader.

The collapsed **Other local models** group shows a cached, read-only scan of the internal store, limited to 128 top-level entries examined. It excludes metadata and ordinary files, displays resolved symlink targets in Details, and distinguishes missing or inaccessible targets. **Refresh model list** requests another background snapshot. A detected shared model is labeled not configured in Standalone; package qualification or an adapter may still be needed. Detected shared models are not added to managed-ready totals, and no fake install, load or removal actions are shown.

Discovery status is not inference evidence. It cannot establish a valid checkpoint hash, license clearance, backend availability, sufficient free memory or output quality. Full verification remains in the existing worker when an explicit job starts. The pilot still depends on the checkout and its pinned environments and is not a self-contained distribution package.

### FLUX failure and correction

The existing storyboard worker always instantiated `Flux2KleinEdit`, including requests with zero reference images. In pinned MFLUX 0.24.0, that path attempted to concatenate reference latents with `None` and failed at the first generation step. The initial failed attempt is retained separately.

Requests without references now use `Flux2Klein` text-to-image with `image_path=None`. One or two references retain the existing `Flux2KleinEdit` path. A batch retains its model for consecutive panels using the same mode, and releases the prior model/cache before switching mode. The existing scalar `loadSeconds` receipt remains numeric; additive per-load fields describe mixed-mode batches. No weights, quantization, offline policy or memory floor was changed.

Verified model: `mlx-community/flux2-klein-4b-4bit`, revision `860e87183ceb29e39627c0612ebd66d8ea66e68c`, under `AetherFlow-Local-AI/models/flux2-klein-4b-4bit`. The existing pinned 12-file integrity check passed; five safetensors shards total 4,608,176,698 bytes. Runtime: MFLUX 0.24.0 / MLX 0.32.5, Metal on Apple M4, macOS 26.5.2, 32 GiB unified memory.

Two synthetic 432×768, four-step jobs completed through the existing network-denied worker:

| Job | Seed | Model load | Panel generation | Peak MLX bytes | Peak RSS bytes |
| --- | ---: | ---: | ---: | ---: | ---: |
| Text-only watercolor study of three oranges | 742 | 0.687 s | 21.616 s | 4,829,788,500 | 4,011,343,872 |
| One-reference edit using only that generated study | 743 | 0.778 s | 33.851 s | 5,097,912,916 | 4,037,525,504 |

These timings are worker stages, not complete Studio interaction latency, HD/4K inference, character consistency, or a statistically stable benchmark. Model hash checks and the unchanged 10 GiB admission / 5 GiB post-panel memory guard passed. Models unload when the worker exits. The generated images were visually inspected; no production references or assets were used or transmitted. No two-reference real-model job or mixed-mode real-model batch was run in this task; routing/reuse has separate unit coverage.

These storyboard-route results do **not** qualify the separate Z-Image package or the normal Image Generator node. The later connection follow-up above adds explicit FLUX provider selection and separately tracks node acceptance. A general installer/version catalog and unified inference/playback memory scheduler remain open.

### Source and validation boundaries

- `src/bin/studio_support/runtime_catalog.rs`: bounded cached background discovery and isolated-filesystem tests.
- `src/bin/studio_support/roto_ui.rs` and the module declaration in `src/bin/studio.rs`: compact Runtime Manager rows, Details, refresh and existing Storyboard entry point.
- `tools/generation/storyboard_flux.py` and `test_storyboard_flux.py`: no-reference/reference routing, single-resident-mode lifecycle and focused tests.
- `src/bin/studio_support/playback_metrics.rs`: a separate correction rebases measurement duration/serials and initial cache state at a route/quality scope change. Expected frame phase retains its playback-clock origin. The old raw live traces remain unchanged and require their documented sample-bounded analysis.

The compact-mask storage optimization is **not implemented in this batch**. Its audit identified a required packed-mask output-addressing change in `gpu_vector_rows.rs` and the packed-only row-event shader. The saved design keeps global geometry/clip/count semantics while adding a compact origin/extent for a conservative single-mask case. It requires exact CPU/full-path coverage parity, resource/cancellation tests and matched HD/4K completed-time evidence before production activation. The prior uncached 24 fps gap remains open; see [Uncached mask performance](MASK-UNCACHED-PERFORMANCE.md).

Final combined checks, exact source/binary identity and native Runtime Manager acceptance are recorded separately with the local test build receipt. File discovery, worker inference, compilation, automated UI tests and native app interaction are separate validation scopes. Windows and a public installer/release are not tested here.

### Prior implementation queue (catalog-only baseline)

1. Qualify and integrate the existing FLUX adapter with general Image Generator nodes through one shared provider/package contract; preserve Z-Image projects and fail-closed admission.
2. Implement the compact-mask origin/addressing slice, prove byte parity, and measure fresh HD/4K rendering toward 24 fps.
3. Connect additional verified pilot runtimes and shared-model dependencies to normal application workflows, with real lifecycle actions and license/package qualification rather than filename-based readiness.
4. Add unified memory/resource admission for generation, playback, Roto and export so an installed model can be scheduled without overcommitting the 32 GiB Mac.

## Historical catalog-only validation and local build (earlier 2026-12-07)

Combined validation passed formatting, strict all-target Clippy, 1,442 Rust tests (zero failures, 527 ignored across 81 groups), release/render/repeatability/refusal checks, and 164 Metal correctness cases plus 6,607 soak frames with zero device errors. The CPU and Metal file inventories match: 1,248 files, `daa53ab3374da2965d4e19ca4d012f80810c80bd91b1fe20c47767ca4686e3e8`. Separately, 45 Python unittest cases and 12 fixture-only function tests passed. The initial Clippy failure is preserved; no test was dropped or lint suppressed. Documentation closure follows these gates; application code remains unchanged.

The new non-DMG local app is `out/local-test/AetherFlow Studio GPU Runtime Models 20261207 Test.app`, version 1.02.33. Executable SHA-256: `f1810910a05affd95968468d2d2456f9c49fcf73a39a03a96d12233096c772a7`; code-tree SHA-256: `bd00cb7dcf89dc9beae5698854959b30bee329c172f11567b8f9cda38f54c311`. Strict deep ad-hoc signature verification passed. The manifest is `out/local-test/runtime-models-20261207.json`; reports are under `out/local-test/runtime-models-review-20261207/`. It includes 29 effect packages and the Frame helper; optional Roto/Camera helpers and caption install payload are excluded. It is not a release or a complete optional-runtime installation.

Native Finder launch succeeded and the new bundle appeared running in desktop inventory. However, two desktop-control attachment calls returned expired continuations after long waits, so native model rows, collapse/refresh and Open Storyboard have **not** been verified in this window. A read-only process sample showed AppKit/winit and Metal surface acquisition; no filesystem/TCC blocker, lock state or UI responsiveness was established. The normal external test-profile guard was preserved, with no in-memory override or security-setting change. The app remains running for user review; the model worker tests above remain separate successful evidence.

The live-blocker receipt and a durable report are at `/Users/danracusin/Documents/AetherFlow/diagnostics/runtime-models-20261207/`. No model weights were downloaded, moved or deleted. No production assets, version, dependencies, global model selection, Git commit/push or published binaries changed.
