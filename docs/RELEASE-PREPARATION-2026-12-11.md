# Release preparation — 2026-12-11

Historical 1.02.34 record. The repository was subsequently made public; see the
[current 1.02.35 qualification record](RELEASE-QUALIFICATION-1.02.35.md) for follow-up work.

This batch prepares the **1.02.34 preview** for separate application and model
delivery. It also synchronizes the local development work since the Dec 9
source audit. Older documents retain their original dated validation; they do
not establish acceptance of this preview.

## GitHub baseline

The active source checkout is `AetherFlow-Standalone`, branch
`agent/core/afs-001-headless`, initially at `fd47cfc`, matching GitHub `main`.
The chat working directory contains diagnostics, not the source repository.
Existing local implementation changes were preserved and included for review.
They cover video generation and One-to-All workers, camera/tracking controls,
preview invalidation, timeline/workspace refinements and scene updates.

GitHub metadata was checked on Dec 11. The repository is **private**. Downloads
therefore require repository access; creating releases does not make them
public. Its published `v0.21.0` alpha includes an ARM64 app ZIP, source/evidence
archive, manifests and checksums. The README's previous claim that no binary
release existed was stale. No repository visibility change is made here.

## Application and model separation

- The model-free application candidate carries the native application, reviewed
  helper/runtime code, effects, documentation and third-party notices.
- Checkpoint weights remain outside both Git and the application release.
  `.gitignore` covers common weight formats and local model/cache directories.
- `tools/generation/one_to_all_core.zip` and `wan_fastmetal_core.zip` are small,
  required source archives used by `include_bytes!`; they contain code and license
  notices, no model weights. Omitting them would break a fresh-clone build.
- Runtime Manager offers a default per-user Models folder and automatic
  verification/binding for its enrolled SAM 2.1 Small download. Other model/runtime
  combinations retain explicit supported import/binding controls.
- The native GPU Roto helper and model download must be accepted together;
  downloaded file integrity alone does not establish usable Roto inference.

## Next model families

| Family | Current preview behavior | Work needed for the same one-click experience |
| --- | --- | --- |
| SAM 2.1 Small | Official verified download, automatic binding, model-free signed MPS helper | Clean-machine artist acceptance and final matte-quality checks |
| FLUX / MFLUX | Connect and verify existing compatible local folders | Versioned model manifest plus a redistributable frozen runtime for each supported platform |
| Speech / translation | Verified local component payload installation when supplied | Separately hosted runtime/model packages and accepted download-to-job integration |
| WAN / One-to-All | Existing qualified local development workflows | Reproducible runtime packages, model manifests, hardware requirements and per-recipe acceptance |

Each future install should present a friendly model name, download size and any
required license choice, retain the selected/default storage location, install
its matching runtime automatically, verify all payloads and bind them as one
transaction. Runtime-only presence must remain distinct from a usable model.
The application installer should never require the user to install Python or
find a model directory manually for an advertised supported workflow.

## Visual reference

The original CEP `docs/aetherflow-runtime-manager.png` and its stylesheet were
inspected read-only. The shared palette is graphite `#17191d`, panel `#23262b`,
card `#2b2f35`, border `#3a4048` and teal `#69c7b6`. Runtime Manager uses the
four summary tiles, category headers and responsive two-column card layout from
that reference. Global in-app menus, dialogs and widgets share the palette;
native macOS menus retain the system appearance.

## Verification and release status

The official network installation acceptance downloaded SAM into a new isolated,
marked profile, verified exact bytes and checksum, selected the default library,
persisted its binding and verified the opened file identity. It passed in 28.08s.
No preexisting local checkpoint was substituted for the download.

The model-free signed helper was then exercised with that downloaded file:
MPS seed inference, seed acceptance, two completed 256×256 temporal selection
frames, and 131,072 response bytes passed. The helper's inherited-descriptor
canary at FD 4096 also passed with the soft descriptor limit lowered to 256.
This establishes external-checkpoint loading and bounded complete model output;
it does not establish final alpha quality or full artist interaction. Reproduce
with `tools/roto/test_broker_helper_macos.py --helper-app PATH --checkpoint PATH`.
Both the helper MPS probe and inference run require CPU fallback disabled.

Current [wide](images/runtime-manager-preview.png) and
[narrow](images/runtime-manager-preview-narrow.png) UI captures render the actual
production Runtime Manager widgets on Metal; see the
[reference and reproduction notes](images/runtime-manager-previews.md). These
are offscreen layout evidence, not live desktop acceptance.

