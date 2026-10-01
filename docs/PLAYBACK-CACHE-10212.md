# Work-area cache and RAM preview controls — 1.02.12

**Spacebar** starts playback immediately from the cached run containing the
playhead, then keeps filling the missing work-area frames. It advances at the
composition frame rate through resident frames, pauses at the first uncached
frame, and resumes on the next frame boundary as soon as that frame is ready.
Once the full work area is cached, playback continues without a cache-fill
mode. Pressing Spacebar again pauses playback and stops the active fill.

**Ctrl+0** toggles RAM preview. The first press fills from the playhead while
playing only frames that are already cached; at the cache frontier the
playhead holds and its clock resets until the next frame arrives. The second
press stops filling and plays the contiguous cached span containing the
playhead (or the longest available span if the playhead is outside one). When
the cache budget is reached, filling stops and playback uses that same
contiguous span rather than evicting the frames it is trying to play. A RAM
preview button with active state and progress text is available in the Preview
panel. Existing passively warmed frames are reused by either playback mode.

Preview UI repaint scheduling is frame-boundary based during playback. While a
render request is in flight, the UI waits for the worker's repaint notification
instead of polling every 8 ms and cloning the document repeatedly. Transport
buttons use the full panel width with distributed alignment.

The cache is revision-scoped. Editing the project while a cache-first mode is
active cancels that mode; stale worker results remain rejected by the existing
revision/generation checks. This does not promise real-time cold decoding.
Previous host measurements show cold 1080p ProRes decode around 0.60 seconds
per frame; RAM preview improves playback only after frames have rendered into
the cache. Exact presentation cadence and interaction latency still require
hands-on testing in the unlocked app.

The 3D Camera Tracker is available as a layer effect under **Effects System →
Tracking & Stabilization → 3D Camera Tracker**. It opens the Tracking panel's
analysis workflow and does not alter the footage pixels. See
[Camera Solving Status](CAMERA-SOLVING-STATUS.md) for the current solve gate,
backend setup, and limitations.

Validation: `python3 tools/validate.py` passed after the Spacebar interaction
correction, including format, warning-free clippy, release build, reference
renders, deterministic repeat output, and 422 Rust tests passed / 0 failed / 18
ignored. The cached-run/frontier regression and camera-tracker effect-entry
regression both passed. GPU-specific validation was not run because this change
is in scheduling/UI code. Live app testing was not run: the Mac was locked and
CUA could not unlock it. Confirm Spacebar playback over an existing cached
span while the next frames fill, Ctrl+0 stop-fill behavior, memory use, and
transport alignment in the unlocked app before treating artist acceptance as
complete.
