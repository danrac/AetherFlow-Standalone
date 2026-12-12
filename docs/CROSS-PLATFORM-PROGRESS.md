# Cross-platform development progress

Updated 2026-12-11 (America/Los_Angeles). Scope: repository audit and the first
incremental CI/compilation milestone. No Windows compatibility or release claim.

Canonical checkout: `/Volumes/FrameFusion_C/AetherFlow-Standalone`, branch
`agent/core/afs-001-headless`, base HEAD
`8cd4b1075312603d8d9025c3009989eadde15e96`. Existing changes and concurrent native-agent
work were preserved. The milestone and CI repair are now committed/pushed; no
dependency upgrade, merge to main or application release was performed.
The EffectCraft repository is a UI reference, not this application's source.

See the [detailed audit and prioritized roadmap](CROSS-PLATFORM-AUDIT.md) and
[Windows development/validation handoff](WINDOWS-DEVELOPMENT.md).

## Gate status

| Gate | Status | Evidence and scope |
| --- | --- | --- |
| Repository audit / compatibility and model matrices / roadmap | Implemented | CROSS-PLATFORM-AUDIT.md; includes complexity, Mac-only work, Windows hardware requirements and native-agent coordination |
| Windows and macOS CI configuration | Implemented; hosted jobs both passed | `.github/workflows/cross-platform.yml`, `tools/ci_portable.py`; pinned Rust 1.95.0, native ARM64/macOS and x64/MSVC jobs, retained logs and development executables |
| macOS compilation | Pass locally | Release binaries built; all-target strict Clippy passed with concurrent agent modules; Studio strict Clippy/build rechecked after startup-order change |
| Windows-target Rust compilation on macOS | Pass locally | Final `cargo clippy --offline --locked --all-targets --target x86_64-pc-windows-msvc -- -D warnings`; includes tests, examples and current agent modules; no MSVC linking or Windows execution |
| Full macOS source validation | Pass on recorded earlier inventory | `tools/validate.py`: 1,594 Rust tests passed, zero failed, 608 ignored across 95 result groups; prerequisite, format, lint, release and CLI checks passed. Source boundary below applies |
| Later focused automated tests | Pass locally | Frame-server transport 13 passed; generation UI 10 passed / 3 ignored; new agent contracts 10 Rust passed / 1 ignored and 4 Python passed |
| Shader admission | Automated tests passed on recorded source | Existing enrolled WGSL/Naga/ABI coverage; not every WGSL file or DX12 shader translation |
| Explicit headless reference fixture | Pass locally | Four frames independently checked with `verify_png.py`; explicitly named CPU oracle, not production GPU fallback |
| Headless Studio refusal | Pass locally | Wrong-platform backend returns exit 2 before native initialization; no crash-session marker created; CI also checks the refusal |
| Native Metal regression | Pass on recorded inventory | `tools/validate_gpu.py`: 164 correctness cases, 60-second soak / 6,372 frames, zero device errors; Apple M4. Not artist/GUI or all-production-feature acceptance |
| Diagnostics export | Pass locally | Native Metal adapter report and rejected DX12 override; inference/dependency execution and physical memory budgets explicitly unprobed |
| Software-rendering compatibility | Not run | No production software fallback enabled |
| Windows MSVC linking / executable artifacts | Native MSVC link/build passed | Hosted Windows x64 job built the five release executables; uploads were deliberately disabled pending artifact-storage allowance verification |
| Native NVIDIA DX12 rendering | Not run | Requires collaborator hardware and the documented hardware acceptance workflow |
| Native Windows desktop, media and Python acceptance | Not run | Compilation does not qualify UI, helper processes, drivers, colors, timing or dependency installation |
| Windows CUDA / ONNX / TensorRT inference | Not implemented / not run | Provider/model-specific qualification and resource scheduler remain backlog |
| Windows packaging / installation / updates | Planned | CI executable archive is development-only |

## Implemented first slice

