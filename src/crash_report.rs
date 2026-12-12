//! Local crash diagnostics. Reports never include a project document or media.
use std::{
    fs::{self, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

const MARKER: &str = "session.active";
const MANAGED_MARKER_PREFIX: &str = "session-";
const MANAGED_MARKER_SUFFIX: &str = ".active";
const MAX_DETAIL_BYTES: usize = 48 * 1024;
const MAX_REPORTS: usize = 20;
const MAX_MARKER_BYTES: u64 = 4096;
const MAX_MARKERS_TO_SCAN: usize = 64;
const MAX_DIRECTORY_ENTRIES_TO_SCAN: usize = 512;
#[cfg(target_os = "macos")]
const MAX_NATIVE_REPORT_BYTES: u64 = 2 * 1024 * 1024;
#[cfg(target_os = "macos")]
const MAX_LOCAL_REPORT_BYTES: u64 = 64 * 1024;
#[cfg(target_os = "macos")]
const MAX_MARKER_LAUNCH_DELTA_MS: i128 = 30_000;
#[cfg(target_os = "macos")]
const NATIVE_CAPTURE_ROUNDING_MS: i128 = 1_000;
static PANIC_RECORDED: AtomicBool = AtomicBool::new(false);
static NEXT_SESSION_TOKEN: AtomicU64 = AtomicU64::new(0);

pub fn directory() -> Option<PathBuf> {
    if let Some(path) = crate::app_profile::local_test_path("Crash Reports") {
        Some(path)
    } else if cfg!(target_os = "windows") {
        std::env::var_os("LOCALAPPDATA")
            .map(|path| PathBuf::from(path).join("AetherFlow/Crash Reports"))
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|path| {
            PathBuf::from(path).join("Library/Application Support/AetherFlow/Crash Reports")
        })
    } else {
        std::env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|path| PathBuf::from(path).join(".local/state"))
            })
            .map(|path| path.join("AetherFlow/Crash Reports"))
    }
}

pub fn install_panic_hook(root: &Path, app_version: &str) {
    let root = root.to_path_buf();
    let app_version = app_version.to_owned();
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        PANIC_RECORDED.store(true, Ordering::Release);
        let payload = info
            .payload()
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| info.payload().downcast_ref::<String>().map(String::as_str))
            .unwrap_or("non-string panic payload");
        let location = info.location().map_or_else(
            || "unknown".to_owned(),
            |location| {
                format!(
                    "{}:{}:{}",
                    location.file(),
                    location.line(),
                    location.column()
                )
            },
        );
        let detail = format!(
            "Panic: {payload}\nLocation: {location}\nThread: {}\n\nBacktrace:\n{}",
            std::thread::current().name().unwrap_or("unnamed"),
            std::backtrace::Backtrace::force_capture()
        );
        let _ = write_report(&root, "panic", &app_version, &detail);
        previous(info);
    }));
}

pub struct Session {
    marker: PathBuf,
    marker_contents: Vec<u8>,
    pub previous_report: Option<PathBuf>,
}

impl Session {
    pub fn start(root: &Path, app_version: &str) -> io::Result<Self> {
        Self::start_with(root, app_version, process_liveness, write_report)
    }

