# Image formats and project precision — local update

Import through File → Import or drag into Project. A shared extension registry supplies the file chooser. Existing JPEG, PNG and TIFF support remains available.

| Format | Implemented import |
|---|---|
| JPEG, PNG, TIFF | Existing raster decoder; 16-bit PNG/TIFF retain floating-point working samples rather than passing through an 8-bit buffer. |
| OpenEXR | Native Rust image/exr decoder, RGB/RGBA image data. Float HDR values and alpha are retained; a separate SDR proxy serves source inspection/analysis. |
| Photoshop PSD | macOS ImageIO reads the merged composite. Save with Maximize Compatibility. File → Import PSD as Composition imports supported 8-bit RGB pixel layers as separate native layers and project items. |
| Illustrator AI | macOS Quartz draws the first page of PDF-compatible AI. Legacy PostScript AI is rejected, never executed. Regular import is flattened. File → Import Editable Illustrator Paths converts supported simple filled paths into editable native Bézier shapes. |
| PDF | Same first-page artwork adapter. |

Original imported files are copied into managed project media, preserving the source files for save/reopen and collection. The existing 1920×1080 decoded-preview bound still applies: this is **not** full-resolution or continuously rasterized Illustrator support. The source-size/proxy system remains a further integration task. PSD/AI decode to 8-bit sRGB composites; their original layer and color-depth data remains in the retained file but does not enter this version's renderer. PSD/AI are macOS-only; the UI reports an unavailable native helper on other platforms. The EXR/PNG/TIFF Rust path has no macOS dependency, but Windows was not tested.

## Bits per channel

Project Settings now offers 8, 16 and 32 bpc. Changes use normal document replacement, invalidate previews, save with the project, and support Undo. The versioned `org.aetherflow.precision` extension requires `working-precision.v1` so older versions cannot silently ignore the selection.

8 and 16 bpc use FP32 internal buffers with explicit integer rounding at image/effect/composite boundaries: respectively 255 and 65535 levels, in the linear-sRGB working space. Straight RGB and alpha are rounded separately and re-premultiplied; integer modes clamp RGB to 0–1. This is not a claim of matching After Effects' integer arithmetic exactly. 32 bpc skips integer quantization and preserves negative/over-white source values. Selecting 32 bpc explicitly enables unclamped exposure, contrast, saturation and hue behavior in layer and graph color processing. Existing projects without the extension keep their former effect behavior until a precision mode is selected, preserving prior renders.

Explicit precision currently routes composition rendering through the existing CPU compositor; it is not yet implemented in the solid-only GPU compute backend. Node image boundaries follow the same quantization. Individual effects with intrinsically bounded mappings (for example the current curve graph) still have their own range behavior; this is not a blanket guarantee that every effect supports all HDR values. Working precision does not select export encoding. Render Queue → Output Module → Image sequence offers PNG 8-bit, PNG 16-bit and OpenEXR 32-bit float. The last selected format is remembered for new queue entries. PNG uses straight sRGB with linear alpha; EXR uses straight linear RGBA and preserves HDR values. Both carry enabled project-path metadata. Video uses the existing PNG8 intermediates and codec pipeline; this does not upgrade video precision.

EXR RGB is interpreted as linear sRGB/D65; arbitrary EXR chromaticities, deep data, multipart/layer selection and ACES transforms are not implemented. PNG/TIFF high-depth RGB follows the established sRGB transfer assumption; general ICC management is not added. Finite input samples are required. The raster cache counts both proxy and float storage and is bounded to 64 MiB; decode admission remains bounded by the existing image limits.

## Validation fixtures

`tests/image_formats.rs` writes reproducible fixtures. EXR checks a linear red value of 4 with alpha 0.5, premultiplied output 2, and +1-stop exposure yielding 4 in explicit 32-bpc mode. Integer modes clip to their alpha; precision save/reopen and undo are checked. A 16-bit PNG distinguishes adjacent values 30000 and 30001 that have the same 8-bit proxy. Native tests generate an RGB Photoshop composite and a simple PDF-compatible AI and verify dimensions and red pixels. These are basic format acceptance tests, not proof of compatibility with every Adobe file variant.

Implementation: `src/media.rs`, `native/Movie.swift`, `src/precision.rs`, `src/render.rs`, `src/evaluate.rs`, `src/effects.rs`, `src/node_graph.rs`, `src/scene3d.rs`, project settings and import UI. No native OpenEXR runtime or user-installed library is needed. See DEPENDENCIES.md for the newly locked Rust decoder dependency licenses.

## Build and verification

Open `out/prototype/AetherFlow Image and Depth Update.app` (local version 0.32.2). The workflow build is preserved separately. No release was published.

- `python3 tools/validate.py`: PASS, 233 tests, formatting, Clippy with warnings denied, release build and existing image/protocol validation. Final log: `out/prototype/validate-image-depth-final.log`.
- `sh tools/cargo.sh test --offline --locked --test image_formats -- --ignored --nocapture`: PASS, generated Photoshop and PDF-compatible AI fixtures through the real macOS helper. Log: `out/prototype/artwork-native.log`.
- `sh tools/build_movie.sh`: PASS, updated native helper.
- `python3 tools/validate_gpu.py`: PASS, 163 Metal cases and soak. This run preceded the final CPU-only integer effect-boundary correction; explicit precision uses CPU and the final CPU behavior is tested independently. Log: `out/prototype/gpu-image-depth.log`.
- App signature verified. Source and executable hashes: `out/prototype/image-depth-validation.json`.
- Native mouse UI test: NOT RUN because the Mac was locked. Windows: NOT RUN. Layered/production Adobe documents and broad EXR variants were not validated by these synthetic fixtures.

## Editable artwork limits and validation

Layered PSD import is a background, revision-checked, undoable document operation. It retains the original PSD and generates per-layer PNG sources. The initial decoder accepts ungrouped, on-canvas, nonempty 8-bit RGB pixel layers, up to 128 layers / 4 million canvas pixels / 128 MiB input. Layer opacity, order, visibility, names and supported blend modes are preserved. Groups, masks, clipping groups, layer styles and unsupported blends are refused with a flattened-import message. Photoshop text remains pixel content, not native text. Cancellation removes partial generated media; durable successful media remains available for Undo/Redo.

Editable Illustrator uses the first unrotated PDF-compatible page. It supports RGB/gray filled paths with line/cubic segments and graphics-state transforms, up to 128 paths / 256 points per path. Each becomes a native project shape and composition layer. Strokes, compound paths/holes, clipping, text, images/forms, gradients, transparency states and other color spaces require flattened import. Fill colors use the existing sRGB assumption. Native shapes are standalone authored geometry; they are not live-linked to the AI file.

`tests/deep_output.rs` checks .afp and legacy serialization, 16-bit alpha precision, HDR EXR round-trip and embedded project metadata. `tests/layered_artwork.rs` builds a tiny independent PSD fixture, checks render/save/reopen and cancellation, and checks that imported vector edits affect real output. Native `tests/image_formats.rs` verifies Quartz path extraction followed by native shape rendering. These are synthetic fixtures, not a claim of general Photoshop/Illustrator fidelity.

New saves default to `.afp` (AetherFlow Project). The native header/schema remain unchanged; `.aetherflow` and JSON projects remain readable.
