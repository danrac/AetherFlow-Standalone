# IMG_7330 real-footage camera-solve evaluation

Updated 2026-09-25. This section supersedes earlier assessments below. The whole 83.7-second source now solves at 15 fps (1,256/1,256 poses), and aggregate adjacent-feature-flow checks pass. This is **full-clip solve coverage, not a validated full-shot object attachment**: the selected marker is observable for only 27 transitions (2.15% of the clip), though its local attachment gate passes. Candidate feature and optical-flow parameters were selected/tuned against this one clip.

## 2026-09-28 decoder timestamp registration probe

A bounded three-time probe compared the saved sequential FFmpeg analysis frames with both AetherFlow's headless render path and its native AVFoundation frame helper. The test used the existing `IMG_7330.MOV` input (3840×2160, H.264 High, yuv420p, BT.709, 1/600 stream time base) at 0, 41.8, and 83.6667 seconds; no solve or application launch was performed.

The production `afs render` path emitted 1920×1080 frames byte-identical to the sequential FFmpeg analysis plates at all three requested times. In this command environment the native AVFoundation helper failed with `AVFoundationErrorDomain -11821`; the application decoder's documented FFmpeg fallback succeeded. When the same helper was run outside the command sandbox, AVFoundation decoded the source and reported these actual timestamps:

| Requested sample | Requested PTS | AVFoundation returned PTS | Alignment observation |
| --- | --- | --- | --- |
| 0 | 0 | 0 | 1500/1500 ORB inliers against the matching sequential frame; median 0.007 px |
| 627 (41.8 s) | 25081/600 | 24961/600 (41.601667 s; sequential sample 624) | 1499/1500 inliers against sample 624; median 0.014 px. Against requested sample 627 there were 285 inliers and a −39.7 px horizontal translation. |
| 1255 (83.6667 s) | 50201/600 | 49981/600 (83.301667 s; between samples 1249 and 1250) | 1474/1500 and 1455/1500 inliers against the two adjacent samples, respectively; subpixel median residuals. Against requested sample 1255 there were 715 inliers and a −39.1 px horizontal translation. |

This narrows the previously documented analysis-plate framing limitation: the FFmpeg extraction and AetherFlow fallback raster agree at these samples, while the native AVFoundation helper's **time selection** can return frames 0.20–0.367 seconds earlier than requested. The visual displacement during the pan is temporal, not a crop/scale offset; comparing each AVFoundation frame to the sequential frame at its returned PTS gives near-identity registration. `native/Movie.swift` currently sets both `requestedTimeToleranceBefore` and `requestedTimeToleranceAfter` to positive infinity, so those tolerances are a concrete candidate cause. A follow-up should use tighter AVFoundation tolerances and verify actual returned PTS against the request, then exercise the in-app frame server. These three probes do not establish behavior of the signed in-app helper or end-to-end camera solve alignment.

Probe outputs and exact binary/source hashes are in `out/review/img7330-decoder-alignment-20260928/native-avfoundation-pts-report.json`; the labeled image comparison is `out/review/img7330-decoder-alignment-20260928/native-avfoundation-pts-contact.png`. Requested-time fallback comparisons are in `production-alignment-report.json` and `production-alignment-contact.png` in the same directory. The direct native helper decoded a separate 960×540 H.264 High control clip outside the command sandbox; sandboxed helper attempts produced the same `-11821` plus `kern.hv_vmm_present` sysctl error and are not evidence of an unsupported source codec.

## 2026-09-25 continuation: strict feature-track coverage and refreshed project

Rebuilt `out/camera-solve-img7330-feature-marker-0925/IMG_7330-camera-solve-feature-review.afp` from the saved OpenMVG reconstruction and frame manifest; OpenMVG was not rerun. The project now persists actual sampled observations for all 256 feature candidates and rendered seven review frames through AetherFlow. The longest retained candidate is observed in 70/1,256 solve samples (5.6%). The inspector now displays this shot-coverage percentage, and a selected candidate can create a renderable sphere at its reconstructed world position after the solve camera has been applied.