- Kept one shared renderer and project schema. No Cargo dependency/lockfile or
  vendored renderer changes. The patched egui-wgpu submission behavior remains.
- Added one backend policy used by Studio, headless GPU initialization and
  diagnostics: Metal on macOS, DX12 on Windows, with an explicit
  `AETHERFLOW_GPU_BACKEND` override. Invalid, incompatible and unsupported policy
  selections fail clearly before Studio plugin/session/native initialization.
  Vulkan remains a future application policy even though transitive Cargo
  defaults currently compile additional wgpu backends.
- Added read-only `afs-diagnostics` JSON stdout/new-file export covering adapter,
  backend, driver information, features, limits, formats and Runtime Manager
  inventory. It does not equate model presence with verified inference, or
  resource limits with available VRAM.
- Made the trusted Python default platform-aware and FFmpeg/ffprobe discovery
  aware of Windows `.exe` names. Preserved explicit configured paths and native
  command validation. Fixed a Unix-absolute-path assumption in a profile test.
- Resolved five Windows-target lib-test compilation errors by isolating native
  Unix/macOS helper tests and their definitions. Retained portable protocol tests
  and macOS process-cleanup tests; unsupported Windows native-helper entrypoints
  still refuse explicitly.
- Resolved target-specific dead-code/import and Clippy blockers. Boxed only the
  optional frame-server start-error quarantine payload because Windows Child
  makes the error larger; preserved child ownership, lifetime permit and cleanup.
  The final 13 transport tests passed after this change.
- Added a scoped hosted CI runner with offline/locked Cargo commands after an
  explicit dependency fetch, source-change detection, failure logs, formatting,
  all-target compilation/Clippy, portable command/agent tests, shader admission,
  release builds, startup refusal and an explicit CPU reference comparison.
  This is deliberately distinct from native GPU validation and the full suite.

## Evidence and source boundaries

Local evidence is ignored under `out/cross-platform-20261211/`; it is not a
published release receipt. `verification-summary.json` and
`current-source-inventory.json` record the closing checkout inventory and gate
scopes. CI will independently inventory its own checkout and retain logs.

- Full source validator: `source-validation-report.json`, `source-tests.log`,
  `source-native-frame-server-isolated-tests.log`, `source-lint.log`,
  `source-format.log`. Recorded source SHA-256:
  `bacd2cd3b029324e85be7bab9b7ccbc8e42365691907a62ff3da610d11bc459a`.
- Accepted native GPU suite: `accepted-metal-report.json`. Recorded source SHA-256:
  `4a3c8a2b1b9d0b930e5d6fe802a8a226876fa5d9e8389387f44e8f913efe6a98`.
  An earlier preliminary run used an older binary and is excluded from these
  claims. The accepted run followed an explicit release-binary build.
- Later checks: `accepted-macos-clippy.log`, `accepted-macos-build.log`,
  `final-startup-macos-clippy.log`, `final-startup-build.log`,
  `windows-final-recheck.log`, `final-media-transport.log`,
  `final-generation-ui-tests.log`, `current-agent-rust-contract.log`,
  `current-agent-python-contract.log`, `headless-startup-refusal.json`,
  `reference-comparison.json`, `macos-diagnostics.json`.

Concurrent native-agent source was added after the full source-validator run.
Its Rust/Python contracts were tested separately and it was included in later
macOS builds/lint and final Windows-target lint. The full 1,594-test count does
not certify those later additions. The accepted Metal run includes the initial agent
modules but precedes later concurrent agent/capability-tool refinements, the final
Studio early startup refusal and CI/doc changes. Its source inventory and binary
hash certify that run; another build subsequently replaced `target/release/afs-gpu`
with a different binary hash. The receipt therefore does not qualify that current
binary. No renderer/shader source differs from the accepted GPU inventory. Exact
snapshot deltas are recorded in the closing receipt rather than claiming one
unchanged source tree throughout. Later focused agent tests also certify their
individual runs, not every subsequent concurrent edit. Ignored real-provider/GPU
tests remain ignored, not successful inference.

