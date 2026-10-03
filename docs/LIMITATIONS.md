# Current limitations — local source audit, 2026-10-03

These limits apply to the inspected local source tree, not automatically to the
tagged 0.21.0 alpha source or the previously staged 1.02.33 app. No GitHub
Release object was found on 2026-10-03. The source changes are uncommitted; the
staged app predates some of them. See the
[implementation audit](IMPLEMENTATION-AUDIT-2026-10-03.md) for evidence and the
[0.21.0 alpha source notes](releases/v0.21.0.md) for that snapshot’s boundary.

## Current blockers and scope limits

- `python3 tools/validate.py` fails strict Clippy on
  `clippy::nonminimal_bool` in `src/workflows.rs:1907`. The separately run
  all-target tests and formatting passed on 2026-10-03. GPU, Windows, release,
  and manual artist-acceptance checks were not run.
- The current Node Editor contains an image-processing DAG and specialized
  timeline/layer adapters; it is not a universal typed graph for arbitrary
  audio, geometry, and value data. The separate Workflow graph supports a
  bounded set of materialization and timeline-bridge operations. Do not claim
  every node connection is a live, fully bidirectional layer.
- Camera layers support up to 32 cameras when `multiple-cameras.v1` is declared;
  documents without that feature retain the one-camera rule. General 3D
  parenting is not implemented. The existing parenting module is 2D affine.
- Effect values can be sampled from bounded serialized tracks, but general
  artist-facing keyframe authoring for every effect parameter is incomplete.
  Particle v2 disallows animated emission timing and limits which birth/render
  properties can vary.
- The particle system is a usable procedural layer effect with seeded emission,
  supported image/precomp/curve inputs, appearance variation and project bake
  data. It is not feature-equivalent to commercial particle systems; graph-node
  bake transport, unbounded simulation state and all emission/force controls are
  not supported.
- Paths now include open-path strokes, animated Trim Paths and taper for the
  supported path geometry. This does not provide arbitrary animated path-point
  editing or complete vector/shape modifier parity.
- Tracking and Roto code paths, workers and brokers exist, but full footage and
  live artist acceptance are not established by current automation. The local
  staged app manifest lists the Camera and Roto sandbox helpers as not included.
- macOS sandboxing applies only to explicitly enrolled helpers. Arbitrary
  third-party native workers are not sandboxed by this contract; the development
  legacy mode is not OS-confined. Windows/Linux enforcement is not established.
- GPU execution is eligibility-bounded with CPU fallback. This audit did not
  run current-branch Metal equivalence or performance validation. Prior GPU
  reports belong to their dated source snapshots; Windows/DX12 remains untested.
- The playback scheduler and cache are implemented, but smooth real-time
  playback, cadence, and memory usage have not been measured for current local
  footage/compositions in this audit.
- The existing 1.02.33 app/PKG are side-by-side development artifacts, ad-hoc
  signed and not rebuilt/installed here. No Developer ID signature,
  notarization, DMG/install-upgrade acceptance, or new release was performed.
- Crash diagnostics report Rust panics and unclean shutdowns locally. They do
  not capture every native/macOS crash, automatically upload reports, or
  identify the cause of the reported connected-layer transform crash without a
  matching new `.ips` or application report.
- macOS-specific codec, artwork and model/runtime behavior must not be described
  as cross-platform based on this machine. Windows tests were not run.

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