The independent checker's former pass only considered transitions where that anchor had adjacent solver observations, so it could report 96.30% local lock while the point covered 2.15% of the shot. The checker now reports separate local and whole-clip gates. On this footage the local result remains 26/27 within 5 source pixels, with one false accept, but the strict whole-clip candidate-track gate fails at 2.15% coverage against its 90% minimum. This does not invalidate the camera's aggregate solve gate (94.72% accepted adjacent transitions); it shows that the selected single feature is too sparse to demonstrate a whole-shot attachment. The project, marker action, and UI remain unverified in a live interactive session.

Independent recheck command:

```sh
python3 tools/check_camera_solve_image_lock.py \
  out/camera-solve-img7330-feature-marker-0925 \
  --images out/camera-solve-img7330-full-15fps-seq-0924/images \
  --window 41 --max-level 5
```

The refreshed report is `out/camera-solve-img7330-feature-marker-0925/independent-image-lock.json`; the project and seven `img7330-camera-render-*.png` samples are in the same folder. This project references the already-approved source at `/Volumes/FrameFusion/TrainingFootageCollection/IMG_7330.MOV` and the locally generated analysis plate.

## Current measured result

### Full-source solve and feature-flow check

The full source was decoded sequentially by FFmpeg 8.1.2, sampled at 15 fps, and mapped to actual source presentation timestamps. At 1920×1080 analysis resolution, OpenMVG 2.1 reconstructed all **1,256/1,256 camera poses** and 75,252 landmarks. Source-resolution reprojection residuals are **0.997 px median**, **4.032 px p95**, and **7.992 px maximum**. These are reconstruction fit measurements, not ground-truth camera-pose errors.

An independent OpenCV PyrLK adjacent-frame evaluation checked 275,287 expected landmark transitions. It accepted 260,764 (**94.72% coverage**); false accepts were 9,086 (**3.30%**), and 1,228/1,255 adjacent pairs (**97.85%**) passed the minimum 40-point, 5-region gate. This establishes dense, clip-wide feature continuity for the chosen 15 fps samples; it does not by itself prove a compelling 3D composite.

The included square marker's selected feature is in frame for only **27 transitions**, or **2.15% whole-clip coverage**. Across those visible transitions it passes the independent 5-source-pixel lock gate on 26/27 (**96.30%**, 3.70% false accepts; accepted median 1.91 px, p95 3.25 px, maximum 4.24 px). Since most of the clip has no valid observation for this anchor, this is a local feature check and **not** a full-shot object-lock pass. A convincing moving object attachment needs artist-selected points/planes across changing views and scene surfaces, which the current UI does not yet support.

The saved full-clip review project with current feature-review data is `out/camera-solve-img7330-full-15fps-seq-0924/IMG_7330-camera-solve-feature-review.afp`; machine-readable metrics are in `img7330-camera-solve-report.json`, `full-feature-track-check.json`, and `independent-image-lock.json` in the same folder. The builder reused the saved OpenMVG scene (no new SfM run), passed save/reopen validation, and reported 256 bounded review candidates, including the sample demo-marker landmark. The composition viewer overlays candidate source-pixel measurements on their reference frame; selecting a candidate in **Tracking → 3D Camera Solver** highlights it, jumps to that frame, and shows its temporal support, occupied regions, residual, and reconstructed position. Point exclusion/correction/re-solving remain unsupported. A live UI open and interaction check is **NOT RUN**.

Reproduction commands from the repository root:

```sh
python3 tools/evaluate_camera_solve_footage.py \
  '/Volumes/FrameFusion/TrainingFootageCollection/IMG_7330.MOV' \
  '.tooling/openmvg-runtime-v2.1' \
  out/camera-solve-img7330-full-15fps-seq-0924 \
  --count 1256 --fps 15 --seed-start 0 --seed-end 2 --sequence-overlap 32

python3 tools/check_camera_solve_feature_tracks.py \
  out/camera-solve-img7330-full-15fps-seq-0924/reconstruction/sfm_data.json \
  out/camera-solve-img7330-full-15fps-seq-0924/images \
  out/camera-solve-img7330-full-15fps-seq-0924/full-feature-track-check.json

python3 tools/check_camera_solve_image_lock.py \
  out/camera-solve-img7330-full-15fps-seq-0924 \
  --images out/camera-solve-img7330-full-15fps-seq-0924/images \
  --window 41 --max-level 5
```

