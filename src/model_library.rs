//! Explicit standalone model-library roots and opt-in offline backups.
//!
//! This module owns storage metadata and backup I/O only. Runtime launchers
//! continue to resolve the existing component bindings in `runtime_locations`.

use crate::runtime_locations::{self, ComponentId, ComponentStatus};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_BACKUP_ENTRIES: usize = 200_000;
const MAX_BACKUP_METADATA_BYTES: u64 = 128 * 1024 * 1024;
const BACKUP_METADATA_BYTES_PER_ENTRY: u64 = 256;
const MAX_BACKUP_BYTES: u64 = 4 * 1024 * 1024 * 1024 * 1024;
const MAX_MANIFEST_BYTES: usize = 64 * 1024 * 1024;
const MAX_RELATIVE_PATH_BYTES: usize = 4096;
const COPY_BUFFER_BYTES: usize = 1024 * 1024;
const BACKUP_FREE_RESERVE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const MANIFEST_NAME: &str = "aetherflow-model-library-backup.json";
const OWNER_NAME: &str = ".aetherflow-backup-owner";

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
pub struct LibraryComponent {
    pub id: ComponentId,
    pub path: Option<PathBuf>,
    pub status: ComponentStatus,
    pub enabled: bool,
    pub bytes: Option<u64>,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
pub struct LibrarySnapshot {
    /// Serialized as `models_root` in the existing profile for compatibility.
    pub library_root: Option<PathBuf>,
    pub library_available: bool,
    pub backup_root: Option<PathBuf>,
    pub backup_available: bool,
    pub components: Vec<LibraryComponent>,
}

pub fn snapshot() -> Result<LibrarySnapshot, String> {
    let runtime = runtime_locations::snapshot()?;
    let mut components = Vec::with_capacity(runtime.components.len());
    for component in runtime.components {
        components.push(LibraryComponent {
            enabled: runtime_locations::component_enabled(component.id)?,
            id: component.id,
            path: component.path,
            status: component.status,
            bytes: component.bytes,
            detail: component.detail,
        });
    }
    let library_root = runtime.models_root;
    let backup_root = runtime_locations::backup_root()?;
    Ok(LibrarySnapshot {
        library_available: configured_directory_available(library_root.as_deref()),
        backup_available: configured_directory_available(backup_root.as_deref()),
        library_root,
        backup_root,
        components,
    })
}

fn configured_directory_available(path: Option<&Path>) -> bool {
    let Some(path) = path else {
        return false;
    };
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return false;
    };
    !metadata.file_type().is_symlink()
        && metadata.is_dir()
        && path.canonicalize().is_ok_and(|canonical| canonical == path)
}

pub fn choose_root(path: &Path) -> Result<LibrarySnapshot, String> {
    runtime_locations::choose_models_root(path)?;
    snapshot()
}

pub fn choose_backup_root(path: &Path) -> Result<LibrarySnapshot, String> {
    runtime_locations::choose_backup_root(path)?;
    snapshot()
}

