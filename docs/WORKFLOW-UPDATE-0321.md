# Local workflow update 0.32.1

Launch `out/prototype/AetherFlow Workflow Update.app`. The previous packaged alpha is preserved. No commit, push, or publication was performed.

## Artist workflow

- Select Roto Brush in the main toolbar, then double-click a footage layer in the Composition or Timeline. The tool applies a single Roto effect and opens the layer in Item Viewer. Existing subject data is retained.
- Adjust Radius in source pixels or use `[` / `]`. Paint strokes disappear upon release; their corrections remain saved. Gold diamonds in the layer time strip identify painted correction frames.
- Scrub within the active Roto span to request missing draft frames from a painted foreground anchor. The existing asynchronous worker handles analysis; frozen results are protected. Cache span remains available for deliberate analysis/retry. Refine and known-alpha strokes are still frame-local. Painted anchors are not ordinary interpolated transform keys.
- Effect controls open Matte finishing by default. Setup, model maintenance, subject actions, and analysis controls are collapsed. The packaged offline model loads automatically. Edge expansion, feather, gamma, contrast, amount and inversion use the existing implemented finishing pipeline. Temporal chatter suppression and motion-blur reconstruction are **not implemented** in this update.
- The main timeline bottom toolbar displays the current frame or non-drop-frame timecode according to Project Settings.
- **Layer → Split at Playhead** (`Shift+Command+D` on macOS) splits selected layers whose trim contains the playhead. It preserves source start time, transforms, keys and effects, and is one undoable document edit.
- **Layer → Detect Shot Changes…** analyzes the selected video layer's trim. Review the candidate list, click a time to inspect it, remove unwanted cuts with ×, and choose Apply cuts. Enable Pre-compose each segment to create individual compositions in the same operation. Pre-comps retain the original composition time range, preserving animation timing rather than rebasing keys.

## Limits and implementation

Detection compares consecutive decoded source frames using a 64×36 spatial RGB signature. A candidate requires both mean absolute normalized RGB difference above the threshold (default 0.25) and more than half the samples above it. This detects abrupt cuts; it does not promise dissolve detection or distinguish every flash/camera move from an edit. Review is intentionally required. Analysis holds only the current decoded image and small adjacent-frame signatures; it is capped at 10,000 composition frames per request. Current native decoding launches a helper for each sampled frame and can be slow on long clips. Existing media admission/fingerprint limits apply.

Analysis results are tied to session and document revision. Project changes cancel the worker and invalidate results. Closing the dialog cancels analysis. No document mutation happens until Apply cuts. Normal split is a validated document replacement. Optional pre-comp uses the existing pre-compose command and its restrictions on parenting, mattes, 3D and blend modes. Splitting Roto subjects/cameras is explicitly refused rather than discarding their associated state. Render Roto footage before splitting it in this version.

Integration: `studio_support/shots.rs` owns disposable analysis/UI state and constructs validated document edits; `menus.rs` and `studio.rs` dispatch native commands; `authoring.rs` exposes the existing pre-compose operation. Roto changes remain in the existing `roto_ui.rs`, toolbar, viewer dispatch and layer-open paths. Timeline display uses the existing project time formatter.

## Validation

- `python3 tools/validate.py`: PASS, 229 tests, formatting, Clippy with warnings denied, release builds and existing rendering/protocol validation. Log: `out/prototype/validate-roto-shots.log`.
- `python3 tools/validate_gpu.py`: PASS on Metal for the Roto workflow changes, before subsequent timeline-only additions. Log: `out/prototype/gpu-roto-tool.log`. Initial sandbox attempt could not see Metal; rerun with native access passed.
- `AETHERFLOW_ROTO_DEVELOPMENT_ROOT="$PWD" sh tools/cargo.sh test --offline --locked --test roto_native natural_subject -- --ignored --nocapture`: PASS, 33.84 seconds. Real offline model, propagation/refinement, freeze, undo, purge, reopen, collect and out-of-order rendering. Initial sandbox attempt could not decode AVFoundation footage; rerun with native access passed.
- `sh tools/cargo.sh test --offline --locked --bin aetherflow-studio shots::tests::native_video_detects_known_cut -- --ignored --nocapture`: PASS, 8.21 seconds including synthetic MOV encoding and decoding. Independently prescribed eight-frame ProRes fixture has one cut at frame 4; detected exactly `[4]`. Not a general footage accuracy or throughput benchmark.
- Split/pre-comp tests compare actual rendered pixels before, at and after the cut and check serialized round-trip. Roto tests cover forward/backward bounded anchor ranges and repeated layer opening without duplicate effects or altered subject data.
- App ad-hoc signature verified. Source/binary hashes: `out/prototype/workflow-update-validation.json`.
- Native mouse interaction for this update: **NOT RUN**, Mac locked; UI inspection request stalled then reported lock. Windows: **NOT RUN**. The app was launched, but successful launch is not counted as visual verification.

## Layer context menu update

Right-click a layer name or timeline row to open layer commands. Detect Shot Changes is enabled for video layers and opens the existing review/options window. With Pre-compose each segment off, Apply cuts creates segments directly in the current comp. Right-clicking within the selected group preserves that group; clicking an unselected layer targets it. The update passes 230 tests and the standard validator (`out/prototype/validate-layer-context.log`). Native mouse verification remains NOT RUN because the Mac was locked. Reopen the Workflow Update app to load the updated executable.
