# Preview cache and playback follow-up — 1.02.11

The cache uses indexed frame lookup; scrub and playback suspend background
cache fill, and idle warming resumes 250 ms after the last scrub. Cached ranges
are drawn as coalesced spans. Playback repaints at 60 Hz rather than 125 Hz to
reduce repeated full-workspace UI work. During playback, if a requested frame
is not cached, the playhead holds on that frame while it renders, then resumes
from there. This prevents the single render worker from returning frames that
have already fallen behind the wall-clock playhead.

On macOS, the movie helper now persists for the app session and video preview
frames use raw RGBA transfer instead of a per-frame PNG write/reopen cycle. A
1920×1080, 30 fps ProRes clip was rendered cold through the CLI in 22.24 s for
30 frames, versus 27.14 s before the decoder/cache changes (about 18% faster).
The output's first frame is pixel-identical to the PNG helper path. The
decode-only probe remained about 0.60 s per frame, so cold cache filling is
still too slow for real-time playback on this host; the gain primarily comes
from reusing the helper and removing image-file round-trips, not a faster codec
decode.

Validation passed with `python3 tools/validate.py`: format, warning-free
clippy, all Rust tests (418 passed, 0 failed, 18 ignored), release build, reference renders, independent PNG
decode, deterministic repeat output, and invalid-frame refusal. Native helper
build, release sequence render, and exact pixel comparison also passed. GPU,
Windows, and hands-on interactive playback checks were not run. Cache-hit unit
coverage confirms an exact cached playhead frame is displayed without a render
request; this is not a substitute for measuring playback cadence in the live
application.

Next diagnostic: measure cache-hit rate and frame presentation intervals in
the user's 1080p composition during both scrubbing and playback. If misses
remain common, prioritize a faster video decode/proxy path; this change alone
does not claim to resolve the reported stutter.