pub fn set_enabled(id: ComponentId, enabled: bool) -> Result<LibrarySnapshot, String> {
    runtime_locations::set_component_enabled(id, enabled)?;
    snapshot()
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum BackupPhase {
    Scanning,
    Copying,
    Verifying,
    Complete,
    Cancelled,
    Failed,
}

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
pub struct BackupProgress {
    pub phase: BackupPhase,
    pub files_done: u64,
    pub files_total: u64,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub destination: Option<PathBuf>,
    pub detail: String,
    pub manifest_sha256: Option<String>,
}

impl Default for BackupProgress {
    fn default() -> Self {
        Self {
            phase: BackupPhase::Scanning,
            files_done: 0,
            files_total: 0,
            bytes_done: 0,
            bytes_total: 0,
            destination: None,
            detail: "Scanning model library".into(),
            manifest_sha256: None,
        }
    }
}

pub struct BackupJob {
    cancelled: Arc<AtomicBool>,
    progress: Arc<Mutex<BackupProgress>>,
}

impl BackupJob {
    /// Begin one user-requested backup of the configured library. Both roots
    /// must already exist, be canonical directories, and not overlap.
    pub fn start() -> Result<Self, String> {
        let source = runtime_locations::library_root()?
            .ok_or("Choose a model library folder before backing it up")?;
        let backup = runtime_locations::backup_root()?
            .ok_or("Choose a backup folder before starting a backup")?;
        validate_backup_roots(&source, &backup)?;
        let external_bindings = runtime_locations::bindings_snapshot()?
            .into_iter()
            .filter(|(_, path)| !path.starts_with(&source))
            .map(|(component, path)| ExternalBindingReference {
                component,
                path,
                included: false,
            })
            .collect::<Vec<_>>();
        let cancelled = Arc::new(AtomicBool::new(false));
        let thread_cancelled = Arc::clone(&cancelled);
        let progress = Arc::new(Mutex::new(BackupProgress::default()));
        let thread_progress = Arc::clone(&progress);
        std::thread::Builder::new()
            .name("aetherflow-model-library-backup".into())
            .spawn(move || {
                let result = run_backup(
                    &source,
                    &backup,
                    &external_bindings,
                    &thread_cancelled,
                    &thread_progress,
                );
                if let Err(detail) = result {
                    if let Ok(mut state) = thread_progress.lock() {
                        state.phase = if detail == "Backup cancelled" {
                            BackupPhase::Cancelled
                        } else {
                            BackupPhase::Failed
                        };
                        state.detail = detail;
                    }
                }
            })
            .map_err(|error| format!("Could not start model backup: {error}"))?;
        Ok(Self {
            cancelled,
            progress,
        })
    }

    pub fn poll(&mut self) -> BackupProgress {
        self.progress
            .lock()
            .map(|state| state.clone())
            .unwrap_or_else(|_| BackupProgress {
                phase: BackupPhase::Failed,
                detail: "Backup progress is unavailable".into(),
                ..BackupProgress::default()
            })
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }
}

impl Drop for BackupJob {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[derive(Clone, Debug, Serialize)]
struct BackupManifest {
    format: &'static str,
    version: u32,
    source_root: PathBuf,
    root_mode: u32,
    created_unix_nanos: u128,
    external_bindings: Vec<ExternalBindingReference>,
    excluded_paths: Vec<String>,
    entries: Vec<BackupEntry>,
}

#[derive(Clone, Debug, Serialize)]
struct ExternalBindingReference {
    component: ComponentId,
    path: PathBuf,
    included: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum BackupEntry {
    File {
        path: String,
        bytes: u64,
        mode: u32,
        sha256: String,
    },
    Directory {
        path: String,
        mode: u32,
    },
    SymlinkReference {
        path: String,
        target: PathBuf,
        mode: u32,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum SourceEntry {
    File {
        relative: PathBuf,
        identity: FileIdentity,
    },
    Directory {
        relative: PathBuf,
        mode: u32,
        identity: FileIdentity,
    },
    Symlink {
        relative: PathBuf,
        target: PathBuf,
        mode: u32,
        identity: FileIdentity,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct FileIdentity {
    len: u64,
    modified: Option<SystemTime>,
    #[cfg(unix)]
    device: u64,
    #[cfg(unix)]
    inode: u64,
    #[cfg(unix)]
    changed_seconds: i64,
    #[cfg(unix)]
    changed_nanos: i64,
}

fn validate_backup_roots(source: &Path, backup: &Path) -> Result<(), String> {
    let source_real = source
        .canonicalize()
        .map_err(|_| "Configured model library is unavailable; reconnect its volume")?;
    let backup_real = backup
        .canonicalize()
        .map_err(|_| "Configured backup folder is unavailable; reconnect its volume")?;
    if source_real != source || backup_real != backup || !source.is_dir() || !backup.is_dir() {
        return Err(
            "Model library and backup folder must be available canonical directories".into(),
        );
    }
    if source.starts_with(backup) || backup.starts_with(source) {
        return Err("Backup folder and model library must be disjoint".into());
    }
    Ok(())
}

fn identity(metadata: &fs::Metadata) -> FileIdentity {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        FileIdentity {
            len: metadata.len(),
            modified: metadata.modified().ok(),
            device: metadata.dev(),
            inode: metadata.ino(),
            changed_seconds: metadata.ctime(),
            changed_nanos: metadata.ctime_nsec(),
        }
    }
    #[cfg(not(unix))]
    {
        FileIdentity {
            len: metadata.len(),
            modified: metadata.modified().ok(),
        }
    }
}

fn directory_identity(metadata: &fs::Metadata) -> FileIdentity {
    let mut identity = identity(metadata);
    // Directory contents are tracked as separate entries. Ignore directory
    // timestamps so creation/removal of the explicitly excluded jobs subtree
    // cannot make an otherwise stable library backup fail.
    identity.len = 0;
    identity.modified = None;
    #[cfg(unix)]
    {
        identity.changed_seconds = 0;
        identity.changed_nanos = 0;
    }
    identity
}

#[cfg(unix)]
fn mode(metadata: &fs::Metadata) -> u32 {
    use std::os::unix::fs::MetadataExt;
    metadata.mode() & 0o777
}

#[cfg(not(unix))]
fn mode(_: &fs::Metadata) -> u32 {
    0
}

fn safe_relative(path: &Path) -> Result<String, String> {
    if path.as_os_str().is_empty()
        || path
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
    {
        return Err("Model library contains an unsafe relative path".into());
    }
    let value = path
        .to_str()
        .ok_or_else(|| "Model library contains a non-UTF8 path".to_string())?;
    if value.len() > MAX_RELATIVE_PATH_BYTES {
        return Err("Model-library path exceeds the backup manifest limit".into());
    }
    Ok(value.to_owned())
}

fn charge_metadata_path(
    relative: &Path,
    target: Option<&Path>,
    total: &mut u64,
) -> Result<(), String> {
    charge_metadata_path_with_limit(relative, target, total, MAX_BACKUP_METADATA_BYTES)
}

fn charge_metadata_path_with_limit(
    relative: &Path,
    target: Option<&Path>,
    total: &mut u64,
    limit: u64,
) -> Result<(), String> {
    let path_bytes = safe_relative(relative)?.len() as u64;
    let target_bytes = target
        .map(|value| {
            value
                .to_str()
                .map(str::len)
                .ok_or_else(|| "Model-library link target is not UTF-8".to_string())
        })
        .transpose()?
        .unwrap_or(0) as u64;
    // This deliberately charges more than the serialized row: the scan and
    // manifest retain separate owned path strings/PathBufs until publication.
    let charge = BACKUP_METADATA_BYTES_PER_ENTRY
        .checked_add(
            path_bytes
                .checked_mul(4)
                .ok_or("Model metadata size overflow")?,
        )
        .and_then(|value| value.checked_add(target_bytes.checked_mul(2)?))
        .ok_or("Model metadata size overflow")?;
    *total = total
        .checked_add(charge)
        .ok_or("Model metadata size overflow")?;
    if *total > limit {
        return Err("Model library exceeds the bounded backup metadata budget".into());
    }
    Ok(())
}

fn reserve_backup_entry(count: &mut usize, limit: usize) -> Result<(), String> {
    if *count >= limit {
        return Err("Model library has too many backup entries".into());
    }
    *count += 1;
    Ok(())
}

fn serialize_bounded<T: Serialize>(value: &T, limit: usize) -> Result<Vec<u8>, String> {
    struct LimitedWriter {
        bytes: Vec<u8>,
        limit: usize,
    }
    impl Write for LimitedWriter {
        fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
            let new_len = self.bytes.len().checked_add(buffer.len()).ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidData, "manifest length overflow")
            })?;
            if new_len > self.limit {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "model-library backup manifest exceeds its bounded size",
                ));
            }
            self.bytes
                .try_reserve(buffer.len())
                .map_err(|error| io::Error::new(io::ErrorKind::OutOfMemory, error.to_string()))?;
            self.bytes.extend_from_slice(buffer);
            Ok(buffer.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    let mut writer = LimitedWriter {
        bytes: Vec::new(),
        limit,
    };
    serde_json::to_writer(&mut writer, value)
        .map_err(|error| format!("Could not serialize bounded model backup manifest: {error}"))?;
    Ok(writer.bytes)
}

fn scan_tree(root: &Path, cancel: &AtomicBool) -> Result<(Vec<SourceEntry>, u64), String> {
    fn visit(
        root: &Path,
        dir: &Path,
        entries: &mut Vec<SourceEntry>,
        total: &mut u64,
        metadata_bytes: &mut u64,
        entry_count: &mut usize,
        cancel: &AtomicBool,
    ) -> Result<(), String> {
        if cancel.load(Ordering::Acquire) {
            return Err("Backup cancelled".into());
        }
        let mut children = Vec::new();
        for child in
            fs::read_dir(dir).map_err(|error| format!("Cannot read library directory: {error}"))?
        {
            if children.len() >= MAX_BACKUP_ENTRIES {
                return Err("Model library has too many backup entries".into());
            }
            children.push(child.map_err(|error| error.to_string())?);
        }
        children.sort_by_key(|entry| entry.file_name());
        for child in children {
            if cancel.load(Ordering::Acquire) {
                return Err("Backup cancelled".into());
            }
            let path = child.path();
            let relative = path
                .strip_prefix(root)
                .map_err(|error| error.to_string())?
                .to_path_buf();
            let _ = safe_relative(&relative)?;
            let meta = fs::symlink_metadata(&path).map_err(|error| error.to_string())?;
            if relative == Path::new(".aetherflow/cache/jobs") {
                if meta.file_type().is_symlink() || !meta.is_dir() {
                    return Err("Reserved generation scratch path is not a real directory".into());
                }
                // Only per-job scratch is transient. Model/runtime caches
                // elsewhere in the library remain part of the backup.
                continue;
            }
            reserve_backup_entry(entry_count, MAX_BACKUP_ENTRIES)?;
            let entry = if meta.file_type().is_symlink() {
                let target = fs::read_link(&path).map_err(|error| error.to_string())?;
                charge_metadata_path(&relative, Some(&target), metadata_bytes)?;
                SourceEntry::Symlink {
                    relative,
                    target,
                    mode: mode(&meta),
                    identity: identity(&meta),
                }
            } else if meta.is_dir() {
                charge_metadata_path(&relative, None, metadata_bytes)?;
                let entry = SourceEntry::Directory {
                    relative: relative.clone(),
                    mode: mode(&meta),
                    identity: directory_identity(&meta),
                };
                visit(
                    root,
                    &path,
                    entries,
                    total,
                    metadata_bytes,
                    entry_count,
                    cancel,
                )?;
                entry
            } else if meta.is_file() {
                charge_metadata_path(&relative, None, metadata_bytes)?;
                *total = total
                    .checked_add(meta.len())
                    .ok_or("Model library size overflow")?;
                if *total > MAX_BACKUP_BYTES {
                    return Err("Model library exceeds the bounded backup size".into());
                }
                SourceEntry::File {
                    relative,
                    identity: identity(&meta),
                }
            } else {
                return Err(
                    "Model library contains a special file that cannot be backed up".into(),
                );
            };
            entries.push(entry);
        }
        Ok(())
    }
    let mut entries = Vec::new();
    let mut total = 0;
    let mut metadata_bytes = 0;
    let mut entry_count = 0;
    visit(
        root,
        root,
        &mut entries,
        &mut total,
        &mut metadata_bytes,
        &mut entry_count,
        cancel,
    )?;
    Ok((entries, total))
}

fn run_backup(
    source: &Path,
    backup_root: &Path,
    external_bindings: &[ExternalBindingReference],
    cancel: &AtomicBool,
    progress: &Mutex<BackupProgress>,
) -> Result<(), String> {
    validate_backup_roots(source, backup_root)?;
    let source_root = source.canonicalize().map_err(|error| error.to_string())?;
    let backup_root = backup_root
        .canonicalize()
        .map_err(|error| error.to_string())?;
    let source_identity =
        directory_identity(&fs::symlink_metadata(&source_root).map_err(|error| error.to_string())?);
    let backup_identity =
        directory_identity(&fs::symlink_metadata(&backup_root).map_err(|error| error.to_string())?);
    require_same_directory(&source_root, &source_identity, true)?;
    require_same_directory(&backup_root, &backup_identity, false)?;
    set_progress(
        progress,
        BackupProgress {
            phase: BackupPhase::Scanning,
            detail: "Scanning model library".into(),
            ..BackupProgress::default()
        },
    );
    let (entries, bytes_total) = scan_tree(&source_root, cancel)?;
    let source_root_mode =
        mode(&fs::symlink_metadata(&source_root).map_err(|error| error.to_string())?);
    require_same_directory(&source_root, &source_identity, true)?;
    require_same_directory(&backup_root, &backup_identity, false)?;
    let files_total = entries
        .iter()
        .filter(|entry| matches!(entry, SourceEntry::File { .. }))
        .count();
    let free_bytes = available_bytes(&backup_root)?;
    ensure_backup_capacity(bytes_total, free_bytes)?;
    let source_directories = source_directory_identities(&source_root, &source_identity, &entries);
    let token = format!(
        "{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .as_nanos()
    );
    let stage = backup_root.join(format!(".aetherflow-backup-stage-{token}"));
    fs::create_dir(&stage)
        .map_err(|error| format!("Cannot reserve backup staging directory: {error}"))?;
    let stage_identity =
        directory_identity(&fs::symlink_metadata(&stage).map_err(|error| error.to_string())?);
    let owner_token = token.clone();
    let result = (|| {
        write_new(&stage.join(OWNER_NAME), owner_token.as_bytes())?;
        let data_root = stage.join("library");
        fs::create_dir(&data_root).map_err(|error| error.to_string())?;
        let mut manifest_entries = Vec::with_capacity(entries.len());
        let mut files_done = 0usize;
        let mut bytes_done = 0u64;
        set_progress(
            progress,
            BackupProgress {
                phase: BackupPhase::Copying,
                detail: "Copying and hashing library files".into(),
                files_total: files_total as u64,
                bytes_total,
                ..BackupProgress::default()
            },
        );
        for entry in &entries {
            if cancel.load(Ordering::Acquire) {
                return Err("Backup cancelled".into());
            }
            require_same_directory(&source_root, &source_identity, false)?;
            require_same_directory(&backup_root, &backup_identity, false)?;
            require_same_directory(&stage, &stage_identity, false)?;
            match entry {
                SourceEntry::Directory {
                    relative,
                    mode,
                    identity: before,
                } => {
                    let src = source_root.join(relative);
                    if directory_identity(
                        &fs::symlink_metadata(&src).map_err(|error| error.to_string())?,
                    ) != *before
                    {
                        return Err("Model library changed during backup".into());
                    }
                    let dest = data_root.join(relative);
                    fs::create_dir_all(&dest).map_err(|error| error.to_string())?;
                    manifest_entries.push(BackupEntry::Directory {
                        path: safe_relative(relative)?,
                        mode: *mode,
                    });
                }
                SourceEntry::Symlink {
                    relative,
                    target,
                    mode,
                    identity: before,
                } => {
                    let src = source_root.join(relative);
                    let metadata = fs::symlink_metadata(&src).map_err(|error| error.to_string())?;
                    if !metadata.file_type().is_symlink()
                        || identity(&metadata) != *before
                        || fs::read_link(&src).map_err(|error| error.to_string())? != *target
                    {
                        return Err("Model library link changed during backup".into());
                    }
                    let dest = data_root.join(relative);
                    let parent = dest.parent().ok_or("Invalid backup symlink path")?;
                    create_safe_parents(&data_root, parent)?;
                    create_symlink_reference(target, &dest)?;
                    manifest_entries.push(BackupEntry::SymlinkReference {
                        path: safe_relative(relative)?,
                        target: target.clone(),
                        mode: *mode,
                    });
                }
                SourceEntry::File {
                    relative,
                    identity: before,
                } => {
                    let src = source_root.join(relative);
                    verify_source_parent_chain(&source_root, relative, &source_directories)?;
                    let meta = fs::symlink_metadata(&src).map_err(|error| error.to_string())?;
                    if meta.file_type().is_symlink()
                        || !meta.is_file()
                        || identity(&meta) != *before
                    {
                        return Err("Model library file changed before backup".into());
                    }
                    let mut input = open_source_nofollow(&src)?;
                    if identity(&input.metadata().map_err(|error| error.to_string())?) != *before {
                        return Err("Model library file changed while opening".into());
                    }
                    let dest = data_root.join(relative);
                    let parent = dest.parent().ok_or("Invalid backup file path")?;
                    create_safe_parents(&data_root, parent)?;
                    let mut output = OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(&dest)
                        .map_err(|error| error.to_string())?;
                    let mut hash = Sha256::new();
                    let mut copied = 0u64;
                    let mut buffer = vec![0u8; COPY_BUFFER_BYTES];
                    loop {
                        if cancel.load(Ordering::Acquire) {
                            return Err("Backup cancelled".into());
                        }
                        require_same_directory(&source_root, &source_identity, false)?;
                        require_same_directory(&backup_root, &backup_identity, false)?;
                        require_same_directory(&stage, &stage_identity, false)?;
                        let count = input.read(&mut buffer).map_err(|error| error.to_string())?;
                        if count == 0 {
                            break;
                        }
                        output
                            .write_all(&buffer[..count])
                            .map_err(|error| error.to_string())?;
                        hash.update(&buffer[..count]);
                        copied = copied
                            .checked_add(count as u64)
                            .ok_or("Backup size overflow")?;
                        bytes_done = bytes_done
                            .checked_add(count as u64)
                            .ok_or("Backup size overflow")?;
                        set_progress(
                            progress,
                            BackupProgress {
                                phase: BackupPhase::Copying,
                                detail: "Copying and hashing library files".into(),
                                files_done: files_done as u64,
                                files_total: files_total as u64,
                                bytes_done,
                                bytes_total,
                                ..BackupProgress::default()
                            },
                        );
                    }
                    output.sync_all().map_err(|error| error.to_string())?;
                    set_mode(&dest, mode(&meta))?;
                    drop(output);
                    let after = fs::symlink_metadata(&src).map_err(|error| error.to_string())?;
                    if copied != before.len || identity(&after) != *before {
                        return Err("Model library changed while backup was copying a file".into());
                    }
                    verify_source_parent_chain(&source_root, relative, &source_directories)?;
                    files_done += 1;
                    manifest_entries.push(BackupEntry::File {
                        path: safe_relative(relative)?,
                        bytes: copied,
                        mode: mode(&meta),
                        sha256: hash.finish_hex(),
                    });
                }
            }
        }
        if cancel.load(Ordering::Acquire) {
            return Err("Backup cancelled".into());
        }
        // Directory permissions are applied only after all descendants have
        // been copied, so a read-only source directory cannot block staging.
        // scan_tree emits directories after their children (post-order).
        for entry in &manifest_entries {
            if let BackupEntry::Directory { path, mode } = entry {
                set_mode(&data_root.join(path), *mode)?;
            }
        }
        set_progress(
            progress,
            BackupProgress {
                phase: BackupPhase::Verifying,
                detail: "Verifying unchanged sources and backup manifest".into(),
                files_done: files_done as u64,
                files_total: files_total as u64,
                bytes_done,
                bytes_total,
                ..BackupProgress::default()
            },
        );
        for entry in &manifest_entries {
            if cancel.load(Ordering::Acquire) {
                return Err("Backup cancelled".into());
            }
            match entry {
                BackupEntry::File {
                    path,
                    bytes,
                    mode: expected_mode,
                    sha256,
                } => {
                    verify_copied_file(
                        &data_root.join(path),
                        *bytes,
                        *expected_mode,
                        sha256,
                        cancel,
                    )?;
                }
                BackupEntry::Directory {
                    path,
                    mode: expected_mode,
                } => {
                    let directory = data_root.join(path);
                    let metadata =
                        fs::symlink_metadata(&directory).map_err(|error| error.to_string())?;
                    if metadata.file_type().is_symlink()
                        || !metadata.is_dir()
                        || mode(&metadata) != *expected_mode
                    {
                        return Err(
                            "Staged model backup directory has unexpected type or mode".into()
                        );
                    }
                }
                BackupEntry::SymlinkReference { path, target, .. } => {
                    let staged = data_root.join(path);
                    let metadata =
                        fs::symlink_metadata(&staged).map_err(|error| error.to_string())?;
                    if !metadata.file_type().is_symlink()
                        || fs::read_link(&staged).map_err(|error| error.to_string())? != *target
                    {
                        return Err("Staged model-library symlink did not match its source".into());
                    }
                }
            }
        }
        drop(source_directories);
        manifest_entries.sort_by(|left, right| entry_path(left).cmp(entry_path(right)));
        let created_unix_nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .as_nanos();
        require_same_directory(&source_root, &source_identity, true)?;
        require_same_directory(&backup_root, &backup_identity, false)?;
        require_same_directory(&stage, &stage_identity, false)?;
        if !fs::read(stage.join(OWNER_NAME)).is_ok_and(|bytes| bytes == owner_token.as_bytes()) {
            return Err("Backup staging ownership marker changed".into());
        }
        set_mode(&data_root, source_root_mode)?;
        verify_source_unchanged(
            &source_root,
            &source_identity,
            &entries,
            &manifest_entries,
            cancel,
        )?;
        // The source inventory is no longer needed; release its owned paths
        // before serializing the bounded manifest.
        drop(entries);
        let manifest = BackupManifest {
            format: "aetherflow.model-library-backup",
            version: 1,
            source_root: source_root.clone(),
            root_mode: source_root_mode,
            created_unix_nanos,
            external_bindings: external_bindings.to_vec(),
            excluded_paths: vec![".aetherflow/cache/jobs/**".into()],
            entries: manifest_entries,
        };
        let bytes = serialize_bounded(&manifest, MAX_MANIFEST_BYTES)?;
        let manifest_hash = crate::particle_bake::hex(&crate::particle_bake::sha256(&bytes));
        write_new(&stage.join(MANIFEST_NAME), &bytes)?;
        let complete_name = format!("AetherFlow-Model-Library-Backup-{created_unix_nanos}-{token}");
        let complete = backup_root.join(complete_name);
        require_same_directory(&backup_root, &backup_identity, false)?;
        require_same_directory(&stage, &stage_identity, false)?;
        if cancel.load(Ordering::Acquire) {
            return Err("Backup cancelled".into());
        }
        rename_directory_noreplace(&stage, &complete).map_err(|error| {
            format!("Could not publish backup without replacing an existing folder: {error}")
        })?;
        set_progress(
            progress,
            BackupProgress {
                phase: BackupPhase::Complete,
                detail: "Backup complete".into(),
                files_done: files_done as u64,
                files_total: files_total as u64,
                bytes_done,
                bytes_total,
                destination: Some(complete),
                manifest_sha256: Some(manifest_hash),
            },
        );
        Ok(())
    })();
    if result.is_err() {
        cleanup_owned_stage(
            &stage,
            &owner_token,
            &stage_identity,
            &backup_root,
            &backup_identity,
        );
    }
    result
}

fn ensure_backup_capacity(bytes_total: u64, free_bytes: u64) -> Result<(), String> {
    let required = bytes_total
        .checked_add(BACKUP_FREE_RESERVE_BYTES)
        .ok_or("Backup size plus required free-space reserve overflowed")?;
    if free_bytes < required {
        return Err(format!(
            "Insufficient free space for backup: need {bytes_total} bytes plus a {BACKUP_FREE_RESERVE_BYTES}-byte reserve, found {free_bytes} bytes"
        ));
    }
    Ok(())
}

#[cfg(unix)]
pub(crate) fn available_bytes(path: &Path) -> Result<u64, String> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let path = CString::new(path.as_os_str().as_bytes())
        .map_err(|_| "Backup folder path contains a NUL byte")?;
    let mut stats = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: `path` is NUL-terminated and `stats` points to writable storage.
    if unsafe { libc::statvfs(path.as_ptr(), stats.as_mut_ptr()) } != 0 {
        return Err(format!(
            "Could not check free space at the backup folder: {}",
            std::io::Error::last_os_error()
        ));
    }
    // SAFETY: successful statvfs initializes the output structure.
    let stats = unsafe { stats.assume_init() };
    u128::from(stats.f_bavail)
        .checked_mul(u128::from(stats.f_frsize))
        .and_then(|bytes| u64::try_from(bytes).ok())
        .ok_or_else(|| "Available backup space could not be represented safely".into())
}

#[cfg(not(unix))]
pub(crate) fn available_bytes(_path: &Path) -> Result<u64, String> {
    Err("Cannot safely check free space for model-library backups on this platform".into())
}

fn set_progress(progress: &Mutex<BackupProgress>, update: BackupProgress) {
    if let Ok(mut state) = progress.lock() {
        *state = update;
    }
}

fn source_directory_identities(
    root: &Path,
    root_identity: &FileIdentity,
    entries: &[SourceEntry],
) -> std::collections::BTreeMap<PathBuf, FileIdentity> {
    let mut directories =
        std::collections::BTreeMap::from([(PathBuf::new(), root_identity.clone())]);
    for entry in entries {
        if let SourceEntry::Directory {
            relative, identity, ..
        } = entry
        {
            directories.insert(relative.clone(), identity.clone());
        }
    }
    let _ = root;
    directories
}

fn verify_source_parent_chain(
    root: &Path,
    relative: &Path,
    directories: &std::collections::BTreeMap<PathBuf, FileIdentity>,
) -> Result<(), String> {
    let mut current = PathBuf::new();
    for component in relative.parent().into_iter().flat_map(Path::components) {
        let Component::Normal(part) = component else {
            return Err("Unsafe model-library source path".into());
        };
        current.push(part);
        let expected = directories
            .get(&current)
            .ok_or("Model-library source parent was not in the scanned inventory")?;
        let path = root.join(&current);
        let metadata = fs::symlink_metadata(&path)
            .map_err(|_| "A model-library directory disappeared during backup".to_string())?;
        if metadata.file_type().is_symlink()
            || !metadata.is_dir()
            || directory_identity(&metadata) != *expected
        {
            return Err("A model-library directory changed during backup".into());
        }
    }
    Ok(())
}

fn verify_source_unchanged(
    root: &Path,
    root_identity: &FileIdentity,
    initial: &[SourceEntry],
    copied: &[BackupEntry],
    cancel: &AtomicBool,
) -> Result<(), String> {
    verify_source_unchanged_with_hook(root, root_identity, initial, copied, cancel, |_| {})
}

fn verify_source_unchanged_with_hook(
    root: &Path,
    root_identity: &FileIdentity,
    initial: &[SourceEntry],
    copied: &[BackupEntry],
    cancel: &AtomicBool,
    mut after_file_hash: impl FnMut(&Path),
) -> Result<(), String> {
    require_same_directory(root, root_identity, true)?;
    let (current, _) = scan_tree(root, cancel)?;
    if current != initial {
        return Err("Model library changed during backup".into());
    }
    let copied_files = copied
        .iter()
        .filter_map(|entry| match entry {
            BackupEntry::File {
                path,
                bytes,
                sha256,
                ..
            } => Some((path.as_str(), (*bytes, sha256.as_str()))),
            _ => None,
        })
        .collect::<std::collections::BTreeMap<_, _>>();
    for entry in initial {
        if cancel.load(Ordering::Acquire) {
            return Err("Backup cancelled".into());
        }
        let SourceEntry::File {
            relative,
            identity: before,
        } = entry
        else {
            continue;
        };
        let relative_string = safe_relative(relative)?;
        let (expected_bytes, expected_hash) = copied_files
            .get(relative_string.as_str())
            .ok_or("Backup manifest omitted a scanned model file")?;
        verify_file_digest(&root.join(relative), *expected_bytes, expected_hash, cancel)?;
        let after = fs::symlink_metadata(root.join(relative)).map_err(|error| error.to_string())?;
        if identity(&after) != *before {
            return Err("Model library file changed during final backup verification".into());
        }
        after_file_hash(&root.join(relative));
    }
    if cancel.load(Ordering::Acquire) {
        return Err("Backup cancelled".into());
    }
    let (closed, _) = scan_tree(root, cancel)?;
    if closed != initial {
        return Err("Model library changed during final backup verification".into());
    }
    require_same_directory(root, root_identity, true)?;
    Ok(())
}

fn verify_copied_file(
    path: &Path,
    expected_bytes: u64,
    expected_mode: u32,
    expected_hash: &str,
    cancel: &AtomicBool,
) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path).map_err(|error| error.to_string())?;
    if metadata.file_type().is_symlink()
        || !metadata.is_file()
        || metadata.len() != expected_bytes
        || mode(&metadata) != expected_mode
    {
        return Err("Staged model backup file has unexpected type, size, or mode".into());
    }
    verify_file_digest(path, expected_bytes, expected_hash, cancel)
}