    fn start_with(
        root: &Path,
        app_version: &str,
        mut liveness: impl FnMut(u32) -> ProcessLiveness,
        report_writer: impl Fn(&Path, &str, &str, &str) -> io::Result<PathBuf>,
    ) -> io::Result<Self> {
        fs::create_dir_all(root)?;
        let previous_report =
            recover_stale_markers(root, app_version, &mut liveness, &report_writer)?;
        prune_reports(root, MAX_REPORTS);
        let (marker, marker_contents) = create_session_marker(root, app_version)?;
        Ok(Self {
            marker,
            marker_contents,
            previous_report,
        })
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if !PANIC_RECORDED.load(Ordering::Acquire) {
            let _ = remove_if_unchanged(&self.marker, &self.marker_contents);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ProcessLiveness {
    #[cfg(any(unix, test))]
    Alive,
    Dead,
    Unknown,
}

fn process_liveness(pid: u32) -> ProcessLiveness {
    #[cfg(unix)]
    {
        use std::os::raw::c_int;
        unsafe extern "C" {
            fn kill(pid: c_int, signal: c_int) -> c_int;
        }
        if pid == 0 || pid > c_int::MAX as u32 {
            return ProcessLiveness::Unknown;
        }
        // Signal zero checks whether this PID exists without sending a signal.
        // A reused PID is conservatively treated as alive; we do not claim to
        // distinguish process-birth identity here.
        if unsafe { kill(pid as c_int, 0) } == 0 {
            return ProcessLiveness::Alive;
        }
        match io::Error::last_os_error().raw_os_error() {
            Some(1) => ProcessLiveness::Alive, // EPERM: present, not signalable
            Some(3) => ProcessLiveness::Dead,  // ESRCH
            _ => ProcessLiveness::Unknown,
        }
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        ProcessLiveness::Unknown
    }
}

fn create_session_marker(root: &Path, app_version: &str) -> io::Result<(PathBuf, Vec<u8>)> {
    let pid = std::process::id();
    let started = now_ms();
    for _ in 0..100 {
        let token =
            now_ns().saturating_add(NEXT_SESSION_TOKEN.fetch_add(1, Ordering::Relaxed) as u128);
        let name = format!("{MANAGED_MARKER_PREFIX}{pid}-{started}-{token}{MANAGED_MARKER_SUFFIX}");
        let marker = root.join(name);
        match create_private(&marker) {
            Ok(mut file) => {
                let contents = format!(
                    "AetherFlow session v1\nversion={}\npid={}\nstarted_unix_ms={}\ntoken={}\nos={}-{}\n",
                    app_version,
                    pid,
                    started,
                    token,
                    std::env::consts::OS,
                    std::env::consts::ARCH
                )
                .into_bytes();
                file.write_all(&contents)?;
                file.sync_all()?;
                return Ok((marker, contents));
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not allocate a unique crash session marker",
    ))
}

fn recover_stale_markers(
    root: &Path,
    app_version: &str,
    liveness: &mut impl FnMut(u32) -> ProcessLiveness,
    report_writer: &impl Fn(&Path, &str, &str, &str) -> io::Result<PathBuf>,
) -> io::Result<Option<PathBuf>> {
    // Always inspect the one legacy path, even if unrelated directory entries
    // exhaust the bounded scan below.
    let mut candidates = vec![root.join(MARKER)];
    let mut managed_count = 0;
    if let Ok(entries) = fs::read_dir(root) {
        for entry in entries.take(MAX_DIRECTORY_ENTRIES_TO_SCAN).flatten() {
            let name = entry.file_name();
            if name == MARKER || parse_managed_marker_name(&name.to_string_lossy()).is_none() {
                continue;
            }
            candidates.push(entry.path());
            managed_count += 1;
            if managed_count == MAX_MARKERS_TO_SCAN {
                break;
            }
        }
    }

    let mut previous_report = None;
    for path in candidates {
        // An unreadable or concurrently changing candidate is unknown. Do not
        // let one orphan marker prevent this process from recording its own
        // session, and never reclaim a marker we could not validate.
        let Some((identity, contents)) = read_marker(&path).ok().flatten() else {
            continue;
        };
        if let Some(name) = path.file_name().and_then(|name| name.to_str()) {
            if name != MARKER {
                let Some((pid, started, token)) = parse_managed_marker_name(name) else {
                    continue;
                };
                if identity.pid != pid
                    || identity.started_ms != started
                    || identity.token != Some(token)
                {
                    continue;
                }
            } else if identity.token.is_some() {
                continue;
            }
        }
        if liveness(identity.pid) != ProcessLiveness::Dead {
            continue;
        }
        let detail = format!(
            "The previous process did not finish its normal shutdown sequence.\n\nPrevious session marker:\n{}\n\nThis can indicate a crash, force-quit, power loss, or system restart. Native operating-system crash details may be available in system diagnostics.",
            String::from_utf8_lossy(&contents)
        );
        let report = report_writer(root, "unexpected-exit", app_version, &detail)?;
        // If identity changed or removal fails, leave the marker untouched.
        // A later startup may produce a duplicate report for that stale marker.
        let _ = remove_if_unchanged(&path, &contents);
        previous_report = Some(report);
    }
    Ok(previous_report)
}

#[derive(Debug)]
struct MarkerIdentity {
    pid: u32,
    started_ms: u128,
    token: Option<u128>,
    #[cfg_attr(
        not(target_os = "macos"),
        expect(dead_code, reason = "Retained for macOS native crash correlation")
    )]
    version: Option<String>,
}

fn read_marker(path: &Path) -> io::Result<Option<(MarkerIdentity, Vec<u8>)>> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_file() => metadata,
        Ok(_) => return Ok(None),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if metadata.len() == 0 || metadata.len() > MAX_MARKER_BYTES {
        return Ok(None);
    }
    let mut contents = Vec::with_capacity(metadata.len() as usize);
    OpenOptions::new()
        .read(true)
        .open(path)?
        .take(MAX_MARKER_BYTES + 1)
        .read_to_end(&mut contents)?;
    if contents.len() as u64 > MAX_MARKER_BYTES {
        return Ok(None);
    }
    Ok(parse_marker_contents(&contents).map(|identity| (identity, contents)))
}

fn parse_marker_contents(contents: &[u8]) -> Option<MarkerIdentity> {
    let text = std::str::from_utf8(contents).ok()?;
    let lines: Vec<_> = text.lines().collect();
    let (pid_index, started_index, token, version) = if lines.first()
        == Some(&"AetherFlow session v1")
    {
        if lines.len() != 6 || !lines[1].starts_with("version=") || !lines[5].starts_with("os=") {
            return None;
        }
        let version = lines[1]
            .strip_prefix("version=")
            .filter(|value| valid_version(value))?;
        let token = lines[4]
            .strip_prefix("token=")
            .and_then(|value| value.parse().ok())?;
        (2, 3, Some(token), Some(version.to_owned()))
    } else if lines
        .first()
        .is_some_and(|line| line.starts_with("AetherFlow "))
    {
        if lines.len() != 4 || !lines[3].starts_with("os=") {
            return None;
        }
        (1, 2, None, None)
    } else {
        return None;
    };
    let pid = lines[pid_index]
        .strip_prefix("pid=")
        .and_then(|value| value.parse::<u32>().ok())
        .filter(|pid| *pid > 0)?;
    let started_ms = lines[started_index]
        .strip_prefix("started_unix_ms=")
        .and_then(|value| value.parse::<u128>().ok())?;
    Some(MarkerIdentity {
        pid,
        started_ms,
        token,
        version,
    })
}

fn valid_version(version: &str) -> bool {
    !version.is_empty()
        && version.len() <= 64
        && version
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_' | b'+'))
}

fn parse_managed_marker_name(name: &str) -> Option<(u32, u128, u128)> {
    let stem = name
        .strip_prefix(MANAGED_MARKER_PREFIX)?
        .strip_suffix(MANAGED_MARKER_SUFFIX)?;
    let mut parts = stem.split('-');
    let pid_text = parts.next()?;
    let pid = pid_text.parse::<u32>().ok().filter(|pid| *pid > 0)?;
    let started_text = parts.next()?;
    let started = started_text.parse::<u128>().ok()?;
    let token_text = parts.next()?;
    let token = token_text.parse::<u128>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    if pid_text != pid.to_string()
        || started_text != started.to_string()
        || token_text != token.to_string()
    {
        return None;
    }
    Some((pid, started, token))
}

fn remove_if_unchanged(path: &Path, expected: &[u8]) -> io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.file_type().is_file() || metadata.len() != expected.len() as u64 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "session marker identity changed",
        ));
    }
    let mut current = Vec::with_capacity(expected.len());
    OpenOptions::new()
        .read(true)
        .open(path)?
        .take(expected.len() as u64 + 1)
        .read_to_end(&mut current)?;
    if current != expected {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "session marker identity changed",
        ));
    }
    fs::remove_file(path)
}

fn write_report(root: &Path, kind: &str, app_version: &str, detail: &str) -> io::Result<PathBuf> {
    fs::create_dir_all(root)?;
    let mut detail = detail.to_owned();
    if detail.len() > MAX_DETAIL_BYTES {
        let mut boundary = MAX_DETAIL_BYTES;
        while !detail.is_char_boundary(boundary) {
            boundary -= 1;
        }
        detail.truncate(boundary);
        detail.push_str("\n[Diagnostic details truncated]\n");
    }
    let report = format!(
        "AetherFlow Crash Report\n=======================\nType: {kind}\nApp version: {app_version}\nOS: {}-{}\nProcess ID: {}\nTimestamp (Unix ms): {}\n\n{detail}\n",
        std::env::consts::OS,
        std::env::consts::ARCH,
        std::process::id(),
        now_ms()
    );
    let stamp = now_ms();
    for suffix in 0..100 {
        let name = if suffix == 0 {
            format!("crash-{stamp}-{}.txt", std::process::id())
        } else {
            format!("crash-{stamp}-{}-{suffix}.txt", std::process::id())
        };
        let path = root.join(name);
        match create_private(&path) {
            Ok(mut file) => {
                file.write_all(report.as_bytes())?;
                file.sync_all()?;
                return Ok(path);
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not allocate a unique crash report filename",
    ))
}

fn create_private(path: &Path) -> io::Result<fs::File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

fn prune_reports(root: &Path, keep: usize) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    let mut reports: Vec<_> = entries
        .filter_map(Result::ok)
        .filter(|entry| {
            entry.file_type().is_ok_and(|kind| kind.is_file())
                && entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| name.starts_with("crash-") && name.ends_with(".txt"))
        })
        .filter_map(|entry| {
            let modified = entry.metadata().ok()?.modified().ok()?;
            Some((modified, entry.path()))
        })
        .collect();
    reports.sort_by_key(|(modified, _)| *modified);
    let remove_count = reports.len().saturating_sub(keep);
    for (_, path) in reports.into_iter().take(remove_count) {
        let _ = fs::remove_file(path);
    }
}

