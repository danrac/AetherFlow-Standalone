# Alpha 0.28.0 — validation and measured limits

Status: integrated native tracking and keying workflows, with the bounded behavior in [the guide](TRACKING-KEYER.md). Standard checks, native decoded-footage tests and real Metal validation pass. Native app launch, Composition/Timeline rendering and the Tracking panel were observed. A complete native gesture walkthrough was interrupted by concurrent input and is **NOT RUN**; automated egui tests are separate evidence.

## Commands and results

Run from the standalone `afs-001-headless` repository. No CEP or synced reference files were changed.

| Command | Result / evidence |
|---|---|
| `python3 tools/validate.py` before changes | PASS; baseline 198 tests; `out/prototype/baseline-tracking-keyer.log` |
| `sh tools/build_movie.sh` | PASS; bundled native helper builds with orientation, actual PTS and pixel-aspect metadata |
| `sh tools/cargo.sh fmt --all` | PASS |
| `python3 tools/validate.py` final | PASS; 209 tests, 3 ignored; format, Clippy with warnings denied, release builds and bridge checks; `out/validation-report.json`, `out/tests.log`, `out/prototype/validate-0280.log` |
| `python3 tools/validate_gpu.py` | PASS; 163 real Metal renderer cases, benchmark and soak; `out/gpu/validation-report.json` |
| `python3 examples/generate_tracking_keyer.py` | PASS with native media access; self-authored 24-frame ProRes 4444 fixture and independent ground truth |
| `sh tools/cargo.sh test --offline --locked --test chroma --test tracking_native -- --ignored --nocapture` | PASS; 2 explicitly executed native tests; `out/prototype/native-tracking-keyer-0280.log` |
| `sh tools/cargo.sh test --offline --locked --bin aetherflow-studio chroma_ui` | PASS; actual panel click path with pan/zoom, partial-alpha input, one commit and undo |
| `sh tools/cargo.sh test --offline --locked --bin aetherflow-studio tracking_ui` | PASS; creative worker writes rejected after editing, Stop, deletion, undo and reopening |
| `sh tools/cargo.sh test --offline --locked --bin aetherflow-studio analysis_panels_own_delete` | PASS; background layer and playback state unchanged by Delete/Space in the analysis panels |
| `sh tools/cargo.sh run --offline --locked --release --example tracking_keyer_bench` | PASS on Apple M4 / Metal; `out/prototype/tracking-keyer-benchmark.json` |
| `python3 tools/package_alpha.py` | Creates local app and source/evidence ZIPs, bundles native helper and dependency notices, verifies ad-hoc signature and ZIP integrity; no publishing |

For the native integration test, the existing helper must be alongside its test executable: `ln -s "$PWD/target/release/afs-movie" target/debug/deps/afs-movie` when that link is absent. Artist builds bundle it automatically. The standard suite's ignored tests are not included in its pass count; the two feature-specific native tests above were executed separately. The remaining ignored legacy movie test was not rerun for this milestone.

## Tracking quality

Thresholds were set before judging translation results: median ≤0.5 full-resolution source pixels, 95th percentile ≤1 pixel, and complete expected coverage.

| Fixture | Coverage | Median error | 95th-percentile error |
|---|---:|---:|---:|
| Independently defined, nonrepeating textured translation | 17/17 (100%) | 0.0117 px | 0.0190 px |
| Decoded self-authored ProRes plate, two points / 24 frames | 48/48 (100%) | 0.0656 px | 0.1025 px |

The five deterministic rejection cases—textureless seed, textureless occlusion, unusable border, repeated stripes and displacement beyond the bounded search—produced **0 falsely accepted tracks out of 5**. These are individual fixtures, not a calibrated real-world false-positive rate. Small ±3° rotation / ±3% scale and a bounded brightness/noise fixture also retain valid measurements within 1 pixel. The native test exercises backward analysis, preserved automatic provenance when resuming, protected correction anchors outside retracked intervals, cancellation, saved samples after purge/reopen, undo, target parent-space offsets, angle wrapping through 180°, one-point helpers, repeat baking and rejection of edited keys/changed source timing.

The first accuracy fixture used an overly periodic analytic texture and exposed ambiguity; it was replaced by an independently generated nonrepeating accuracy fixture, while a separate repeated-pattern rejection test remains. No claims of broad appearance invariance or occlusion recovery follow from these results.

## Key quality

