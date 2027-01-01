# Review 82 on Windows x64 and NVIDIA

**Unsigned local test build.** The editor, DX12 compositor, 37 scene comparisons,
filtered reflection and GI regions and session-scoped MCP were exercised on one
Windows machine. Keep this build out of supported releases and updater feeds.

## Source and scope

The annotated tag `review-82` peels to
`624c3bbd9689e6e9004fbce90e15ba806b6181c2`. The Windows branch descends
directly from that commit. To reproduce this port, use the **feature branch**
in a fresh checkout. The tag alone predates these changes.

```powershell
git clone -c core.longpaths=true -c core.autocrlf=false https://github.com/danrac/AetherFlow-Standalone.git
Set-Location AetherFlow-Standalone
git fetch origin --tags
git switch --track origin/windows/review82-nvidia
git rev-parse 'review-82^{commit}'
git merge-base --is-ancestor review-82 HEAD
git diff --check review-82
git status --short
```

The audit compared `origin/main` at `0271f30` and Review 82 from their common
ancestor `3918d7c`. Main has 1.02.36 bootstrap, updater, runtime distribution
and caption work. The tag has its own extensive editor, renderer and agent
changes. The port adapted the settings persistence in `644a6a3` to the tag's
profile and runtime binding code. It retains local configuration, rejects
redirected test profiles, and uses Windows file identity and change time when
checking model receipts. Old Windows receipts need re-verification. Metadata
alone cannot establish content integrity or inference readiness.

The tag already provided a locked MSVC build, wgpu DX12 policy, a native
Studio window, diagnostic tools and WGSL enrollment. Actual compilation and
execution exposed Unix-only ticket code, stale test/example constructors,
FXC shader failure, export publication and save issues, path serialization,
profile handling and missing Windows IPC. This branch addresses those paths.
The version, Apple packaging, signed helpers and updater feeds stay separate.
Main's Velopack bootstrap and provider downloads require their own release
and licensing review. No updater, Python environment or CUDA runtime is staged.

## Tested environment and build

* Windows 11 Pro x64 build 26300, Ryzen 7 9850X3D, 64 GB installed RAM.
  GeForce RTX 5080, 16,303 MiB reported, driver 621.12 / 32.0.16.2112,
  PCI 0000:01:00.0, vendor 0x10de, device 11266, wgpu 30.0.1 DX12.
  These versions record one machine. No minimum GPU has been established.
* Git 2.54.0.windows.1, Python 3.12.10, Rust 1.95.0 MSVC, Visual Studio
  2022 Build Tools with Desktop development with C++, MSVC 14.44.35207
  and Windows SDK 10.0.26100.0. Use an x64 developer PowerShell if MSVC
  discovery fails. CMake 3.31.6-msvc6 and Ninja 1.12.1 were available
  through Visual Studio. There is no manual CMake configure step.
  `build.rs` uses `cc` for vendored meshoptimizer and Manifold (C++17).
* Install the x64 MSVC runtime and the SDK's x64 DXC tools on the test host.
  Windows looks under `Windows Kits\10\bin\<version>\x64` for the newest
  numeric SDK containing both DXC DLLs. For a custom SDK, set
  `AETHERFLOW_DXC_PATH` to the trusted absolute path of **dxcompiler.dll**
  beside **dxil.dll**. DXC 1.9.2602.17 was tested. FXC failed the compositor
  with X3507 at `expanded_blend`. Do not depend on FXC or a project-local DLL.
* Optional media tests used independently installed FFmpeg and ffprobe 8.1.1
  on PATH. No private assets, model weights or cloud service are required.

Run in the repository root. Check each native command's exit status. Use a
fresh output folder for each run. Debug symbols were disabled for test and
development profiles to keep this large checkout manageable.

```powershell
$target = 'x86_64-pc-windows-msvc'
rustup toolchain install 1.95.0 --profile minimal --component rustfmt --component clippy --target $target
$env:CARGO_PROFILE_DEV_DEBUG = '0'
$env:CARGO_PROFILE_TEST_DEBUG = '0'
$env:PYTHONUTF8 = '1'
$env:AFS_TEST_FONT = "$env:WINDIR\Fonts\arial.ttf"
$env:AETHERFLOW_GPU_BACKEND = 'dx12'
$env:AETHERFLOW_REQUIRE_NVIDIA = '1'
Remove-Item Env:AETHERFLOW_EFFECTS_BUNDLE -ErrorAction SilentlyContinue
cargo fetch --locked --target $target
cargo check --offline --locked --all-targets --target $target
cargo build --release --offline --locked --target $target --bins
$bin = "target\$target\release"
& "$bin\afs-diagnostics.exe"
nvidia-smi --query-gpu=name,driver_version,memory.total --format=csv
```