#[cfg(target_os = "macos")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeReportImportError {
    InvalidLocalReport,
    CannotReadSelectedFile,
    InvalidNativeReport,
    NotAMacCrashReport,
    SessionDoesNotMatch,
    SummaryAlreadyExists,
    CannotSaveSummary,
}

#[cfg(target_os = "macos")]
impl std::fmt::Display for NativeReportImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            Self::InvalidLocalReport => "The local unexpected-exit report is unavailable",
            Self::CannotReadSelectedFile => "Could not safely read the selected file",
            Self::InvalidNativeReport => "The selected file is not a supported macOS crash report",
            Self::NotAMacCrashReport => "The selected report is not a macOS application crash",
            Self::SessionDoesNotMatch => "The report does not match this prior session's metadata",
            Self::SummaryAlreadyExists => "A native-report summary already exists for this session",
            Self::CannotSaveSummary => "Could not save the local native-report summary",
        };
        f.write_str(message)
    }
}

/// Match one user-selected macOS `.ips` crash report to the startup notice's
/// local unexpected-exit report. The raw native report is never copied.
#[cfg(target_os = "macos")]
pub fn import_macos_native_report(
    unexpected_exit_report: &Path,
    selected_ips: &Path,
) -> Result<(), NativeReportImportError> {
    let root = directory().ok_or(NativeReportImportError::InvalidLocalReport)?;
    import_macos_native_report_in(&root, unexpected_exit_report, selected_ips)
}

#[cfg(target_os = "macos")]
fn import_macos_native_report_in(
    root: &Path,
    unexpected_exit_report: &Path,
    selected_ips: &Path,
) -> Result<(), NativeReportImportError> {
    let root_metadata =
        fs::symlink_metadata(root).map_err(|_| NativeReportImportError::InvalidLocalReport)?;
    if !root_metadata.file_type().is_dir()
        || unexpected_exit_report.parent() != Some(root)
        || !unexpected_exit_report
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("crash-") && name.ends_with(".txt"))
    {
        return Err(NativeReportImportError::InvalidLocalReport);
    }
    if selected_ips.extension().and_then(|value| value.to_str()) != Some("ips") {
        return Err(NativeReportImportError::InvalidNativeReport);
    }

    let local_report = read_regular_nofollow(unexpected_exit_report, MAX_LOCAL_REPORT_BYTES)
        .map_err(|_| NativeReportImportError::InvalidLocalReport)?;
    let marker = marker_from_unexpected_exit_report(&local_report)
        .ok_or(NativeReportImportError::InvalidLocalReport)?;
    let selected = read_regular_nofollow(selected_ips, MAX_NATIVE_REPORT_BYTES)
        .map_err(|_| NativeReportImportError::CannotReadSelectedFile)?;
    let summary = correlate_ips(&marker, &selected)?;

    let file_name = unexpected_exit_report
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or(NativeReportImportError::InvalidLocalReport)?;
    let destination = unexpected_exit_report.with_file_name(format!(
        "{}.native-match.txt",
        file_name.strip_suffix(".txt").unwrap_or(file_name)
    ));
    write_companion_noreplace(root, &destination, summary.as_bytes())
}

#[cfg(target_os = "macos")]
fn read_regular_nofollow(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    use std::os::unix::fs::OpenOptionsExt;

    let path_metadata = fs::symlink_metadata(path)?;
    if !path_metadata.file_type().is_file() || path_metadata.len() > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid input file",
        ));
    }
    let mut options = OpenOptions::new();
    options
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
    let file = options.open(path)?;
    let metadata = file.metadata()?;
    if !metadata.file_type().is_file() || metadata.len() > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid input file",
        ));
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "input too large",
        ));
    }
    Ok(bytes)
}

#[cfg(target_os = "macos")]
fn marker_from_unexpected_exit_report(report: &[u8]) -> Option<MarkerIdentity> {
    let text = std::str::from_utf8(report).ok()?;
    if !text.starts_with("AetherFlow Crash Report\n")
        || !text.lines().any(|line| line == "Type: unexpected-exit")
    {
        return None;
    }
    let (_, detail) = text.split_once("\n\n")?;
    let (_, marker_and_tail) = detail.split_once("Previous session marker:\n")?;
    let (marker, _) = marker_and_tail.split_once("\n\nThis can indicate")?;
    let identity = parse_marker_contents(marker.trim_end().as_bytes())?;
    if identity.token.is_none() || identity.version.is_none() {
        return None;
    }
    Some(identity)
}

