# Timeline preview cache responsiveness — 1.02.9 follow-up

The timeline preview cache now uses indexed frame lookup rather than scanning
every cached texture for each playhead update. Background cache fill yields
while the artist is playing or dragging the timeline, then waits 250 ms after
the last scrub before resuming. Missing playhead frames still take priority and
render normally. Timeline cache marks are coalesced into contiguous spans and
clipped to the visible range, avoiding one draw call per cached frame.

The macOS movie helper now stays alive for the session and returns raw RGBA
frames for video previews instead of launching once per frame and writing a
PNG that Rust immediately reopens. On the 1920×1080, 30 fps ProRes test clip
`CODWM_EC_JP_Footage.mov`, 30 cold CLI-rendered frames improved from 27.14 s to
22.34 s (17.7%). A decode-only probe still measured about 0.60 s per 1080p
frame, so cold cache fill is not real-time on this host. Repaints during
playback are capped at 60 Hz rather than 125 Hz to reduce full-workspace UI
work; cached frame retrieval remains indexed and does not invoke rendering.

Validation: native helper build, `cargo fmt`, and `cargo check --offline
--locked --all-targets` passed. The cache-index, scrub-yield, and cached-range
regression tests pass. The raw decoder produced 1920×1080 frames with the
expected byte count. Native interactive playback and visual color parity have
not been measured; GPU checks are not part of this validation. Treat this as a
measured improvement to cold decode/render, not proof that every cached
timeline will play smoothly. The next diagnostic is an in-app capture of cache
hit rate and frame presentation intervals during scrub and playback.
