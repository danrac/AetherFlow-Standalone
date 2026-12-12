//! Shared bounded download and extraction for source-pinned runtime packages.
use crate::runtime_locations::InstallProgress;
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AssetSpec {
    pub name: String,
    pub url: String,
    pub bytes: u64,
    pub sha256: String,
}
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ArchiveFile {
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
    #[serde(default)]
    pub executable: bool,
}

pub(crate) fn check_cancel(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Acquire) {
        Err("Installation cancelled".into())
    } else {
        Ok(())
    }
}
fn safe_relative(path: &str) -> bool {
    !path.is_empty()
        && !path.contains('\\')
        && path.split('/').all(|part| {
            !part.is_empty()
                && !part.ends_with(['.', ' '])
                && !part
                    .chars()
                    .any(|c| c.is_control() || "<>:\"|?*".contains(c))
                && !matches!(
                    part.split('.')
                        .next()
                        .unwrap_or("")
                        .to_ascii_uppercase()
                        .as_str(),
                    "CON"
                        | "PRN"
                        | "AUX"
                        | "NUL"
                        | "COM1"
                        | "COM2"
                        | "COM3"
                        | "COM4"
                        | "COM5"
                        | "COM6"
                        | "COM7"
                        | "COM8"
                        | "COM9"
                        | "LPT1"
                        | "LPT2"
                        | "LPT3"
                        | "LPT4"
                        | "LPT5"
                        | "LPT6"
                        | "LPT7"
                        | "LPT8"
                        | "LPT9"
                )
        })
        && Path::new(path)
            .components()
            .all(|p| matches!(p, std::path::Component::Normal(_)))
}

fn reparse_point(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        let _ = metadata;
        false
    }
}
fn digest_valid(digest: &str) -> bool {
    digest.len() == 64 && digest.bytes().all(|c| c.is_ascii_hexdigit())
}

fn system_tool(name: &str) -> Result<PathBuf, String> {
    if !matches!(name, "curl" | "tar") {
        return Err("Unsupported runtime system tool".into());
    }
    #[cfg(windows)]
    {
        let root = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .filter(|root| root.is_absolute())
            .ok_or("Windows system directory is unavailable")?;
        let path = root.join("System32").join(format!("{name}.exe"));
        if !path.is_file() {
            return Err(format!("Windows built-in {name}.exe is unavailable"));
        }
        Ok(path)
    }
    #[cfg(not(windows))]
    {
        Ok(PathBuf::from("/usr/bin").join(name))
    }
}

/// Every installer child has a dedicated process group and an RAII owner.
/// Cleanup kills descendants before reaping the leader, including error paths.
pub(crate) fn spawn_owned_command(
    command: &mut Command,
) -> Result<crate::plugin_api::WorkerProcess, String> {
    crate::plugin_api::configure_worker_process_group(command);
    let child = command.spawn().map_err(|e| e.to_string())?;
    Ok(crate::plugin_api::WorkerProcess::new(child))
}