#[cfg(target_os = "macos")]
fn correlate_ips(marker: &MarkerIdentity, bytes: &[u8]) -> Result<String, NativeReportImportError> {
    use serde::de::{self, MapAccess, SeqAccess, Visitor};
    use serde::{Deserialize, Deserializer};
    use serde_json::Value;

    struct UniqueValue(Value);
    impl<'de> Deserialize<'de> for UniqueValue {
        fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
        where
            D: Deserializer<'de>,
        {
            struct UniqueVisitor;
            impl<'de> Visitor<'de> for UniqueVisitor {
                type Value = UniqueValue;

                fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                    formatter.write_str("a JSON value with unique object keys")
                }

                fn visit_bool<E>(self, value: bool) -> Result<Self::Value, E> {
                    Ok(UniqueValue(Value::Bool(value)))
                }
                fn visit_i64<E>(self, value: i64) -> Result<Self::Value, E> {
                    Ok(UniqueValue(Value::from(value)))
                }
                fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E> {
                    Ok(UniqueValue(Value::from(value)))
                }
                fn visit_f64<E>(self, value: f64) -> Result<Self::Value, E>
                where
                    E: de::Error,
                {
                    serde_json::Number::from_f64(value)
                        .map(Value::Number)
                        .map(UniqueValue)
                        .ok_or_else(|| E::custom("non-finite JSON number"))
                }
                fn visit_str<E>(self, value: &str) -> Result<Self::Value, E> {
                    Ok(UniqueValue(Value::String(value.to_owned())))
                }
                fn visit_string<E>(self, value: String) -> Result<Self::Value, E> {
                    Ok(UniqueValue(Value::String(value)))
                }
                fn visit_unit<E>(self) -> Result<Self::Value, E> {
                    Ok(UniqueValue(Value::Null))
                }
                fn visit_seq<A>(self, mut sequence: A) -> Result<Self::Value, A::Error>
                where
                    A: SeqAccess<'de>,
                {
                    let mut values = Vec::new();
                    while let Some(value) = sequence.next_element::<UniqueValue>()? {
                        values.push(value.0);
                    }
                    Ok(UniqueValue(Value::Array(values)))
                }
                fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
                where
                    A: MapAccess<'de>,
                {
                    let mut values = serde_json::Map::new();
                    while let Some(key) = map.next_key::<String>()? {
                        if values.contains_key(&key) {
                            return Err(de::Error::custom("duplicate JSON object key"));
                        }
                        let value = map.next_value::<UniqueValue>()?;
                        values.insert(key, value.0);
                    }
                    Ok(UniqueValue(Value::Object(values)))
                }
            }
            deserializer.deserialize_any(UniqueVisitor)
        }
    }

    let malformed = || NativeReportImportError::InvalidNativeReport;
    if bytes.len() > MAX_NATIVE_REPORT_BYTES as usize {
        return Err(malformed());
    }
    let newline = bytes
        .iter()
        .position(|byte| *byte == b'\n')
        .ok_or_else(malformed)?;
    if newline == 0 || newline > 64 * 1024 {
        return Err(malformed());
    }
    let metadata = serde_json::from_slice::<UniqueValue>(&bytes[..newline])
        .map_err(|_| malformed())?
        .0;
    let body = serde_json::from_slice::<UniqueValue>(&bytes[newline + 1..])
        .map_err(|_| malformed())?
        .0;
    if !metadata.is_object() || !body.is_object() {
        return Err(malformed());
    }
    let metadata_string = |key: &str| metadata.get(key).and_then(Value::as_str);
    if metadata_string("bug_type") != Some("309") {
        return Err(NativeReportImportError::NotAMacCrashReport);
    }
    let expected_bundle = ["org.aetherflow.studio", "org.aetherflow.studio.localtest"];
    let bundle_id = metadata_string("bundleID").ok_or_else(malformed)?;
    let bundle_info = body.get("bundleInfo").ok_or_else(malformed)?;
    let app_version = marker.version.as_deref().ok_or_else(malformed)?;
    let build_version = app_version.replace('.', "");
    let pid = body
        .get("pid")
        .and_then(Value::as_u64)
        .filter(|pid| *pid > 0 && *pid <= u32::MAX as u64)
        .ok_or_else(malformed)? as u32;
    let process_name = body
        .get("procName")
        .and_then(Value::as_str)
        .ok_or_else(malformed)?;
    let launch = body
        .get("procLaunch")
        .and_then(Value::as_str)
        .and_then(parse_apple_timestamp_ms)
        .ok_or_else(malformed)?;
    let start = i128::try_from(marker.started_ms).map_err(|_| malformed())?;
    let launch_delta = start - launch;

    if metadata_string("name") != Some("aetherflow-studio")
        || process_name != "aetherflow-studio"
        || !expected_bundle.contains(&bundle_id)
        || bundle_info
            .get("CFBundleIdentifier")
            .and_then(Value::as_str)
            != Some(bundle_id)
        || bundle_info
            .get("CFBundleShortVersionString")
            .and_then(Value::as_str)
            != Some(app_version)
        || bundle_info.get("CFBundleVersion").and_then(Value::as_str)
            != Some(build_version.as_str())
        || metadata_string("build_version") != Some(build_version.as_str())
        || pid != marker.pid
        || !(0..=MAX_MARKER_LAUNCH_DELTA_MS).contains(&launch_delta)
    {
        return Err(NativeReportImportError::SessionDoesNotMatch);
    }

    let capture_ms = match body.get("captureTime") {
        Some(value) => {
            let capture = value
                .as_str()
                .and_then(parse_apple_timestamp_ms)
                .ok_or_else(malformed)?;
            if capture < start - NATIVE_CAPTURE_ROUNDING_MS {
                return Err(NativeReportImportError::SessionDoesNotMatch);
            }
            Some(capture)
        }
        None => None,
    };
    let exception = body.get("exception");
    let exception_type = exception
        .and_then(|value| value.get("type"))
        .and_then(Value::as_str)
        .filter(|value| safe_native_token(value, 64));
    let signal = exception
        .and_then(|value| value.get("signal"))
        .and_then(Value::as_str)
        .filter(|value| value.starts_with("SIG") && safe_native_token(value, 16));
    let termination = body.get("termination");
    let termination_namespace = termination
        .and_then(|value| value.get("namespace"))
        .and_then(Value::as_str)
        .filter(|value| safe_native_token(value, 32));
    let termination_code = termination
        .and_then(|value| value.get("code"))
        .and_then(Value::as_i64);
    let app_frames = faulting_app_frames(&body);

    let mut summary = String::from(
        "AetherFlow Native Crash Report Match\n====================================\nThis records matching session metadata only; it does not establish crash cause or exact binary identity.\n",
    );
    summary.push_str(&format!(
        "Process: aetherflow-studio\nBundle ID: {bundle_id}\nApp version: {app_version}\nProcess ID: {}\nProcess launch UTC milliseconds: {launch}\nSession marker UTC milliseconds: {}\n",
        marker.pid, marker.started_ms
    ));
    match capture_ms {
        Some(time) => summary.push_str(&format!("Capture time UTC milliseconds: {time}\n")),
        None => summary.push_str("Capture time: not provided by the native report\n"),
    }
    if let Some(value) = exception_type {
        summary.push_str(&format!("Exception type: {value}\n"));
    }
    if let Some(value) = signal {
        summary.push_str(&format!("Signal: {value}\n"));
    }
    if let Some(value) = termination_namespace {
        summary.push_str(&format!("Termination namespace: {value}\n"));
    }
    if let Some(value) = termination_code {
        summary.push_str(&format!("Termination code: {value}\n"));
    }
    if app_frames.is_empty() {
        summary.push_str("AetherFlow stack frames: no app frames available\n");
    } else {
        summary.push_str("AetherFlow stack frames:\n");
        for (symbol, offset) in app_frames {
            if let Some(symbol) = symbol {
                summary.push_str(&format!("  {symbol} + {offset}\n"));
            } else {
                summary.push_str(&format!("  image offset + {offset}\n"));
            }
        }
    }
    Ok(summary)
}

