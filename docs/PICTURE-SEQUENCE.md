# Picture Sequence baseline

Node Library → Compositing → Picture Sequence. Connect direct Object or Composition Input nodes in playback order, then connect the Sequence to Viewer or Render. Choose 1–8 segments in the Inspector. Each has a source Trim and a Frames length, both measured in output-FPS frame ticks. Set workflow output Frames to at least the sum; any remaining output time displays the sequence background. Queue all Render outputs produces separately named deliveries from one captured revision.

Sources advance at normal speed in rational seconds. A 30 FPS source inside a 24 FPS output retains its duration; the existing decoder/evaluator chooses samples at those times. This is not optical-flow interpolation or a speed-change tool. Ranges are half-open, and source composition/media overrun is rejected. Stills may hold for any valid segment duration. Sources are centered at native dimensions; use a composition for deliberate resizing, effects and layout.

This first node assembles **pictures only** with hard cuts. It does not assemble audio, transitions, a separate sequence timeline, or pinned approved versions. The existing Image connection represents the evaluated picture; durable Segment values retain integer trim/length metadata. Do not treat this as the completed typed audiovisual sequencer. Non-picture sources and processed graph inputs are rejected; put upstream processing inside a source composition. Missing inputs, excessive duration and cycles fail before a batch is queued.

The document owns node settings. Existing workflow edit transactions provide undo and persistence. Evaluation builds disposable compositions with ordinary timed instances and does not insert them into the live project. Explicit Create composition uses the existing undoable publish action. Published composition instances retain project source references, while Render Queue snapshots retain their captured revision. Sequence trims are compiled into normal layer timing; no parallel playback engine or new dependency is introduced.

Reproducible example:

```
sh tools/cargo.sh run --release --offline --locked --example picture_sequence -- out/prototype/picture-sequence
```

Open picture-sequence.afp. Both Render branches share the first 48 frames, then show distinct 24-frame end cards. The generator checks rendered frames on both sides of the cut and save/reopen. This is a picture-only shared-body demonstration, not caption or audio acceptance.

Audio safety: compiled picture-only compositions carry `org.aetherflow.picture-only.v1` keyed by composition ID. The native movie helper respects this boundary during preview/export audio traversal, including nested sources, rather than collecting original untrimmed input layers. Other compositions are unaffected. `python3 tools/check_sequence_audio.py` checks the actual native planner with independently specified trim expectations; it does not claim an encoded-audio quality test. The helper's read-only `audio-plan` operation exposes begin/end/source offset diagnostics without reading media.
