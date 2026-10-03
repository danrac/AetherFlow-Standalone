# AetherFlow local implementation status — APP_VERSION 1.02.33

**Audit date:** 2026-10-03
**Local version marker:** `APP_VERSION` = `1.02.33`
**Rust crate version:** `Cargo.toml` = `0.1.0`
**GitHub `main` and tag `v0.21.0`:** `0.21.0` (September 11 baseline)
**GitHub Releases API:** no release object found on 2026-10-03; no binary release verified
**Artifact boundary:** the side-by-side 1.02.33 app/PKG are local, ad-hoc-signed
artifacts last staged 2026-09-30. This audit did not rebuild or install them.

This checkout contains substantial uncommitted application changes beyond the
GitHub source tag and the staged app. They are primary evidence for the local
feature audit, but are **not available from GitHub `main` or tag `v0.21.0`**. For exact paths, current documentation claims, feature status,
validation evidence and limits, see the [2026-10-03 implementation
audit](IMPLEMENTATION-AUDIT-2026-10-03.md).

## Local implementation at a glance

- The timeline remains canonical for layer IDs/order/time and the Node Editor
  has an image-processing DAG plus separate workflow graphs. Supported
  workflow-to-timeline bridge operations include connect/reorder/disconnect,
  source edits and live output refresh. This is not a general typed graph or
  universal bidirectional sync for every node.
- The local source supports bounded multi-camera documents, 2D parenting,
  editable color curves, selected animated effect values, expanded particles
  and bake data, open-path trim/taper, tracking/Roto analysis, captions and
  local runtime/package manager code. General 3D parenting is still absent;
  effect keyframe authoring and tracking/Roto artist acceptance remain partial.
- macOS strict sandbox code exists for enrolled helpers, but arbitrary third
  party native packages are not confined. The existing bundle manifest omits
  Camera and Roto helpers; do not infer they run sandboxed in that artifact.
- Current release status remains development only: not Developer ID signed or
  notarized, no current DMG/install-upgrade acceptance, and no public release.

## Validation performed 2026-10-03

- `git fetch origin --prune` plus `git ls-remote origin HEAD refs/heads/main refs/heads/agent/core/afs-001-headless`: passed. Remote main remains `33bbd50` (2026-09-11); the documentation branch is `bceb438` before this audit update.
- `sh tools/cargo.sh test --offline --locked --all-targets`: passed, exit 0. Studio UI tests: 290 passed, 0 failed, 5 ignored. Library tests: 165 passed, 0 failed, 3 ignored. Integration targets completed without reported failures; their per-target counts are recorded by the command output. Ignored cases require optional native runtimes, generated media, artwork helpers, codecs or real GPU access.
- `sh tools/cargo.sh test --offline --locked --lib`: passed, 165 passed, 0 failed, 3 ignored.
- `python3 tools/validate.py`: failed as a whole at strict Clippy, `clippy::nonminimal_bool` in `src/workflows.rs:1907`. Before Clippy, source inventory, upgrade rehearsal, macOS FD canary, camera worker, Roto worker, Roto broker lifecycle, particle worker and formatting gates passed. The report says GPU, Windows, release and artist acceptance were not run.
- `sh tools/cargo.sh fmt --check`: passed within the fast validator.

## Not verified

This audit did not rebuild, install or launch the local bundle; inspect the UI
visually; run current-branch GPU equivalence/performance; test Windows; or
re-run full-footage camera tracking/Roto. The intermittent crash when editing
connected-layer transforms remains without a matching report or established
cause. Public packaging still requires release signing, notarization and
end-to-end install/update acceptance. The audit matrix describes each feature
and the exact boundary of its test evidence.

Earlier test/build counts in dated status notes describe only their named
source snapshots and must not be reused as current evidence.
