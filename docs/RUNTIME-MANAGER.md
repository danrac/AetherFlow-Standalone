# Runtime Manager

Open **Window → Runtime Manager**. The manager uses the original CEP reference's
shared graphite palette, four summary tiles, teal primary actions, uppercase
component groups, and two columns of cards where space permits. Narrow windows
stack cards vertically. Search filters by component name and operation. Folder
bindings, backup settings and technical paths remain in expandable sections.
In-app menus and dialogs share the same palette; the macOS menu bar uses the
system appearance.

The published Mac 1.02.35 release and the Windows 1.02.36 integration candidate
have different enrolled runtimes. See [Windows models](WINDOWS-MODELS.md) for
Windows setup and the supported-action matrix. SAM checkpoint installation is
separate from the Mac MPS or Windows CUDA runtime needed to process it. The Mac
FLUX runtime cannot be used on Windows. Application updates are described in
[application updates](DISTRIBUTION-AND-UPDATES.md).

## Model storage

New installations offer this default without asking the user to find a folder:

| System | Default model folder |
| --- | --- |
| macOS | `~/Library/Application Support/AetherFlow/Models` |
| Windows | `%LOCALAPPDATA%/AetherFlow/Models` |

An isolated development/test profile keeps its Models folder inside that profile.
The folder is created on an explicit install or import/binding action;
opening the manager alone does not write model data. **Change…** selects
another existing folder or drive; **Copy path** copies the displayed location.
Existing explicit locations are retained. Changing a folder does not move existing models or
silently fall back if an external drive is disconnected.

Keeping model files in application support avoids administrator permissions and
lets app updates replace the app without replacing large downloads. Models are
installed separately from GitHub application downloads. No weights are committed
to the repository or included in the new release candidate.

## Downloads and readiness

The first enrolled online checkpoint is **SAM 2.1 Small** (184,416,285 bytes,
Apache 2.0). The app uses the official URL and SHA-256 already pinned in
[`native/roto/model-manifest.json`](../native/roto/model-manifest.json). Installation
runs in the background, verifies the staged file's exact size and digest, publishes
it without overwriting another file, and binds the verified model automatically.
Failed downloads never become the active model; a matching prior download can be
reused. Other architectures and arbitrary checkpoint URLs are unsupported.

The macOS model-free signed Roto helper receives the bound checkpoint over its fixed
bounded binary transport. It verifies the checkpoint again in its private scratch
folder before MPS inference, then removes that temporary copy on job exit. No
weights are written into the signed application bundle. The download remains in
the chosen model library for later jobs.

Model files, an installed runtime, a verified GPU capability and successful
inference are separate states. **Verified files** does not mean inference has
been tested. Runtime absence or disabled components are shown separately.

**FLUX.2 Klein on Apple silicon Mac** has a combined runtime/model installer. It downloads the
model-free frozen runtime and approximately 4.62 GB of pinned upstream model
files, verifies both, binds them and selects FLUX automatically. Its enrolled
runtime requires Apple silicon, macOS 26.2 or later, and at least 10 GiB available
memory for generation. The MFLUX card also supports runtime-only installation.

**Captions** downloads its model-free runtime and the enrolled speech/translation
models directly from their upstream sources. It converts the translation model
locally and binds each completed component. A completed speech component remains
available if translation fails or is cancelled. No development Python setup is
needed. See [automatic model installation](AUTOMATIC-MODEL-INSTALLATION.md) and
[caption downloads](CAPTION-DOWNLOADS.md) for the supported versions and limits.

**Caption upgrades:** the same install action upgrades recognized older managed caption packages automatically. It keeps all currently installed speech/translation operations and verifies the replacement runtime and models together before activation. Cancelling before activation or a failed download leaves the older package usable. Unknown packages, modified files, unexpected entries and links are preserved and refused; choose a fresh library or use the supported managed removal controls for those cases. No unrelated library files are removed.

The Mac catalogs pin separate Developer ID-signed, notarized and stapled runtime
archives, verified again after extraction. The Windows caption runtime uses its
own frozen CPU package and pinned inventory; it does not carry a Mac Developer
ID signature. Windows FLUX/Roto GPU runtime enrollment remains separate. The
published Mac release's checks are recorded in
[1.02.35 qualification](RELEASE-QUALIFICATION-1.02.35.md); newer integration
checks do not rewrite that release's evidence.

The older sections below record historical behavior and validation. Claims of
no network downloads and a mandatory user-selected library describe older builds.