fn verify_file_digest(
    path: &Path,
    expected_bytes: u64,
    expected_hash: &str,
    cancel: &AtomicBool,
) -> Result<(), String> {
    let mut file = open_source_nofollow(path)?;
    let opened = file.metadata().map_err(|error| error.to_string())?;
    if !opened.is_file() || opened.len() != expected_bytes {
        return Err("Model file changed during backup verification".into());
    }
    let expected_identity = identity(&opened);
    verify_reader_digest(&mut file, expected_bytes, expected_hash, cancel)?;
    if identity(&file.metadata().map_err(|error| error.to_string())?) != expected_identity {
        return Err("Model file digest changed during backup verification".into());
    }
    Ok(())
}

pub(crate) fn verify_reader_digest(
    file: &mut impl Read,
    expected_bytes: u64,
    expected_hash: &str,
    cancel: &AtomicBool,
) -> Result<(), String> {
    let mut hash = Sha256::new();
    let total=hash_reader(file,cancel,|bytes|hash.update(bytes))?;
    compare_reader_digest(total,expected_bytes,&hash.finish_hex(),expected_hash)
}

pub(crate) fn verify_model_reader_digest_native(
    file: &mut impl Read, expected_bytes:u64, expected_hash:&str, cancel:&AtomicBool,
) -> Result<(),String> {
    let mut hash=crate::media::FileSha256::new();
    let total=hash_reader(file,cancel,|bytes|hash.update(bytes))?;
    compare_reader_digest(total,expected_bytes,&crate::particle_bake::hex(&hash.finish()),expected_hash)
}

