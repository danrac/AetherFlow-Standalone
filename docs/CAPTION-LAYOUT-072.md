# Caption layout and Node Canvas cache — 0.72

## Artist workflow

Open Window → Captions. In **Caption layout**, choose a wrap-column limit (0 preserves manual line breaks), horizontal and vertical safe margins, a line-count warning limit, and a reading-speed warning threshold. Margins are fractions of composition dimensions: 0.1 means 10%. Save caption edits or Publish / Update text layers to commit these settings in the normal undo history.

Wrapping is word-based and preserves explicit line breaks. It does not rewrite the source transcript or exported SRT, split long words, alter cue timing, or shrink the font silently. Warnings count Unicode scalar characters, including spaces, per second; they are editorial guidance, not a calibrated readability measure. Languages without word spaces need manual line breaks. Actual outlined text bounds are checked against the safe area on publication; oversized captions give an actionable error. Text remains bottom-centered within that area. Line count and reading speed are warnings; safe-area overflow blocks publication.

Caption Source carries saved layout through Caption Style and Publish Captions. Style nodes still override typography only. Publishing remains explicit, repeatable, and protects manual changes. Older projects receive the previous bottom placement by default; automatic wrapping starts disabled. New settings survive save/reopen and are included in graph publication conflict detection.

## Node Canvas preview cache

The active workflow retains visited rendered frames in a 256 MiB texture cache using the composition preview cache implementation. Returning to a cached frame avoids rendering it again. The viewer shows a cached-frame count. Workflow changes, document revisions, and the existing global Purge Entire Cache invalidate it. One render worker remains in flight at a time; results from an invalidated scene cannot populate the new cache.

This is an on-demand cache, not whole-range background pre-rendering. Its budget is separate from the composition RAM-preview budget. It stores display textures, not approved creative assets or export intermediates. External media edited outside the application requires cache purge/reload, as with the existing composition preview. Playback remains silent.

## Evidence

Validation results are recorded in NEXT-VERSION-HANDOFF.md after the final checks. Regression coverage includes wrapped publication and measured bounds, source-text preservation, repeated update/manual-edit protection, undo and rendered reopen, legacy layout defaults, warning thresholds, and Node Canvas cache scope reuse/invalidation. No new dependencies or model packages.

Reproducible demo: `out/prototype/caption-layout/captions.afp`; run the `captions_ui::ui_tests::generate_caption_demo` ignored test explicitly to regenerate. Its rendered two-line example was visually inspected.

Final validation: 325 tests, format/lint, release build, independent pixels/repeated render and full Metal suite PASS. 0.72 packaged, signed and launched. Native Node Canvas showed 96 cached frames; complete native caption-control testing remains pending. Windows NOT RUN.

## Node Canvas cache indicator — 0.72.1

A thin green strip above the Node Canvas viewer's scrubber shows the frames currently held in its cache, matching the composition timeline's green cache marks. Dark gaps are uncached frames. The indicator follows cache completion, eviction, workflow edits and global purge. The orange playhead stays above the indicator and scrubbing works as before. First/last frame marks are clipped within the strip; single-frame workflows fill its width when cached.