---

# Runtime Manager current model library (2026-12-07)

The unpublished local source now has a visible **Library folder** path with Set
and Browse, grouped component cards, and optional collapsed backup controls.
It reuses per-component bindings, background verification and explicit Image
Generator provider choice. Settings read the prior version without rewriting it;
explicit changes save version 2 with backup and enablement choices.

Choose an existing canonical library directory. New caption installs/repairs,
Roto imports and Bind/Rebind require an available selected library; disconnected
storage is not replaced with an internal model directory. Removing owned installed
data remains a separate supported operation. A path change alone copies nothing.
Enablement controls admission of new supported FLUX, caption and Roto jobs; it is
not a RAM Load/Unload operation and does not cancel an already running job.

**Backups** lets the user choose a separate destination and explicitly start or
cancel a verified staged copy. References outside the library are recorded but
not copied, and symlink targets are not traversed. No automatic backup runs at
startup. Full CPU and Metal validation passed; the signed Runtime Library local app is
staged with an isolated profile. Native interaction remains unverified and the
storage cutover and verified cleanup are complete. See
[model-library management](MODEL-LIBRARY-MANAGEMENT.md) for exact scope and limits.

The selected-root catalog examines at most 128 entries across supported models,
CEP/App Support and imported cache layouts. Detected files are not automatically
installed or inference-qualified; without a selected root the manager asks for
a library rather than scanning an internal model store. Paths and detailed diagnostics stay collapsed; model
presence, verification, qualification and inference are distinct. Caption bindings
retain separate Transcribe/Translate receipt membership. Required GPU Roto uses
the model inside its signed helper; a loose SAM path does not replace that model.
See [Runtime model locations and providers](RUNTIME-MODEL-CATALOG.md) for supported
components, exact qualification evidence, current test-launcher scope and limits.
The current Bounds candidate supports 200,000 backup entries with a 128 MiB
aggregate metadata budget and bounded 64 MiB manifest output. The measured
129,994-entry library fits; a full-size real backup was not performed. Use the
current launcher and evidence in [model-library management](MODEL-LIBRARY-MANAGEMENT.md).
The dated sections below retain their historical scope.

# Runtime Manager layout update

## Per-operation caption components (2026-10-06 source)

Transcribe and Translate have separate Install/Remove actions. A v2 manifest
assigns files to each component or shared ownership; install and removal verify
the managed inventory, file modes, and hashes. Existing v1 full-package roots
remain readable; migration requires verified canonical ownership for every
file. Adding a component also requires the retained and shared files to match
the current manifest. Unknown ownership or incompatible hashes fail closed.
Remove uses the existing verified managed root and does not depend on the
source payload still being present. Removing the last component leaves an
empty managed receipt, so bundled/development fallback does not silently
restore it. Project caption cues are retained; runtime-file removal is not
undoable through document history. Legacy roots may be reported Ready,
but only verified managed components are labeled Installed. Runtime readiness
is a filesystem check, not model-quality validation. The source passed tests
and temp-root job acceptance; native UI interaction was not tested, and this
new source snapshot is not in the earlier staged app below.

If an existing managed caption root is damaged but its normalized receipt
exactly matches the selected/shared subset of the currently verified payload,
the manager offers an asynchronous **Repair** action instead of Install/Remove.
Only expected files and directories may remain; missing or corrupt expected
files can be rebuilt. Unknown entries, links, malformed receipts, or payload
mismatches are refused even on explicit Repair. See
[Language workflows](LANGUAGE-WORKFLOWS.md) for bounded cleanup, archive, and
acceptance limits.

## Grouped caption package lifecycle (historical 1.02.33 local build)

The caption card exposes one **Install** or **Remove** action for the grouped
offline speech-and-translation package. Install copies the opt-in Resources
payload to the private managed support directory and validates the complete
bounded manifest before and after copying. Remove accepts only a verified
managed package; it refuses foreign, malformed, or damaged content. Active
caption jobs block either operation. Install/remove validates exact inventory,
modes, and file hashes against the staged manifest. Readiness remains separate
for Transcribe and Translate and checks required files/permissions only; it
does not establish model provenance, semantic validity, loadability, or
inference quality. The manager does not download models or support independent
component/version installs.

