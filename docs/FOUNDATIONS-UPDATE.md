# Foundations increment — local 0.35.0

## Artist workflow

- Window → History opens a dockable/collapsible history panel. Click a retained action or the earliest retained state to restore it. Future actions remain available until a new actual edit. History is linear, in memory, and bounded to 64 retained actions; it is not persistent or branching. Exports/files are not undone.
- Pointer edits routed through the normal Studio command handler coalesce across one pointer gesture. Revisions still advance during the drag to invalidate stale workers. Background commits do not participate in the gesture. Existing specialized draft/pen history remains separate until its normal commit.
- Window → Saved Workspaces lets you save, restore, rename, delete, or reset layouts. Up to 16 named local layouts are retained. Layouts include docking, floating content sizes/positions, visibility, collapsed sections, timeline widths, four-view mode and applicable open composition tabs. Restoring a different project's saved tabs filters missing composition IDs. Floating panels are clamped to the current application display bounds. Workspace restoration does not edit the creative document.

## Shared handlers and actual automation boundary

`src/capabilities.rs` provides the shared history operations and session-bound prepare/commit/apply gateway. Studio command application and the CLI bridge use this gateway. Prepared transactions contain private validated commands, are tied to both session identity and revision, and provide a compact changed/removed-layer summary. Committing is one ordinary undoable batch. A stale revision or different project session is refused.

The self-description registry currently covers `history.inspect` and `history.goto` only. It is an initial capability slice, not full application automation coverage. The bridge supports protocol operations `capabilities`, `history`, `historyGoto` (with `expectedRevision` and `index`), plus its prior `prepare`/`commit`/`apply` operations. `prepare` now returns a compact change summary. The bridge still owns a separate Session: these changes do NOT yet make Python control the open desktop editor.

## Validation and remaining work

`tests/history.rs` covers retained navigation, stale revisions/sessions, redo protection, no-op behavior, limits, grouped edits, separate background edits, and atomic prepared transactions. Native UI-module tests cover history discoverability/nonmutation and workspace persistence/clamping. Full regression commands and logs are recorded in the progress report. Native mouse UI, restart-on-another-monitor, Windows and Linux execution are NOT RUN. Platform profile locations have explicit macOS, Windows and XDG paths.

An initial combined check failed because the new headless egui test dropped unapplied texture deltas. The test harness now explicitly clears them; no application checks were weakened. Prior 0.34 baseline passed. This increment does not implement autosave/recovery, expressions, live Python, complete capability schemas, typed scene execution, camera solving, caption pipelines, or assistant inference. Those remain scheduled in `NEXT-VERSION-ROADMAP.md`.
