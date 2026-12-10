# Crash reports

AetherFlow keeps crash diagnostics on the local machine. Reports are not uploaded or
sent automatically. Open **File → Crash Reports…** to reveal the report folder.

On macOS, reports are stored in `~/Library/Application Support/AetherFlow/Crash Reports`.
Windows uses `%LOCALAPPDATA%/AetherFlow/Crash Reports`; Linux uses
`$XDG_STATE_HOME/AetherFlow/Crash Reports` or `~/.local/state/AetherFlow/Crash Reports`.

Rust panics create a report containing the application version, operating system,
architecture, process ID, timestamp, panic message and location, thread name, and a
backtrace. Reports are size-limited and created with user-only file permissions where
the platform supports them. At most 20 recent reports are retained.

Each app process owns a private, uniquely named session marker containing its
PID, start time, and token. A clean process removes only its own unchanged
marker. At startup, AetherFlow scans bounded sets of strict managed markers and
also checks the legacy `session.active` marker. On Unix, it reports a session
only when the operating system says its PID is absent; live and unknown markers
are preserved. Other platforms currently report liveness as unknown and
preserve markers. A reused PID is conservatively treated as alive because this
check does not establish exact process-birth identity. A proven-dead marker is
removed only after its local report is successfully written and the marker
contents still match. If report writing fails, the marker remains. A stale
marker can mean a crash, force-quit, power loss, or restart; it does not identify
the cause.

The macOS startup notice for a newly detected unexpected exit can offer
**Import Native Report…** for a user-selected `.ips` file. This is a manual
match for that notice's modern, token-bearing session marker, not a general
history browser or automatic system-folder scan. The importer reads at most
2 MiB and requires a first-line metadata object followed by a JSON body. Both
objects must have unique keys. It matches the session PID, process name, app
version, bundle/build identifiers,
and process launch time within 30 seconds of the marker. A capture timestamp
more than one second before the marker is refused to allow for timestamp
rounding; a later capture is expected because a crash can occur during a
session.

On success, AetherFlow writes a private, no-overwrite companion text summary
containing only matched metadata, selected exception/termination fields, and
up to eight faulting-thread frames from the AetherFlow image. Unsymbolicated
frames use image offsets, checked against image size when the report provides
it. It does not copy the raw `.ips`, retain its
incident/device identifiers, or send anything. The summary does not identify
the exact binary or establish crash cause. This feature does not capture every
native crash. Native summaries share the 20-file report retention cap and are
pruned independently, so an orphan summary can remain after its report is
removed.

Review a report before sharing it. It is intended to contain runtime diagnostics,
not project documents or media, but panic messages and backtraces can include local
file paths or other details from the runtime environment.