The grouped action is covered by isolated package transaction tests and
synthetic egui tests. A host-authorized temporary-root acceptance installed the
staged package, ran the existing synthetic AIFF transcription and an
English-to-Spanish translation, checked timing/language, and removed the
package. The staged app received only a startup check (PID 87532); the manager
controls were not exercised, so this does not establish native UI acceptance.
See
[Language workflows](LANGUAGE-WORKFLOWS.md) for readiness scope and current
limitations.

## Component cards and availability (0.71)

The standalone **Window → Runtime Manager** now follows the CEP manager's visual grammar: a compact summary strip, searchable component groups, bordered module cards, status colors, and expandable package locations. Search accepts component names and capability terms; cards and actions wrap at narrow window widths.

Availability is computed from the installed worker/package and required model files. **Ready** means the local files needed to run the component were found; **Partial** means some required pieces exist; **Missing** means none of the required pieces were found. This is a file check, not an integrity test or proof of successful inference. Storage remains a sum of known local model files, not RAM/VRAM use.

Only operations supported by the standalone runtime are shown: select a validated generation package, open Captions, import the approved SAM 2.1 package, remove the imported SAM copy only, and stop an already-running Roto worker. Captions and generation workers load per job and exit afterward, so no unload control is presented for them. No bundled runtime or model removal, general-purpose installer, automatic download, arbitrary model import, or fake placeholder action is exposed. CEP custom-model builders, multi-backend workflows, and its broader install/uninstall catalog remain CEP-only.

Automated UI coverage exercises status classification, case-insensitive normalized search, and card layout at narrow and wide viewport sizes. Native screenshot/interaction acceptance remains a separate live-app check.

The 0.70 layout follows the CEP summary/search/component-card structure. Model controls retain their existing behavior. See [Editor refinements](EDITOR-REFINEMENTS-070.md) for reference paths and supported actions.

> 0.68 adds a separate offline speech/English→Spanish component with package paths, model sizes and a Captions entry point. Models load per analysis job; arbitrary language model import/removal is not exposed yet. See [Language workflows](LANGUAGE-WORKFLOWS.md).

# Runtime Manager — Roto baseline

Open **Window → Runtime Manager** or **AetherFlow → Preferences → Runtime Manager**. No layer needs to be selected. The same controls remain reachable in Roto's collapsed Advanced section.

- **Available locally** means the existing runtime executable and selected model file were found. Expand Locations & details to inspect their paths. This status does not verify model integrity or claim that inference succeeded.
- **Runtime process** is Stopped, Running, Busy, Exited, or Status unavailable. Running describes the child process, not measured GPU allocation or model residency. Inspection never starts inference.
- **Import offline model package…** uses the existing approved SAM 2.1 package manifest and validation. It does not accept arbitrary models or download anything. Import runs through the existing Roto job handler and reports errors.
- **Unload model** shuts down the resident Roto worker when idle. Analysis restarts it when needed. Durable/frozen mattes and document data are retained.

This increment centralizes and clarifies existing runtime management. It is not a general plugin/model catalog: alternate backends, per-model memory accounting, version switching and new speech/assistant models remain unimplemented. The existing runtime/model license and packaging records remain authoritative; no new model or dependency is bundled. Frozen matte rendering still needs no model. Native interaction acceptance remains pending.

## Model copies (0.60)

The manager lists imported, bundled and development model copies separately, with disk size and the selected file. This uses the same precedence as analysis: imported copy first, then bundled copies, then the explicit development location. Selection means the file that would be used, not a claim about model residency or integrity. Byte counts are file sizes, not RAM/VRAM usage.

**Remove imported copy** deletes only the known personal SAM checkpoint, after stopping the idle resident worker. Bundled files and saved mattes are retained; the next analysis resolves to a bundled fallback if one exists. If none exists, import is required before analysis. This filesystem action is not document-undoable; reimport restores a personal copy. Symlink/nonregular checkpoints are refused by removal, and a busy worker prevents removal. No development or bundle removal control is offered. Automated tests use isolated files, not the user's installed model.

This remains a single-supported-model manager. No speech, translation or assistant model has been added, and there are no placeholder controls for them.

## Interface reference — 0.66

The installed AetherFlow_CEP source was inspected read-only: `source/html/index.html` Runtime Manager panel and `knowledge-base/architecture/runtime-manager.md`. Standalone adopts its summary-first layout, component grouping, explicit storage/process state and expandable technical details. No CEP source or runtime files were modified. Only supported SAM actions are shown; CEP multi-component installers, custom model builders and readiness claims were not ported as nonfunctional controls. Model storage is the summed size of known checkpoint copies, not the entire runtime or GPU memory.
