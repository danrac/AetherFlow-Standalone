# Reusable 2D tracked attachment

This example runs the native point tracker on self-authored synthetic video; saved measurements are actual analysis results, not prefilled ground truth. Generate it on macOS with the built native media helper:

```
python3 examples/generate_tracking_keyer.py
mkdir -p target/release/examples
cp target/release/afs-movie target/release/examples/afs-movie
sh tools/cargo.sh run --release --offline --locked --example tracked_attachment -- out/tracking-keyer-demo/plate.mov out/prototype/tracked-attachment
```

The example executable must have the existing media helper beside it, as the packaged app does. The generator's Python is development tooling; opening/rendering the resulting project needs no Python or AI model. This fixture is a 192×128, 24-frame, 24-fps plate; it is not a general-purpose footage analyzer.

Open **tracked-attachment.afp**. The yellow attachment follows the textured square. In Window → Tracking, select **Textured patch** and **Open in Item Viewer**. Scrub, move the feature/attachment or correct a frame, analyze the affected range, and bake to the existing attachment. Existing baked ownership prevents duplicate or compounded animation; manually altered target animation requires an explicit replacement choice.

The manual frame-12 correction demonstrates a correction anchor. Earlier measurements are preserved when retracking frames 12–23. Raw tracking data remains separate from target keys. The graph's Composition Input feeds Viewer and Render through normal project references. Render snapshots are captured when queued. Load **tracked-attachment.workflow.json** in another project and bind its Composition Input; the JSON transfers connections, not media or tracked measurements. Use the complete AFP directory for the supplied tracked scene.

Acceptance requires all 24 initial samples valid, median error ≤0.5 source pixels and p95 ≤1 pixel against the independently authored motion. The generator additionally checks target offset/motion, correction preservation, repeat-bake equality, atomic bake undo, saved measurements after reopen/cache purge, and Viewer/Render pixel equality at frames 0/12/23. Results are in out/prototype/tracked-attachment.log. This clean translation fixture does not establish occlusion or camera-solving performance. Native mouse and Windows checks remain NOT RUN.
