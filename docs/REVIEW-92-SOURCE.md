# AetherFlow Standalone — Review 92 source preview

**Development source handoff, not a supported Windows binary release.**

This branch follows the published Review 82 source-only development preview. It carries later native renderer, scene, Studio and MCP work, with the same portable-distribution policy. Its private Apple Silicon qualification source inventory was SHA-256 `132539635ca2ae681cf1e66af24d00daaeb01b3dda1050ada4f2f2b1a3ad5cc6`; normal native core `8db9493243778f5fdc7162f3c0bc798281078e7f54625a7d047aa2215c19e6c7` corresponds to the qualified Layout Responsive candidate.

## Windows/NVIDIA contributor handoff

From a normal Windows x86-64 developer PowerShell:

```powershell
git clone https://github.com/danrac/AetherFlow-Standalone.git
cd AetherFlow-Standalone
git switch -c windows/review92 origin/review/92
rustup show
cargo metadata --locked --no-deps --format-version 1
cargo check --locked --target x86_64-pc-windows-msvc --all-targets
cargo build --locked --target x86_64-pc-windows-msvc --bin afs --bin afs-gpu --bin aetherflow-studio --bin afs-mcp
```

This is a separate branch descended from `review/82` (`624c3bbd9689e6e9004fbce90e15ba806b6181c2`). It does not overwrite main, the Review 82 tag, or the existing Windows/NVIDIA contributor branch or pull request. Porting changes from that PR and the published main runtime/updater line should be reconciled explicitly on the contributor branch, rather than force-merging unrelated development snapshots. Record Windows version, NVIDIA driver/device/VRAM, DX12 adapter and first failing build/runtime error. Avoid dependency updates just to bypass initial errors.

## What changed

- Resource-aware large-scene geometry capacity, per-face texture placement, camera framing and native material/rigging controls.
- Scoped native inspection, revision deltas, structural layout, exact approved-preview retrieval and faster editor round trips.
- Native Grid mask/cell controls, world-volume authoring and analytic volume-to-mesh, project organization and adjacent asset folder handling.
- Layout/Fast Preview and depth-aware approximate fog, contact layout AO, independent wireframe, camera/selection controls and responsive moving Layout raster with the exact parked/Final route unchanged.
- CPU/GPU render preparation and bounded scene-work reuse, responsive native Studio layout and graph panels, native timeline organizational tools.

The identified private Apple Silicon build passed native CPU/GPU, Studio interaction, and packaged checks, including full-resolution still-frame parity and a small native production export fixture. This does **not** establish direct dense-scene sequence-export qualification, Windows readiness, or exact pixel parity for the portable public tree. Motion preview is intentionally approximate and not an acceptance/export frame. Physical Final and export remain separate. This handoff stops at the qualified Layout Responsive source line; subsequent unqualified candidates are not included.

## Distribution boundary

The branch contains source, lockfile, build tools, portable fixture tests and required source-level runtime identity manifests. It excludes signed applications, compiled runtime/model binaries or weights, private reference media/projects, signing material, personal profiles, internal diagnostic evidence and private-fixture-only tests. Prior public Review 82 portable model-location handling is preserved through three-way reconciliation; new private-scene tests are omitted while generic native tests remain. Exact public source requires native integration qualification on the target OS.

See [Review 82 source preview](REVIEW-82-SOURCE.md), [Windows development](WINDOWS-DEVELOPMENT.md), and [dependencies](../DEPENDENCIES.md). Obtain optional runtimes through their authorized installation workflow and observe their own licenses; this source handoff makes no new redistribution claim.
