# Render Cancellation and Preview Scheduling

This document records the implemented first cancellation slice and its remaining boundaries. Studio keeps one latest pending foreground request and one latest pending background request, always dispatching foreground first. Completed results use bounded foreground/background slots, which lets urgent output arrive while retaining a completed warm frame; the worker never waits on a full UI result channel.

## Identity and validity

Keep two identities separate:

- **Scope epoch** identifies work that is reusable only for one render scope: session ID, document revision, preview divisor, and editor-view/navigation state. A scope change invalidates cached frames and cancels queued or active work from the old scope. The render request must carry the document snapshot and the exact session/revision captured with that snapshot.
- **Foreground demand generation** identifies the latest urgent, uncached frame request within the same scope. An uncached scrub target supersedes older foreground targets. A cached playhead advance does not change this generation, cancel a useful background frame, or clear its result.

A completed frame is cached whenever its scope epoch still matches, even if its frame is no longer the playhead. It is displayed only when the full scope and frame key match the current view. A cancellation result is silent and never becomes a preview error.

The request cases are intentionally different:

- **Uncached scrub:** advance foreground demand generation and replace any older pending scrub target. A cached scrub target is a cache hit; it leaves an unrelated warm frame alone.
- **Playback advance:** when the desired frame is cached, advance immediately without touching the warm ticket. When it is uncached, enqueue a foreground miss; do not throw away completed warm frames from the same scope.
- **Pause:** stop advancing the playhead. Keep a needed uncached current-frame request as foreground work; if the current frame is already cached, do not render it again and allow valid background work to continue.
- **UI document edit or new session:** use the newly captured snapshot and its matching identity, advance the scope epoch, discard old-scope queued work, and reject any old in-flight result. Session ID is part of the scope so a reopened project with a coincidentally equal revision cannot reuse the previous session's output.
- **Preview divisor or editor-view change:** advance scope, clear incompatible cache entries, and reject in-flight outputs made for the former resolution/view.

## Scheduling

Use distinct pending foreground and background work slots. Select foreground work first whenever the worker reaches a scheduling point; passive cache-fill work must never sit ahead of a newly requested scrub frame. Keep only the latest pending foreground request and coalesce redundant warm requests. Do not submit a new render for a cached frame.

Studio now implements the scope/foreground epochs, coalesced request slots, and two-slot result delivery described above. CPU cancellation reaches the normal renderer, nested precomposition and matte renders, composition graph source recursion, motion-blur samples, layer/effect boundaries, extended-composite pixel spans, viewport downsampling, and vector/path mask/taper loops. A cancellation returns `RENDER_SUPERSEDED`; Studio drops it silently. Scope-valid completed output remains cacheable after a newer foreground demand, while display still requires the exact current frame key. Scope changes reject old output.

An initial single-worker implementation can only respond at cooperative checkpoints; it cannot render foreground and warm frames simultaneously. The queue policy reduces avoidable latency, but the maximum checkpoint interval remains a measured limitation. A later independent worker lane is only justified if those bounded checkpoints still cause visible playback stalls.

## Render backends and limits

The Studio worker remains single-threaded and cooperative. GPU backend stages and external plugin/process workers do not yet accept the cancellation predicate; cancellation is checked before and after those opaque calls, so they may finish in the background. Pixmap fill/stroke and selected scene/render kernels also have only surrounding checkpoints. Their worst-case interruption latency has not been measured. Active node effects can still wait for a third-party worker's own protocol/timeout policy. Reduced-resolution graph preview continues to render the graph at full resolution before downsampling, although its render and downsample phases now observe cancellation.

External effect workers and other long-running subprocess calls need explicit protocol cancellation or a bounded process-termination path before they can promise prompt cooperative cancellation. Do not wait indefinitely at a render checkpoint for such a worker. Cancellation must preserve worker cleanup and sandbox guarantees. For reduced-resolution previews, the active node-graph path currently renders full resolution and downsamples, so cancellation helps responsiveness but does not reduce its active render cost.

## Acceptance tests

1. A cached playhead advance submits no foreground render and does not change the background ticket.
2. An uncached scrub replaces an older pending foreground target and receives priority over pending warm work.
3. A warm or foreground frame that completes in the current scope is cacheable even when the playhead moved; display requires the exact frame key.
4. A document edit, new session, preview-divisor change, or view change invalidates old-scope output and prevents it from entering the new cache.
5. CPU cancellation returns a typed superseded error, does not surface as a preview error, and allows the newest request to continue.
6. Nested composition/graph/motion-blur evaluation observes the same cancellation context; uncancelled output stays pixel-identical.
7. Result delivery never blocks the render worker on a full UI channel, and the last Studio sender closes the idle request queue.
8. A plugin worker that ignores cancellation is bounded by an explicit timeout/termination policy; this remains a separate acceptance gate.

Focused evidence on Darwin arm64: `sh tools/cargo.sh check --offline --locked --all-targets` passed; `sh tools/cargo.sh test --offline --locked --lib render::cancellation_tests -- --nocapture` passed 4/4; `sh tools/cargo.sh test --offline --locked --test path_strokes` passed 10/10. Six Studio checks passed individually for request coalescing/priority, concurrent and idle queue shutdown, foreground result precedence with warm-frame retention, camera preview cache behavior, and cached-hit no duplicate render.

The reproducible CPU fixture `examples/render_cancel_review.rs` is run with `sh tools/cargo.sh run --offline --locked --example render_cancel_review`. Four runs at 1920×1080 on Darwin arm64 reached the same checkpoint sequence (6 checks), returned the typed cancellation 0.086–0.103 ms after the cancellation signal, and completed the newest frame in 295.8–297.5 ms; exact uncancelled pixel parity passed. These measurements characterize this headless CPU fixture only. They do not establish native interactive FPS, GPU cancellation, or third-party worker cancellation latency.

Before claiming playback improvement, record request-to-first-valid-frame latency and cache-hit cadence on a deterministic fixture at a stated resolution and backend. The current headless checks do not establish native interactive FPS.
