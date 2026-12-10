# Current limitations — local source audit, 2026-10-06

These limits apply to the inspected local source tree, not automatically to the
tagged 0.21.0 alpha source or a public release. No GitHub Release object was
found on 2026-10-03. The current source passed CPU and Apple M4 / Metal
validation and a version-unchanged local test app is staged, but that app was
not launched while the existing app session is open; native feature acceptance
remains pending. The staged app is
`out/local-test/perf-optimized-2026-10-06/output/AetherFlow Studio Local Test.app`.
The earlier version-unchanged local test app is
`out/local-test/caption-runtime-2026-10-05/AetherFlow Studio Local Test.app`;
it contains the v1 grouped caption payload, 25 effect packages, and verified
Frame/Roto/Camera helpers. Strict deep ad-hoc signature verification passed;
its executable SHA-256 is
`a1616c364f74487bac612344dd5a137c6e59a531d32b086ff96b0df5d0d02a69`. PID
87532 opened it for a startup-only check: Accessibility showed “First motion
study,” Window-menu controls were disabled, Escape did not change observed AX
state, and screenshot capture was unavailable. No native feature interaction
acceptance was completed. Staging
refreshed the marked default local-test bundle path, but its prior content hash
was not captured and restoration is not claimed. The local PKG may predate
these changes. See the
[implementation audit](IMPLEMENTATION-AUDIT-2026-10-03.md) for evidence and the
[0.21.0 alpha source notes](releases/v0.21.0.md) for that snapshot’s boundary.

## Current blockers and scope limits

- The earlier caption-runtime staged-source snapshot passed 865 tests, 0
  failed, and 19 ignored across 65 groups (Studio: 340 passed, 0 failed, 5
  ignored). Its Metal validation passed 164 correctness cases and 5,861 frames
  over 60.009 seconds, with zero device errors. A host-authorized temp-root test
  installed the staged caption package, ran synthetic AIFF transcription and
  English-to-Spanish translation, then removed the managed package. Windows, release
  signing, and current-source native feature interaction acceptance were not
  completed; only the limited startup check above was observed.
- The current Node Editor contains an image-processing DAG and specialized
  timeline/layer adapters; it is not a universal typed graph for arbitrary
  audio, geometry, and value data. The separate Workflow graph supports a
  bounded set of materialization and timeline-bridge operations. Do not claim
  every node connection is a live, fully bidirectional layer. Timeline refresh
  fingerprints referenced compositions within bounded dependency limits, but
  does not fingerprint the contents of external assets.
- Camera layers support up to 32 cameras when `multiple-cameras.v1` is declared;
  documents without that feature retain the one-camera rule. Current 3D
  parenting uses `scene-3d-affine-parenting.v1`: eligible visual child layers
  inherit parent translation, rotation, and scale through an affine bind offset.
  Camera/light layers are excluded. Legacy documents declaring only
  `scene-3d-translation-parenting.v1` retain translation-only behavior. The
  separate 2D affine parenting contract remains distinct. Code and focused tests
  cover this behavior; manual UI/runtime acceptance was not performed.
- The standard effect inspector can author current-time keys for bounded numeric
  `amount` and parameter controls. Chroma and Luma specialized numeric controls
  have their own key controls, and the Roto Brush effect `amount` is keyable;
  Roto brush/analysis and Camera controls remain outside those paths. Particle
  system v2 adds current-time keys for `emitter_x`, `emitter_y`, `emitter_width`,
  `emitter_height`, `velocity_x`, `velocity_y`, `lifetime`, `seed`, and
  `sprite_size`. Continuous v2 **Rate** is also keyable from 0.001 to 1000
  particles per second with Hold or Linear interpolation. Start/end timing,
  burst timing, enum controls, and legacy v1 particle controls remain static.
