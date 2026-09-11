# CPU review before AFS-002

Status: accepted as the bounded comparison baseline for the founder-authorized
GPU experiment. This is the implementing agent's review, not independent human
or graphics-expert sign-off. The original AFS-001 archive remains unchanged in
the parent workspace. Foundation documents remain the original Proposed record.

The CPU validation was rerun successfully before GPU implementation. Source review
covered rational sampling/interpolation, point coverage, premultiplied source-over,
PNG transfer/quantization, and save failure behavior. Hand calculations agree with
the 4×2 fixture at frames 0, 6, 12 and 23, the independent half-alpha composition,
and the exact output bytes. The CPU implementation and its expected-pixel tables
were retained. GPU comparisons additionally assert independent raw/byte values.

Known limits do not invalidate this solids experiment: the renderer is serial,
scans all pixels per visible layer, validates twice through at_frame, and has no
cache or optimized rectangular fill. A speed ratio against it cannot establish
an advantage over an optimized CPU renderer or After Effects. Session history is
bounded cloned state, not production-scale undo. Save checks have a cross-process
check/rename race; recovery journaling and real crash-kill testing are deferred.
Those storage limitations are unrelated to GPU pixel correctness.

One necessary scope adjustment raises the total-pixel admission cap from 1,048,576
to 2,073,600 for the already-specified 1080p BENCH-02. No creative operators or
color/time semantics changed. The added boundary test admits 1920×1080 and refuses
1920×1081. This is a prototype budget change, not approval of unrestricted sizes.
