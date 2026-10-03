> 0.68 adds offline speech and saved caption languages. See [Language workflows](LANGUAGE-WORKFLOWS.md). The original SRT publication baseline and its limits are described below.

# Editable captions — 0.67 SRT baseline

Open **Window → Captions** (Captions in the fallback File menu). Select the destination composition, then Import SRT or type plain-text SRT in the editor. Cue times are relative to that composition, not automatically remapped from a footage layer. Save caption edits stores the editable cue data without creating layers. Expand Caption style for existing font, fill, stroke, spacing and alignment controls.

Choose **Publish / Update text layers** to save the edited cues/style and create ordinary editable text layers in one undoable transaction. Each cue has its own in/out points. Captions are centered near the bottom, at a 10% bottom margin. Adjust font size or line breaks for your composition: automatic wrapping, reading-speed validation and language-specific layout are not implemented. There are no caption graph nodes in this increment.

Re-publishing updates the same generated layer IDs. Manual layer/font edits are protected: publication reports a conflict instead of replacing them. The explicit Replace manual edits option permits rebuilding changed or removed captions. Editing the caption track is the normal route for changes that should persist through future publication. Removing a cue removes its owned layer on the next publication. Clear the editor and publish to remove the generated captions. Existing unused text sources may remain in managed media.

Export saved SRT writes the saved cue data as a subtitle sidecar. Save first to include uncommitted edits. Composition renders use the published text layers through the ordinary viewer/export path; rendering or scrubbing never creates layers. The generated SVG outlines preserve rendering without installing the original font, while later font edits require an available font.

## Data and boundaries

- `org.aetherflow.captions.v1` stores one caption track per composition, with version 1, stable cue IDs, millisecond start/end times, editable text, a shared text style and generated-object ownership. SRT cue IDs follow imported order. This is not transcription or translation and does not infer word timings.
- Up to 64 ordered, non-overlapping cues; one-day maximum range; 4096 bytes per cue; 1 MiB UTF-8 SRT input. Plain text only: markup and positioning extensions are rejected. UTF-8 BOM and CRLF are accepted. Publication rejects times beyond composition duration rather than silently trimming them.
- Milliseconds become exact rational composition times. The normal evaluator uses a right-open out point; frames and subframes sample these ranges through the standard animation system.
- Published layers, text metadata and source content fingerprints detect manual edits. Relocating identical outlined media preserves ownership. Re-publication is explicit and atomic at the document level. Outline files are generated using the existing text pipeline; failed operations can leave unused generated files, but cannot partially publish document layers.
- No new model, dependency or bundled font. Caption import/editing works offline. Managed transcription, localization tracks, translations, caption/style nodes, cross-workflow publication, capability-specific automation and advanced layout remain roadmap work.
- The editor and text publication use existing validated document replacement/undo handlers. Draft text is separate from saved data and resets when switching composition, reopening, or undoing a document revision.

## Evidence and example

`examples/captions.srt` is an original two-cue fixture. Generate a native example and PNG with:

```
sh tools/cargo.sh test --offline --locked --bin aetherflow-studio generate_caption_demo -- --ignored
```

The result is `out/prototype/caption-demo/captions.afp`. The packaged version collects its outlined media under Examples/Captions. The first caption PNG was visually inspected.

Tests cover SRT round-trip, Unicode text storage, invalid/overlapping times, publication without duplicate layers, correction, manual-edit refusal/explicit replacement, relocation, undo, the actual egui Publish button, save/reopen pixel equality and exact cue boundaries. A two-cue fixture showed foreground pixels only during the expected range and equality to the original composition outside it. Logs: `captions-core.log`, `captions-publication.log`, `captions-demo.log`, `validate-captions-final.log`, `gpu-captions-final.log` in out/prototype. Native UI acceptance and Windows are NOT RUN; a locked Mac prevented the last native inspection. These are bounded regression results, not general subtitle production validation.