fn hash_reader(file:&mut impl Read,cancel:&AtomicBool,mut update:impl FnMut(&[u8])) -> Result<u64,String> {
    let mut buffer = vec![0; COPY_BUFFER_BYTES];
    let mut total = 0u64;
    loop {
        if cancel.load(Ordering::Acquire) {
            return Err("Backup cancelled".into());
        }
        let count = file.read(&mut buffer).map_err(|error| error.to_string())?;
        if count == 0 {
            break;
        }
        total = total
            .checked_add(count as u64)
            .ok_or("Backup verification size overflow")?;
        update(&buffer[..count]);
    }
    Ok(total)
}

fn compare_reader_digest(total:u64,expected_bytes:u64,actual:&str,expected:&str)->Result<(),String> {
    if total != expected_bytes || actual != expected {
        return Err("Model file digest changed during backup verification".into());
    }
    Ok(())
}

fn entry_path(entry: &BackupEntry) -> &str {
    match entry {
        BackupEntry::File { path, .. }
        | BackupEntry::Directory { path, .. }
        | BackupEntry::SymlinkReference { path, .. } => path,
    }
}

fn write_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| error.to_string())?;
    file.write_all(bytes).map_err(|error| error.to_string())?;
    file.sync_all().map_err(|error| error.to_string())
}

