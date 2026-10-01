# Runtime Manager layout update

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