pub(crate) fn run_bounded_command(
    command: &mut Command,
    cancel: &AtomicBool,
    timeout: Duration,
    output_limit: usize,
) -> Result<std::process::Output, String> {
    check_cancel(cancel)?;
    if output_limit > 32 * 1024 * 1024 {
        return Err("Runtime command output bound is invalid".into());
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = spawn_owned_command(command)?;
    let stdout = child
        .child
        .stdout
        .take()
        .ok_or("Runtime command stdout is unavailable")?;
    let stderr = child
        .child
        .stderr
        .take()
        .ok_or("Runtime command stderr is unavailable")?;
    let failed = std::sync::Arc::new(AtomicBool::new(false));
    fn read(
        mut stream: impl Read,
        limit: usize,
        failed: std::sync::Arc<AtomicBool>,
    ) -> Result<Vec<u8>, String> {
        let mut bytes = Vec::new();
        let mut buffer = [0u8; 8192];
        loop {
            let count = match stream.read(&mut buffer) {
                Ok(count) => count,
                Err(e) => {
                    failed.store(true, Ordering::Release);
                    return Err(e.to_string());
                }
            };
            if count == 0 {
                return Ok(bytes);
            }
            if bytes.len().saturating_add(count) > limit {
                failed.store(true, Ordering::Release);
                return Err("Runtime command output exceeded its bound".into());
            }
            bytes.extend_from_slice(&buffer[..count]);
        }
    }
    let stdout_failed = std::sync::Arc::clone(&failed);
    let stderr_failed = std::sync::Arc::clone(&failed);
    let stdout_thread = std::thread::spawn(move || read(stdout, output_limit, stdout_failed));
    let stderr_thread = std::thread::spawn(move || read(stderr, output_limit, stderr_failed));
    let start = Instant::now();
    let outcome = loop {
        if cancel.load(Ordering::Acquire) {
            break Err("Installation cancelled".to_string());
        }
        if failed.load(Ordering::Acquire) {
            break Err(
                "Runtime command output exceeded its bound or could not be read".to_string(),
            );
        }
        if start.elapsed() > timeout {
            break Err("Runtime command timed out".to_string());
        }
        match child.has_exited() {
            Ok(true) => break Ok(()),
            Ok(false) => {}
            Err(e) => break Err(e.to_string()),
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    // Always terminate/reap before joining readers: a surviving descendant may
    // otherwise retain a pipe after the direct child has exited.
    let status = child.terminate().map_err(|e| e.to_string());
    let stdout = stdout_thread
        .join()
        .map_err(|_| "Runtime stdout reader stopped".to_string());
    let stderr = stderr_thread
        .join()
        .map_err(|_| "Runtime stderr reader stopped".to_string());
    outcome?;
    Ok(std::process::Output {
        status: status?,
        stdout: stdout??,
        stderr: stderr??,
    })
}

pub(crate) fn hash_file(path: &Path, cancel: &AtomicBool) -> Result<String, String> {
    check_cancel(cancel)?;
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x0020_0000); // FILE_FLAG_OPEN_REPARSE_POINT
    }
    let mut file = options.open(path).map_err(|e| e.to_string())?;
    let metadata = file.metadata().map_err(|e| e.to_string())?;
    if !metadata.is_file() || reparse_point(&metadata) {
        return Err("Runtime checksum source must be a regular file".into());
    }
    let mut hash = crate::model_library::Sha256::new();
    let mut buffer = vec![0u8; 1024 * 1024];
    let mut total = 0u64;
    loop {
        check_cancel(cancel)?;
        let count = file.read(&mut buffer).map_err(|e| e.to_string())?;
        if count == 0 {
            break;
        }
        total = total
            .checked_add(count as u64)
            .ok_or("Runtime checksum size overflow")?;
        if total > 64 * 1024 * 1024 * 1024 {
            return Err("Runtime checksum source exceeds its size bound".into());
        }
        hash.update(&buffer[..count]);
    }
    check_cancel(cancel)?;
    Ok(hash.finish_hex())
}

pub(crate) fn verify_file(
    path: &Path,
    bytes: u64,
    digest: &str,
    cancel: &AtomicBool,
) -> Result<(), String> {
    let before = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !before.file_type().is_file() || before.len() != bytes || !digest_valid(digest) {
        return Err("Downloaded file size or type differs from its pinned manifest".into());
    }
    if hash_file(path, cancel)? != digest {
        return Err("Downloaded file checksum differs from its pinned manifest".into());
    }
    let after = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !after.file_type().is_file()
        || after.len() != before.len()
        || after.modified().ok() != before.modified().ok()
    {
        return Err("Downloaded file changed during verification".into());
    }
    Ok(())
}

pub(crate) fn fetch_verified_asset(
    spec: &AssetSpec,
    destination: &Path,
    cancel: &AtomicBool,
    progress: impl Fn(InstallProgress),
) -> Result<(), String> {
    if !spec.url.starts_with("https://")
        || spec.bytes == 0
        || spec.bytes > 32 * 1024 * 1024 * 1024
        || !digest_valid(&spec.sha256)
    {
        return Err("Runtime download manifest is invalid".into());
    }
    check_cancel(cancel)?;
    if destination.exists() {
        return verify_file(destination, spec.bytes, &spec.sha256, cancel);
    }
    let part = destination.with_extension(format!("part-{}", uuid::Uuid::new_v4()));
    struct Partial(PathBuf);
    impl Drop for Partial {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }
    let _partial = Partial(part.clone());
    let started = Instant::now();
    for attempt in 0..3 {
        check_cancel(cancel)?;
        let mut command = Command::new(system_tool("curl")?);
        command
            .args([
                "--http1.1",
                "--fail",
                "--location",
                "--silent",
                "--show-error",
                "--proto",
                "=https",
                "--proto-redir",
                "=https",
                "--connect-timeout",
                "30",
                "--max-time",
                "21600",
                "--speed-limit",
                "1024",
                "--speed-time",
                "120",
                "--header",
                "Cache-Control: no-cache",
                "--max-filesize",
            ])
            .arg(spec.bytes.to_string());
        if fs::metadata(&part).is_ok_and(|m| m.len() > 0) {
            command.args(["--continue-at", "-"]);
        }
        command
            .arg("--output")
            .arg(&part)
            .arg(&spec.url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut child = spawn_owned_command(&mut command)
            .map_err(|e| format!("Could not start runtime download: {e}"))?;
        let status = loop {
            let bytes = fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
            progress(InstallProgress {
                phase: format!(
                    "Downloading {}{}",
                    spec.name,
                    if attempt > 0 { " · resuming" } else { "" }
                ),
                bytes_done: bytes,
                bytes_total: Some(spec.bytes),
            });
            if cancel.load(Ordering::Acquire)
                || bytes > spec.bytes
                || started.elapsed() > Duration::from_secs(22000)
            {
                let _ = child.terminate();
                check_cancel(cancel)?;
                return Err("Runtime download exceeded its size or time bound".into());
            }
            if child.has_exited().map_err(|e| e.to_string())? {
                break child.terminate().map_err(|e| e.to_string())?;
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        if status.success() {
            break;
        }
        // A peer may close after delivering the complete body. Transport exit
        // status cannot substitute for the stronger enrolled content digest.
        if fs::metadata(&part).is_ok_and(|m| m.len() == spec.bytes)
            && verify_file(&part, spec.bytes, &spec.sha256, cancel).is_ok()
        {
            break;
        }
        check_cancel(cancel)?;
        if attempt == 2 {
            return Err(format!("Could not download {} after reconnecting. Check your connection and free disk space, then try again",spec.name));
        }
        if matches!(status.code(), Some(33 | 36)) {
            // The upstream endpoint declined a range request. Start a fresh
            // private attempt; only the final enrolled checksum is published.
            fs::remove_file(&part).map_err(|e| e.to_string())?;
        }
        for _ in 0..20 {
            check_cancel(cancel)?;
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    progress(InstallProgress {
        phase: format!("Verifying {}", spec.name),
        bytes_done: spec.bytes,
        bytes_total: Some(spec.bytes),
    });
    verify_file(&part, spec.bytes, &spec.sha256, cancel)?;
    check_cancel(cancel)?;
    fs::hard_link(&part, destination).map_err(|e| {
        format!("Could not publish verified download without replacing existing data: {e}")
    })?;
    Ok(())
}

pub(crate) fn extract_verified_tar(
    archive: &Path,
    destination: &Path,
    files: &[ArchiveFile],
    cancel: &AtomicBool,
    progress: impl Fn(InstallProgress),
) -> Result<(), String> {
    check_cancel(cancel)?;
    if files.is_empty() || files.len() > 32768 || destination.exists() {
        return Err("Runtime extraction requires a new bounded destination".into());
    }
    let expected = files
        .iter()
        .map(|f| (f.path.clone(), f))
        .collect::<BTreeMap<_, _>>();
    if expected.len() != files.len()
        || files.iter().any(|f| {
            !safe_relative(&f.path) || !digest_valid(&f.sha256) || (f.executable && f.bytes == 0)
        })
    {
        return Err("Runtime archive inventory is invalid".into());
    }
    // Only a source-pinned, checksum-verified archive reaches this operation.
    // Preflight rejects all links and non-normal paths before tar touches disk.
    for verbose in [false, true] {
        let output = run_bounded_command(
            Command::new(system_tool("tar")?)
                .arg(if verbose { "-tvf" } else { "-tf" })
                .arg(archive),
            cancel,
            Duration::from_secs(120),
            16 * 1024 * 1024,
        )?;
        if !output.status.success() || output.stdout.len() > 16 * 1024 * 1024 {
            return Err("Runtime archive listing is invalid or oversized".into());
        }
        let listing = std::str::from_utf8(&output.stdout)
            .map_err(|_| "Runtime archive listing is not UTF-8")?;
        for line in listing.lines() {
            if verbose {
                if !matches!(line.as_bytes().first(), Some(b'-' | b'd')) {
                    return Err("Runtime archives must not contain links or special files".into());
                }
            } else {
                let path = line.trim_end_matches('/');
                if !safe_relative(path) {
                    return Err("Runtime archive contains an unsafe path".into());
                }
            }
        }
    }
    fs::create_dir(destination).map_err(|e| e.to_string())?;
    let output = run_bounded_command(
        Command::new(system_tool("tar")?)
            .arg("-xf")
            .arg(archive)
            .arg("-C")
            .arg(destination),
        cancel,
        Duration::from_secs(1800),
        64 * 1024,
    )?;
    if !output.status.success() {
        return Err("Runtime extraction failed".into());
    }
    fn walk(root: &Path, path: &Path, out: &mut BTreeMap<String, u64>) -> Result<(), String> {
        for entry in fs::read_dir(path).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let meta = fs::symlink_metadata(entry.path()).map_err(|e| e.to_string())?;
            if reparse_point(&meta) {
                return Err("Runtime archive contains a reparse point".into());
            }
            if meta.file_type().is_dir() {
                walk(root, &entry.path(), out)?;
            } else if meta.file_type().is_file() {
                out.insert(
                    entry
                        .path()
                        .strip_prefix(root)
                        .map_err(|e| e.to_string())?
                        .to_str()
                        .ok_or("Invalid runtime file name")?
                        .replace(std::path::MAIN_SEPARATOR, "/"),
                    meta.len(),
                );
            } else {
                return Err("Runtime archive contains a link or special file".into());
            }
            if out.len() > 32768 {
                return Err("Runtime inventory exceeds its file bound".into());
            }
        }
        Ok(())
    }
    let mut actual = BTreeMap::new();
    walk(destination, destination, &mut actual)?;
    if actual.len() != expected.len()
        || actual
            .iter()
            .any(|(p, b)| expected.get(p).is_none_or(|f| f.bytes != *b))
    {
        return Err("Runtime extracted inventory differs from the pinned manifest".into());
    }
    let total_bytes = files.iter().map(|f| f.bytes).sum();
    let mut verified_bytes = 0;
    for (index, file) in files.iter().enumerate() {
        progress(InstallProgress {
            phase: format!("Verifying runtime files ({}/{})", index + 1, files.len()),
            bytes_done: verified_bytes,
            bytes_total: Some(total_bytes),
        });
        verify_file(
            &destination.join(&file.path),
            file.bytes,
            &file.sha256,
            cancel,
        )?;
        verified_bytes += file.bytes;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let expected = if file.executable { 0o755 } else { 0o644 };
            fs::set_permissions(
                destination.join(&file.path),
                fs::Permissions::from_mode(expected),
            )
            .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn root() -> PathBuf {
        let p = std::env::temp_dir().join(format!("af-runtime-download-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&p).unwrap();
        p.canonicalize().unwrap()
    }
    fn file(path: &str, bytes: &[u8]) -> ArchiveFile {
        ArchiveFile {
            path: path.into(),
            bytes: bytes.len() as u64,
            sha256: crate::particle_bake::hex(&crate::particle_bake::sha256(bytes)),
            executable: false,
        }
    }
    fn tar(root: &Path, names: &[&str]) -> PathBuf {
        let archive = root.join("payload.tar");
        let status = Command::new(system_tool("tar").unwrap())
            .arg("-cf")
            .arg(&archive)
            .arg("-C")
            .arg(root.join("source"))
            .args(names)
            .status()
            .unwrap();
        assert!(status.success());
        archive
    }
    #[cfg(unix)]
    fn assert_not_live(pid: u32) {
        for _ in 0..50 {
            let output = Command::new("/bin/ps")
                .args(["-p", &pid.to_string(), "-o", "stat="])
                .output()
                .unwrap();
            let state = String::from_utf8_lossy(&output.stdout);
            if state.trim().is_empty() || state.trim().starts_with('Z') {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("owned installer process {pid} remained live after cleanup");
    }

    #[cfg(unix)]
    fn fixture_command(root: &Path) -> Command {
        let mut command = Command::new("/bin/sh");
        command.args(["-c",r#"printf %s $$ > "$1/leader"; /bin/sleep 30 & printf %s $! > "$1/descendant"; wait"#,"installer-fixture"]).arg(root);
        command
    }

    #[cfg(unix)]
    #[test]
    fn cancellation_reaps_owned_child_and_descendant_before_return() {
        let root = root();
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        let watched = root.clone();
        let signal = std::sync::Arc::clone(&cancel);
        let watcher = std::thread::spawn(move || {
            let start = Instant::now();
            while !watched.join("descendant").exists() && start.elapsed() < Duration::from_secs(2) {
                std::thread::sleep(Duration::from_millis(10));
            }
            signal.store(true, Ordering::Release);
        });
        let start = Instant::now();
        let error = run_bounded_command(
            &mut fixture_command(&root),
            &cancel,
            Duration::from_secs(5),
            1024,
        )
        .unwrap_err();
        watcher.join().unwrap();
        assert!(error.contains("cancelled"));
        assert!(start.elapsed() < Duration::from_secs(3));
        for name in ["leader", "descendant"] {
            assert_not_live(
                fs::read_to_string(root.join(name))
                    .unwrap()
                    .parse()
                    .unwrap(),
            );
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn dropping_child_owner_cleans_up_unfinished_process_group() {
        let root = root();
        let mut command = fixture_command(&root);
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let owner = spawn_owned_command(&mut command).unwrap();
        let start = Instant::now();
        while !root.join("descendant").exists() && start.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(10));
        }
        drop(owner);
        for name in ["leader", "descendant"] {
            assert_not_live(
                fs::read_to_string(root.join(name))
                    .unwrap()
                    .parse()
                    .unwrap(),
            );
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn output_flood_and_hung_listing_respect_their_bounds() {
        let start = Instant::now();
        let error = run_bounded_command(
            Command::new("/bin/sh").args(["-c", "while :; do printf 1234567890; done"]),
            &AtomicBool::new(false),
            Duration::from_secs(5),
            1024,
        )
        .unwrap_err();
        assert!(error.contains("output"));
        let error = run_bounded_command(
            Command::new("/bin/sleep").arg("30"),
            &AtomicBool::new(false),
            Duration::from_millis(50),
            1024,
        )
        .unwrap_err();
        assert!(error.contains("timed out"));
        assert!(start.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn native_file_hash_streams_past_buffer_boundaries_and_refuses_cancel() {
        let root = root();
        let path = root.join("streamed");
        let bytes = (0..(2 * 1024 * 1024 + 65))
            .map(|index| ((index * 37) % 256) as u8)
            .collect::<Vec<_>>();
        fs::write(&path, &bytes).unwrap();
        // Fixed independent hashlib SHA-256 oracle for this exact byte pattern.
        assert_eq!(
            hash_file(&path, &AtomicBool::new(false)).unwrap(),
            "898d0029889d8b1802fc30950e8ba902dffefca16e89b52d26dea85d501fb6a1"
        );
        assert!(hash_file(&path, &AtomicBool::new(true))
            .unwrap_err()
            .contains("cancelled"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn exact_pinned_archive_extracts_and_checks_inventory() {
        let root = root();
        fs::create_dir(root.join("source")).unwrap();
        fs::write(root.join("source/model.txt"), b"good").unwrap();
        let archive = tar(&root, &["model.txt"]);
        let destination = root.join("extracted");
        extract_verified_tar(
            &archive,
            &destination,
            &[file("model.txt", b"good")],
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap();
        assert_eq!(fs::read(destination.join("model.txt")).unwrap(), b"good");
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn archive_inventory_corruption_and_cancellation_fail_closed() {
        let root = root();
        fs::create_dir(root.join("source")).unwrap();
        fs::write(root.join("source/model.txt"), b"evil").unwrap();
        let archive = tar(&root, &["model.txt"]);
        assert!(extract_verified_tar(
            &archive,
            &root.join("bad"),
            &[file("model.txt", b"good")],
            &AtomicBool::new(false),
            |_| {}
        )
        .unwrap_err()
        .contains("checksum"));
        assert!(extract_verified_tar(
            &archive,
            &root.join("cancelled"),
            &[file("model.txt", b"evil")],
            &AtomicBool::new(true),
            |_| {}
        )
        .unwrap_err()
        .contains("cancelled"));
        assert!(!root.join("cancelled").exists());
        assert!(extract_verified_tar(
            &archive,
            &root.join("missing"),
            &[file("other.txt", b"evil")],
            &AtomicBool::new(false),
            |_| {}
        )
        .unwrap_err()
        .contains("inventory"));
        fs::remove_dir_all(root).unwrap();
    }
    #[cfg(unix)]
    #[test]
    fn archive_links_are_rejected_before_extracting_anything() {
        let root = root();
        fs::create_dir(root.join("source")).unwrap();
        std::os::unix::fs::symlink("/etc/passwd", root.join("source/link")).unwrap();
        let archive = tar(&root, &["link"]);
        let destination = root.join("rejected");
        assert!(extract_verified_tar(
            &archive,
            &destination,
            &[file("link", b"good")],
            &AtomicBool::new(false),
            |_| {}
        )
        .unwrap_err()
        .contains("links"));
        assert!(!destination.exists());
        fs::remove_dir_all(root).unwrap();
    }
}
