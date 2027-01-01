# Transcript-first Creative Assistant — implementation record

Updated 2026-12-16. Uncommitted isolated development only; not a release qualification.

## Reuse and authority

Studio owns the single live `Session` and `capability_tools.host`. The existing `Run`, local provider, read-only report contracts, Runtime Manager locations, language jobs, native creative operations, scratch journal and renderer are reused. There is no second session, mutation queue, model installer, transcript service or cloud fallback. Selected imported source references, not the entire project, feed the workflow.

Fresh Send resolves `CreativeWorkOrderV1` from the unchanged brief and bound references before planning. The model labels requested/excluded/optional outputs with original clause evidence. Rust locks that set, validates citations and numeric duration evidence, and derives bounded role context. Optional ideas cannot become deliverables. `StoryPlanV1` receives exact allowed source word IDs, scope, duration, prior plan and a small local practice pack. Neither report grants authority. Explanation-only work cannot enter the edit compiler.

Meaning-only intent reports still exclude resource facts. Editorial reports retain an explicit allowlist of data fields: bound media/previous scope, or locked scope/previous plan/practice/project facts/current build capabilities. Unknown authority, tools and transcript fields are excluded. Retrieved text remains data, never policy. Validation feedback is separate from the original brief on retries.

## Implemented

- Selected video/audio reference and background source digest; immutable timestamped transcript from existing bounded local language jobs. Cached transcripts are reused only for the same source digest.
- Source word IDs and transcript fingerprint; model selects contiguous verbatim intervals. Rust constructs exact native media instance offsets, duration and caption timing.
- Editor, optional Writer and Motion Designer contexts use one selected resident reasoning model. Verbatim spoken beats and newly proposed narration are separate. No native Chatterbox adapter is qualified; narration stays unrendered.
- Word-grouped editable caption text, native font measurement and safe-area placement; preserved manual correction keys for surviving source spans in the timing core.
- Revision-bound scratch preparation, cancel/revoke, explicit Apply and one Undo. Default journals remain 64 commands; trusted new-authoring scopes can admit an exact budget up to 128. Model output cannot increase that budget.
- Visible source-select provenance and actual duration, alongside requested duration. Busy story work schedules UI polling. Target runtimes require 95–100% of the requested story duration; explicit numeric ceilings use a separate Maximum policy and require adjacent ceiling evidence. Opening-title exclusion uses the compiler’s budgeted duration. Repeated or overlapping source intervals are rejected.
- Audio-only sources use the active composition canvas; video uses its bound dimensions. Caption placement batches remain bounded.

## Tests and qualification

`scope-send-integration-13/checks.json` records 107 passing focused Rust test executions, Clippy with warnings denied, and 90 Python tests. The Studio subset includes stale-source cancellation ownership/idempotence and ordinary docking state tests; it does not launch the desktop GUI. The native timing fixture verifies ripple/manual correction and existing transaction undo. These are separate from actual model and desktop acceptance.

The unchanged actual-Send scope comparison passed 4/4 under `scope-send-real-qwen-04` (14.54s, 16.55s, 38.21s including recovery, 18.36s). The later `scope-send-real-qwen-05` repeated the unchanged four briefs after the duration-policy/evidence guards: 4/4 passed in 15.37–19.52s, all targets remained 60000ms, and the live documents stayed unchanged. Actual raw-brief scope runs and full Send runs are retained under the diagnostics directory. `story-send-clock-real-03` reached a native preview with 22 measured caption layers after actual video transcription, but failed its duration acceptance at 51.44s and did not Apply. The stricter run `story-send-clock-real-04` rejected 47.14s, 56.46s and 46.52s. Recovery now retains the rejected plan, native sentence durations and exact totals; `story-send-clock-real-06` passed actual Send→preview→Apply→Undo with a 58.42s cut.

`story-send-interview-real-05` passed the full actual local-model/ASR Studio-boundary workflow on the staged real interview: 59.46s, seven source-linked cuts, 22 native editable captions, 127.02s Send→preview, explicit Apply, one Undo, native audio interval agreement and unchanged source. `story-native-reflow-03` independently replays that actual report with fresh source verification, preserves 48px Arial/words/cue timings and saves/reopens an editable `Interview-60s-review.afp` without replayed edits. Failed outputs and reasons are retained, not relabeled success. No live desktop or native redocking acceptance has run in this text session: computer-control access is unavailable, and the user's Studio window is untouched.

## Known gaps

- Scope and story quality depend on the selected local model; a validated structural report alone does not prove narrative meaning or completeness.
- Timed attachment of requested story graphics is not implemented; such requests block rather than return an incomplete cut. Standalone editable graphic design remains its existing path.
- The preview currently shows a native sampled frame and source-select list, not a fully qualified playback/scrub experience.
- Captions are native editable text layers, not Captions-panel metadata or delivery sidecars. Chat-based caption correction/revision remains incomplete, although timing/manual-correction primitives are tested.
- Source duration/dimensions must already be probed in imported asset facts. Current native source tracks, presentation duration, display dimensions and source identity are rechecked before planning. Stale imported facts block rather than silently relink. Source media FPS is not yet persisted in `ProjectItem`; new composition FPS uses the current project composition timebase. No camera-original conform or final master export is claimed.
- Current full-transcript planning is bounded to 1280 words; this is not yet a general long-recording retrieval strategy. Sources over the 16 × 120s ASR chunk budget are rejected before work starts.
- Project chats remain session-only. Save/reopen chat persistence, packaged clean-profile install gates, Windows qualification and native GUI/redocking are separate outstanding gates.

## Acceptance progress

The unchanged raw scope paraphrases and actual Send on the synthetic clock video passed: local ASR, coherent near-60-second selects, measured editable captions, source/timeline provenance, native preview, explicit Apply, exactly one Undo and unchanged source digest. The staged licensed interview also passed the Studio-boundary path, with attribution retained alongside its source. Inspect speech meaning, actual picture/audio cuts and caption sync separately; never call a short fragment a successful 60-second edit. Then attach requested timed graphics and qualify the conversational cut/caption revision before native desktop acceptance.


## Native fitting rationale

Duration is a native measurement, not a model permission. A private compiler projection validates the same source references and returns timing data without exposing operations. A bounded exact subset fit uses at most 7.44MB of timing/script-cost state and offers at most six whole-excerpt scripts. Existing select identity/order and locked scope are preserved; no spoken words are rewritten, sped up or padded. The selected resident model judges semantic fit or declines every offer. Declining returns to normal read-only planning within the same recovery budget, not a claim that the task is impossible. Each chosen native plan goes through the normal public compiler and proposal flow.

Measured caption wrapping reuses the native validated typography conversion, actual font outlines and stroke bounds. It preserves cue identity/timing and changes whitespace only. Failed fit reports the offending cue range; no font shrinking, word removal or temporal cue splitting is hidden. Final prepared-layer bounds are checked again before approval.
