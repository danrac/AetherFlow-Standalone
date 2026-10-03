# Caption workflow nodes

The Node Library’s collapsible **Captions** section contains three connected modules:

- **Caption Source:** select a composition containing saved captions, then Current or a saved language. This is a live reference to editable caption data, not a rendered image.
- **Caption Style:** override typography locally for this branch. Source text, timing and style remain unchanged.
- **Publish Captions:** choose a separate target composition and click **Publish / Update captions**. This creates ordinary editable text layers in one undoable action.

Create source captions in Window → Captions using SRT import, local transcription, or the separate English-to-Spanish translation operation. Save corrections before using the graph. Create empty delivery compositions through the Composition menu. Connect the cyan Captions sockets in the order above. Connect an ordinary Object node referencing each delivery composition to Viewer or Render to inspect or queue its published output.

Publication is explicit. Scrubbing, graph evaluation, or rendering never creates layers. A changed source or branch style requires Publish / Update again; Viewer/Render show the last published target. Repeated publication updates the same owned layer IDs. Manual target-caption or generated-layer edits stop replacement unless the explicit replacement option is enabled. A different workflow cannot claim an occupied caption target even with that option. Undo restores the previous document; generated asset files are not deleted by undo.

## Example and validation

`out/prototype/caption-workflow/localized-captions.afp` contains English and Spanish branches with separate published delivery compositions, one Viewer and two named Render outputs. Source versions come from the real offline-language fixture; no model is required to view, edit, republish or render saved captions. The packaged example collects its media and generated assets.

Reproduce after the language fixture:

```
sh tools/cargo.sh test --offline --locked --bin aetherflow-studio generate_caption_workflow_demo -- --ignored
sh tools/cargo.sh test --offline --locked caption
python3 tools/validate.py
python3 tools/validate_gpu.py
```

The generator tests the real egui inspector button, a single undoable publication, two different rendered language outputs, idempotent publication and identical rendering after save/reopen. Focused tests cover live source updates, local style isolation, incompatible sockets, dependency cycles, missing references, target ownership and manual-edit protection. Native pointer-driven UI testing is separate from this egui harness.

## Data and limits

Caption values carry source composition ID, language, cue IDs, integer composition-relative millisecond intervals, editable text and style. They do not pretend to be images or invoke model inference. Current source cues and saved language versions remain document-owned. Publication records stable ownership, source dependency and the last published caption state. Source-to-target publication cycles are rejected. Standard project/node validation and normal text rendering remain authoritative.

Targets currently retain source cue times in milliseconds; this node does not retime captions through a picture sequence or automatically resegment translated text. Limits remain 64 cues per track and eight saved languages. Reading-speed assistance, localization-specific line breaking, additional translation pairs and capability/API coverage for publishing remain roadmap work. Workflow presets deliberately clear composition references; relink these on import. Custom font paths are excluded from shared presets and require local selection. No scripts execute and no model downloads occur when opening a workflow.

## Current evidence

Standard validation passed 319 Rust tests, formatting, lint with warnings denied, release build, independent pixel expectations and repeated-render checks. The explicit example/egui generator passed separately. The Spanish output was visually inspected. Metal regression status and native UI testing are recorded in the implementation handoff; Windows remains NOT RUN.

Next executable work: extend validated capability handlers to caption publication, then add caption reading/layout diagnostics without re-running transcription. Advanced 3D, camera solving and the assistant remain explicitly open in the main roadmap.

Packaging: `python3 tools/package_caption_nodes_update.py` passed, including strict bundle signature verification. The collected AFP rendered from inside the bundle with `target/release/afs render PROJECT --frames 24 --output DIRECTORY`. Native launch and the Node Editor module layout were inspected; full native publication and Windows tests remain NOT RUN.