The tested input is `/Volumes/FrameFusion/TrainingFootageCollection/IMG_7330.MOV`, 3840×2160 VFR H.264. FFmpeg 8.1.2 decoded actual PTS-selected frames through AetherFlow's analysis-frame path. OpenMVG 2.1 ran on the Apple Silicon CPU. The first-range run sampled source seconds 0–20 at 15 fps (300 frames), used a 30-view contiguous match window and the 0/2-second seed, and registered all 300/300 camera poses with 16,478 reconstructed landmarks. Reported reprojection errors are in full-resolution source pixels: median **0.981 px**, p95 **4.013 px**, maximum **7.982 px**. These describe reconstruction fit, not absolute pose truth.

For the first-range review, a marker was attached to a textured point on the patterned lamp base (not the monitor). Independent OpenCV PyrLK forward/backward tracking was compared to the solver's projected feature over all transitions where the projection stayed in frame. With a 41×41 LK window, pyramid level 5, 1.0 analysis-pixel forward/backward cutoff, and a fixed 5 full-resolution-pixel attachment tolerance, it accepted **226/239 transitions (94.6% coverage)**, with **11 false accepts (4.60%)** and 2 misses. Accepted error was median **1.46 px**, p95 **3.87 px**, maximum **4.56 px**. The predeclared fixture gate is at least 90% coverage and at most 5% false accepts, so this selected point passes narrowly. CPU renders show the cube attached to the lamp base and leaving frame with the surface. Save/reopen was validated in the generated project. These settings and the anchor were selected using this footage; the result is not generalized accuracy evidence.

For source seconds 20–40, the same 15 fps / 300-frame sampling registered 300/300 poses and 16,400 landmarks (median/p95/max reprojection **0.981/3.987/7.993 source px**, median parallax **5.35°**). A surface anchor at `[995.5, 689.1]` in the first analysis frame failed: **107/209** in-frame transitions accepted (51.2% coverage), 28 false accepts (13.4%) and 74 misses. A separate scan of 285 opening-frame landmarks found 13 candidates meeting the numerical gate, but each was in frame for only 68–81 expected transitions; this is visibility-conditioned evidence, not a long-range guarantee. The reviewed music-stand/riser feature at `[1630.8, 225.8]` had **76/76** visible transitions accepted, zero false accepts and zero misses (100% coverage of the 76 expected in-frame transitions); accepted error median **2.75 px**, p95 **3.74 px**, max **3.88 px**. Rendered frames show the marker remaining on that stand feature while it is visible. The desk-anchor failure and limited visibility are retained as important caveats; success on this feature does not mean all surfaces or all 20 seconds are solved.

Both numerical passes use optical-flow windows and selected landmarks tuned on this footage, so the gate is a fixture check, not an unbiased generalization test. Full-shot end-to-end validation, independent hand-authored placement review, and live UI interaction remain outstanding. Keep both projects as review fixtures rather than claiming IMG_7330 is solved end to end.

## Reproduce the solve with a cropped review project

The runner accepts an integer `--start-seconds` offset and optional `--anchor X Y` in analysis-image pixels. It still stores actual decoded source PTS, samples rationally, and maps local review frames to those identities. Example for the later segment (requires FFmpeg, FFprobe, and the local OpenMVG 2.1 runtime):

```sh
python3 tools/evaluate_camera_solve_footage.py \
  '/Volumes/FrameFusion/TrainingFootageCollection/IMG_7330.MOV' \
  '.tooling/openmvg-runtime-v2.1' \
  out/camera-solve-img7330-20-40-0924 \
  --count 300 --fps 15 --start-seconds 20 --sequence-overlap 30 \
  --seed-start 0 --seed-end 2 --anchor 1630.8 225.8
```

The report records solve sample count and source-time range; the frame map retains each source PTS. The runner refuses to overwrite an output directory. Fresh extraction and OpenMVG reconstruction completed for source seconds 20–40; the review project was built and independently checked. Artifacts: `out/camera-solve-img7330-seed000-lamp-0924/IMG_7330-camera-solve.afp` (0–20s), `out/camera-solve-img7330-seed000-lamp-0924/independent-image-lock.json`, and `out/camera-solve-img7330-20-40-0924/IMG_7330-camera-solve-attachment-pass.afp` with `independent-image-lock.json` (20–40s selected feature pass). The separate `IMG_7330-camera-solve.afp` in the 20–40 folder contains the failed desk-anchor attempt; use the `*-attachment-pass.afp` project for the passing result.

