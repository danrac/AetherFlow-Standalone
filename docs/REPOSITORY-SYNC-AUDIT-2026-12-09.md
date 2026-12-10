# Standalone repository synchronization audit — 2026-12-09

## Scope and history

This update consolidates the latest AetherFlow Standalone development source for
GitHub `main`. The application version remains **1.02.33** (`APP_VERSION`), and
the Cargo package remains 0.1.0. This is a source synchronization; no release
tag, downloadable binary, installer, update feed or installed app is published
or modified by this task.

The scoped checkout `agent/core/afs-001-headless` began at `74f8af3`.
GitHub `main` was fetched at `481b738`, the merge of PR #1 containing two earlier
documentation commits. The scoped branch was fast-forwarded to that baseline.
No history was rewritten. After concurrent authoring was paused, all final
changes were reconciled into a single staged snapshot and validated.

The snapshot contains **1,479 changed files: 1,405 additions and 74
modifications**, among 1,632 tracked candidate files. This is an accumulated
development implementation, not a single feature patch or a line-by-line
correctness certification. Historical feature documents retain their dated
evidence and limitations.

## Consolidated changes

| Area | Included development work |
| --- | --- |
| Core and persistence | Document/editor/session updates, feature capabilities, channels, parenting, recovery, provenance, application profiles and storage locations |
| GPU rendering | Resident frames, compositor, graph operations, display/output, media, animated masks, vector coverage, scene/texture/material operations, tracking and analysis |
| Effects | 224 enrolled GPU packages; Gaussian/Fast Box Blur, automatic color/histogram operations, noise, particles, keying, wipes, surface/geometry, VR and other effects; admission/oracle/refusal tests |
| Studio | Timeline and graph/key editing, mask/pen/point tools, docking/workspaces, viewers, node editing, captions, runtime/model management, generation controls and diagnostics |
| Node operations | Difference Matte, Gradient Wipe, Displacement Map, temporal operations, blend/arithmetic/calculations/stereo operations, compound/vector blur, Texturize, Environment Map and Color Link |
| 3D and workflows | Scene lights, materials, mesh textures/normals, text extrusion, primitives, modifiers, composition workflows and scripting/expressions |
| Native helpers | Movie/codec updates; Camera, Roto broker v3 and retry/absence handling, language, generation, sandbox and updater source/configuration |
| Builds and tests | Pinned dependencies, build-time enrollment, required assets, small fixtures, examples/plugins, a macOS test runner that avoids crowded Cargo directory discovery, local packaging and validation scripts |
| Dependencies | New direct dependency declarations and a local egui-wgpu queue/surface synchronization patch, with upstream licenses and patch notes |
| Documentation | Existing implementation audits and limitations, GPU/mask performance notes, model/runtime/generation workflows and corrected repository/version wording |

Packaging and updater implementation is preserved as source. Runtime/model
payloads remain local. Existing documentation links into ignored `out/` or
temporary directories do not make those historical evidence files available in
a fresh clone.

## Repository hygiene

The following items remain on disk and are excluded from Git:

- `SOURCE-MANIFEST.sha256`: a 295,244,853-byte generated inventory containing
  Git metadata and generated trees.
- `:-`: a code-signing output fragment.
- `:memory:.ses`: session scratch data.
- `afs-001-headless/`: an accidental nested path with an empty shader file;
  the actual implementation is under `src/shaders/`.
- `examples/media/media`: an absolute, machine-specific symlink into the checkout.
- Existing ignored build outputs, toolchains, runtime/model payloads, private
  working projects, Python caches and credentials.

A bounded scan of candidate files found no common private-key, GitHub-token or
AWS access-key patterns, no unexpected symlinks and no oversized GitHub files.
This is not a comprehensive security review. Required binary coefficient assets
and small regression fixtures remain included. The astronaut sample has a
checked-in provenance record.

Two excessive-precision point-effect fixture literals were shortened to the
same represented f32 values. Redundant EOF lines and three whitespace-only
shader lines were normalized. Upstream license notices and unified-patch
context bytes were preserved verbatim; the scoped authored-file whitespace
check excludes those imported files and passes.

## Final validation

All results below were obtained after authoring was paused. Candidate source
hashes were checked throughout the final run and showed no drift. The CPU and
GPU validation reports cover the same 1,668-entry local walker inventory:

`c6c22216a95e142280d801bd8c288d789700bd4ae20a1caee2e83f43f7e1e07e`

That local inventory includes ignored local files beyond the 1,632-file Git
candidate. It predates the final README and audit wording update; runtime,
shader, build and test sources were unchanged after validation.

| Check | Result |
| --- | --- |
| `RUST_TEST_THREADS=4 python3 tools/validate.py` | PASS: format, strict all-target Clippy, 1,533 Rust tests, zero failures; 600 ignored across 90 result groups; release build; independent reference pixels, invalid-frame refusal and byte-repeatability |
| Focused native Rust GPU suites | PASS: 69 tests across Gaussian Blur, Fast Box Blur, Fractal Noise, point effects, spatial production rendering and node graphs; two node timing tests excluded |
| `python3 tools/validate_gpu.py` | PASS on Apple M4 / Metal: 164 correctness cases, native examples, cold/warm control/stress benchmarks and a 60.007-second soak; 6,494 frames, zero device errors |
| Local packaging checks | PASS: 22 build/staging tests, 6 distribution metadata tests, 18 GPU-migration runner tests |
| Roto retry oracle | PASS: 2 native MPS tests in the pinned Roto environment, with CPU fallback disabled |
| Worker/transport prerequisites | PASS: source inventory, payload-upgrade rehearsal, native FD canary, Camera/Roto worker tests, Roto broker lifecycle and particle appearance checks |

The first full run under default concurrency had two frame-server helper
timeouts. All 13 transport tests passed in isolation; the complete validation
then passed with four test threads. No production deadline or test expectation
was relaxed. Initial failure evidence is retained locally under ignored
`out/repository-sync-initial-*`; final reports are `out/validation-report.json`,
`out/gpu/validation-report.json` and `out/repository-sync-native-tests.log`.
The retry oracle requires the pinned Torch/MPS environment; system Python does
not supply Torch.

Native UI/gesture acceptance, Windows, notarization, public distribution,
optional model quality and the exhaustive curated GPU-migration suite were not
run for this synchronization. The 69 native checks are a focused subset;
passing them and the historical GPU benchmark suite does not establish every
workflow or new effect as GPU complete. Broader HD/4K acceptance and remaining
production boundaries remain documented in `GPU-MIGRATION-AUDIT.md` and the
feature limitations.