## Next acceptance gates

1. Preserve the successful hosted CI gate on subsequent coherent commits.
   Investigate new build/test failures using Actions logs and optional artifacts.
   This gate qualifies compilation and scoped tests, not native GPU/desktop use.
2. Collaborator runs diagnostics and native DX12/NVIDIA reference, performance,
   memory and desktop/media checks following WINDOWS-DEVELOPMENT.md. Retain
   adapter/driver/source hashes and numerical image differences.
3. Complete project resource relinking/font behavior, shared media interfaces,
   additional reference compositions and Windows helper alternatives before
   production workflow acceptance.
4. Add provider-specific offline NVIDIA inference only after model compatibility
   and dedicated-VRAM scheduling are implemented and tested. Coordinate model
   leases and validated command dispatch with the native Qwen framework.
5. Qualify packaging, runtime redistribution licenses, installation/update and
   production stability separately from development CI artifacts.

## Publication preparation (2026-12-11)

The first milestone is isolated from unrelated generation/UI and native-agent
working-tree changes. The published CI suite uses only interfaces present in this
commit; agent/capability contracts remain the independent agent task's integration
work. The audit above describes the original dirty working-tree inspection, not
an assertion that every inspected concurrent feature is included in this commit.
Earlier local validation receipts likewise describe their recorded inventories,
not the isolated publication tree. Native macOS/Windows CI must qualify this tree
separately; current workflow results will be recorded in a follow-up.

This repository is public. Standard GitHub-hosted macOS/Windows runner compute
is free under GitHub's current public-repository rules. No self-hosted runner was
registered for this repository at preparation time. The billing usage endpoint
was unavailable to the current token, so artifact storage allowance was not
verified. Automatic runs retain console logs without uploading artifacts.
Manual workflow dispatch can enable `retain_artifacts` after checking the storage
allowance; those evidence/development executable uploads expire after one day.
No paid/larger runner, account budget or runner registration is changed.

## First hosted CI result

