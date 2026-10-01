# Live-editor Python — local 0.37.0

File → Scripts opens the script runner. Select layers in the timeline, choose a trusted `.py` file, and choose Run & Preview. AetherFlow sends a snapshot of the **open editor session** to Python. The proposed changes appear in Edit details. Apply Edit validates the captured session and revision again, then applies one labeled undoable action. Discard changes nothing. Editing, undoing, switching composition, or opening another project can invalidate the proposal; run again against the new state.

Start with bundled `Examples/scripts/rename_selected.py`: it prefixes selected layer names with “Review · ” without duplicating an existing prefix. Select layers before running. Undo reverses the whole batch. This example uses no files, network or third-party packages.

## Python and trust

The Python field accepts an executable path, not a shell command. The default is `python3`; Choose selects an installed interpreter when GUI PATH discovery is insufficient. Run saves that preference locally. Python 3 is optional and currently must be installed separately; the application does not install packages, download runtimes or reuse the Roto model worker. macOS process execution is tested; Windows/Linux execution is NOT RUN.

Run only trusted scripts. Python runs as a child with the application's operating-system permissions. `-I` disables implicit user-site imports; it is **not a sandbox**. Scripts can access files/network and launch children. Stop kills the immediate Python process; descendant processes and external side effects are outside this baseline's cancellation/undo guarantees. This is not suitable for untrusted workflow code. No script runs on project open, workflow import, scrub, render, or startup. No shell interpolation, listening port or automatic execution is added.

## Protocol v1

The script receives one JSON object through standard input, then EOF:

- `version: 1`, `revision` (captured session revision).
- `document`: current validated project snapshot, including stable layer/item/composition IDs. Media remain references; pixels are not sent.
- `selection.layers`: selected layer IDs; `selection.projectItem`: current project item ID when present.
- `compositionId`: active composition, `frame`: integer composition frame index. Use the composition's rational `fps` for seconds; no floating-point frame accumulation.
- `capabilities`: current registry. History metadata is covered; full command/analysis/export metadata remains incomplete and is labeled accordingly.

Standard output must be exactly one JSON object with `version: 1`, `label` (1–120 printable characters), and `commands` (at most 256 existing typed Command values). Unknown fields, invalid commands and invalid resulting documents are rejected. See `PROTOCOL.md` for supported command fields and `CONTRACT.md` for document/time/color conventions. Logs belong on standard error. Runtime errors show up to 4096 diagnostic characters. Successful stderr is not currently displayed.

The worker runs at most 60 seconds, with a 4 MiB input limit and separate 1 MiB stdout/stderr limits. Only one job runs per window. Stop or closing Scripts cancels the pending run and prevents application of its result. Opening a new project does not let an old result modify it. Cancellation cannot undo external Python file writes. Scripts should not launch subprocesses.

The worker cannot mutate the Session. The UI owner uses `scripting::prepare` → shared `capabilities::prepare` → `capabilities::commit_named` with both session and revision guards. Failed batches leave no partial document changes. Normal animation/rendering/storage evaluate the result. The older `afs-bridge` still owns a separate headless session; it is not used to impersonate the live editor.

## Validation and remaining work

`tests/scripting.rs` executes real Python and checks protocol errors, bounded output, cancellation, timeout, atomic validation, stale sessions/revisions, labeled undo/redo, save/reopen and rendered alpha. `scripts_ui.rs` checks application to the Studio's open Session and rejection of stale preview commits. These are automated handler tests, not mouse-based desktop acceptance.

Full checks: `python3 tools/validate.py` and `python3 tools/validate_gpu.py`. Local package: `python3 tools/package_scripting_update.py`. Reports live in `out/prototype/validate-scripting.log`, `gpu-scripting.log` and `scripting-update-validation.json`.

Remaining: native mouse acceptance, packaged optional Python runtime/manager, fuller capability schemas and coverage, selection-edit commands, script discovery folders/search, isolated untrusted execution, extension/custom-node registration and expressions. None are implied by this baseline. No new dependency or redistribution license was introduced; the included Python example is original project code.