#[cfg(target_os = "macos")]
fn faulting_app_frames(body: &serde_json::Value) -> Vec<(Option<String>, u64)> {
    let threads = body.get("threads").and_then(serde_json::Value::as_array);
    let faulting_thread = body
        .get("faultingThread")
        .and_then(serde_json::Value::as_u64)
        .and_then(|index| usize::try_from(index).ok())
        .or_else(|| {
            let threads = threads?;
            let mut triggered = threads.iter().enumerate().filter(|(_, thread)| {
                thread.get("triggered").and_then(serde_json::Value::as_bool) == Some(true)
            });
            let found = triggered.next()?.0;
            triggered.next().is_none().then_some(found)
        });
    let Some(thread) = faulting_thread.and_then(|index| threads?.get(index)) else {
        return Vec::new();
    };
    let Some(used_images) = body.get("usedImages").and_then(serde_json::Value::as_array) else {
        return Vec::new();
    };
    let Some(frames) = thread.get("frames").and_then(serde_json::Value::as_array) else {
        return Vec::new();
    };
    frames
        .iter()
        .filter_map(|frame| {
            let image = frame
                .get("imageIndex")
                .and_then(serde_json::Value::as_u64)
                .and_then(|index| usize::try_from(index).ok())
                .and_then(|index| used_images.get(index))?;
            if image.get("name").and_then(serde_json::Value::as_str) != Some("aetherflow-studio") {
                return None;
            }
            let image_offset = frame.get("imageOffset").and_then(serde_json::Value::as_u64);
            let image_size = image.get("size").and_then(serde_json::Value::as_u64);
            if image_offset
                .zip(image_size)
                .is_some_and(|(offset, size)| offset >= size)
            {
                return None;
            }
            let bounded_image_offset =
                image_offset.filter(|offset| image_size.is_none_or(|size| *offset < size));
            let symbol_offset = frame
                .get("symbol")
                .and_then(serde_json::Value::as_str)
                .filter(|value| safe_native_symbol(value))
                .and_then(|symbol| {
                    let offset = frame
                        .get("symbolLocation")
                        .and_then(serde_json::Value::as_u64)?;
                    let within_image = image_size.is_none_or(|size| offset < size);
                    let within_frame =
                        image_offset.is_none_or(|image_offset| offset <= image_offset);
                    (within_image && within_frame).then(|| (Some(symbol.to_owned()), offset))
                });
            symbol_offset.or_else(|| bounded_image_offset.map(|offset| (None, offset)))
        })
        .take(8)
        .collect()
}

#[cfg(target_os = "macos")]
fn safe_native_symbol(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 160
        && value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || matches!(byte, b'_' | b'$' | b':' | b'<' | b'>' | b'.' | b'-')
        })
}

#[cfg(target_os = "macos")]
fn safe_native_token(value: &str, max_len: usize) -> bool {
    !value.is_empty()
        && value.len() <= max_len
        && value
            .bytes()
            .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_')
}

