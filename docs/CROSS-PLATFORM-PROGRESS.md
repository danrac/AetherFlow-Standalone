# Cross-platform development progress

Updated 2026-12-11 (America/Los_Angeles). Scope: repository audit and the first
incremental CI/compilation milestone. No Windows compatibility or release claim.

Canonical checkout: `/Volumes/FrameFusion_C/AetherFlow-Standalone`, branch
`agent/core/afs-001-headless`, base HEAD
`8cd4b1075312603d8d9025c3009989eadde15e96`. Existing changes and concurrent native-agent
work were preserved. No commit, push, dependency upgrade or publication performed.
The EffectCraft repository is a UI reference, not this application's source.

See the [detailed audit and prioritized roadmap](CROSS-PLATFORM-AUDIT.md) and
[Windows development/validation handoff](WINDOWS-DEVELOPMENT.md).

## Gate status

| Gate | Status | Evidence and scope |
| --- | --- | --- |
| Repository audit / compatibility and model matrices / roadmap | Implemented | CROSS-PLATFORM-AUDIT.md; includes complexity, Mac-only work, Windows hardware requirements and native-agent coordination |
| Windows and macOS CI configuration | Implemented; GitHub execution not run | `.github/workflows/cross-platform.yml`, `tools/ci_portable.py`; pinned Rust 1.95.0, native ARM64/macOS and x64/MSVC jobs, retained logs and development executables |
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
| Windows MSVC linking / executable artifacts | Not run | CI is configured to build/upload; no GitHub run or resulting Windows binary yet |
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

1. Run the committed coherent checkout in GitHub Actions; investigate native
   MSVC link/test failures using uploaded per-step evidence. Do not describe the
   macOS cross-check as a Windows executable build.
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