- The Workflow effect inspector now has compact per-property key lanes and
  previous/next navigation. Lane selection targets the exact key while preview
  seeks to a rounded, range-clamped frame. Ordinary sampled property controls
  use that preview frame, and navigation alone creates no content undo entry.
  Visible keys in supported
  numeric and R/G/B lanes drag by a shared time delta: the visible anchor snaps
  to a rounded, range-clamped frame while other selected keys retain exact
  relative offsets and may move outside the visible range. Collisions are
  refused, Escape cancels, and Delete/Backspace removes selected keys without
  moving them. An out-of-range badge itself cannot be dragged, though that key
  may move as a selected group member when another visible key is the anchor.
  Each accepted move/delete is one undoable edit. Workflow lanes support
  Shift-selection and session-only multi-key Copy/Paste within one property to
  a compatible same-property row. Paste aligns the earliest copied key to the
  current preview frame, retains exact relative offsets, values, tangents, and
  interpolation, and rejects occupied-time collisions atomically. Paste and
  drag use a common exact time delta bounded by ±86,400 seconds; each accepted
  action is undoable. One-property horizontal range marquee selection is
  implemented for visible keys; plain drag replaces selection and Shift-drag
  unions it without changing document, preview frame, or history. Cross-property
  marquee selection, value-batch editing, and cross-property Cut remain
  unsupported. Same-property Select All is
  non-document selection; focused-lane Cut copies and removes the exact
  selection in one undoable edit. The Workflow curve editor remains unavailable.
  A selected-key field now edits one exact numeric/RGB key value, separate from
  the sampled preview-frame property controls. It preserves exact key time and
  neighboring metadata and commits one undo step. Multi-key value editing and
  curve/tangent editing remain unavailable.
  Generated bridge effect edits
  write through only for supported inline properties and stable node ownership;
  structural graph edits remain Workflow-editor-owned. Refresh preserves
  generated child-layer effect stacks only with an exact prior ownership
  witness and matching compiled source identity. This stack preservation does
  not synchronize ordinary `Layer.effects` into the Workflow Book.
- Cmd+D / **Duplicate Keys** duplicates the selected keys in the focused
  Workflow property one Workflow frame after the last selected key. It
  preserves exact relative times and key metadata, leaves the Copy/Paste
  clipboard unchanged, and refuses destination collisions atomically. It does
  not provide cross-property duplication or value-batch editing.
- 2D mask stack reorder is supported through Timeline/Properties controls.
  The current point target follows an immediate accepted index permutation;
  an unrecognized revision clears that target until **Edit path** retargets it.
  There are no persistent mask IDs, identical-mask no-op reorder creates no
  document edit, and 3D reorder is blocked. This is not stable identity across
  Undo/Redo.
- The 2026-10-06 source-only snapshot passed CPU validation with 899 tests (0
  failed, 19 ignored across 65 groups; Studio: 356 passed, 5 ignored) and Apple
  M4 / Metal validation with 164 correctness cases and 5,929 frames over
  60.002663458 seconds, with zero device errors. Both reports match the 973-file
  inventory SHA-256 `c9be189d3be330a086cd9c5ec9595d2616040bac64264aab67bbd5cf1a45ab6c`.
  One earlier full run intermittently failed during plugin-worker process-group
  cleanup; the final full run passed, but the cause is unconfirmed. A diagnostic
  retains the raw `killpg` errno; cleanup policy was not changed. That
  source-only snapshot was not staged or launched; native UI/artist acceptance
  and Windows execution were not run.
- Caption Runtime Manager now has per-operation Transcribe and Translate
  Install/Remove controls backed by a v2 component-ownership manifest. A valid
  v1 full package remains readable; migration refuses unknown file ownership
  or shared-file mismatches. Removing the last managed component leaves an
  empty receipt that prevents silent fallback to bundled/development models.
  Install/remove validates exact inventory, modes, and SHA-256 against the
  bundled manifest; this establishes copied-file integrity, not model
  provenance, structure, loadability, or quality. Legacy bundled/development
  readiness remains a filesystem check. Native UI acceptance remains
  unverified. Explicit repair is offered only for an existing root with an
  intact trusted receipt and expected selected/shared paths; unknown entries,
  links, malformed receipts, ownership/hash mismatches, or changed payloads
  fail closed. Repair has bounded scans (512 entries, depth 64, 350 MiB), uses
  staged no-replace promotion and descriptor-relative expected-file cleanup,
  and may leave previous-copy archive remnants if cleanup cannot complete.
  Current repair tests use synthetic temporary directories; no user Library
  repair or native manager interaction was tested.
- The particle system is a usable procedural layer effect with seeded emission,
  supported image/precomp/curve inputs, appearance variation and project bake
  data. It is not feature-equivalent to commercial particle systems; graph-node
  bake transport, unbounded simulation state and all emission/force controls are
  not supported.
- Paths now include open-path strokes, animated Trim Paths and taper for the
  supported path geometry. Option-click inserts an anchor while preserving the
  curve, selected anchors can be deleted while at least two remain, and typed
  Trim Paths can be opened/closed in Properties. Closure edits fork shared path
  sources and preserve the stored style flag; legacy Bézier masks and shapes are
  unchanged. This does not provide arbitrary animated path-point arrays or
  complete vector/shape modifier parity.
- Tracking and Roto code paths, workers and brokers exist, but full footage and
  live artist acceptance are not established by current automation. The current
  staged app records Frame, Camera, and Roto helpers as verified; this proves
  bundle presence, not runtime acceptance.
