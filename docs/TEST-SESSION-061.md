# Picture Sequence test session

Open Examples/Picture Sequence/picture-sequence.afp in the 0.61 app. Open Node Editor and inspect the two Picture Sequence nodes. Both reference Shared Body; each uses a different end-card input.

1. Preview either Render output at frames 47 and 48. The body ends at 47 and its end card starts at 48.
2. Change a segment Trim or Frames value, keeping the total within output Frames. Preview the new cut, undo, and verify restoration.
3. Change Shared Body in its composition. Preview both outputs and confirm both bodies update while end cards stay distinct.
4. Choose Workflow → Queue all Render outputs. Review destinations/formats and render. Both jobs should capture the same revision. New changes should affect later batches only.
5. Save/reopen the project and confirm node connections and segment settings persist.
6. Picture Sequence is deliberately silent. Verify a video source with audio produces no sound in this output; ordinary compositions retain their normal audio behavior.

Source trim/length are measured in output-FPS frames. Sources play at normal speed, centered at native size. Transitions, audiovisual sequencing and pinned approvals are not implemented by this node. Automated image/timing/planner checks do not replace these native interaction checks.