| Check | Result |
| --- | --- |
| `RUST_TEST_THREADS=4 python3 tools/validate.py` | PASS: 1,563 Rust tests, zero failures; 605 ignored across 91 result groups; format, strict Clippy, optimized build, independent reference pixels, invalid-frame refusal and repeatability |
| Final-source strict all-target Clippy and formatting | PASS after the cold signature-timeout and UI text follow-ups |
| Release packaging / distribution metadata / local staging / helper provenance | PASS: 5 / 6 / 22 / 5 checks; rerun after native minimum-OS scanning was added |
| Checkpoint parser / existing broker lifecycle | PASS: 4 independent size/hash/truncation cases and 7 lifecycle cases |
| Official model install | PASS: HTTPS download → digest verification → default-folder creation → persisted binding → verified open-file identity |
| Signed model-free helper | PASS: real MPS capability, complete two-frame external-model output, inherited-FD closure, cancellation after first model output, scratch removal and process-group reaping |
| Runtime Manager layout | PASS: production-widget native Metal captures at 1000px and 360px; focused readiness/search/inspection regressions |
| `python3 tools/validate_gpu.py` | PASS: 164 correctness cases, independent image comparisons, native examples, benchmarks and 60.007-second soak; 3,151 completed frames, zero device errors |
| Exact preview app | PASS: current optimized Studio, 226 effect packages, model-free signed Roto helper, strict deep signature, model-exclusion inventory and native minimum-OS scan |
| Native app launch | Process launch observed with new isolated profile, effects initialization and preferences; no native interaction acceptance |
| Live desktop menus / installation / full artist workflow | NOT VERIFIED: desktop accessibility inspection timed out twice; offscreen captures and backend execution do not substitute for these checks |
| Developer ID / notarization / Windows / clean-machine install | NOT RUN |

CPU validation walker inventory:
`9ccc55aaf1d73ffb118a26836aaaf3c30001b1bc5b40d290a5d68fb95940e522`.
GPU walker inventory:
`63f4936a1f37d446c961fe3d9322e4e5c9b4756ffc1e141ecad0224ed4a055e0`.
These differ only in `docs/BUILDING.md`, `docs/RELEASING.md`, the preview release
notes, and `tools/package_release.py` / `tools/stage_release_preview.py`, which
received the final minimum-OS packaging correction. Rust, native helper, shader
and test sources match between both inventories. Packaging checks were rerun
after that correction. This audit's final evidence wording was added afterward.
The walker also contains ignored local inventory material; it is not the Git
candidate file count.

The final model-free app is staged locally at
`out/release-preview-1.02.34/release-preview-10234-isolated/AetherFlow.app`.
Studio executable SHA-256:
`2d57e00e3750ce00dffb4ec1a4578d37cc46b194570e70a8aeb774f6e559a894`.
Application inventory SHA-256:
`0feb8ee357e80f5609792a0f78de49298465f0e20432f82ad98bfa4832d296e7`.
The app is approximately 683 MiB uncompressed and contains no checkpoint.
The 349 Mach-O leaves require **Apple Silicon macOS 26.0 or later**; testing
used Apple M4 / macOS 26.5.2. This floor comes from the current helper/runtime
builds, not a tested claim that the app runs on older macOS versions.

A bounded source-candidate scan covered 1,677 files with no common private-key,
GitHub-token or AWS-key patterns, oversized files or unexpected symlinks. This
is repository hygiene evidence, not a comprehensive security review. No model
weight files are tracked. Required source ZIPs retain their upstream notices. The imported FastMetal
source retains four upstream whitespace-only/trailing-space lines in `rotary.py`
to preserve exact archive/source byte equality; the authored-file whitespace
check excludes that imported directory and passes.

The source is synchronized through a reviewable GitHub PR. Release tooling creates
a **draft prerelease** tagged `v1.02.34-preview.1` with the model-free app ZIP,
checksums, notes and a manifest bound to the source commit and exact app inventory.
The draft remains unpublished while the installation/trust/artist gates above
remain open.
The preview is not represented as a notarized, publicly available release.
Only an Apple Development identity was available at inspection; Developer ID
signing/notarization and clean-machine artist acceptance remain separate gates.

See [Runtime Manager](RUNTIME-MANAGER.md) for installation behavior and limits,
and [release process](RELEASING.md) for packaging and publication.

## Concurrent authoring boundary

New generator-controls edits appeared in the shared checkout after validation
and during Git staging. Release preparation moved to an isolated worktree on
`agent/releases/1.02.34-preview`. The Studio and workspace files were recovered
from the other task's original preimage and independently matched against the
GPU report's SHA-256 values before inclusion. At isolation, every tracked source file in the
release snapshot matched that validated GPU inventory, except this audit's final
evidence wording. The fresh worktree exposed a staging precondition: the receipt
parent must exist before its containment check. The preview stager now creates
that output directory after payload preflight; packaging/staging checks were
rerun, and release-tooling CI now includes staging and distribution metadata
checks. These follow-ups change packaging/CI only. Newer generator-controls work remains in the original working
checkout and is outside this release's acceptance; it was not overwritten.

The distributable was rebuilt and staged in the isolated worktree. Its staging
source digest, measured before and after staging, is
`0ff6677f3f9b10fb771e8f711667bf865aab79189ea5e23d20ef0e9305c51060`.
The earlier app staged from the shared checkout is not the release asset.

Preview receipts also refresh executable digests after the final outer signature,
so recorded hashes describe signed distributable bytes rather than the earlier
local-stage signature. The release manifest independently inventories every final
file; the app inventory is unchanged by this receipt-only correction.
