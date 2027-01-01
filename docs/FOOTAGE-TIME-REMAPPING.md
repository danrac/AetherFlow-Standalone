# Footage Time Remapping and Frame Mix

Right-click an eligible 2D video layer in Timeline > Time. Enable Time
Remapping expands its editable **Source Time** property, in source seconds.
The existing key navigator, key editing, timeline drag, copy/paste, per-key
linear/hold/Bezier modes and Value Graph operate on the native scalar track.
Composition key times remain on the composition clock; a Source Time value
selects the footage sample independently of the original layer start, in and out
points. A rising curve moves forward, a descending curve reverses, constant
or Hold segments freeze. The first and last default keys sample the original
first and last visible composition-frame times; enabling does not automatically
extend the clip. Trim/move operations retain the track.

Freeze Frame at Playhead replaces the remap with a constant source sample
at the current visible time. Reverse Visible Footage replaces the remap with
descending values covering the original visible source interval. Both retain
existing layer bounds. Disable Time Remapping restores ordinary linear source
time (and clears Frame Mix). Removing the last Source Time key also disables
remapping. Source keys must be nonnegative and strictly less than source duration;
interpolation weights are bounded to endpoint values, and outside the authored
key range the endpoint is held. Numeric source seconds recover common rational
timestamps rather than accumulating floating frame increments.

**Audio is intentionally muted for a video layer with enabled remapping** in both
native preview and native movie export; unrelated audio/video remains audible.
Pitch-adjusted, reversed and stretched audio are not enrolled yet. Disable
remapping to restore the video's original audio. Source Time is currently for
2D video with a known duration; Roto and previously tracked/camera-solved
subjects are refused, to avoid reusing incompatible source-frame analysis.
Audio-only layers, precomposition retiming and 3D video surfaces are deferred.

Frame Mix is a separate switch on a remapped video layer. It cross-fades actual
adjacent presentation samples, with an interval verified by the existing native
decoder. The weight comes from actual rational neighboring PTS, not nominal FPS,
and the GPU mixes the two scene-linear premultiplied frames. An exact PTS remains
the original frame; a verified final sample with no next sample is held. The
independent CPU reference mixes decoded source frames in premultiplied linear
light. Verified AVFoundation NV12 intervals are the first supported fractional
sample path; unsupported fractional samples report an explicit error instead of
guessing FPS or silently substituting a frame. Optical-flow/Pixel Motion/RIFE is
not implemented by this policy.

Design references: Adobe's [Time stretching and remapping](https://helpx.adobe.com/after-effects/desktop/animate-in-after-effects/time-stretching-and-time-remapping/time-stretching-time-remapping.html)
and EffectCraft [architecture](https://github.com/storytold/effectcraft/blob/main/docs/architecture.md)
and [AEP import](https://github.com/storytold/effectcraft/blob/main/docs/aep-import.md)
descriptions were used for workflow principles only. No external source code is
included; AetherFlow's own native Track, document and renderer are extended.

Tests: pure source timing, history, frame-mix state/duplicate/save admission,
and opt-in actual native Metal/AVFoundation test
`native_source_time_and_verified_frame_mix_render_known_silent_frames`
generates a silent 3-frame RGB fixture locally, checks exact interval blend,
freeze/reverse, terminal hold, audio-plan mute and same rendered pixel after save/open.
