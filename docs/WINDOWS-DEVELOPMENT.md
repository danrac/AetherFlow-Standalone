# Windows development and native validation handoff

**Review 82** has a separate [Windows x64 / NVIDIA build and test record](WINDOWS-REVIEW82.md).
Use that procedure for the review branch. It requires DXC and describes the
session-only MCP connection. The earlier testing prerelease below predates these checks.

Status: development foundation, **not a supported Windows release**. See
[CROSS-PLATFORM-PROGRESS.md](CROSS-PLATFORM-PROGRESS.md) for observed results and
[audit/backlog](CROSS-PLATFORM-AUDIT.md) for unavailable subsystems.

The downloadable [Windows testing prerelease](https://github.com/danrac/AetherFlow-Standalone/releases/tag/v1.02.34-windows-testing.1)
includes the binaries, bundled GPU resources, [testing instructions](WINDOWS-TESTING.md),
checksums and a test-report template. It is unsigned and has no native NVIDIA
or Windows desktop acceptance yet. The source commands below select that exact
release tag before building.

## Build prerequisites

Use Windows x86-64, Git, Rust via rustup, Python 3.11 for the validation scripts,
and Visual Studio 2022 Build Tools with **Desktop development with C++**, MSVC x64
compiler/linker and Windows SDK. Run from a developer PowerShell if the linker
is not found. `rust-toolchain.toml` pins Rust 1.95.0, rustfmt and Clippy;
`Cargo.lock` pins dependencies. Do not update dependencies to work around an
unexplained failure. Hosted CI uses windows-2025 and macos-15/ARM64, following the
[GitHub runner architecture table](https://docs.github.com/en/actions/reference/runners/github-hosted-runners).

Native GPU work needs an NVIDIA driver exposing DirectX 12. Record exact GPU,
driver version/date and dedicated VRAM rather than assuming a universal minimum
driver or VRAM size; no supported hardware floor has been qualified yet. CUDA,
cuDNN, ONNX Runtime and TensorRT are **not required to compile the editor** and
are not delivered by this milestone. Install them only for an explicitly pinned,
model-specific provider test. Do not copy macOS MLX runtimes to Windows.

```powershell
git clone https://github.com/danrac/AetherFlow-Standalone.git
cd AetherFlow-Standalone
git checkout v1.02.34-windows-testing.1
rustup toolchain install 1.95.0 --profile minimal --component rustfmt --component clippy --target x86_64-pc-windows-msvc
python --version
python tools/ci_portable.py --target x86_64-pc-windows-msvc
```

The script fetches locked build dependencies once, then runs Cargo offline. It
retains each command's log, a source inventory/hash and explicit gate results
under `out/ci-portable`. Builds do not download models or perform inference.
The suite compiles all Rust targets but **executes a portable subset**, including
command/history/scripting and enrolled WGSL/Naga admission. It runs an explicitly
named CPU reference fixture and independent Python PNG expectations; that is not
a production GPU fallback. Full platform-specific/helper/GPU tests remain separate.

Direct build and launch:

```powershell
cargo fetch --locked --target x86_64-pc-windows-msvc
cargo build --release --offline --locked --bins --target x86_64-pc-windows-msvc
$env:AETHERFLOW_GPU_BACKEND = 'dx12'
.\target\x86_64-pc-windows-msvc\release\aetherflow-studio.exe
```

Omit the backend variable for automatic DX12. `auto`, `metal` and `dx12` are
recognized; incompatible/unsupported selections fail rather than switching quality.
Vulkan is not enabled by application policy (it is compiled transitively by eframe). Production GPU contexts reject CPU/software adapters.
Use normal in-app menus on Windows; macOS global menus/open-document hooks,
Storyboard pilot and native movie export do not become available through compilation.

Python settings accept an explicit `python.exe` path. The default is `python` on
Windows; a venv normally provides `Scripts\python.exe`. Trusted scripts use the
same JSON proposal/validation/history contract as macOS. This is not generated-code
sandbox support. Model bindings are local configuration, not project dependencies.

## Diagnostics and failure triage

```powershell
.\target\x86_64-pc-windows-msvc\release\afs-diagnostics.exe --output .\windows-diagnostics.json
$env:RUST_BACKTRACE = '1'
.\target\x86_64-pc-windows-msvc\release\aetherflow-studio.exe 2> .\studio-stderr.log
```

The pinned wgpu default DX12 compiler is Auto (static DXC, dynamic DXC, then
FXC). Record which compiler/DLL environment is available during shader failures;
this milestone does not bundle DXC DLLs or qualify FXC/DXC numerical parity.

The diagnostic destination must be new. The JSON reports OS/architecture,
requested backend, headless selected/enumerated adapters, available/requested
features, driver information exposed by wgpu, relevant limits/texture formats
and Runtime Manager component inventory. It neither creates a production device
nor executes providers. Memory budget/usage and missing runtime dependencies are
explicitly unknown/not probed; buffer-size limits are **not VRAM capacity**.
Model verification/qualification receipts remain scoped to their source platform.
Supplement with `nvidia-smi` output, Windows version/build, CPU/RAM and installed
provider DLL/wheel versions when investigating inference. Share reports manually;
review local model paths first. No automatic upload is performed.

Local crash reports/recovery use `%LOCALAPPDATA%\AetherFlow`. macOS `.ips` matching
has no Windows equivalent yet. For CI failures, download `evidence-<target>` from
Actions and inspect `report.json` and the first failing command log; preserve the
source inventory. macOS developers can run the same compile check without MSVC
linking:

```sh
rustup target add x86_64-pc-windows-msvc
cargo check --locked --all-targets --target x86_64-pc-windows-msvc
```

The CI development artifact contains Rust executables only: no model weights,
Python/provider packages, media helper, installer/signature or production resource
closure. Run from a matching source checkout for development effect packages;
artifact-only end-user installation is not claimed. For a downloaded CI artifact,
use a curated bundle of the matching enrolled GPU packages. The whole
`examples\plugins` directory can contain duplicate plug-in IDs. The compiled development path
otherwise points at the CI runner's checkout. The existing macOS package
scripts must not be repurposed as Windows packaging without a resource audit.

## Native NVIDIA acceptance checklist

Keep receipts bound to source inventory, executable hashes, backend, adapter,
driver, output dimensions and precision. Run on an unlocked desktop.

```powershell
.\target\x86_64-pc-windows-msvc\release\afs-gpu.exe verify out\windows-gpu\frames
.\target\x86_64-pc-windows-msvc\release\afs-gpu.exe bench stress warm out\windows-gpu\stress.png
.\target\x86_64-pc-windows-msvc\release\afs-gpu.exe soak
cargo test --offline --locked --test gpu_raster_render -- --ignored --nocapture
cargo test --offline --locked --test gpu_scene_resident -- --ignored --nocapture
```

Create `out\windows-gpu` before the commands; use fresh destinations. Cargo without
`--target` writes native test/build products under `target\debug`/`release`, while
the explicit-target CI products above live in the target triple directory.
The existing `afs-gpu` verifier exercises the bounded solid experiment and its
independent values, not all compositor features. Other ignored GPU tests may need
matching effect packages and fixtures. The macOS `tools/validate_gpu.py` still
contains `/usr/bin/time -l`, sysctl and shell assumptions; do not present it as a
portable Windows runner. Full common reference/baseline orchestration is backlog.

Record additionally: text/outlines/fonts, shapes/masks, alpha/blends/effects,
transforms/keys/expressions, camera/light/depth/3D, color and high-resolution
compute; resize/minimize/restore and monitor DPI changes; file dialogs/clipboard,
project collect/relink/save/reopen/undo; Python success/refusal/cancel/stale proposal;
media timestamps/range/alpha/audio; memory pressure, long soak and simultaneous
inference/render p95 responsiveness. Missing Windows media/provider paths are
expected limitations, not evidence of successful workflow validation.

Bug report: source SHA **and inventory hash**, local changes, exe SHA-256
(`Get-FileHash`), exact command/steps, expected/actual output, diagnostics/logs,
minimal shareable project/asset fixture, frequency, and GPU/driver/precision.
Classify failure as compile, automated test, software renderer, native GPU,
desktop, media or inference. A green compile never closes native acceptance.

## Artifact storage and first hosted run

Push/PR builds run on standard GitHub-hosted runners. Artifact uploads are opt-in
because runner compute and artifact storage have different billing rules. Use
Actions → Cross-platform foundation → Run workflow and set `retain_artifacts`
only after confirming storage allowance. Evidence and Windows development
executables are then retained for one day. Normal run logs remain available
without this option. These executables are not an installer or native GPU
qualification. See [GitHub billing rules](https://docs.github.com/en/billing/concepts/product-billing/github-actions).