fn create_safe_parents(root: &Path, parent: &Path) -> Result<(), String> {
    let relative = parent
        .strip_prefix(root)
        .map_err(|_| "Backup path escaped staging root")?;
    let mut current = root.to_path_buf();
    for part in relative.components() {
        let Component::Normal(part) = part else {
            return Err("Invalid backup directory path".into());
        };
        current.push(part);
        match fs::create_dir(&current) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                let metadata = fs::symlink_metadata(&current).map_err(|error| error.to_string())?;
                if !metadata.is_dir() || metadata.file_type().is_symlink() {
                    return Err("Backup parent is not a real directory".into());
                }
            }
            Err(error) => return Err(error.to_string()),
        }
    }
    Ok(())
}

#[cfg(unix)]
fn open_source_nofollow(path: &Path) -> Result<File, String> {
    use std::os::unix::fs::OpenOptionsExt;
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
        .map_err(|error| error.to_string())
}

#[cfg(not(unix))]
fn open_source_nofollow(path: &Path) -> Result<File, String> {
    let metadata = fs::symlink_metadata(path).map_err(|error| error.to_string())?;
    if metadata.file_type().is_symlink() {
        return Err("Refusing to follow a model-library link".into());
    }
    File::open(path).map_err(|error| error.to_string())
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).map_err(|error| error.to_string())
}