The NVIDIA switch explicitly requires a hardware NVIDIA DX12 adapter for
headless rendering and a surface-compatible one for Studio. Inspect
`selected_adapter` and the Studio presentation log. The switch is process-local
and absent from project files. Without it the usual platform policy applies.
Metal on macOS remains the default there. A Windows Metal override, missing
DXC pair or missing eligible NVIDIA device must fail. CPU references below
are explicit test oracles.

The tested Windows media path uses the CPU for ffprobe metadata inspection,
FFmpeg video decoding and scratch-file I/O. AetherFlow uploads the decoded
planes or packed samples to DX12 for color conversion and compositing.
For PNG export the GPU packs the output pixels, then the CPU reads them
back, compresses the PNG and writes the file. Geometry preparation also uses
the CPU. These checks did not exercise NVDEC or NVENC.

## Local ZIP and acceptance

```powershell
$run = Join-Path (Get-Location) ("out\win-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $run | Out-Null
python tools/package_windows_test.py "$run\Review82.zip"
python -m zipfile -e "$run\Review82.zip" "$run\app"
$stage = "$run\app"
python tools/validate_gpu.py --bin-dir $stage
python tools/acceptance/windows_mcp.py --bin $stage --output "$run\mcp" --with-3d
& "$stage\Start-NVIDIA.cmd"
```

The ZIP contains the six native binaries, registered WGSL packages from
`native/gpu/effects.tsv`, a marked local TestProfile, launcher, instructions
and a SHA-256 manifest tied to the Git tree. Build from clean source first.
The entire examples plug-in directory can contain duplicate effect IDs.
Extract to a new writable local directory. Use the launcher for an isolated
profile and strict NVIDIA selection. Check `TestProfile\studio.log`.
Keep profiles, native logs and project-bearing PNG metadata private.

The GPU runner prints a new directory under `out/windows-gpu`. Inspect
`report.json`, `source.json`, binary hashes, PNGs and timing logs. It checks
the adapter, FP32 and byte comparisons, production export and a 60 s soak.
One test intentionally destroys a device to exercise failure handling. The
soak must independently return zero device errors. The MCP runner creates a
disposable project and drives real Studio and afs-mcp processes. See
[MCP](MCP.md) for consent and connection lifetime. For interactive testing,
open a synthetic animated project, play and pause, check cached frame
positions and use File → New after saving. Region inspection requires
eligible 3D content. A 2D-only request can return `REGION_UNSUPPORTED`.

Additional focused commands use the same shell and run tests serially to
isolate profiling counters. The sphere test writes its own maps and project.

```powershell
cargo test --offline --locked --target $target --test gpu_raster_render --test mask_animation_render --test gpu_export_boundary -- --include-ignored --test-threads=1
cargo test --offline --locked --target $target --test creative_control -- --ignored contact_sheet_native_gpu editable_path_agent general_authoring_native --test-threads=1
$env:AF_SCENE_PROOFS = "$run\sphere"
cargo test --offline --locked --release --target $target --test gpu_scene_animation -- --ignored --nocapture
& "$stage\afs.exe" sequence "$run\sphere\sphere.afp" --frames 0:12 --output "$run\sequence"
Remove-Item Env:AF_SCENE_PROOFS
Remove-Item Env:AFS_SCENE_CASE -ErrorAction SilentlyContinue
cargo run --offline --locked --release --target $target --example verify_scene_gpu -- "$run\all-scenes"
cargo test --offline --locked --target $target --lib -- dx12_specialization dx12::tests empty_ray_specialization native_residual_shader_variants
cargo test --offline --locked --release --target $target --test region_render --test bounce -- --include-ignored --test-threads=1 --nocapture
cargo test --offline --locked --release --target $target --test diffuse_depth -- --include-ignored --test-threads=1 --nocapture gi_depth_occluded_emitter_and_three_segment_color_bleed gi_depth_secondary_mirror_sees_the_relay
python tools/ci_portable.py --target $target
python tools/validate.py
```

## Observations and remaining failures

Results span targeted debug and optimized builds during the port. The
packaged run has its own binary hashes and timing report. Timings include
transfers where indicated. Builds ran concurrently for some measurements.

