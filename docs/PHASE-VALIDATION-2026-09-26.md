# Phase validation — 2026-09-26

## Verified in this phase

The macOS frame-worker sandbox is implemented for the fixed 23-entry registry
in `native/sandbox/workers.tsv` (20 product workers and three examples). The
hosted package at
`out/prototype/AetherFlow External Effects 1.02.22 Sandboxed Test.app` carries
the strict policy marker, the enrolled resources, and separately signed helper
and Python runtime. The bundle owner verified the outer app, Studio executable,
helper app/executable, and Python app/executable signatures and their exact
App Sandbox entitlements. This is an ad-hoc signed local test artifact, not a
Developer ID or notarized release.

The policy lifecycle is startup-immutable: parsing and UI label reads remain
non-freezing; the first worker/configuration/analysis launch freezes the
selected policy, and conflicting late initialization is rejected rather than
switching modes while a persistent worker or cache may still exist. The
`plugin_sandbox_acceptance` test covers CLI conflict parsing, non-freezing
reads, strict initialization, late policy conflict, and fail-closed worker and
analysis launch behavior.

The production-path integration harness builds a temporary signed app and
exercises every TSV entry through strict configure and the public worker APIs.
All 23 workers returned finite 2×2 images across 45 frames; the one-shot
example ran once and persistent workers handled two requests each. The test
also checks Channel Gain output parity, enabled Glow through the public
renderer, and refusal to start another worker after tampering with the helper.
The separate hostile-prefix helper probe confirmed that an outside file read
and network connection were denied (`EPERM`), inherited fd 99 was closed, host
Python environment variables were absent, and an unenrolled ID was refused.

Commands and results:

- `python3.14 tools/test_plugin_sandbox_runtime_macos.py` (run outside the
  Codex child sandbox): PASS — `STRICT_RUNTIME_PASS: 45 worker frames across
  23 enrolled IDs + public renderer + tamper refusal`.
- `python3.14 tools/test_plugin_sandbox_macos.py` (run outside the Codex child
  sandbox): PASS — helper denial, descriptor/environment isolation, protocol,
  and unenrolled-ID checks.
- `python3.14 tools/package_effect_plugin_update.py`: PASS — produced the local
  signed test artifact above; the bundle owner separately verified its
  signatures, marker, entitlements, and 23 helper resources.
- `sh tools/cargo.sh test --offline --locked --test plugin_sandbox_acceptance
  -- --nocapture`: PASS (1 test), covering strict policy refusal for
  non-enrolled manifest launches and analysis jobs.
- `sh tools/cargo.sh check --offline --locked --all-targets`: PASS (reported
  after source freeze by the bundle owner).
- Studio UI regression suite: PASS (207 passed, 0 failed, 5 ignored, reported
  by the updater owner). Coverage includes `shared_number_click_selects_exact_value_and_commits_one_edit`,
  `shared_number_subthreshold_pointer_motion_remains_a_click`,
  `focused_general_text_edit_uses_white_border`, and
  `effect_numeric_drag_and_typed_commit_each_undo_as_one_action`.
- `sh tools/cargo.sh test --offline --locked --lib`: PASS (48 passed, 0 failed,
  3 ignored; reported by the phase owner). These are Rust library unit tests,
  not node-library UI checks.
- `sh tools/cargo.sh check --offline --locked --example
  plugin_sandbox_runtime`: PASS.
- `python3.14 -m py_compile tools/test_plugin_sandbox_runtime_macos.py`: PASS.
- `python3.14 tools/roto/test_sandbox_cpu_probe_macos.py`: PASS — the saved
  ad-hoc signed helper/runtime clone completed one real SAM 2.1 small CPU
  inference on a synthetic 256×256 frame (1.87 seconds, 1.47 GB peak RSS),
  checked nonempty regular 256×256 alpha and segmentation PNGs, denied outside
  read/write and outbound/inbound networking, cooperatively cancelled, cleaned
  helper scratch, and verified installed runtime hashes were unchanged. The
  closure check signed 237 objects and strictly verified all 236 unique Mach-O
  paths after signing the outer helper app. This is runtime feasibility only;
  the test uses scratch PNGs, not the proposed production in-memory broker.
  Exact dependency hashes and remaining boundaries are recorded in
  [the sandbox enforcement record](PLUGIN-SANDBOX-ENFORCEMENT.md) and
  [the Roto broker ADR](ADR-ROTO-SANDBOX-BROKER.md).
- `sh tools/cargo.sh test --offline --locked --test node_graph`: PASS (10
  model tests, as recorded in [the node-editor phase record](NODE-EDITOR-OVERHAUL.md)).
- `sh tools/cargo.sh check --offline --locked --bin aetherflow-studio`: PASS;
  focused Studio egui interaction checks passed (2 inline nested-composition
  tests); the node-editor record also covers reorder and nested-composition
  navigation/add/return, including
  `composition_layer_drag_pointer_path_is_one_undo_and_rejects_cancel_or_stale_drop`
  and
  `nested_object_input_inline_stack_edits_shared_source_without_rewiring_parent`
  and `nested_object_input_inline_drag_is_discarded_after_parent_rebind`.
- `sh tools/cargo.sh test --offline --locked --test glow_threshold_softness
  -- --nocapture`: PASS (reported by the effect-validation owner), comparing
  external Glow to the host for hard and soft thresholds, alpha, and HDR.

The node editor uses canonical `Composition.layers` and `layer_order`, stable
Object Input IDs, guarded nested-composition navigation, and undoable edits.
Opening and returning from a referenced composition changes editor context
without changing project history. Adding a child input creates one real child
layer and its Object Input binding atomically; cycle/depth checks reject the
edit before mutation. Object Input inspectors can add and reorder layers in the
referenced shared source composition while preserving the parent graph and
selection; this is not a multi-layer composition socket or typed non-image
port. The generic `icons::Number` widget
is shared by effect, workflow, source, and composition controls; headless egui
regressions cover typed numeric commits and scrub gestures as one undo action.

Glow's public strict-render path is covered by the signed-app smoke test.
Separate CPU parity coverage for hard and soft threshold behavior is in
`tests/glow_threshold_softness.rs`.

## Boundaries not verified here

- Native visual inspection and live artist acceptance of the Studio UI.
- Strictly sandboxed analysis jobs: Camera Tracker and Roto remain explicitly
  unsupported in the current strict production route. The persisted signed
  Roto CPU feasibility harness now passes, but it does not test the production
  in-memory broker, multiframe propagation, broker cancellation/timeout/crash
  handling, parity, full-size budgets, or a distribution-signed product
  package. Camera Tracker still needs its own model/source/scratch access
  design and acceptance pass. See the Roto broker ADR for remaining gates.
- Arbitrary third-party worker execution in strict mode. Unenrolled packages
  fail closed; the 23 fixed entries are the only accepted workers.
- Windows/Linux OS enforcement equivalent to macOS App Sandbox.
- Developer ID distribution signing, notarization, and release installation.
- Full-resolution worker latency/memory or interactive playback performance.

The current frame-worker boundary is intentionally narrow: fixed enrolled
Python scripts receive bounded pixel buffers and scalar parameters over stdio;
project paths, media paths, network access, and third-party commands are not
passed through this route. See [sandbox enforcement](PLUGIN-SANDBOX-ENFORCEMENT.md)
and [node-editor scope](NODE-EDITOR-OVERHAUL.md) for the detailed contracts and
next implementation slices.