#[cfg(not(unix))]
fn set_mode(_: &Path, _: u32) -> Result<(), String> {
    Ok(())
}

#[cfg(unix)]
fn create_symlink_reference(target: &Path, destination: &Path) -> Result<(), String> {
    std::os::unix::fs::symlink(target, destination).map_err(|error| error.to_string())
}

#[cfg(not(unix))]
fn create_symlink_reference(_: &Path, _: &Path) -> Result<(), String> {
    Err("Model-library symlink backups are unsupported on this platform".into())
}

fn make_owned_tree_removable(root: &Path) {
    fn visit(dir: &Path) {
        let Ok(children) = fs::read_dir(dir) else {
            return;
        };
        for child in children.flatten() {
            let path = child.path();
            let Ok(metadata) = fs::symlink_metadata(&path) else {
                continue;
            };
            if metadata.file_type().is_symlink() {
                continue;
            }
            if metadata.is_dir() {
                let _ = set_mode(&path, 0o700);
                visit(&path);
            }
        }
    }
    let _ = set_mode(root, 0o700);
    visit(root);
}

fn cleanup_owned_stage(
    stage: &Path,
    token: &str,
    expected: &FileIdentity,
    backup_root: &Path,
    backup_identity: &FileIdentity,
) {
    let marker = stage.join(OWNER_NAME);
    if fs::read(&marker).is_ok_and(|bytes| bytes == token.as_bytes())
        && require_same_directory(stage, expected, false).is_ok()
        && require_same_directory(backup_root, backup_identity, false).is_ok()
    {
        make_owned_tree_removable(stage);
        let _ = fs::remove_dir_all(stage);
    }
}

fn require_same_directory(
    path: &Path,
    expected: &FileIdentity,
    exact_metadata: bool,
) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|_| "A configured model-library volume became unavailable".to_string())?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err("A configured model-library directory changed type".into());
    }
    let current = directory_identity(&metadata);
    #[cfg(unix)]
    let same_object = current.device == expected.device && current.inode == expected.inode;
    #[cfg(not(unix))]
    let same_object = path.canonicalize().is_ok_and(|canonical| canonical == path);
    if !same_object || (exact_metadata && current != *expected) {
        return Err("A configured model-library volume changed during backup".into());
    }
    Ok(())
}

#[cfg(unix)]
pub(crate) fn rename_directory_noreplace(source: &Path, destination: &Path) -> std::io::Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let source = CString::new(source.as_os_str().as_bytes())
        .map_err(|_| std::io::ErrorKind::InvalidInput)?;
    let destination = CString::new(destination.as_os_str().as_bytes())
        .map_err(|_| std::io::ErrorKind::InvalidInput)?;
    #[cfg(target_os = "macos")]
    let result = unsafe {
        libc::renameatx_np(
            libc::AT_FDCWD,
            source.as_ptr(),
            libc::AT_FDCWD,
            destination.as_ptr(),
            libc::RENAME_EXCL,
        )
    };
    #[cfg(target_os = "linux")]
    let result = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            source.as_ptr(),
            libc::AT_FDCWD,
            destination.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let result = {
        let _ = (source, destination);
        return Err(std::io::ErrorKind::Unsupported.into());
    };
    if result == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

#[cfg(windows)]
pub(crate) fn rename_directory_noreplace(source: &Path, destination: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileExW;

    fn wide(path: &Path) -> std::io::Result<Vec<u16>> {
        let mut bytes: Vec<u16> = path.as_os_str().encode_wide().collect();
        if bytes.contains(&0) {
            return Err(std::io::ErrorKind::InvalidInput.into());
        }
        bytes.push(0);
        Ok(bytes)
    }
    let source = wide(source)?;
    let destination = wide(destination)?;
    // Both strings are NUL-terminated and remain live for the call. Zero flags
    // forbids replacement and cross-volume copy, even if another writer wins.
    if unsafe { MoveFileExW(source.as_ptr(), destination.as_ptr(), 0) } == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(any(unix, windows)))]
