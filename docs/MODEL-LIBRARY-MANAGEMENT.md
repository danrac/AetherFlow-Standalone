# Standalone model library management

## Acceptance follow-up — small backups and native launch

The same Bounds executable was subsequently launched through its marked-profile
`.command` from Finder. The user confirmed that **Window → Runtime Manager opens
and responds**. A bounded process sample showed normal UI painting/Metal surface
acquisition and no AX-handler deadlock evidence; this is not a guarantee against
all hangs. Desktop automation returned one partial main-window accessibility
tree but repeated app attachment/screenshot calls timed out or reset their kernel.
Full Runtime Manager control/layout acceptance is therefore still unverified.

The production public backup API passed a separate **24 MiB synthetic** acceptance
run in a new marked profile. Two distinct 4.19 MB publications matched independent
source inventories, file hashes, directory modes, raw relative/external links and
manifest entries; the first publication was retained. A separate 20 MiB job was
cancelled after copying began and left no stage or publication. Source fixtures
were unchanged. The backup driver did not modify the real model library, normal
preferences or current Bounds profile; it used its separate fixture profile.
Native launch/user workspace changes are not claimed unchanged. No full-library
backup was run.

Evidence: `out/local-test/runtime-library-bounds-20261207-review/acceptance-followup.json`
and `backup-acceptance/acceptance-receipt.json` in that review directory. This
follow-up changes documentation/evidence only; application code, model weights,
version, signed app and the earlier CPU/Metal gate scope are unchanged.

## Backup-capacity follow-up — final local test app (2026-12-07)

The current unpublished source and new **Runtime Library Bounds** candidate support
200,000 backup entries, a 128 MiB aggregate metadata budget and a bounded 64 MiB
manifest writer. The measured library has 129,994 entries, metadata accounting
87,954,116 bytes and estimated manifest size 29,000,097 bytes: all fit. Payload
copying remains streamed in 1 MiB chunks; manifest entries are moved instead of
cloned. Ten focused model-library tests pass. No full-size backup was performed.

Final checks passed: **1,491 tests, zero failed, 530 ignored** across 81 groups,
formatting, strict all-target Clippy, release and render/refusal/repeatability;
**164 Metal correctness cases, 6,510 soak frames, zero device errors**, Apple M4,
macOS 26.5.2. The complete 1,256-file maps match at
`149c9b4d0498afe17a3c8ead78a4b27ed30b65da18f80435c9fabd434b7ad4ea`.
These inventories predate final documentation closure; application code did not
change during closure. Reports: `out/local-test/runtime-library-bounds-20261207-review/`.

Use `out/local-test/AetherFlow Studio GPU Runtime Library Bounds 20261207 Test.command` to start
`AetherFlow Studio GPU Runtime Library Bounds 20261207 Test.app` with its separate marked profile.
Version remains 1.02.33; no DMG, release or normal-profile replacement occurred.
Executable SHA-256: `149e68e1e2023c5be1e1159f36e2a46fdb8545ea43328fa47e1d75bc04c89742`.
Code-tree SHA-256: `981619452cd7c0a50acf11acdae86abf4d83065f3c11dd55e788b4726a505ec3`.
Strict deep ad-hoc signatures/provenance passed for the app and Frame/Roto/fresh
Camera helpers; the bundle contains 29 effects and the caption install payload.

Public profile setup qualified FLUX and verified its runtime, reused verified
caption Transcribe/Translate under the library, and selected the byte-verified
HDRI package at `<library>/runtime/hdri-research-20261207`. HDRI remains the
previously accepted 256×128 research model; no new HDRI inference was run.
The Roto capability probe passed `mps:0`, Torch 2.5.1, fallback disabled; it uses
the sealed helper checkpoint, independently of the optional loose SAM reference.
Active profile paths and helper/package symlinks have zero CEP dependency hits.
No new model inference or native app launch was needed for the capacity fix.
**Full native control/layout acceptance and a full-library backup remain
unverified; the later user responsiveness report and small API backups are
recorded above.**

Storage migration/cleanup completed: nine internal roots moved with verified
compatibility links, 34 legacy aliases retargeted directly and eight direct
aliases preserved. The measured internal gain was **50.89 GiB**, leaving
**365.76 GiB free**. Both CEP Git states and user edits were preserved.
See [storage evidence](STORAGE-LOCATIONS.md) for exact scope and exclusions.

## Library and component controls

Open **Window → Runtime Manager**. The visible **Library folder** row accepts an
existing directory through Set/Enter or Browse. The current test profile uses
`/Volumes/FrameFusion_C/AetherFlow-Local-AI`, outside both source checkouts and
signed app bundles. Selecting a path does not copy, install, bind or activate
models. Expand Model locations for explicit binding, verification and provider
selection. Technical paths and diagnostics remain in Details.

Discovery examines at most 128 entries across known models, CEP/App Support and
imported-cache layouts. Empty Hugging Face repository placeholders are omitted.
Detection does not establish model compatibility, licensing or inference quality.
A missing selected drive stays unavailable instead of selecting an internal
store. Without a library the UI asks the user to choose one.