| Area | Evidence on the RTX 5080 |
| --- | --- |
| Compositing and export | 164 FP32 cases, maximum absolute error 5.96e-8 against 1e-6, zero differing RGBA8 channels. Four 1080p PNG pairs were byte-identical. Export produced 24 frames. Raster 12/12, masks 17/17 including 4K and GPU export boundary 1/1 passed. |
| Editing and display | Native 640 × 360 playback cached 96 frames. Changes in position and opacity were visible. File → New opened Untitled. Targeted tests covered text, shapes, paths, keyframes, blends, effects, particles, alpha, preview registration and cached playback. |
| Studio and MCP | Live session, Assistant register/poll, disallowed composition, stale revision and premature commit refusals, preview, commit, Undo, redo, save copy, read-only reopen and endpoint retirement passed. Three frames matched independent RGBA values. A 128 × 96 native region matched every pixel of the full cube crop. Separate Studio tests exercised pointer consent and message delivery. |
| 3D | 13 frames at 256 × 144. Reopening preserved midpoint pixels. Debug vs optimized differed by at most one RGB code with exact alpha. Removing normal, color or height maps changed 4,492 / 6,795 / 3,267 pixels by over eight RGB codes. Displacement refined 960 triangles to 3,840. Area lights, light linking, shadows and textured geometry passed targeted tests. |
| Performance and memory | Earlier optimized sphere harness measured 48.35 s for the first render and PNG pack, then 12.49 ms median and 15.67 ms p95 across 13 warm frames. Tracked texture peak 1,179,648 bytes. The 1080p stress fixture tracked 66,355,728 GPU bytes and 33,177,600 readback bytes. These counters do not measure total VRAM. |
| Optional components | Synthetic H.264/AAC and high-depth FFmpeg decode, GPU color cases, tracking, Roto primitives and camera extraction/solve passed targeted checks. Signed macOS helpers, native movie export, local inference, captioning, model-based Roto and CUDA providers remain unqualified or unavailable. No persistent pairing, generated-image inbox or hosted assistant connection was tested on Windows. |

The comparison used the historical CPU-oracle limits from [GPU scene](GPU-SCENE.md),
[render quality](RENDER-QUALITY.md) and [normal maps](NORMAL-MAPS.md).
No paired Metal captures or private benchmark projects were supplied. The
native shadow changed 5,054 pixels, matching the historical M4 result in
[the handoff](NEXT-VERSION-HANDOFF.md). A fresh macOS run is still needed.

### DX12 scene checks

* **Depth ordering.** A near-tie at (57,129) previously chose the wrong
  triangle for one 4× sample. DX12 now compares interpolated reciprocal
  depth offsets and retains the original perspective denominator. The
  optimized result at that pixel matches CPU RGBA (115,99,111,255).
  Maximum linear error for 4× dropped from 0.16954173 to 3.58e-7.
  All 37 optimized cases passed with zero coverage disagreements. The
  worst maximum error was 0.001787 at 64× and the worst mean was
  5.04e-8 or less, within the original 0.002 and 0.00005 limits.
* **Shader compilation.** DXC previously expanded repeated buffer loads in
  each switch arm and compiled secondary paths even for unused features.
  Windows now computes the word address before loading, shares GI evaluation
  and specializes from primary packets and secondary geometry, including
  off-camera ray targets. The cache holds up to 16 variants. Metal uses
  the original WGSL. No ray budgets or image tolerances were reduced.
  Tests parse and validate 48 specialized WGSL variants and check depth
  rewrites on full and bounded dispatches.
* **Regions and latency.** All nine region comparisons matched full-frame
  pixels exactly, including filtered 4× reflections and GI that previously
  timed out. All ten region tests passed in 112.27 s. The filtered crops
  dispatched 56, 9 and 12 groups out of 221.
  First use can still stall during DXC compilation. The optimized verifier
  measured 8.58 s for the first environment reflection and warm medians
  of 3.93 ms for the default scene, 21.62 ms at 1080p, 3.61 / 5.54 / 9.94 ms
  at 4× / 16× / 64× and 125.46 ms for soft shadows. These include planning,
  upload and readback. Other jobs were active.

### Repository checks

Locked all-target checking passed. Windows rustfmt now runs in batches
to avoid command-line error 206. The portable runner reports independent
checks even on failure and still returns failure when any gate fails.
Workspace formatting differences and 423 strict Clippy library diagnostics
remain blocking. Focused rustfmt passed on the new shader modules and animation
fixture. For a separate lint run use `cargo clippy --offline --locked --lib
--bins --target x86_64-pc-windows-msvc -- -D warnings`.

The 17 Python suites in the source validator reported 235 passes and
18 skips. The release and source-inventory fixtures exercise real NTFS junctions.
Symlink creation tests requiring unavailable privileges skip explicitly
on WinError 1314. POSIX-only One-to-All helpers remain unavailable on
Windows. Their refusal is tested separately. The synthetic worker tests
do not establish readiness for model inference.
