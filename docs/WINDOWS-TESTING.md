# Windows NVIDIA testing preview

This is an unsigned, portable **testing preview** of AetherFlow Standalone
1.02.34 for Windows x86-64. It is not an installer or a supported Windows
production release. Native MSVC builds and portable automated tests are required
before publication. DX12/NVIDIA rendering, desktop workflows and Windows AI
inference still require hardware validation. `BUILD-MANIFEST.json` identifies the
exact source commit, workflow run, artifact digest and packaged file hashes.

## Download and launch

1. Download the Windows x86-64 ZIP and `SHA256SUMS` from this release's **Assets**.
   GitHub's automatic source-code ZIP is not the application. Check the ZIP:

   ```powershell
   Get-FileHash .\AetherFlow-*.zip -Algorithm SHA256
   ```

   Compare the complete hash with `SHA256SUMS` before extraction.
2. Extract the entire ZIP into a writable local folder such as
   `Downloads\AetherFlow-Windows-Test`. Keep `Effects`, `examples`, `Docs`,
   `THIRD-PARTY-NOTICES`, the launcher and all executables together.
3. Use Windows x64 on a local desktop with an NVIDIA GPU and a driver supporting
   DirectX 12. Windows 11 is the initial manual test target; Windows 10 and any
   minimum driver/VRAM configuration are unqualified. Rust, Visual Studio and
   Python are not needed to launch this archive. If Windows reports a missing
   MSVC runtime DLL, install Microsoft's current [Visual C++ v14 x64
   Redistributable](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist/).
   No DLL downloader, CUDA toolkit or model download is required for these tests.
4. Open `Launch-AetherFlow.cmd`. It supplies the adjacent effects directory,
   starts Studio from the extracted folder, and saves output to
   `Reports\studio.log`. No administrator rights are required. If Windows or
   organizational policy blocks this unsigned build, report the exact message;
   do not disable security controls. There is no signing/SmartScreen acceptance
   claim for this preview.

Keep a copy of the ZIP and its manifest. Use copies of projects for testing.
Preferences, recovery and crash records use `%LOCALAPPDATA%\AetherFlow`;
removing the extracted folder does not reset those records. The native desktop
launch itself has not been accepted by the hosted headless CI checks.

## Capture diagnostics

Open PowerShell in the extracted application folder. Use a new report folder for
each run. Reports are written locally and are not uploaded automatically.

```powershell
$run = Join-Path $PWD ('Reports\' + (Get-Date -Format 'yyyyMMdd-HHmmss'))
New-Item -ItemType Directory -Path $run | Out-Null
$env:AETHERFLOW_EFFECTS_BUNDLE = Join-Path $PWD 'Effects'
$env:AETHERFLOW_GPU_BACKEND = 'dx12'
$env:RUST_BACKTRACE = '1'
.\afs-diagnostics.exe --output "$run\diagnostics.json"
if ($LASTEXITCODE -ne 0) { throw 'Diagnostics failed; record the error.' }
Get-CimInstance Win32_OperatingSystem | Format-List Caption,Version,BuildNumber | Out-File "$run\windows.txt"
Get-CimInstance Win32_VideoController | Format-List Name,DriverVersion,DriverDate | Out-File "$run\display.txt"
nvidia-smi | Out-File "$run\nvidia-smi.txt"
Get-FileHash .\*.exe -Algorithm SHA256 | Format-Table -AutoSize | Out-File "$run\executable-hashes.txt"
```

`nvidia-smi` is supplementary; if unavailable, record that and continue. The
application diagnostics enumerate adapters/features/limits, but do not render,
probe inference, or measure physical VRAM availability. For a GPU test the
selected adapter must be the intended NVIDIA hardware using DX12. A report that
only enumerates an adapter is not a successful render.

## Native GPU checks

Keep the same PowerShell session and `$run` directory. Check each exit code
before continuing. Run on the local desktop, not a software-rendering substitute.
The verifier embeds its exact Invert fixture and does not require a source checkout.

```powershell
.\afs-gpu.exe verify "$run\frames" > "$run\gpu-verify.json" 2> "$run\gpu-verify-stderr.log"
if ($LASTEXITCODE -ne 0) { throw 'GPU verification failed; preserve the reports.' }
.\afs-gpu.exe bench stress warm "$run\stress.png" > "$run\gpu-bench.json" 2> "$run\gpu-bench-stderr.log"
if ($LASTEXITCODE -ne 0) { throw 'GPU benchmark failed.' }
.\afs-gpu.exe soak > "$run\gpu-soak.json" 2> "$run\gpu-soak-stderr.log"
if ($LASTEXITCODE -ne 0) { throw 'GPU soak failed.' }
.\afs.exe render .\examples\two-solids.json --frames 0,6,12,23 --output "$run\production-frames" > "$run\render.json" 2> "$run\render-stderr.log"
if ($LASTEXITCODE -ne 0) { throw 'Production render failed.' }
```

Expect a pass result from verification/soak and no device errors. The soak runs
for about 60 seconds. Preserve numerical differences, timing and output images,
even when they look correct. The bounded verifier compares GPU results with an
explicit CPU oracle; it does not certify all compositor features or enable a
production CPU fallback. Benchmark timings include the scope stated in each
JSON, not a whole-application responsiveness guarantee.

## Desktop checklist

- Launch, resize, minimize/restore, change display DPI/monitor, and close/relaunch.
- Open `examples\two-solids.json`, play/scrub frames, change a property, undo/redo,
  save under a new name, reopen, and compare the saved result.
- Create/edit shapes and masks; inspect transparency, premultiplied alpha, blend
  modes and color effects over light and dark backgrounds. Report missing effects.
- Test text outlines, transforms, keyframes, expressions, cameras/lights and 3D
  using your own shareable fixtures. Stored outlines and font editing have
  different dependencies; report missing fonts rather than substituting silently.
- Exercise file dialogs, clipboard, keyboard shortcuts, project asset relinking
  and high-resolution rendering. Record exact project/frame/settings for issues.
- Observe RAM, dedicated VRAM and interactive responsiveness during playback and
  a long render. Do not infer available VRAM from the diagnostic buffer limits.

## Known exclusions

The archive contains the shared Rust executables and enrolled WGSL effect
resources. It contains no model weights, Python environment, CUDA/ONNX/TensorRT
providers, macOS media/sandbox helpers, FFmpeg distribution, installer or updater.
Native movie export, strict Camera/Roto helper workflows, Storyboard pilot and
Apple MLX/MPS generation are not Windows-qualified. Windows AI inference is not
implemented by this milestone. Do not test these exclusions as though they were
advertised working features. Basic editor/GPU tests can run offline once the
archive, graphics driver and any required Microsoft runtime are installed.

Python 3.11 and an explicitly selected `python.exe` are optional for trusted
scripting tests. Rust/Visual Studio/Python are needed for source-level tests;
see `Docs\WINDOWS-DEVELOPMENT.md`. Follow its pinned-toolchain commands at the
manifest's source commit, not an arbitrary newer branch.

## Return a test report

Copy `WINDOWS-TEST-REPORT.md`, fill in the fields and attach the relevant report
folder/PNGs to a GitHub issue or send them to the collaborator who supplied this
build. Review diagnostics for private project/model paths before sharing. Include:
release tag, source commit, ZIP/executable hashes, Windows build, GPU/VRAM/driver,
exact commands, return codes, steps, expected/actual result and a minimal project.
Separate compilation, automated tests, native GPU, desktop, media and inference
results. Do not mark an unavailable or skipped feature as passed.