Settings retain `models_root` and read version 1 without rewriting it. Explicit
changes save version 2 with optional backup location and disabled components.
Malformed settings are refused. Enabled means admitting new supported FLUX,
caption and Roto jobs; it does not preload/unload RAM or cancel an existing job.
Existing Cancel/idle-worker controls retain their own meanings.

New caption installs/repairs, Roto imports and Bind/Rebind require an available
selected library. Unbound caption installs resolve to `<library>/captions-runtime`;
existing explicit component bindings are honored until deliberately rebound.
Existing reads and owned-data removal remain compatible. New generation scratch
uses `<library>/.aetherflow/cache/jobs`. Storyboard workers receive the validated
library override; disconnected selected storage is an error.

GPU Roto uses the checkpoint sealed inside its signed helper. Its main card
reports **Signed helper + bundled model: Ready** when the capability check passes.
An unbound loose SAM reference can remain Missing in Details without disabling
that helper. Importing or binding a loose checkpoint does not redirect it.
The helper-owned deployment copy is separate from user-library model data.

## Optional backups

Expand **Backups**, choose a separate existing destination, then explicitly
start a backup. Progress and Cancel run off the UI thread. Startup and path
changes never begin a transfer. No full-size real backup was run for this task.

The implementation refuses overlapping/noncanonical roots, insufficient space
(payload plus a 2 GiB reserve), unknown collisions and changed source/target
identities. It streams SHA-256 with 1 MiB buffers, independently verifies copied
files, rechecks the source and publishes through atomic no-replace rename.
Cancellation is checked between chunks and before publication. Failed/cancelled
jobs clean only their owned staging directory; source files are not deleted.

Latest source bounds are 200,000 entries, 128 MiB accounted metadata,
4 TiB logical file bytes and a 64 MiB serialized manifest. The c46 candidate
retains its earlier 100,000-entry bound.
Directory modes and raw symlink references are preserved. Symlink targets are
not traversed; explicit component bindings outside the library are recorded as
references, not copied. Only `.aetherflow/cache/jobs/**` is excluded; model-bearing
Hugging Face/Torch caches are included. This is a library backup, not a backup of
application/profile settings, external packages or sealed helper deployments.
The currently selected HDRI package was copied and byte-verified into
`<library>/runtime/hdri-research-20261207`, retaining the original; it is included
by a library backup. No new HDRI inference was run.
There is no restore/migration button. Non-Unix backup capacity checks currently
refuse rather than proceeding without a safe query; Windows was not tested.

## CEP reference and independence

CEP was inspected read-only: `html/index.html`, `html/js/main.js`, `jsx/host.jsx`
and `AetherFlow_Assets/bootstrap_runtime.py`. Its grouped cards expose
Install/Reinstall, Mute and Remove. Mute skips full-install components; it does
not unload inference memory. Configuration sets model source/backup roots;
Backup Cache seeds an additive offline installer cache. Standalone reuses its
own bindings/jobs and adopts the compact library/backup controls rather than
importing CEP code. Credential-bearing preferences were excluded from inspection.

Current external relocation progress and exact compatibility boundaries are in
[Storage locations](STORAGE-LOCATIONS.md). Physical copy verification is separate
from inference, native UI acceptance and model licensing.

## Earlier c46 validation and local test app

- Nine model-library fixture tests passed: streaming hashes, copied-byte
  verification, source changes, symlinks/readonly modes, collision refusal,
  cancellation, owned cleanup and capacity/overflow guards. Config, unavailable
  storage, no-internal-write, policy-entry-point and synthetic UI checks also pass.
- Root-aware offline FLUX qualification passed at 128×128 and 512×512 with the
  same exact PNG witnesses as before the root change. The corrected normal-provider
  test passed both jobs, retained versions and save/reopen. No new weights were
  downloaded. These are not HD/4K, character-consistency or native UI benchmarks.
- `RUST_TEST_THREADS=2 python3 tools/validate.py`: 1,490 passed, zero failed,
  530 ignored across 81 groups; formatting, strict all-target Clippy, release and
  render/refusal/repeatability checks passed.
- `python3 tools/validate_gpu.py`: 164 correctness cases and 6,333 soak frames,
  zero device errors, Apple M4 / Metal, macOS 26.5.2, 32 GiB unified memory.
  Complete CPU/Metal maps match: 1,256 files,
  `c46b6ff2e8dbe7d65dcd089dc3a64eb81809efe2d3a6884789e2d799b4b74291`.
  These inventories predate documentation closure; application source stayed frozen.

Evidence: `out/local-test/runtime-library-20261207-review/`. The version-unchanged
app is `out/local-test/AetherFlow Studio GPU Runtime Library 20261207 Test.app`;
use its same-name `.command` launcher to select the marked isolated profile.
Executable SHA-256: `97a9c1f855a0e5913d7b0de21537403bb04475f60bff2f3f96cc08971a295bd4`.
Strict deep ad-hoc signing and helper provenance passed. It contains 29 effects,
Frame/Roto/fresh Camera helpers, the caption payload and four enrolled FLUX sources.
The new profile selects qualified FLUX, verified captions under the library and
the existing accepted 256×128 research HDRI package. The staged Roto capability
probe passed MPS with fallback disabled; no new SAM image inference was run.
The app has not been launched for native acceptance. Normal profiles and older
apps were preserved. See [provider evidence](RUNTIME-MODEL-CATALOG.md).
