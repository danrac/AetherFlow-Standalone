# Hands-on checks for 0.60

The automated gates are recorded in NEXT-VERSION-HANDOFF.md. These are the remaining artist checks when the Mac is unlocked.

1. Open **Examples/Named Outputs/named-outputs.afp** in the new app. In Node Editor, choose Workflow → Queue all Render outputs. Confirm two distinctly named jobs, review their formats/folder in Render Queue, and render. Compare Original and Inverted.
2. Queue a fresh batch, then edit Shared Master. Confirm queued jobs retain their captured appearance and a newly prepared batch reflects the edit. Trying to queue the same destinations twice should produce an error and add no partial jobs.
3. Open Preferences → Runtime Manager. Check file origin, disk size and selection. If an imported copy exists, test removal and confirm a bundled copy becomes selected. Existing frozen Roto footage should still render. Reimport only the approved package when testing installation.
4. Open the tracked-attachment example. Choose its tracker and Open in Item Viewer. Drag feature/search/attachment handles, scrub, correct, retrack and undo. Confirm controls remain in Tracking and the image stays in Item Viewer.
5. Open the Roto portrait example. Paint a correction, scrub to trigger propagation, inspect the matte, Freeze, save/reopen and render. Report failed steps with frame, source and expected behavior.

No native interaction checks are counted as passed merely because the app launches. The full sequencer, general multi-model catalog and 3D camera solver remain unfinished.
