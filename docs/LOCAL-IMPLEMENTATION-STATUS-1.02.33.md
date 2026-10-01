# AetherFlow local implementation status — 1.02.33

**Status date:** 2026-10-01
**Build:** `APP_VERSION` 1.02.33, side-by-side macOS local test app
**Release status:** development build only; not published, Developer ID signed, or notarized.

This page summarizes the implementation represented by the current local checkout
and its 1.02.33 local test bundle. Feature notes linked from the [documentation
index](FEATURE-INDEX.md) hold the detailed contracts. Historical test results
remain historical; they are not evidence for later code unless rerun.

## Included in the current implementation

### Project, timeline, viewer, and node graph

- Native AetherFlow projects contain compositions, source items, and editable
  layers. The timeline remains the canonical owner of layer identity, order,
  timing, transforms, animation, visibility, and effect stacks.
- Composition and workflow/node editing share stable layer identities. Connected
  layers can be selected, reordered, disconnected, and edited in the inspector;
  edits to a connected row propagate to its source node and canonical timeline
  layer. Existing composition layers are shown as reference rows alongside
  connected inputs.
- The node library includes object/composition inputs, effect and compositing
  nodes, Viewer/Render outputs, Pre-comp, and Sequencer. A Pre-comp creates a
  real project composition. Sequencer places connected compositions in order;
  per-slot frame offsets allow overlaps and gaps while preserving source
  durations. See [node editor and timeline](NODE-EDITOR-OVERHAUL.md),
  [native project workflows](NATIVE-PROJECTS-WORKFLOWS.md), and
  [timeline viewer changes](TIMELINE-VIEWERS-071.md).
- The Composition panel hosts a smart viewer that follows editor focus or a
  pinned source. The separate Node Canvas Viewer panel is removed from current
  workspaces. Node output and timeline/composition views share the viewer
  presentation controls, including display bounds and alpha checkerboard.
- Timeline editing includes keyframes, graph editing, expressions, markers,
  work areas, audio/video layers, workspace docking, and undo/redo. In 3D
  composition views, Q/W/E/R switch universal, translate, rotate, and scale
  manipulators.

### Effects, plugins, and runtime management

- Effects use versioned external package manifests and worker APIs. The staged
  1.02.33 app manifest contains 25 plugin packages (first-party and examples).
  Existing effect identities and project values remain compatible through
  package migrations and host adapters.
- Plugin Manager controls which packages load on the next launch and preserves
  user-installed packages. Runtime Manager reports local component availability
  and exposes only supported install/remove/import actions. Neither window
  installs models or plugins merely by opening it.
- Current effect families include blur/glow, color and RGB/alpha curves,
  gradients, keying, distortion/noise, particles, and analysis effects for
  tracking and roto. Parameter stacks support ordering and per-module
  disclosure. Particle simulation supports repeatable seeded evaluation and
  project-associated bake data; path modifiers include animated Trim Paths and
  stroke taper.
- macOS strict sandbox helpers exist for enrolled frame workers and separate
  analysis helpers. This is not a universal sandbox for arbitrary third-party
  native code, and equivalent Windows/Linux enforcement is not established.
  The local test bundle manifest from this build reports the frame helper
  verified and Camera/Roto helpers not included; see
  [sandbox evidence and limits](PLUGIN-SANDBOX-ENFORCEMENT.md).

### Rendering, media, and recovery

- The renderer supports 2D compositing, paths/masks, live text, image/video
  sources, 3D layers, cameras, primitives, materials, mesh textures, lights,
  environment lighting, normal/height maps, modifiers, and CPU/GPU paths with
  explicit eligibility and fallback rules. A feature's implementation does not
  imply GPU eligibility on every device.
- Preview caching and playback scheduling are implemented, but this document
  does not claim smooth real-time playback for every composition or source.
  Hardware-specific GPU parity and live playback measurements must be reported
  separately.
- Render Queue supports image sequences and movie exports using the available
  macOS media helper. Format, precision, and quality limitations are collected
  in [known limits](LIMITATIONS.md).
- Automatic recovery checkpoints preserve unsaved document snapshots. The
  current crash-report feature writes a local report for Rust panics and flags
  an unclean previous shutdown on next launch. Reports are not uploaded
  automatically. Native operating-system crash logs remain separate; see
  [recovery](RECOVERY.md) and [crash reports](CRASH-REPORTS.md).

## Build and validation evidence

- `python3 tools/build_local_test.py` completed and staged
  `out/local-test/AetherFlow Studio Local Test.app` (version 1.02.33, ad-hoc
  signature). This is a side-by-side test bundle, not the installer or a
  distribution release.
- Focused crash-report tests passed: 4 passed, 0 failed. They cover clean and
  unclean shutdown, report metadata and bounds, user-only permissions on Unix,
  and retention of at most 20 reports.
- `sh tools/cargo.sh test --offline --locked --all-targets` completed with no
  reported test failures in this run. Studio UI tests reported 290 passed and
  5 ignored; library unit tests reported 165 passed and 3 ignored. The ignored
  tests require optional native runtimes, media fixtures, or real GPU access.
- `sh tools/cargo.sh fmt --all -- --check` and `git diff --check` passed.
- `python3 tools/validate.py` did not pass all gates: it stopped at strict
  Clippy on the existing `clippy::nonminimal_bool` warning in
  `src/workflows.rs:1907`. GPU validation was not run for this documentation
  update. No live artist acceptance was performed here.

## Still open

- Fix and revalidate the Clippy warning before claiming the full validation gate
  passes.
- Reproduce the intermittent crash when editing a connected composition
  layer's Position/Scale in the live app. The crash logs inspected so far do not
  match that interaction. Collect a fresh macOS `.ips` report or Rust panic
  report from a reproduced event before attributing a cause.
- Complete visual acceptance for the current smart viewer, node inspector,
  effects/runtime/plugin manager, playback cadence, and layer editing on the
  live macOS app. Automated UI tests do not replace this check.
- Run current-branch GPU equivalence/performance validation on a host exposing
  Metal, and Windows/DX12 validation on a supported host.
- Rehearse the intended installer path end to end. The direct local app build
  does not prove the PKG/DMG installation or upgrade path. Public distribution
  still requires stable release identities, Developer ID signing,
  notarization, and validated update-feed credentials and artifacts.
- Camera Tracker and Roto Brush have analysis packages and broker code, but the
  current test bundle omits their sandbox helpers. Real-footage acceptance,
  resource/performance limits, and a full bundled-helper install test remain
  outstanding.

## Reproduction and report collection

To investigate an intermittent connected-layer transform crash, open a copy of
the affected project in the current local test app, select a connected layer row
inside a Composition node, and edit Position and Scale one field at a time.
Record the project/build version, exact field and gesture, whether the crash
occurs while typing or committing, and the timestamp. Preserve the matching
macOS `.ips` file from `~/Library/Logs/DiagnosticReports`; do not share project
media or credentials. If the app reopens after an unclean exit, inspect
**File → Crash Reports…** for the local session report.