Commit `678c6ca` was pushed to the existing scoped branch. The first hosted run
[48909420956](https://github.com/danrac/AetherFlow-Standalone/actions/runs/48909420956)
failed compilation on both macOS ARM64 and Windows MSVC because an existing
Studio unit test referenced removed `SolidDraft.width`/`height` fields. The
isolated follow-up changes those assertions to the existing `size` array, with
no application/rendering behavior change. Native Windows execution, GPU and
provider acceptance remain unverified until their respective gates run.

## Hosted milestone verification — passed

[GitHub Actions run 48909886444](https://github.com/danrac/AetherFlow-Standalone/actions/runs/48909886444)
passed both jobs for commit `6548a594da584e5c5c66d50092d823707dc4093c` on the
existing `agent/core/afs-001-headless` branch:

| Gate | macOS ARM64 (`macos-15`) | Windows x64 (`windows-2025`) |
| --- | --- | --- |
| Pinned Rust / formatting / locked dependency fetch | Pass | Pass |
| All-target Rust compilation | Pass | Pass |
| All-target strict Clippy | Pass | Pass |
| Scoped portable unit/integration/protocol tests | Pass | Pass |
| Enrolled WGSL/Naga/ABI admission | Pass | Pass |
| Native release executable build/link | Pass | Pass (MSVC) |
| Explicit CPU reference frames and independent PNG comparison | Pass | Pass |
| Invalid frame and early invalid-backend startup refusal | Pass | Pass |
| Native GPU / desktop / inference / full test suite | Not run | Not run |

The hosted suite runs the app-profile, backend-policy and GPU-context unit groups;
correctness, history, timeline, expressions, scripting and shader-admission
integration tests; and the bridge protocol tests. It does not include the separate
uncommitted agent task or replace the earlier full macOS/GPU qualification suites.
Windows built Studio, afs, afs-gpu, afs-bridge and afs-diagnostics. Executable
artifacts were not retained because artifact uploads were off for this push.
The first hosted failure and its minimal assertion repair remain in history.

Per-job source inventory SHA-256 (checkout bytes, including platform line endings):

- macOS: `cf0d69d5f169c2a4e53204217b76994dca4acbb71dc0af852172fd87f17372ce`
- Windows: `1dc066b08f00d321b544ae8d23580da107a1f552e2c3a407e688d43294b3069b`

Local copies of completed job logs, parsed reports and job metadata are under
`out/cross-platform-20261211/github-*`. The public run link provides the hosted
result; no published receipt claims that the documentation-only follow-up commit
was rebuilt. That follow-up uses `[skip ci]` because it changes only this record.
Native NVIDIA DX12 rendering, Windows GUI/media/provider behavior and distribution
still require their documented acceptance gates.

## Downloadable Windows testing preview — published 2026-12-11

[Windows x64 Testing Preview 1](https://github.com/danrac/AetherFlow-Standalone/releases/tag/v1.02.34-windows-testing.1)
is a separate published prerelease, excluded from the stable/latest update
channel. Existing macOS release drafts were not changed. This is an unsigned
portable testing archive, not an installer or supported Windows production release.

- Application/tag source: `5af4879eda9cd7cc6f19854d9e21b6fd4a97f46d`.
- Exact-source [artifact CI run 48914383660](https://github.com/danrac/AetherFlow-Standalone/actions/runs/48914383660)
  passed both native Windows x64/MSVC and macOS ARM64 jobs, including all-target
  compilation/strict Clippy, scoped portable tests, shader admission, release
  linking, explicit CPU reference checks and headless startup refusal.
- Fixed the verifier's packaging dependency on the CI source directory by
  embedding its exact enrolled Invert manifest/WGSL. The shared renderer/shader
  algorithm is unchanged. Local Mac build/lint and its 164-case Metal verifier
  passed; this is not Windows GPU evidence or a repeat of the complete GPU suite.
- ZIP: `AetherFlow-1.02.34-windows-x86_64-testing.1.zip`, 46,547,427 bytes.
  SHA-256: `e45027bda7070a9f3f56450ea9ad5b43e0066a59b1cdc97858ef4ec648d53cc3`.
- Payload: five AMD64 Rust executables, 224 enrolled GPU manifest/shader pairs,
  sample compositions, a launcher, Windows testing/development instructions,
  test-report template, CI evidence, dependency/standard-library notices and
  exact file inventory. No Python worker fallback, model weights, Apple helpers,
  CUDA/ONNX/TensorRT providers, FFmpeg distribution, installer or updater included.
- GitHub artifact ZIP digests were checked before extraction. All five executable
  PE architectures/import tables were independently checked with LLVM. ZIP CRC,
  file inventories/checksums and all six uploaded release asset digests passed.
  The release tag was verified to target the exact application commit.
- Temporary workflow artifacts were enabled for this requested build and expire
  after one day. The release ZIP permanently contains Windows CI evidence and
  the macOS job report. Downloadable release assets are distinct from those
  temporary Actions artifacts.

The release includes [WINDOWS-TESTING.md](WINDOWS-TESTING.md) and
[WINDOWS-TEST-REPORT.md](WINDOWS-TEST-REPORT.md) for the collaborator's diagnostics,
DX12 verifier/benchmark/soak, desktop checks and bug reporting. The development
guide is pinned to the release tag. The documented Microsoft x64 runtime is an
external prerequisite if not already installed; actual PE imports confirm
`VCRUNTIME140.dll`. No signing/SmartScreen or clean-machine install acceptance
is claimed. Native NVIDIA rendering, Windows desktop/media and AI inference
remain unverified/not implemented as recorded in the build manifest. This
follow-up only updates documentation; the binary/source receipts remain bound
to the tagged application commit rather than this later documentation commit.