## Earlier evaluation history

The remainder of this document is historical and records the earlier 2 fps/40-frame experiment. Its workflow and metric claims should not be read as the latest status.

Updated 2026-09-23. This records an offline CPU evaluation of the supplied `/Volumes/FrameFusion/TrainingFootageCollection/IMG_7330.MOV` clip using the integrated OpenMVG 2.1 adapter and AetherFlow camera apply/render path.

## Setup and reproducibility

The source is an 83.7-second, 3840×2160, square-pixel H.264 MOV with audio and a 1/600-second video time base. Its observed frame timestamps are not a simple integer-rate CFR sequence, so the evaluation stores each selected frame's actual best-effort PTS. Analysis is limited to the first 20 seconds and 40 samples at 2 fps, scaled to 1920×1080 with Lanczos. The seed views are at 2 and 4 seconds. OpenMVG runs sequential incremental SfM with a pinhole model and one focal length; the lens is not allowed to absorb radial distortion.

On this Apple Silicon arm64 Mac running macOS 26.5.2, OpenMVG 2.1 ran on CPU. FFmpeg 8.1.2 supplied the frames through AetherFlow's `media::analysis_frame` fallback. The CPU model was not available in the execution environment. The repository's native AVFoundation helper could probe the MOV but failed on frame decode (`AVFoundation -11821`, underlying `kVTVideoDecoderMalfunctionErr -12911`); a separate clean synthetic H.264 clip failed with the same VideoToolbox error. The source file was left untouched. AetherFlow now continues through FFmpeg when its AVFoundation probe or decode fails, and uses FFprobe/FFmpeg's reported source PTS for time identity.

Run from `afs-001-headless` with the relocatable OpenMVG 2.1 runtime included in the local camera test app:

```sh
python3 tools/evaluate_camera_solve_footage.py \
  '/Volumes/FrameFusion/TrainingFootageCollection/IMG_7330.MOV' \
  'out/prototype/AetherFlow Camera Tracking Test 1.02.2.app/Contents/Resources/OpenMVG' \
  out/camera-solve-img7330-pinhole-1022
```

The command requires `ffmpeg`, `ffprobe`, and the OpenMVG runtime; it refuses to overwrite an existing output directory. Frame extraction uses the same AetherFlow media decoder called by import, preview, and tracking. The 1.02.2 local test app has OpenMVG's 21 dylib dependencies relocated and no Homebrew path references; its licenses are bundled for review, but this prototype is not cleared for redistribution. FFmpeg/FFprobe are discovered on `PATH` or standard Homebrew locations and can be set explicitly with `AFS_FFMPEG` and `AFS_FFPROBE`; those binaries are not bundled, so installs without them still depend on AVFoundation working. The saved project includes the untouched original as the solve source plus 40 relative-path still plates, one every 0.5 seconds, for quick review.

## Results

The solve reconstructed all **40/40** sampled views (100% sampled coverage) and 6,373 landmarks. The median, per-feature maximum triangulation-ray parallax was **8.035°**, above the solver's 0.1° weak-parallax rejection threshold. Independently recomputed reprojection residuals were **0.447 px median**, **1.937 px p95**, and **3.959 px maximum** at 1920×1080. This is reprojection fit, not a pose-ground-truth error measurement; the footage has no independent camera-pose truth.

**Artist-facing attachment acceptance: FAIL. Do not count this as a camera-tracking win.** The first preview used the most persistent feature near image center, which landed on the monitor stand. The square marker looked like it floated across unrelated desk objects even though its projected center agreed with the solver's feature observations. That exposed a gap in the test: low reprojection error alone did not assess placement, surface alignment, or whether the composite reads as a deliberate attachment. I changed the example to use a fixture-specific desk feature (landmark 212, near `[984, 626]` in the first 1920×1080 sample) and regenerated the saved project and previews. This candidate is observed in only **25/40 views (62.5%)**; renderer-space center error is **1.552 px median**, **3.010 px p95**, **3.888 px maximum** on the 25 observed views. Its square marker is still only an alignment aid, not a convincing placed object. No independent visual lock/occlusion/grounding acceptance has passed. The renders demonstrate solve import and persistence only, not artist-ready attachment quality.

