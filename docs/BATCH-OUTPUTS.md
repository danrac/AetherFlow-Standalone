# Named Render outputs — 0.60 baseline

In **Window → Node Editor**, give each Render node a delivery name. Connect each to its intended image branch. Choose **Workflow → Queue all Render outputs**. Every explicit Render node in the active workflow is included; Viewer nodes are not queued. No combinations are inferred.

The action validates all branches and available queue capacity before adding jobs. All jobs capture the same editor revision and their own evaluated composition snapshot. The open composition, layer selection, creative document and undo history are unchanged. Edits made after queuing affect future batches, not existing jobs. Use the normal Render Queue controls to review settings, remove jobs, Render or cancel.

Output folders are deterministic: workflow name, two-digit output order, then output name. Characters outside ASCII letters/digits/hyphens become underscores, name parts are bounded to 48 characters, and the numeric prefix distinguishes duplicate names. An existing folder or already queued destination refuses the entire batch; change the output names/destination or remove the prior jobs before retrying. The renderer retains its own overwrite checks for changes after queuing.

All branches use workflow dimensions, integer frame rate and frames 0 through Frames−1, and the existing saved output defaults. At most 32 queue jobs and the normal export frame limit are supported; long workflows are refused rather than silently truncated. This is image-branch batching, not a timed sequencer, audio-transition system, Cartesian variant generator or pinned-approval workflow.

## Example and validation

`sh tools/cargo.sh run --release --offline --locked --example named_outputs -- out/prototype/named-outputs` creates **named-outputs.afp**, a workflow preset and two preview PNGs. Open the AFP, edit Shared Master, and inspect Original and Inverted Render outputs. They share a live composition reference; the invert processing belongs to its branch. Save/reopen preserves both outputs.

Tests verify distinct branch renders, captured-snapshot independence, future batches following source edits, safe names, broken-branch rejection, no partial queue mutation, unchanged editor revision, collision refusal and actual two-job PNG output equality. Native clicking remains NOT RUN. This increment uses the existing workflow schema, snapshot renderer and queue; no external encoder or dependency changes.
