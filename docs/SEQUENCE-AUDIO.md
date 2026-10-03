# Sequence audio — 0.62

Select a Picture Sequence node and enable **Include source audio (direct output)**. Connect that node directly to Viewer or Render. Nested composition/video audio follows segment trims and lengths at normal speed in movie export and ordinary composition audio playback. PNG output has no audio. Existing sequences remain muted until explicitly enabled. Viewer still-image preview does not itself play sound; use the published composition transport or a movie export.

This baseline has hard cuts, no crossfades or independent audio sockets/tracks. Image effects or composite nodes between an audio-enabled sequence and its output are rejected with a clear error; they do not silently reroute sound. Place treatments in source compositions. Native audio encoding/playback is the existing macOS helper path; Windows audio acceptance is NOT RUN.

The compiled output carries `org.aetherflow.audio-routing.v1`, a composition-ID map to allowed layer IDs. This prevents the movie helper from also mixing the input copies generated for picture graph evaluation. Routing is captured with the output snapshot, persists in published compositions, and does not alter original sources. Muted sequences retain the prior explicit picture-only policy. Regular compositions without routing retain their original audio traversal.

A discovered hard-cut defect is fixed in the existing mixer: a track's right-open end was sampled as zero, producing a fade over the last output frame. Ramps are now clipped to the actual inserted range and sample its interior right limit. Opacity animation still uses the existing per-output-frame approximation; this is not sample-accurate expression-driven mixing.

Validation:

- `python3 tools/check_sequence_audio.py`: actual native audio planner; nested trims, explicit routing excludes duplicate input, picture-only suppression and unrelated composition preservation.
- `python3 tools/check_sequence_audio_export.py`: synthetic 48 kHz tone with independently specified amplitudes, two trimmed segments, actual H.264 and ProRes4444 encoding followed by PCM decoding. Expected RMS 0.223606798; tolerance 0.012; sample-count range 94,000–99,000. Observed both 96,000 samples; H.264 RMS 0.223572154 and ProRes RMS 0.223599148. Initial failure before the cut fix: H.264 RMS 0.129101988. Two-second fixture only; not a general audio-quality benchmark.
- Workflow regression verifies single routed sequence layer, persistence and legacy default mute, alongside image cut/frame-rate tests.

Next: overlapping transitions with an explicit audio gain policy, longer AV synchronization fixtures and native artist acceptance. No general audiovisual socket system, speed changes, sample-rate UI or approved-version locking is claimed.