The pinhole reconstruction calibrated focal length to **1236.0 px** with principal point `[965.51, 547.60]`; AetherFlow preserves this principal-point offset in its camera projection. The integrated UI solver now explicitly asks OpenMVG for the pinhole model because the compositor cannot undistort source imagery and redistort rendered geometry. Lens distortion is therefore fixed to zero for accepted solves. Nonsquare pixels, rolling shutter, explicit ground-plane/origin setup, scale references, and user correction/exclusion of features remain unsupported.

## Live-app integration check

The local camera test app imported the supplied MOV through the actual File → Import Assets flow and displayed it as 1920×1080, 29.976 fps nominal, 83.702 seconds. Make Composition from Item created a matching-duration 1920×1080 composition. In the Tracking panel, the 1.02.1 UI completed a 12-second sample (24/24 views, 154 landmarks, median reprojection 0.40 px, p95 1.52 px, arbitrary baseline 4.36 scene units), but applying it was correctly refused because it fitted unsupported radial distortion. The integrated pipeline now requests a pinhole model. Using the 1.02.2 bundled OpenMVG runtime, the full 40-view real-footage solve was reapplied by the AetherFlow example path, saved, reopened, and rendered successfully: 6,373 landmarks, 0.447 px median / 1.937 px p95 reprojection, and an attached marker at 0.999 px median / 2.247 px p95 projection error on 33 observed frames. This establishes real-shot CPU solve/apply/persistence/render integration, but does not replace the final live UI interaction check: macOS locked before the corrected project could be opened in the UI and applied through the panel. Do not treat the earlier 24-view diagnostic as a successful apply.

At 1 fps the same clip was too sparsely sampled: a widely separated seed failed initialization, and the alternate seed reconstructed only 2/20 views. Moving to 2 fps with a 2-second baseline produced full coverage. This demonstrates how strongly this solver depends on useful inter-frame baselines and should not be read as a universal setting recommendation.

## Artifacts and validation

- Corrected project: `out/camera-solve-img7330-pinhole-1022/IMG_7330-camera-solve.afp`
- Machine-readable metrics and sampled PTS: `out/camera-solve-img7330-pinhole-1022/img7330-camera-solve-report.json`
- OpenMVG stage log: `out/camera-solve-img7330-pinhole-1022/openmvg.log`
- Five full-resolution AetherFlow CPU renders: `img7330-camera-render-0000.png`, `0150.png`, `0300.png`, `0450.png`, and `0570.png` in the corrected output folder.
- Earlier pre-fix diagnostic project and report are retained in `out/camera-solve-img7330-media-path/` for comparison; they are not the accepted pinhole result.
- Local test app used for the measured 40-view footage evaluation: `out/prototype/AetherFlow Camera Tracking Test 1.02.2.app` (relocated OpenMVG bundle; independent license review pending).
- Latest local test app: `out/prototype/AetherFlow Camera Tracking Test 1.02.6.app`; it adds a selectable solved-frame world origin to the scale and parallax controls. It does not level ground axes. Its signature, bundled-runtime synthetic test, and full repository validation pass; the machine remains locked, so the UI is not visually checked.

Validation run for this change:

```sh
sh tools/cargo.sh test --offline --locked --test camera_planes --test camera_solve
sh tools/cargo.sh check --offline --locked --example camera_solve_footage
python3 -m py_compile tools/evaluate_camera_solve_footage.py
```

Results: camera plane tests **4 passed**; camera-solver tests **7 passed, 1 ignored** (the ignored test is a separate local-runtime synthetic integration test); example checks and Python syntax check passed. Full repository `python3 tools/validate.py` **passed**. The bundled-runtime synthetic solve passed at 8/8 views (0.154 px median / 0.428 px p95 reprojection), and a weak-parallax fixture is rejected. The real-footage pipeline completed media extraction for all 40 PTS-selected frames, solve (8.035° median parallax), camera application, save/reopen, and five full-resolution CPU renders. A corrected live UI apply remains **NOT RUN** because the Mac locked during the final interaction attempt. GPU, Windows, and solver-throughput benchmark were not run; the CPU previews do not establish GPU or interactive playback performance.