- macOS sandboxing applies only to explicitly enrolled helpers. Arbitrary
  third-party native workers are not sandboxed by this contract; the development
  legacy mode is not OS-confined. Windows/Linux enforcement is not established.
- GPU execution is eligibility-bounded with CPU fallback. The current GPU
  validator passed its bounded Metal correctness and soak checks; Windows/DX12
  remains untested.
- The playback scheduler and cache are implemented, but smooth real-time
  playback, cadence, and memory usage have not been measured for current local
  footage/compositions in this audit.
- An earlier source-only Workflow multi-key clipboard and per-operation
  caption-runtime snapshot passed CPU validation (879 passed, 0 failed, 19
  ignored; Studio: 343 passed, 5 ignored) and Metal validation (164 cases,
  5,835 frames over 60.006 seconds, zero device errors). Its 973-file inventory SHA-256,
  captured before this documentation update, is
  `be733bb93ffcdd47a0b09599b7a0b66305cf6a578d4786f096b60eead7fd0536`.
  This source was not staged or launched. The older v1 caption-runtime bundle
  and its startup-only observation do not establish native interaction
  acceptance for the current source. No Developer ID
  signature, notarization, DMG/install-upgrade acceptance, or new release was
  performed.
- A previous 2026-10-06 source snapshot added focused-lane Select All/Cut
  and trusted-receipt caption repair. Full CPU validation passed 886 tests (0
  failed, 19 ignored across 65 groups; Studio 343 passed, 5 ignored). Apple M4 /
  Metal passed 164 correctness cases and 5,834 frames over 60.006464 seconds,
  with zero device errors. The matching 973-file inventory SHA-256 is
  `ef3f19272086832964ea267a08b0f4ef3a90453e191b72f0e84ce5dfc4c83762`.
  That snapshot was unstaged and not launched. Windows/Linux runtime execution
  and real Library repair were not verified for it.
- The earlier 2026-10-06, 890-test source-only snapshot adds one-property Workflow range
  marquee selection and typed Trim Path Open/Close. CPU validation passed 890
  tests (0 failed, 19 ignored across 65 groups; Studio 347 passed, 5 ignored).
  Apple M4 / Metal passed 164 correctness cases and 5,874 frames over
  60.002936 seconds, with zero device errors. The matching 973-file inventory
  SHA-256 is
  `ca95f55992cb9b035e286ff29525d47318b46dc229d5a6a076a43fc26e1a4cbe`.
  This source is unstaged and was not launched; the earlier 865-test caption
  app does not contain it. Native GUI/artist acceptance and Windows/Linux
  runtime execution are not verified.
- Crash diagnostics report Rust panics and unclean shutdowns locally. A startup
  notice can manually match a selected macOS `.ips` to the latest eligible
  token-bearing unexpected-exit marker and write a sanitized companion summary.
  It does not scan system folders, copy raw `.ips` files, upload reports,
  capture every native crash, establish exact binary identity, or identify
  crash cause. Native summaries share the 20-file cap and are pruned
  independently, so orphan summaries are possible.
- macOS-specific codec, artwork and model/runtime behavior must not be described
  as cross-platform based on this machine. Windows tests were not run.

- The 2026-10-06 direct Workflow render profile measured a 1,343.49 ms warm
  median at 640×360 after a 33.4% improvement from the original 2,018.58 ms
  baseline. It used strict persistent Wave/Hue workers and native turbulence
  noise fallback on a copied project. All seven sampled outputs were bit-exact
  across f32 and RGBA8. This is not Studio playback cadence evidence; the
  measured frame time remains about 1.34 seconds. See
  [the performance profile](PREVIEW-PERFORMANCE-2026-10-06.md).

- The staged optimized app contains current Wave/Hue packages in both the main
  app and strict sandbox helper, plus Frame/Roto/Camera helpers and the offline
  caption payload. Its deep ad-hoc signature passed verification. It was not
  launched while the existing app remained open because startup synchronizes
  packages into the shared Effects directory; native UI and artist acceptance
  are still pending.

## Historical limitations

Earlier 0.21.0 alpha and 0.22–0.32 local-alpha notes remain historical. Some
limitations listed in those records have since changed in local source (for
example, multi-camera support, editable RGB/alpha curves, open-path stroke and
trim, expanded particles, and graph/timeline bridges). Those changes have not
been established as part of a 0.21.0 application build. Keep the dated
release and validation reports intact; use the [feature matrix](IMPLEMENTATION-AUDIT-2026-10-03.md)
for current scope.

Report defects with a reproducible project, steps, expected and actual behavior,
platform and build identity, and matching log. Do not attach private media or
credentials.