CPU/GPU maximum absolute channel tolerance is **3×10⁻⁵** for FP32 fixtures. The native test covers both screen colors, grow/shrink/feather combinations, animated mix with a zero base value, and stacked key effects. The 1080p and 4K benchmark fixtures measured maximum channel error **7.45×10⁻⁹**. Exact-screen and opaque unrelated-foreground fixtures are exact on the CPU reference; fractional-alpha assertions use 10⁻⁷, and the fine-line/noisy-screen matte fixture uses 10⁻⁶.

Tests cover incoming zero/partial alpha, retained working-space highlights, fractional transitions, black/white/saturated backgrounds, brightness changes, despill, clipping reversal/equality, parameter extremes, zero feather and borders. Noisy green/blue plates with a one-pixel red foreground line use an artist-adjusted Similarity of **0.25**; the default 0.12 intentionally leaves some of their less-saturated screen pixels. The initial exact-removal assertion at the default failed, and the fixture was corrected to document this tuning requirement rather than changing the algorithm or its tolerance.

The decoded demo verifies removal to transparent alpha, an opaque foreground, and final compositing over a purple replacement background. `out/tracking-keyer-demo/demo-frame.png` was visually inspected: textured red foreground, yellow attachment and replacement background are present. Source sampling is tested from the effect-prefix image, excluding earlier transparency from the keyer itself and excluding the composition background. Creative effect animation round-trips; diagnostic mode is viewer-only. Save/reopen, cache clearing and undo use the authoritative document/session.

## Performance measured on available hardware

Apple M4, Metal, wgpu 30.0.1, FP32, release build. One synthetic image input, grow −2 px, feather radius 3 px, seven GPU stages including final over. These are single measured cold/reused runs, not a statistical performance guarantee.

| Image | CPU reference | GPU cold total | GPU reused total | Explicit persistent GPU buffers |
|---|---:|---:|---:|---:|
| 1920×1080 | 1107.8 ms | 142.1 ms | 89.2 ms | 199,066,496 bytes (~190 MiB) |
| 3840×2160 | 7626.7 ms | 366.6 ms | 345.7 ms | 796,263,296 bytes (~759 MiB) |

GPU wall time includes upload, all passes, completion, readback and image materialization; it does not isolate GPU kernel time. Each input upload and final readback is 33,177,600 bytes at 1080p or 132,710,400 bytes at 4K. Intermediate keyer passes stay on GPU. Memory figures are explicit buffer allocations, excluding driver/CPU temporary allocations and not claiming total process RSS. CPU tracking averaged **12.33 ms per point/frame** over 20 repetitions with cached pyramids, a 25×25 patch and a 97×97 search; decode is excluded.

Separate decode timings, isolated transfer/kernel timings, cached playback throughput and UI input-latency benchmarks are **NOT MEASURED**. The native 40.6-second integration test includes decoding, debug analysis, reverse/retracking and many assertions; it is not a decode benchmark. Keying is **not yet real-time** at these measured settings. The 4K measurement is the standalone image-processing kernel, not evidence that the existing 1080p-bounded composition/export pipeline supports 4K projects.

## Remaining acceptance and implementation limits

- **NOT RUN:** Windows/DX12 execution, full native gesture acceptance, VFR/orientation/pixel-aspect footage fixtures, long real-world occlusion/appearance tests, and artist-provided real plates. All fixtures here are self-authored; no unlicensed footage was downloaded.
- Source tracking supports current trim/offset timing and actual decoder PTS, square pixels and 2D layers. Reverse/rate remapping and non-square pixel tracking are explicitly unsupported.
- Rotation/scale reject shear, reflection and nonuniform source/parent axes. Gaps reject bake; no silent interpolation or smoothing.
- No typed 2D effect-point binding, holdout-key mask hook, HDR media mastering, arbitrary transparent-foreground recovery or foreground decontamination is claimed.
- Eligible 2D normal-blend stacks retain keyer data on GPU. Other renderer features require CPU effect boundaries and their extra transfers; GPU unavailability uses the CPU reference.
- The trackers and keyer are integrated, not stubs. These limits and unrun checks remain alpha acceptance work.

Launch: `open -n 'out/prototype/AetherFlow Alpha 0.28.0.app'`. Tools: **Window → Tracking**, **Effects System → Keying → Chroma Key**. The app was launched and inspected without closing older user windows. The portable sample is inside the app's Resources/Examples and in the application ZIP's Samples/Tracking and Keying folder. No Git push, release publication or destructive repository operation occurred.
