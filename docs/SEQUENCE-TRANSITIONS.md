# Sequence overlap fades — 0.63

Select a Picture Sequence node and set **Overlap fade (frames)**. Zero retains hard cuts. This is a shared overlap length for every edit, measured at output FPS and limited to half the shortest segment to avoid three-way overlaps. Output sequence length is the sum of segment lengths minus overlap × (segment count − 1). Set workflow Frames accordingly; extra frames show background.

Incoming pictures fade linearly over outgoing pictures using native opacity keys. Opaque full-frame pictures have a conventional dissolve; partially transparent pictures use opacity-over composition, not full premultiplied RGBA interpolation. This is not a wipe or optical-flow transition. Existing source trims retain their meaning and overlaps consume frames from both selected segments.

With Include source audio enabled, incoming audio follows opacity and outgoing audio gets a linear fade over the same overlap. This is a linear-amplitude crossfade, not equal-power. Correlated audio may reinforce or cancel depending on phase. Audio still requires direct Sequence → Viewer/Render, with the existing native macOS audio helper. The compiled layer-ID audio fade data is retained with snapshots and published compositions. Original sources remain unchanged.

Validation: exact expected red/blue midpoint within 0.005, opaque alpha preserved, save/reopen and excessive-overlap rejection. Real native H.264/ProRes exports exercise a 12-second fixture with a two-second crossfade and an independently specified constant-level tone. RMS tolerance 0.005, duration tolerance 0.05 seconds, sample-count tolerance 2048 around 576000. Hard-cut audio regression also rerun. This checks duration and gain continuity, not frame-by-frame audiovisual content alignment or long-form lip sync. Native interaction/Windows NOT RUN.

Generate the picture example:
```
sh tools/cargo.sh run --release --offline --locked --example sequence_transition -- out/prototype/sequence-transition
```
Open sequence-transition.afp. Two branches share the body before frame 36, overlap with different end cards during frames 36–47, and complete at frame 59. Inspect frame 42. Edit overlap, undo, save/reopen, and queue outputs for artist acceptance.

The encoded fixture also enforces peak < 0.22. It exposed an incoming-clip onset spike near 0.396 at 5.00056 seconds despite acceptable average RMS. Initialize each native mix track's gain at output time zero (before delayed insertion), and schedule ramps at authored linear breakpoints. Final H.264/ProRes peaks are approximately 0.20052/0.19999. Nonlinear or stacked opacity animation retains output-frame sampling. Audio changes are verified by rebuilt native helper tests, separate from GPU checks.
