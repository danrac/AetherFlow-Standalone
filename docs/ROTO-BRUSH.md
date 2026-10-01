# Roto Brush — local alpha workflow

Select an imported 2D image/video layer and apply **Effects System → Keying → Roto Brush**. Double-click that layer in the timeline to open its **Item Viewer**. Paint there; **Cache span**, **Freeze/Unfreeze**, and a layer-time scrubber live below the image. The main toolbar’s Roto Brush icon applies/opens this workflow directly. There is no separate Roto Brush panel.

The normal **Effects** panel contains the subject/range, forward/backward analysis, matte finishing and advanced controls. Roto Brush has the same visibility, selection, reorder and delete behavior as other layer effects. It evaluates at its position in the stack. Its analysis still uses the original decoded source, independent of upstream effects.

Opening a Project item shows the ordinary source viewer. Opening a layer shows its instance-specific Roto Brush context: two layers using the same footage have separate subjects. The layer viewer’s scrubber uses that composition’s frames and does not move the main playhead. Blue bars show frozen frames, green draft frames, gray stale frames. Cache span computes draft results; Freeze approves them for export.

Older projects migrate their source-stage Roto Brush into the first effect slot while preserving strokes and mattes. Deleting/bypassing the effect stops its render contribution; undo or reapplying on the same layer restores retained data. Copying an effect to another layer copies effect settings, not source-specific strokes or results. Initialize and analyze that destination layer separately. **Reset subject** in Effect Controls starts fresh from the current source and clears strokes/mattes in one undoable action; use it after replacing footage or changing its timing.

1. Choose a base frame and paint **Foreground** over the subject. Add strokes to distinct subject parts if the model selects only one part. Paint **Background**, or hold Option/Alt, to subtract. Unpainted pixels are not background constraints. B selects brush mode; [ and ] change its source-pixel radius. Scroll zooms; Space-drag pans. A stroke is one undo step.
2. Review Selection, raw Segmentation, Alpha, or the checkerboard Composite. The ordinary composition viewer shows the operation over the actual layers below. Draft, stale, frozen, unprocessed, and authored absence have separate labels. Painting waits until the displayed source corresponds to the current frame/revision.
3. Set a span of at most **48 composition frames**. Analyze a frame, propagate forward/backward from the base, or step. Stop retains completed mattes. A collapsed selection or abrupt image/area change stops propagation with an uncertainty message; it is not an empty successful matte.
4. Correct a later frame, set it as the base, and propagate the affected interval. Existing strokes replay on a reconstructed temporal state. Earlier frozen frames remain protected. After a cut, choose a new span. **Subject absent on this frame** explicitly authors a zero matte and a propagation boundary; clear it to analyze that frame again.
5. **Unknown** marks an image-conditioned refinement region, including inside the object. **Known foreground/background** are separate alpha constraints. These brushes are frame-local; they do not claim to follow motion. Unknown edge band is measured in source pixels. It cannot change a frozen span without Unfreeze.
6. Review and **Freeze** the complete span. Freeze verifies coverage and asset hashes. Unfreeze permits replacement while retaining the prior result as a stale preview. Missing, corrupt, stale/unapproved, or unresolved active frames block final export.
7. Shift, Feather, Contrast, Gamma, Invert and Amount remain editable after Freeze without AI. Shift/feather are measured in the stored refinement raster's pixels. Use **Export frozen matte sequence…** for linear 16-bit grayscale PNGs and the normal sequence manifest. Composition/Render Queue exports use the same matte and existing layer compositing.

**Save / Save As / Collect Project** preserve strokes, segmentation and base alpha assets. Cache purge does not delete them. Collected projects can move. Frozen output renders without a model or inference worker. “Unload model” releases the resident worker; it does not delete results.

## Scope and limits

This is a single-subject-per-layer alpha. The selected backend is SAM 2.1 small, with a 1024 model input and **512 pixels maximum along the refinement raster's longest dimension**. Bilinear coverage is used when applying this matte to larger sources. This is not native 4K edge detail, production hair extraction, automatic invisible-body reconstruction, or Adobe parity.

Analysis uses oriented source imagery before layer effects and transforms. Layer movement/scale/parenting moves the matte with the footage. Other effects run in stack order; place Roto Brush before a distortion to distort the matte with the image. A 3D conversion requires disabling this operation. Existing rational source-time mapping and native decoded PTS are recorded; changing source content, timing or composition FPS invalidates compatibility. Square pixels are required. Synthetic subframes/motion-blur matte synthesis are unsupported: export rejects them instead of blending mismatched masks. Disable motion blur for a roto composition export. Outside active spans and retained frozen frames, the source passes through.

There are at most 48 frames per analysis, 96 stored frames per subject, 256 strokes per subject and 4096 vertices per stroke. The existing project asset count/size limits also apply. The inherited analysis fingerprint limit is 512 MiB per source, even though ordinary video import accepts larger files. Longer shots require deliberate bounded spans; crossing a boundary does not claim to preserve unbounded SAM memory. Runtime work queues and preview caches are bounded. On MPS, some PyTorch operations explicitly fall back to CPU. CPU is selectable; Windows/CUDA are not validated on this Mac.

Closed-form matting uses image color relationships and a trimap. Unknown paint is not a guarantee of recovering arbitrary transparency. A constant translucent patch separated from usable foreground/background context can remain wrongly opaque; the validation notes retain this failure. Use explicit constraints, inspect alpha and composite over contrasting backgrounds. No chatter reduction, decontamination or “AI confidence” control is exposed without an implemented method.

## Demo and verification

The packaged **Examples/Roto Brush** project contains a frozen result from a generated pan of NASA's public-domain Eileen Collins portrait. The pan is synthetic motion, not a captured real-world video. See `examples/roto/provenance.json` and `examples/generate_roto_portrait.py`. Unfreeze a span to test corrections; keep a copy of the supplied approved project.

[Validation evidence](ROTO-VALIDATION.md) · [Runtime and offline installation](../native/roto/RUNTIME.md)

## Roto tool workflow update

Select the Roto Brush toolbar icon, then double-click a 2D footage layer in the Composition or Timeline. This applies one Roto effect and opens that layer in the Item Viewer. Reopening preserves existing corrections and frozen results. Radius is measured in source pixels; use the radius field or the bracket keys. Strokes appear only during the live gesture. Gold diamonds on the layer time strip mark persisted painted correction frames.

Scrubbing an unprocessed frame in the active span schedules propagation from a painted foreground anchor, including intervening correction strokes. Draft frames are cached; frozen frames are preserved. Analysis remains asynchronous and bounded to the existing 48-frame span. Failed requests can be retried with Cache span. Refine/known-alpha strokes remain frame-local; these are correction anchors, not interpolated brush-path animation. Model import and unloading are under the collapsed Advanced runtime section; packaged installations load the included offline model automatically.

The main timeline bottom toolbar again shows the current frame or non-drop-frame timecode according to Project Settings.

Workflow reference: [Adobe Roto Brush and Refine Matte](https://helpx.adobe.com/after-effects/desktop/roto-brush-and-refine-matte/roto-brush/roto-brush-refine-matte.html).