#[cfg(target_os = "macos")]
fn parse_apple_timestamp_ms(text: &str) -> Option<i128> {
    let mut parts = text.split(' ');
    let date = parts.next()?;
    let time = parts.next()?;
    let offset = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    let mut date_parts = date.split('-');
    let year = parse_fixed(date_parts.next()?, 4)?;
    let month = parse_fixed(date_parts.next()?, 2)?;
    let day = parse_fixed(date_parts.next()?, 2)?;
    if date_parts.next().is_some() || year < 1 || !(1..=12).contains(&month) {
        return None;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let month_days = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    if day == 0 || day > month_days[(month - 1) as usize] {
        return None;
    }

    let (clock, fraction) = time
        .split_once('.')
        .map_or((time, None), |(clock, fraction)| (clock, Some(fraction)));
    let mut clock_parts = clock.split(':');
    let hour = parse_fixed(clock_parts.next()?, 2)?;
    let minute = parse_fixed(clock_parts.next()?, 2)?;
    let second = parse_fixed(clock_parts.next()?, 2)?;
    if clock_parts.next().is_some() || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let millis = if let Some(fraction) = fraction {
        if fraction.is_empty()
            || fraction.len() > 9
            || !fraction.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        let mut padded = fraction.to_owned();
        padded.extend(std::iter::repeat_n(
            '0',
            3usize.saturating_sub(padded.len()),
        ));
        padded[..3].parse::<i128>().ok()?
    } else {
        0
    };

    if offset.len() != 5 || !offset.is_ascii() || !matches!(offset.as_bytes()[0], b'+' | b'-') {
        return None;
    }
    let offset_hour = parse_fixed(&offset[1..3], 2)?;
    let offset_minute = parse_fixed(&offset[3..5], 2)?;
    if offset_hour > 14 || offset_minute > 59 || (offset_hour == 14 && offset_minute != 0) {
        return None;
    }
    let offset_minutes =
        (offset_hour * 60 + offset_minute) * if offset.as_bytes()[0] == b'+' { 1 } else { -1 };

    let adjusted_year = year - i128::from(month <= 2);
    let era = adjusted_year.div_euclid(400);
    let year_of_era = adjusted_year - era * 400;
    let adjusted_month = month + if month > 2 { -3 } else { 9 };
    let day_of_year = (153 * adjusted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    let seconds = days * 86_400 + hour * 3_600 + minute * 60 + second - offset_minutes * 60;
    Some(seconds * 1_000 + millis)
}

#[cfg(target_os = "macos")]
fn parse_fixed(text: &str, length: usize) -> Option<i128> {
    if text.len() != length || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

#[cfg(target_os = "macos")]
fn write_companion_noreplace(
    root: &Path,
    destination: &Path,
    contents: &[u8],
) -> Result<(), NativeReportImportError> {
    use std::sync::atomic::Ordering;

    if destination.parent() != Some(root) || contents.len() > 16 * 1024 {
        return Err(NativeReportImportError::CannotSaveSummary);
    }
    let mut staged = None;
    for attempt in 0..100 {
        let nonce = NEXT_SESSION_TOKEN.fetch_add(1, Ordering::Relaxed);
        let path = root.join(format!(
            ".native-match-{}-{}-{attempt}-{nonce}.pending",
            std::process::id(),
            now_ns()
        ));
        match create_private(&path) {
            Ok(mut file) => {
                if file
                    .write_all(contents)
                    .and_then(|_| file.sync_all())
                    .is_err()
                {
                    let _ = fs::remove_file(&path);
                    return Err(NativeReportImportError::CannotSaveSummary);
                }
                staged = Some(path);
                break;
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(_) => return Err(NativeReportImportError::CannotSaveSummary),
        }
    }
    let staged = staged.ok_or(NativeReportImportError::CannotSaveSummary)?;
    let result = match fs::hard_link(&staged, destination) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            Err(NativeReportImportError::SummaryAlreadyExists)
        }
        Err(_) => Err(NativeReportImportError::CannotSaveSummary),
    };
    let _ = fs::remove_file(staged);
    result
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

fn now_ns() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);

    fn temp() -> PathBuf {
        std::env::temp_dir().join(format!(
            "aetherflow-crash-report-test-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed)
        ))
    }

    #[test]
    fn clean_sessions_own_distinct_markers_and_drop_only_their_own() {
        let root = temp();
        let first = Session::start_with(
            &root,
            "test-version",
            |_| ProcessLiveness::Alive,
            write_report,
        )
        .unwrap();
        let second = Session::start_with(
            &root,
            "test-version",
            |_| ProcessLiveness::Alive,
            write_report,
        )
        .unwrap();
        assert_ne!(first.marker, second.marker);
        assert!(first.marker.exists());
        assert!(second.marker.exists());
        assert!(first.previous_report.is_none());
        assert!(second.previous_report.is_none());
        let first_marker = first.marker.clone();
        let second_marker = second.marker.clone();
        drop(first);
        assert!(!first_marker.exists());
        assert!(second_marker.exists());
        drop(second);
        assert!(!second_marker.exists());
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn stale_session_creates_local_report_and_starts_a_fresh_marker() {
        let root = temp();
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join(MARKER),
            "AetherFlow 1.0\npid=987654\nstarted_unix_ms=1\nos=macos-aarch64\n",
        )
        .unwrap();
        let session = Session::start_with(
            &root,
            "1.2.3",
            |pid| {
                if pid == 987654 {
                    ProcessLiveness::Dead
                } else {
                    ProcessLiveness::Alive
                }
            },
            write_report,
        )
        .unwrap();
        let report = session.previous_report.as_ref().unwrap();
        let text = fs::read_to_string(report).unwrap();
        assert!(text.contains("Type: unexpected-exit"));
        assert!(text.contains("pid=987654"));
        assert!(text.contains("force-quit"));
        assert!(!root.join(MARKER).exists());
        drop(session);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn legacy_marker_is_preserved_when_live_unknown_or_malformed() {
        let valid = "AetherFlow 1.0\npid=987654\nstarted_unix_ms=1\nos=macos-aarch64\n";
        for liveness in [ProcessLiveness::Alive, ProcessLiveness::Unknown] {
            let root = temp();
            fs::create_dir_all(&root).unwrap();
            let legacy = root.join(MARKER);
            fs::write(&legacy, valid).unwrap();
            let session = Session::start_with(&root, "new", |_| liveness, write_report).unwrap();
            assert!(session.previous_report.is_none());
            assert_eq!(fs::read_to_string(&legacy).unwrap(), valid);
            drop(session);
            assert_eq!(fs::read_to_string(&legacy).unwrap(), valid);
            fs::remove_dir_all(&root).unwrap();
        }

        let root = temp();
        fs::create_dir_all(&root).unwrap();
        let legacy = root.join(MARKER);
        fs::write(&legacy, "old malformed marker").unwrap();
        let session =
            Session::start_with(&root, "new", |_| ProcessLiveness::Dead, write_report).unwrap();
        assert!(session.previous_report.is_none());
        assert_eq!(fs::read_to_string(&legacy).unwrap(), "old malformed marker");
        drop(session);
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn legacy_symlink_marker_is_preserved() {
        use std::os::unix::fs::symlink;

        let root = temp();
        fs::create_dir_all(&root).unwrap();
        let target = root.join("user-file.txt");
        let valid = "AetherFlow 1.0\npid=987654\nstarted_unix_ms=1\nos=macos-aarch64\n";
        fs::write(&target, valid).unwrap();
        let legacy = root.join(MARKER);
        symlink(&target, &legacy).unwrap();
        let session =
            Session::start_with(&root, "new", |_| ProcessLiveness::Dead, write_report).unwrap();
        assert!(session.previous_report.is_none());
        assert!(fs::symlink_metadata(&legacy)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(fs::read_to_string(&target).unwrap(), valid);
        drop(session);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn stale_marker_is_reported_without_touching_live_sibling() {
        let root = temp();
        fs::create_dir_all(&root).unwrap();
        let current_pid = std::process::id();
        let stale_pid = current_pid.saturating_add(100_000);
        let stale = root.join(format!("session-{stale_pid}-1-9.active"));
        fs::write(&stale, managed_marker_contents(stale_pid, 1, 9)).unwrap();
        let live = root.join(format!("session-{current_pid}-2-10.active"));
        fs::write(&live, managed_marker_contents(current_pid, 2, 10)).unwrap();
        let session = Session::start_with(
            &root,
            "new",
            |pid| {
                if pid == stale_pid {
                    ProcessLiveness::Dead
                } else {
                    ProcessLiveness::Alive
                }
            },
            write_report,
        )
        .unwrap();
        assert!(session.previous_report.is_some());
        assert!(!stale.exists());
        assert!(live.exists());
        drop(session);
        assert!(live.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn unknown_and_malformed_markers_are_preserved_without_reporting() {
        let root = temp();
        fs::create_dir_all(&root).unwrap();
        let unknown = root.join("session-987654-1-9.active");
        let malformed = root.join("session-987653-1-8.active");
        fs::write(&unknown, managed_marker_contents(987654, 1, 9)).unwrap();
        fs::write(&malformed, "not a session marker").unwrap();
        let session =
            Session::start_with(&root, "new", |_| ProcessLiveness::Unknown, write_report).unwrap();
        assert!(session.previous_report.is_none());
        assert!(unknown.exists());
        assert!(malformed.exists());
        drop(session);
        assert!(unknown.exists());
        assert!(malformed.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn failed_report_preserves_stale_marker_and_does_not_start_session() {
        let root = temp();
        fs::create_dir_all(&root).unwrap();
        let stale = root.join("session-987654-1-9.active");
        let contents = managed_marker_contents(987654, 1, 9);
        fs::write(&stale, &contents).unwrap();
        let result = Session::start_with(
            &root,
            "new",
            |_| ProcessLiveness::Dead,
            |_, _, _, _| Err(io::Error::other("report storage unavailable")),
        );
        assert!(result.is_err());
        assert_eq!(fs::read(&stale).unwrap(), contents.as_bytes());
        assert_eq!(managed_markers(&root), vec![stale.clone()]);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn changed_marker_identity_is_not_removed_after_reporting() {
        let root = temp();
        fs::create_dir_all(&root).unwrap();
        let changed = root.join("session-987654-1-9.active");
        fs::write(&changed, managed_marker_contents(987654, 1, 9)).unwrap();
        let session = Session::start_with(
            &root,
            "new",
            |_| ProcessLiveness::Dead,
            |root: &Path, kind: &str, version: &str, detail: &str| {
                fs::write(&changed, b"replacement content").unwrap();
                write_report(root, kind, version, detail)
            },
        )
        .unwrap();
        assert!(session.previous_report.is_some());
        assert_eq!(fs::read(&changed).unwrap(), b"replacement content");
        drop(session);
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_managed_marker_is_preserved() {
        use std::os::unix::fs::symlink;

        let root = temp();
        fs::create_dir_all(&root).unwrap();
        let target = root.join("user-file.txt");
        fs::write(&target, "preserve this file").unwrap();
        let marker = root.join("session-987654-1-9.active");
        symlink(&target, &marker).unwrap();
        let session =
            Session::start_with(&root, "new", |_| ProcessLiveness::Dead, write_report).unwrap();
        assert!(session.previous_report.is_none());
        assert!(fs::symlink_metadata(&marker)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(fs::read_to_string(&target).unwrap(), "preserve this file");
        drop(session);
        fs::remove_dir_all(root).unwrap();
    }

    fn managed_marker_contents(pid: u32, started: u128, token: u128) -> String {
        format!(
            "AetherFlow session v1\nversion=test\npid={pid}\nstarted_unix_ms={started}\ntoken={token}\nos=test-test\n"
        )
    }

    fn managed_markers(root: &Path) -> Vec<PathBuf> {
        fs::read_dir(root)
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| parse_managed_marker_name(name).is_some())
            })
            .collect()
    }

    #[test]
    fn report_has_runtime_metadata_is_bounded_and_created_private() {
        let root = temp();
        let path =
            write_report(&root, "panic", "1.2.3", &"x".repeat(MAX_DETAIL_BYTES + 10)).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("Type: panic"));
        assert!(text.contains("App version: 1.2.3"));
        assert!(text.contains("OS:"));
        assert!(text.contains("Diagnostic details truncated"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn startup_prunes_old_reports_to_the_retention_limit() {
        let root = temp();
        fs::create_dir_all(&root).unwrap();
        for index in 0..(MAX_REPORTS + 5) {
            fs::write(root.join(format!("crash-old-{index}.txt")), "old report").unwrap();
        }
        let session = Session::start(&root, "test-version").unwrap();
        assert_eq!(
            fs::read_dir(&root)
                .unwrap()
                .filter_map(Result::ok)
                .filter(|entry| entry.file_name().to_string_lossy().starts_with("crash-"))
                .count(),
            MAX_REPORTS
        );
        drop(session);
        fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(all(test, target_os = "macos"))]
mod native_report_tests {
    use super::*;
    use serde_json::{json, Value};

    static NEXT_FIXTURE_ID: AtomicU64 = AtomicU64::new(0);

    const LAUNCH: &str = "2026-10-05 11:59:59.500 -0700";
    const START: &str = "2026-10-05 12:00:05.000 -0700";
    const CAPTURE: &str = "2026-10-05 12:01:00.123 -0700";
    const PID: u32 = 49231;

    fn fixture_root() -> PathBuf {
        for _ in 0..100 {
            let root = std::env::temp_dir().join(format!(
                "aetherflow-native-report-test-{}-{}",
                std::process::id(),
                NEXT_FIXTURE_ID.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&root) {
                Ok(()) => return root,
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("could not create isolated native report fixture: {error}"),
            }
        }
        panic!("could not allocate a unique native report fixture directory")
    }

    fn marker_text() -> String {
        format!(
            "AetherFlow session v1\nversion=1.02.33\npid={PID}\nstarted_unix_ms={}\ntoken=123456789\nos=macos-aarch64\n",
            parse_apple_timestamp_ms(START).unwrap()
        )
    }

    fn unexpected_exit_report(root: &Path, marker: &str) -> PathBuf {
        write_report(
            root,
            "unexpected-exit",
            "1.02.33",
            &format!(
                "The previous process did not finish its normal shutdown sequence.\n\nPrevious session marker:\n{marker}\n\nThis can indicate a crash, force-quit, power loss, or system restart."
            ),
        )
        .unwrap()
    }

    fn native_objects() -> (Value, Value) {
        (
            json!({
                "name": "aetherflow-studio",
                "bug_type": "309",
                "bundleID": "org.aetherflow.studio.localtest",
                "build_version": "10233",
                "incident_id": "PRIVATE-INCIDENT-ID"
            }),
            json!({
                "procName": "aetherflow-studio",
                "pid": PID,
                "procLaunch": LAUNCH,
                "captureTime": CAPTURE,
                "bundleInfo": {
                    "CFBundleIdentifier": "org.aetherflow.studio.localtest",
                    "CFBundleShortVersionString": "1.02.33",
                    "CFBundleVersion": "10233"
                },
                "exception": {
                    "type": "EXC_BAD_ACCESS",
                    "signal": "SIGSEGV",
                    "messages": ["/Users/private/Project.afp"]
                },
                "termination": {
                    "namespace": "SIGNAL",
                    "code": 11,
                    "indicator": "private path /Users/private/Project.afp"
                },
                "faultingThread": 0,
                "threads": [{
                    "frames": [
                        {"imageIndex": 1, "symbol": "foreign::frame", "symbolLocation": 10},
                        {"imageIndex": 0, "symbol": "aetherflow_studio::render::frame", "symbolLocation": 42},
                        {"imageIndex": 0, "symbol": "bad/path", "symbolLocation": 77}
                    ]
                }],
                "usedImages": [
                    {"name": "aetherflow-studio", "path": "/Users/private/AetherFlow.app"},
                    {"name": "Other.framework", "path": "/System/Other.framework"}
                ],
                "crashReporterKey": "PRIVATE-DEVICE-KEY",
                "asi": ["private user data"]
            }),
        )
    }

    fn ips_text(metadata: &Value, body: &Value) -> Vec<u8> {
        format!("{}\n{}\n", metadata, body).into_bytes()
    }

    fn write_ips(root: &Path, contents: &[u8]) -> PathBuf {
        let path = root.join("selected.ips");
        fs::write(&path, contents).unwrap();
        path
    }

    #[test]
    fn selected_native_report_writes_only_a_sanitized_metadata_and_app_frame_summary() {
        let root = fixture_root();
        let report = unexpected_exit_report(&root, &marker_text());
        let original_report = fs::read(&report).unwrap();
        let (metadata, body) = native_objects();
        let ips = write_ips(&root, &ips_text(&metadata, &body));

        import_macos_native_report_in(&root, &report, &ips).unwrap();

        let companion = report.with_file_name(format!(
            "{}.native-match.txt",
            report
                .file_name()
                .unwrap()
                .to_string_lossy()
                .strip_suffix(".txt")
                .unwrap()
        ));
        let summary = fs::read_to_string(companion).unwrap();
        assert!(summary.contains("matching session metadata only"));
        assert!(summary.contains("App version: 1.02.33"));
        assert!(summary.contains("Exception type: EXC_BAD_ACCESS"));
        assert!(summary.contains("Signal: SIGSEGV"));
        assert!(summary.contains("Termination namespace: SIGNAL"));
        assert!(summary.contains("Termination code: 11"));
        assert!(summary.contains("aetherflow_studio::render::frame + 42"));
        for private in [
            "PRIVATE-INCIDENT-ID",
            "PRIVATE-DEVICE-KEY",
            "/Users/private",
            "foreign::frame",
            "bad/path",
            "private user data",
            "messages",
            "indicator",
        ] {
            assert!(!summary.contains(private), "summary leaked {private}");
        }
        assert_eq!(fs::read(report).unwrap(), original_report);
        assert_eq!(fs::read_dir(&root).unwrap().count(), 3);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn native_report_requires_exact_identity_and_start_window() {
        let mut invalid = Vec::new();
        for (name, mutate) in [
            ("pid", 0),
            ("bundle", 1),
            ("build", 2),
            ("launch", 3),
            ("capture", 4),
            ("bug-type", 5),
        ] {
            let root = fixture_root();
            let report = unexpected_exit_report(&root, &marker_text());
            let (mut metadata, mut body) = native_objects();
            match mutate {
                0 => body["pid"] = json!(PID + 1),
                1 => metadata["bundleID"] = json!("org.other.studio"),
                2 => body["bundleInfo"]["CFBundleVersion"] = json!("10234"),
                3 => body["procLaunch"] = json!("2026-10-05 11:59:20.000 -0700"),
                4 => body["captureTime"] = json!("2026-10-05 12:00:03.000 -0700"),
                5 => metadata["bug_type"] = json!("288"),
                _ => unreachable!(),
            }
            let ips = write_ips(&root, &ips_text(&metadata, &body));
            let error = import_macos_native_report_in(&root, &report, &ips).unwrap_err();
            invalid.push((name, error));
            assert_eq!(fs::read_dir(&root).unwrap().count(), 2);
            fs::remove_dir_all(root).unwrap();
        }
        assert_eq!(invalid[0].1, NativeReportImportError::SessionDoesNotMatch);
        assert_eq!(invalid[1].1, NativeReportImportError::SessionDoesNotMatch);
        assert_eq!(invalid[2].1, NativeReportImportError::SessionDoesNotMatch);
        assert_eq!(invalid[3].1, NativeReportImportError::SessionDoesNotMatch);
        assert_eq!(invalid[4].1, NativeReportImportError::SessionDoesNotMatch);
        assert_eq!(invalid[5].1, NativeReportImportError::NotAMacCrashReport);
    }

    #[test]
    fn native_import_refuses_legacy_marker_and_duplicate_json_keys() {
        let root = fixture_root();
        let legacy =
            "AetherFlow 1.02.33\npid=49231\nstarted_unix_ms=1791226805000\nos=macos-aarch64\n";
        let report = unexpected_exit_report(&root, legacy);
        let (metadata, body) = native_objects();
        let ips = write_ips(&root, &ips_text(&metadata, &body));
        assert_eq!(
            import_macos_native_report_in(&root, &report, &ips).unwrap_err(),
            NativeReportImportError::InvalidLocalReport
        );
        fs::remove_dir_all(root).unwrap();

        let root = fixture_root();
        let report = unexpected_exit_report(&root, &marker_text());
        let body = body.to_string();
        let duplicate_metadata = format!(
            "{{\"name\":\"aetherflow-studio\",\"name\":\"aetherflow-studio\",\"bug_type\":\"309\",\"bundleID\":\"org.aetherflow.studio.localtest\",\"build_version\":\"10233\"}}\n{body}"
        );
        let ips = write_ips(&root, duplicate_metadata.as_bytes());
        assert_eq!(
            import_macos_native_report_in(&root, &report, &ips).unwrap_err(),
            NativeReportImportError::InvalidNativeReport
        );
        let body_duplicate_pid = body.replacen("\"pid\":49231", "\"pid\":49231,\"pid\":49231", 1);
        let duplicate_body = format!("{}\n{}", metadata, body_duplicate_pid);
        fs::write(&ips, duplicate_body).unwrap();
        assert_eq!(
            import_macos_native_report_in(&root, &report, &ips).unwrap_err(),
            NativeReportImportError::InvalidNativeReport
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn native_summary_keeps_bounded_offsets_for_unsymbolicated_app_frames() {
        let body = json!({
            "faultingThread": 0,
            "threads": [{
                "frames": [
                    {"imageIndex": 0, "imageOffset": 13},
                    {"imageIndex": 0, "symbol": "private/path", "imageOffset": 27},
                    {"imageIndex": 0, "symbol": "safe::symbol", "symbolLocation": 5, "imageOffset": 50},
                    {"imageIndex": 0, "symbol": "bad::location", "symbolLocation": 101, "imageOffset": 50},
                    {"imageIndex": 0, "symbol": "past::image", "symbolLocation": 101},
                    {"imageIndex": 0, "symbol": "out_of_bounds", "symbolLocation": 1, "imageOffset": 101},
                    {"imageIndex": 1, "imageOffset": 42}
                ]
            }],
            "usedImages": [
                {"name": "aetherflow-studio", "size": 100},
                {"name": "Other.framework", "size": 100}
            ]
        });

        assert_eq!(
            faulting_app_frames(&body),
            vec![
                (None, 13),
                (None, 27),
                (Some("safe::symbol".into()), 5),
                (None, 50),
            ]
        );
    }

    #[test]
    fn selected_native_report_is_bounded_nonsymlink_and_never_overwrites_companion() {
        let root = fixture_root();
        let report = unexpected_exit_report(&root, &marker_text());
        let (metadata, body) = native_objects();
        let bytes = ips_text(&metadata, &body);
        let ips = write_ips(&root, &bytes);
        import_macos_native_report_in(&root, &report, &ips).unwrap();
        let companion = report.with_file_name(format!(
            "{}.native-match.txt",
            report
                .file_name()
                .unwrap()
                .to_string_lossy()
                .strip_suffix(".txt")
                .unwrap()
        ));
        let before = fs::read(&companion).unwrap();
        assert_eq!(
            import_macos_native_report_in(&root, &report, &ips).unwrap_err(),
            NativeReportImportError::SummaryAlreadyExists
        );
        assert_eq!(fs::read(&companion).unwrap(), before);

        let too_large = root.join("too-large.ips");
        fs::write(&too_large, vec![b'x'; MAX_NATIVE_REPORT_BYTES as usize + 1]).unwrap();
        assert_eq!(
            read_regular_nofollow(&too_large, MAX_NATIVE_REPORT_BYTES)
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidData
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let link = root.join("selected-link.ips");
            symlink(&ips, &link).unwrap();
            assert!(read_regular_nofollow(&link, MAX_NATIVE_REPORT_BYTES).is_err());
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn apple_timestamp_parser_checks_calendar_offset_and_launch_window() {
        let launch = parse_apple_timestamp_ms("2024-02-29 23:59:59.25 -0800").unwrap();
        assert_eq!(
            parse_apple_timestamp_ms("2024-03-01 07:59:59.250 +0000"),
            Some(launch)
        );
        assert!(parse_apple_timestamp_ms("2023-02-29 12:00:00.000 +0000").is_none());
        assert!(parse_apple_timestamp_ms("2024-01-01 12:00:00.000 +1460").is_none());
        assert!(parse_apple_timestamp_ms("2024-01-01 12:00:00.000 Z").is_none());
        assert_eq!(
            parse_apple_timestamp_ms("2026-10-05 11:59:59.500 -0700")
                .map(|launch| parse_apple_timestamp_ms(START).unwrap() - launch),
            Some(5_500)
        );
    }
}
