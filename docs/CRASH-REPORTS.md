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

If the app next starts without finding a clean-shutdown marker, it reports an
unexpected exit and offers the folder. This detects that the previous process did
not shut down normally; by itself it cannot distinguish a crash from force-quit,
power loss, or a system restart. Native operating-system crash reports (such as
macOS `.ips` files) are separate and may contain additional details.

Review a report before sharing it. It is intended to contain runtime diagnostics,
not project documents or media, but panic messages and backtraces can include local
file paths or other details from the runtime environment.