pub(crate) fn rename_directory_noreplace(source: &Path, destination: &Path) -> std::io::Result<()> {
    if destination.exists() {
        return Err(std::io::ErrorKind::AlreadyExists.into());
    }
    fs::rename(source, destination)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU64;

    static NEXT: AtomicU64 = AtomicU64::new(1);

    fn temp_root(label: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "afs-model-library-{label}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).unwrap();
        root.canonicalize().unwrap()
    }

    fn hash(bytes: &[u8]) -> String {
        crate::particle_bake::hex(&crate::particle_bake::sha256(bytes))
    }

    #[test]
    fn backup_limits_bound_entry_paths_metadata_and_serialized_manifest() {
        let mut count = 0;
        reserve_backup_entry(&mut count, 2).unwrap();
        reserve_backup_entry(&mut count, 2).unwrap();
        assert!(reserve_backup_entry(&mut count, 2).is_err());
        assert_eq!(count, 2);

        let mut metadata_bytes = 0;
        charge_metadata_path_with_limit(Path::new("a"), None, &mut metadata_bytes, 260).unwrap();
        assert_eq!(metadata_bytes, 260);
        assert!(
            charge_metadata_path_with_limit(Path::new("b"), None, &mut metadata_bytes, 519)
                .is_err()
        );
        assert_eq!(metadata_bytes, 520);

        let small = serde_json::json!({"path":"weights.bin"});
        let encoded = serde_json::to_vec(&small).unwrap();
        assert_eq!(serialize_bounded(&small, encoded.len()).unwrap(), encoded);
        assert!(serialize_bounded(&small, encoded.len() - 1).is_err());
        assert!(serialize_bounded(&serde_json::json!({"payload":"x".repeat(4096)}), 64).is_err());
    }

    #[test]
    fn configured_directory_availability_rejects_missing_and_symlink_paths() {
        let root = temp_root("availability");
        let directory = root.join("mounted");
        fs::create_dir(&directory).unwrap();
        assert!(configured_directory_available(Some(&directory)));
        assert!(!configured_directory_available(Some(&root.join("offline"))));
        #[cfg(unix)]
        {
            let link = root.join("library-link");
            std::os::unix::fs::symlink(&directory, &link).unwrap();
            assert!(!configured_directory_available(Some(&link)));
        }
        assert!(!configured_directory_available(None));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn streaming_sha256_matches_fips_and_chunk_boundaries() {
        let empty = Sha256::new();
        assert_eq!(
            empty.finish_hex(),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        let mut abc = Sha256::new();
        abc.update(b"abc");
        assert_eq!(
            abc.finish_hex(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );

        for len in [55usize, 56, 63, 64, 65, 4097, 1_048_777] {
            let bytes = (0..len)
                .map(|index| (index.wrapping_mul(37) & 0xff) as u8)
                .collect::<Vec<_>>();
            let mut stream = Sha256::new();
            for chunk in bytes.chunks(113) {
                stream.update(chunk);
            }
            assert_eq!(stream.finish_hex(), hash(&bytes), "length={len}");
        }
    }

    #[test]
    fn backup_streams_verifies_payload_records_links_and_excludes_only_job_scratch() {
        let parent = temp_root("tree");
        let source = parent.join("library");
        let destination = parent.join("backups");
        fs::create_dir(&source).unwrap();
        fs::create_dir(&destination).unwrap();
        fs::create_dir_all(source.join("cache/weights")).unwrap();
        fs::create_dir_all(source.join(".aetherflow/cache/jobs/run-a")).unwrap();
        fs::write(
            source.join("cache/weights/index.bin"),
            b"model cache payload",
        )
        .unwrap();
        fs::write(
            source.join(".aetherflow/cache/jobs/run-a/scratch.bin"),
            b"transient",
        )
        .unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("cache/weights/index.bin", source.join("shared-model-link"))
            .unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("/external/weights.pt", source.join("external-model-link"))
            .unwrap();
        #[cfg(unix)]
        set_mode(&source.join("cache/weights"), 0o555).unwrap();

        let cancelled = AtomicBool::new(false);
        let progress = Mutex::new(BackupProgress::default());
        let external = vec![ExternalBindingReference {
            component: ComponentId::RotoSamSmall,
            path: PathBuf::from("/external/sam.pt"),
            included: false,
        }];
        run_backup(&source, &destination, &external, &cancelled, &progress).unwrap();
        let state = progress.lock().unwrap().clone();
        assert_eq!(state.phase, BackupPhase::Complete);
        assert_eq!(state.files_done, 1);
        assert_eq!(state.bytes_done, b"model cache payload".len() as u64);
        let published = state.destination.unwrap();
        let manifest_path = published.join(MANIFEST_NAME);
        let manifest_bytes = fs::read(&manifest_path).unwrap();
        assert_eq!(hash(&manifest_bytes), state.manifest_sha256.unwrap());
        let manifest: serde_json::Value = serde_json::from_slice(&manifest_bytes).unwrap();
        assert_eq!(
            manifest["excluded_paths"],
            serde_json::json!([".aetherflow/cache/jobs/**"])
        );
        assert_eq!(
            manifest["external_bindings"][0]["component"],
            "roto_sam_small"
        );
        assert_eq!(manifest["external_bindings"][0]["included"], false);
        let entries = manifest["entries"].as_array().unwrap();
        assert!(entries
            .iter()
            .any(|entry| entry["path"] == "cache/weights/index.bin"));
        assert!(!entries.iter().any(|entry| entry["path"]
            .as_str()
            .is_some_and(|path| path.starts_with(".aetherflow/cache/jobs/"))));
        #[cfg(unix)]
        assert!(entries
            .iter()
            .any(|entry| entry["type"] == "symlink_reference"));
        #[cfg(unix)]
        {
            assert_eq!(
                fs::read_link(published.join("library/shared-model-link")).unwrap(),
                PathBuf::from("cache/weights/index.bin")
            );
            assert_eq!(
                fs::read_link(published.join("library/external-model-link")).unwrap(),
                PathBuf::from("/external/weights.pt")
            );
            assert_eq!(
                mode(&fs::symlink_metadata(published.join("library/cache/weights")).unwrap()),
                0o555
            );
            set_mode(&source.join("cache/weights"), 0o755).unwrap();
            set_mode(&published.join("library/cache/weights"), 0o755).unwrap();
        }
        assert_eq!(
            fs::read(published.join("library/cache/weights/index.bin")).unwrap(),
            b"model cache payload"
        );
        assert!(!published.join("library/.aetherflow/cache/jobs").exists());
        fs::remove_dir_all(parent).unwrap();
    }

    #[test]
    fn changed_late_source_and_corrupted_destination_are_rejected() {
        let root = temp_root("mutation");
        let source = root.join("source");
        fs::create_dir(&source).unwrap();
        let file = source.join("weights.bin");
        fs::write(&file, b"before").unwrap();
        let cancelled = AtomicBool::new(false);
        let (inventory, _) = scan_tree(&source, &cancelled).unwrap();
        let copied = vec![BackupEntry::File {
            path: "weights.bin".into(),
            bytes: 6,
            mode: mode(&fs::metadata(&file).unwrap()),
            sha256: hash(b"before"),
        }];
        fs::write(&file, b"after!").unwrap();
        assert!(verify_source_unchanged(
            &source,
            &directory_identity(&fs::metadata(&source).unwrap()),
            &inventory,
            &copied,
            &cancelled
        )
        .is_err());

        let output = root.join("copy.bin");
        fs::write(&output, b"corrupt").unwrap();
        assert!(verify_copied_file(
            &output,
            6,
            mode(&fs::metadata(&output).unwrap()),
            &hash(b"before"),
            &cancelled
        )
        .is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn final_source_rescan_catches_an_earlier_file_changed_during_later_hashes() {
        let root = temp_root("late-close");
        let first = root.join("a.bin");
        let last = root.join("z.bin");
        fs::write(&first, b"first").unwrap();
        fs::write(&last, b"last").unwrap();
        let cancelled = AtomicBool::new(false);
        let (inventory, _) = scan_tree(&root, &cancelled).unwrap();
        let copied = vec![
            BackupEntry::File {
                path: "a.bin".into(),
                bytes: 5,
                mode: mode(&fs::metadata(&first).unwrap()),
                sha256: hash(b"first"),
            },
            BackupEntry::File {
                path: "z.bin".into(),
                bytes: 4,
                mode: mode(&fs::metadata(&last).unwrap()),
                sha256: hash(b"last"),
            },
        ];
        let root_identity = directory_identity(&fs::metadata(&root).unwrap());
        let mut changed = false;
        let result = verify_source_unchanged_with_hook(
            &root,
            &root_identity,
            &inventory,
            &copied,
            &cancelled,
            |path| {
                if !changed && path == first {
                    changed = true;
                    fs::write(&first, b"altered").unwrap();
                }
            },
        );
        assert!(changed);
        assert!(result
            .unwrap_err()
            .contains("changed during final backup verification"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn native_model_hash_matches_exact_reference_and_rejects_bad_bytes() {
        let length=128*1024*1024;
        let digest="254bcc3fc4f27172636df4bf32de9f107f620d559b20d760197e452b97453917";
        let cancel=AtomicBool::new(false);
        let before=std::time::Instant::now();
        verify_reader_digest(&mut std::io::repeat(0).take(length),length,digest,&cancel).unwrap();
        let portable=before.elapsed();
        let before=std::time::Instant::now();
        verify_model_reader_digest_native(&mut std::io::repeat(0).take(length),length,digest,&cancel).unwrap();
        let native=before.elapsed();
        eprintln!("128 MiB synthetic old/native ms: {:.3}/{:.3}",portable.as_secs_f64()*1000.,native.as_secs_f64()*1000.);
        for (byte,n,wanted) in [(1,16,16),(0,15,16),(0,17,16)] {
            assert!(verify_model_reader_digest_native(&mut std::io::repeat(byte).take(n),wanted,digest,&cancel).is_err());
        }
        cancel.store(true,Ordering::Release);
        assert!(verify_model_reader_digest_native(&mut std::io::repeat(0).take(length),length,digest,&cancel).is_err());
    }

    #[test]
    fn cancellation_is_checked_between_digest_chunks() {
        struct CancellingReader<'a> {
            cancel: &'a AtomicBool,
            read_once: bool,
        }
        impl Read for CancellingReader<'_> {
            fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
                if self.read_once {
                    return Ok(0);
                }
                self.read_once = true;
                buffer[0] = b'x';
                self.cancel.store(true, Ordering::Release);
                Ok(1)
            }
        }
        let cancelled = AtomicBool::new(false);
        let mut reader = CancellingReader {
            cancel: &cancelled,
            read_once: false,
        };
        let error = verify_reader_digest(&mut reader, 2, "unused", &cancelled).unwrap_err();
        assert_eq!(error, "Backup cancelled");
    }

    #[test]
    fn partial_cleanup_requires_matching_owner_token_and_stage_identity() {
        let root = temp_root("owned-stage");
        let stage = root.join("stage");
        fs::create_dir(&stage).unwrap();
        fs::write(stage.join(OWNER_NAME), b"known-token").unwrap();
        let stage_identity = directory_identity(&fs::metadata(&stage).unwrap());
        let root_identity = directory_identity(&fs::metadata(&root).unwrap());
        cleanup_owned_stage(
            &stage,
            "wrong-token",
            &stage_identity,
            &root,
            &root_identity,
        );
        assert!(stage.exists());
        cleanup_owned_stage(
            &stage,
            "known-token",
            &stage_identity,
            &root,
            &root_identity,
        );
        assert!(!stage.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn backup_capacity_requires_payload_plus_headroom_and_fails_closed_on_overflow() {
        assert!(ensure_backup_capacity(123, 123 + BACKUP_FREE_RESERVE_BYTES).is_ok());
        assert!(ensure_backup_capacity(123, 122 + BACKUP_FREE_RESERVE_BYTES).is_err());
        assert!(ensure_backup_capacity(u64::MAX, u64::MAX).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn atomic_publish_never_replaces_an_existing_empty_directory() {
        let root = temp_root("noreplace");
        let stage = root.join("stage");
        let destination = root.join("destination");
        fs::create_dir(&stage).unwrap();
        fs::write(stage.join("owned"), b"source").unwrap();
        fs::create_dir(&destination).unwrap();

        let error = rename_directory_noreplace(&stage, &destination).unwrap_err();
        assert!(matches!(error.kind(), std::io::ErrorKind::AlreadyExists));
        assert!(stage.join("owned").is_file());
        assert!(fs::read_dir(&destination).unwrap().next().is_none());
        fs::remove_dir_all(root).unwrap();
    }
}

// Small streaming SHA-256 state: model files are never buffered as a whole.
#[derive(Clone)]
pub(crate) struct Sha256 {
    state: [u32; 8],
    block: [u8; 64],
    used: usize,
    bytes: u64,
}

impl Sha256 {
    pub(crate) fn new() -> Self {
        Self {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
                0x5be0cd19,
            ],
            block: [0; 64],
            used: 0,
            bytes: 0,
        }
    }
    pub(crate) fn update(&mut self, mut data: &[u8]) {
        self.bytes = self.bytes.wrapping_add(data.len() as u64);
        while !data.is_empty() {
            let count = (64 - self.used).min(data.len());
            self.block[self.used..self.used + count].copy_from_slice(&data[..count]);
            self.used += count;
            data = &data[count..];
            if self.used == 64 {
                let block = self.block;
                self.compress(&block);
                self.used = 0;
            }
        }
    }
    pub(crate) fn finish_hex(mut self) -> String {
        let bits = self.bytes.wrapping_mul(8);
        self.block[self.used] = 0x80;
        self.used += 1;
        if self.used > 56 {
            self.block[self.used..].fill(0);
            let block = self.block;
            self.compress(&block);
            self.block = [0; 64];
            self.used = 0;
        }
        self.block[self.used..56].fill(0);
        self.block[56..].copy_from_slice(&bits.to_be_bytes());
        let block = self.block;
        self.compress(&block);
        let mut bytes = [0u8; 32];
        for (i, word) in self.state.iter().enumerate() {
            bytes[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        crate::particle_bake::hex(&bytes)
    }
    fn compress(&mut self, block: &[u8; 64]) {
        const K: [u32; 64] = [
            0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
            0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
            0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
            0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
            0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
            0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
            0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
            0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
            0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
            0xc67178f2,
        ];
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes(block[i * 4..i * 4 + 4].try_into().unwrap());
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (state, value) in self.state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *state = state.wrapping_add(value);
        }
    }
}
