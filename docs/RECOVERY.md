# Recovery checkpoints — local 0.36.0

The app checkpoints unsaved, committed document edits every 30 seconds using one background writer. Preferences → Automatic recovery checkpoints controls this behavior. It does not force an in-progress text field or drawing gesture to commit. The newest 30 seconds and uncommitted drafts can therefore be lost in a crash.

File → Recover Project opens the recovery folder in a file chooser. Check modification times and choose a checkpoint. The current project's unsaved-work prompt still applies. Recovery opens a new unsaved document, suggests `Recovered Project.afp`, and does not adopt either the checkpoint or the original as its save target. Save As explicitly to retain the recovered work. Corrupt checkpoints are rejected without replacing the open document.

Three files rotate per editing session. Process/time/session identifiers prevent different app instances from sharing slots. Each write uses the established atomic native-project writer; an interrupted pre-replacement write leaves the last checkpoint intact. Completed stale workers never replace editor state. Checkpoints remain after normal save/exit so a later mistake does not immediately destroy recovery options.

Recovery retains asset references and approved analysis settings/assets through normal document serialization. It does not duplicate media, fonts, models, or mattes into a separate backup. Deleting or moving those files can still require relinking. Clearing disposable preview caches does not remove checkpoints or their referenced media.

Storage locations:
- macOS: `~/Library/Application Support/AetherFlow/Recovery`
- Windows: `%LOCALAPPDATA%/AetherFlow/Recovery`
- Linux: `$XDG_STATE_HOME/AetherFlow/Recovery`, falling back to `~/.local/state/AetherFlow/Recovery`

The folder admits up to 192 entries before refusing creation of new slots; existing session slots can continue rotating. Concurrent app instances can race this admission check by a small number of entries. No old sessions are silently deleted. Use the system file manager to remove obsolete checkpoints if the folder fills. Each document is bounded by the existing 16 MiB project limit; media are external references.

Validation: `tests/recovery.rs` exercises atomic failure boundaries, independent sessions, three-slot rotation, unchanged original files, source path restoration after purge, malformed input and path identity validation. `recovery_ui.rs` tests unsaved-copy restoration. See `out/prototype/validate-recovery.log` and `gpu-recovery.log` for full checks. A forced process kill during actual desktop interaction and Windows/Linux execution remain NOT RUN; injected storage faults are not a claim of every OS/power-loss scenario.
