//! Bounded recovery checkpoints. Never writes the original project or source assets.
use crate::{
    document::{Document, MAX_JSON_BYTES},
    error, storage, Result,
};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

pub const MAX_FILES: usize = 192;
const ARCHIVE_NAME: &str = "Archive";
const MAX_TOTAL_BYTES: u64 = MAX_FILES as u64 * MAX_JSON_BYTES as u64;
const MAX_ACCOUNTED_ENTRIES: usize = 65_536;
static TEMP: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckpointStatus {
    pub path: PathBuf,
    /// Number of bake references that could not be copied into Recovery.
    /// Those references remain in the checkpoint and will load as unavailable.
    pub unavailable_bakes: usize,
}

struct BakeCopy {
    recovery_reference: crate::particle_bake::ParticleBakeRef,
    source_reference: crate::particle_bake::ParticleBakeRef,
    source_root: PathBuf,
    destination: PathBuf,
    bytes: u64,
}

pub fn directory() -> Option<PathBuf> {
    if let Some(path) = crate::app_profile::local_test_path("Recovery") {
        Some(path)
    } else if cfg!(target_os = "windows") {
        std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("AetherFlow/Recovery"))
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME")
            .map(|p| PathBuf::from(p).join("Library/Application Support/AetherFlow/Recovery"))
    } else {
        std::env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".local/state")))
            .map(|p| p.join("AetherFlow/Recovery"))
    }
}

/// Lists direct checkpoints and archived checkpoints. The native recovery picker
/// opens `root`, so archive entries remain reachable by opening its `Archive` folder.
pub fn files(root: &Path) -> Result<Vec<PathBuf>> {
    if !root.exists() {
        return Ok(vec![]);
    }
    let mut files = checkpoint_entries(root)?;
    let archive = root.join(ARCHIVE_NAME);
    if real_directory_or_absent(&archive)? {
        files.extend(checkpoint_entries(&archive)?);
    }
    files.sort();
    Ok(files)
}

pub fn checkpoint(
    root: &Path,
    key: &str,
    sequence: u64,
    doc: &Document,
    fault: storage::Fault,
) -> Result<PathBuf> {
    checkpoint_with_status(root, key, sequence, doc, fault).map(|result| result.path)
}

pub fn checkpoint_with_status(
    root: &Path,
    key: &str,
    sequence: u64,
    doc: &Document,
    fault: storage::Fault,
) -> Result<CheckpointStatus> {
    if key.is_empty()
        || key.len() > 128
        || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err(error(
            "INVALID_VALUE",
            "recovery key",
            "Invalid recovery identity",
        ));
    }
    doc.validate()?;
    fs::create_dir_all(root).map_err(ioerr)?;
    let root_meta = fs::symlink_metadata(root).map_err(ioerr)?;
    if !root_meta.file_type().is_dir() {
        return Err(error(
            "INVALID_PATH",
            "recovery",
            "Recovery path is not a directory",
        ));
    }
    let path = root.join(format!("recovery-{key}-{}.afp", sequence % 3));
    let path_exists = match fs::symlink_metadata(&path) {
        Ok(meta) => {
            if !meta.file_type().is_file() {
                return Err(error(
                    "INVALID_PATH",
                    "recovery",
                    "Checkpoint slot is not a regular file",
                ));
            }
            if !is_checkpoint_filename(&path.file_name().unwrap_or_default().to_string_lossy())
                || storage::open_with_base(&path, root).is_err()
            {
                return Err(error(
                    "INVALID_PATH",
                    "recovery",
                    "Checkpoint slot is not a verified recovery file",
                ));
            }
            true
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => return Err(ioerr(e)),
    };

    let root = root.canonicalize().map_err(ioerr)?;
    let (staged_doc, bake_copies, unavailable_bakes) = prepare_bake_copies(&root, doc)?;
    let bytes = storage::project_bytes(&staged_doc, &path)?;
    let new_bake_bytes = bake_copies
        .iter()
        .filter(|copy| !copy.destination.exists())
        .map(|copy| copy.bytes)
        .fold(0u64, u64::saturating_add);
    let current_bytes = recovery_bytes(&root)?;
    // Reserve both pending/final links while the old checkpoint remains intact.
    if current_bytes
        .saturating_add((bytes.len() as u64).saturating_mul(2))
        .saturating_add(new_bake_bytes.saturating_mul(2))
        > MAX_TOTAL_BYTES
    {
        return Err(error(
            "RECOVERY_FULL",
            "recovery",
            "Recovery byte safety limit reached, including nested caches and staging headroom; archive or move checkpoints before continuing",
        ));
    }

    for copy in &bake_copies {
        stage_bake_copy(&root, copy)?;
    }

    // Stage under a hidden private directory: incomplete writes are neither listed
    // as checkpoints nor eligible for archival. Use a unique path and clean only it.
    let pending_dir = root.join(".pending");
    ensure_private_directory(&pending_dir)?;
    let pending = pending_path(&pending_dir, key, sequence);
    stage(&pending, &bytes, fault)?;
    let staged = (|| {
        // The document was validated before serialization; parse it once more before
        // making any old checkpoint eligible for relocation.
        let staged_bytes = storage::read_bounded(&pending)?;
        let mut parsed = storage::parse_project(&staged_bytes)?;
        crate::roto::migrate_effects(&mut parsed);
        parsed.validate()
    })();
    if let Err(e) = staged {
        let _ = fs::remove_file(&pending);
        return Err(e);
    }

    let mut archived = None;
    let full = match active_checkpoint_count(&root) {
        Ok(count) => !path_exists && count >= MAX_FILES,
        Err(e) => {
            let _ = fs::remove_file(&pending);
            return Err(e);
        }
    };
    if full {
        let archive_dir = root.join(ARCHIVE_NAME);
        let result = (|| {
            let candidate = oldest_verified_checkpoint(&root)?.ok_or_else(|| {
                error(
                    "RECOVERY_FULL",
                    "recovery",
                    "No safe checkpoint can be archived",
                )
            })?;
            ensure_private_directory(&archive_dir)?;
            move_to_archive(&candidate, &archive_dir).map(|destination| (candidate, destination))
        })();
        match result {
            Ok(moved) => archived = Some(moved),
            Err(e) => {
                let _ = fs::remove_file(&pending);
                return Err(e);
            }
        }
    }

    // Promote without overwriting a concurrent app's slot. Existing slots retain
    // the original atomic replacement behavior after successful staging.
    let promoted = if path_exists {
        storage::atomic_write(&path, &bytes, storage::Fault::None)
    } else {
        fs::hard_link(&pending, &path).map_err(ioerr)
    };
    if let Err(e) = promoted {
        if let Some((source, destination)) = archived {
            let _ = move_back_from_archive(&destination, &source);
        }
        let _ = fs::remove_file(&pending);
        return Err(e);
    }
    if !path_exists {
        if let Err(e) = fs::remove_file(&pending) {
            // Both links contain the complete checkpoint, so leave the promoted
            // root copy valid and report the cleanup issue.
            return Err(ioerr(e));
        }
    } else {
        let _ = fs::remove_file(&pending);
    }
    Ok(CheckpointStatus {
        path,
        unavailable_bakes,
    })
}

fn prepare_bake_copies(
    recovery_root: &Path,
    document: &Document,
) -> Result<(Document, Vec<BakeCopy>, usize)> {
    use std::collections::HashMap;

    let has_bakes = document
        .compositions
        .iter()
        .flat_map(|composition| &composition.layers)
        .flat_map(|layer| &layer.effects)
        .any(|effect| effect.simulation_bake.is_some());
    if !has_bakes {
        return Ok((document.clone(), Vec::new(), 0));
    }
    let cache = recovery_root.join("Particle Cache");
    let cache_exists = match fs::symlink_metadata(&cache) {
        Ok(meta) if meta.file_type().is_symlink() || !meta.is_dir() => {
            return Err(error(
                "INVALID_PATH",
                "recovery cache",
                "Particle Cache is not a real directory",
            ));
        }
        Ok(_) => true,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => return Err(ioerr(e)),
    };

    let mut staged = document.clone();
    let mut copies = Vec::new();
    let mut by_hash = HashMap::<String, String>::new();
    let mut metadata_by_hash = HashMap::<String, crate::particle_bake::ParticleBakeRef>::new();
    for reference in staged
        .compositions
        .iter_mut()
        .flat_map(|composition| &mut composition.layers)
        .flat_map(|layer| &mut layer.effects)
        .filter_map(|effect| effect.simulation_bake.as_mut())
    {
        let digest = reference.sidecar_sha256.clone();
        if let Some(relative) = by_hash.get(&digest) {
            if metadata_by_hash
                .get(&digest)
                .is_none_or(|metadata| !same_bake_metadata(reference, metadata))
            {
                continue;
            }
            reference.path.clone_from(relative);
            reference.resolved_project_root = Some(recovery_root.to_path_buf());
            continue;
        }

        let filename = format!("bake-{digest}.afspb");
        let relative = format!("Particle Cache/{filename}");
        let destination = cache.join(filename);
        if cache_exists {
            match fs::symlink_metadata(&destination) {
                Ok(meta) if meta.file_type().is_symlink() || !meta.is_file() => {
                    return Err(error(
                        "INVALID_PATH",
                        "recovery cache",
                        "Particle bake destination is not a regular file",
                    ));
                }
                Ok(meta) if meta.len() as usize > crate::particle_bake::MAX_BAKE_BYTES => {
                    return Err(error(
                        "LIMIT_EXCEEDED",
                        "recovery cache",
                        "Particle bake destination exceeds its size limit",
                    ));
                }
                Ok(_) => {
                    let mut candidate = reference.clone();
                    candidate.path.clone_from(&relative);
                    candidate.resolved_project_root = Some(recovery_root.to_path_buf());
                    if !recovery_bake_matches(recovery_root, &candidate) {
                        return Err(error(
                            "CACHE_CONFLICT",
                            "recovery cache",
                            "Hash-named particle bake destination conflicts with its reference",
                        ));
                    }
                    reference.path.clone_from(&relative);
                    reference.resolved_project_root = Some(recovery_root.to_path_buf());
                    by_hash.insert(digest, relative.clone());
                    metadata_by_hash.insert(reference.sidecar_sha256.clone(), reference.clone());
                    continue;
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(ioerr(e)),
            }
        }

        let source_root = reference.resolved_project_root.clone();
        let Some(source_root) = source_root else {
            continue;
        };
        let source_path =
            match crate::particle_bake::resolve_project_bake(&source_root, &reference.path) {
                Ok(path) => path,
                Err(_) => continue,
            };
        let bake = match crate::particle_bake::load_reference(&source_root, reference) {
            Ok(bake) => bake,
            Err(_) => continue,
        };
        let Ok(encoded) = bake.encode() else {
            continue;
        };
        if crate::particle_bake::hex(&crate::particle_bake::sha256(&encoded)) != digest {
            continue;
        }
        let Ok(source_len) = fs::metadata(source_path).map(|metadata| metadata.len()) else {
            continue;
        };
        if source_len != encoded.len() as u64 {
            continue;
        }
        let candidate = crate::particle_bake::ParticleBakeRef {
            path: relative.clone(),
            resolved_project_root: Some(recovery_root.to_path_buf()),
            ..reference.clone()
        };
        copies.push(BakeCopy {
            recovery_reference: candidate,
            source_reference: reference.clone(),
            source_root,
            destination,
            bytes: encoded.len() as u64,
        });
        by_hash.insert(digest, relative.clone());
        metadata_by_hash.insert(reference.sidecar_sha256.clone(), reference.clone());
        reference.path = relative;
        reference.resolved_project_root = Some(recovery_root.to_path_buf());
    }
    let mut unavailable = 0usize;
    for reference in staged
        .compositions
        .iter_mut()
        .flat_map(|composition| &mut composition.layers)
        .flat_map(|layer| &mut layer.effects)
        .filter_map(|effect| effect.simulation_bake.as_mut())
    {
        let Some(relative) = by_hash.get(&reference.sidecar_sha256) else {
            unavailable = unavailable.saturating_add(1);
            continue;
        };
        if metadata_by_hash
            .get(&reference.sidecar_sha256)
            .is_none_or(|metadata| !same_bake_metadata(reference, metadata))
        {
            unavailable = unavailable.saturating_add(1);
            continue;
        }
        reference.path.clone_from(relative);
        reference.resolved_project_root = Some(recovery_root.to_path_buf());
    }
    Ok((staged, copies, unavailable))
}

fn same_bake_metadata(
    left: &crate::particle_bake::ParticleBakeRef,
    right: &crate::particle_bake::ParticleBakeRef,
) -> bool {
    left.format_version == right.format_version
        && left.algorithm_version == right.algorithm_version
        && left.start_frame == right.start_frame
        && left.end_frame_exclusive == right.end_frame_exclusive
        && left.fps == right.fps
        && left.width == right.width
        && left.height == right.height
        && left.fingerprint_sha256 == right.fingerprint_sha256
        && left.sidecar_sha256 == right.sidecar_sha256
}

fn stage_bake_copy(recovery_root: &Path, copy: &BakeCopy) -> Result<()> {
    let directory = recovery_root.join("Particle Cache");
    ensure_private_directory(&directory)?;
    match fs::symlink_metadata(&copy.destination) {
        Ok(meta) if meta.file_type().is_symlink() || !meta.is_file() => {
            return Err(error(
                "INVALID_PATH",
                "recovery cache",
                "Particle bake destination is not a regular file",
            ));
        }
        Ok(_) => {
            if recovery_bake_matches(recovery_root, &copy.recovery_reference) {
                return Ok(());
            }
            return Err(error(
                "CACHE_CONFLICT",
                "recovery cache",
                "Hash-named particle bake destination conflicts with its reference",
            ));
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(ioerr(e)),
    }
    let bake = crate::particle_bake::load_reference(&copy.source_root, &copy.source_reference)
        .map_err(|_| {
            error(
                "INVALID_PARTICLE_BAKE",
                "recovery",
                "Particle bake changed before recovery copy",
            )
        })?;
    let bytes = bake.encode().map_err(|_| {
        error(
            "INVALID_PARTICLE_BAKE",
            "recovery",
            "Could not encode particle bake",
        )
    })?;
    if bytes.len() as u64 != copy.bytes
        || crate::particle_bake::hex(&crate::particle_bake::sha256(&bytes))
            != copy.recovery_reference.sidecar_sha256
    {
        return Err(error(
            "INVALID_PARTICLE_BAKE",
            "recovery",
            "Particle bake changed before recovery copy",
        ));
    }
    let temp = directory.join(format!(
        ".pending-{}-{}.afspb",
        std::process::id(),
        TEMP.fetch_add(1, Ordering::Relaxed)
    ));
    stage(&temp, &bytes, storage::Fault::None)?;
    match fs::hard_link(&temp, &copy.destination) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            let valid = recovery_bake_matches(recovery_root, &copy.recovery_reference);
            let _ = fs::remove_file(&temp);
            if valid {
                return Ok(());
            }
            return Err(error(
                "CACHE_CONFLICT",
                "recovery cache",
                "Hash-named particle bake destination conflicts with its reference",
            ));
        }
        Err(e) => {
            let _ = fs::remove_file(&temp);
            return Err(ioerr(e));
        }
    }
    fs::remove_file(&temp).map_err(ioerr)?;
    if recovery_bake_matches(recovery_root, &copy.recovery_reference) {
        Ok(())
    } else {
        Err(error(
            "INVALID_PARTICLE_BAKE",
            "recovery",
            "Staged particle bake failed verification",
        ))
    }
}

fn recovery_bake_matches(
    recovery_root: &Path,
    reference: &crate::particle_bake::ParticleBakeRef,
) -> bool {
    use std::io::Read;

    let Ok(path) = crate::particle_bake::resolve_project_bake(recovery_root, &reference.path)
    else {
        return false;
    };
    let Ok(file) = fs::File::open(path) else {
        return false;
    };
    let mut bytes = Vec::new();
    if file
        .take((crate::particle_bake::MAX_BAKE_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .is_err()
        || bytes.len() > crate::particle_bake::MAX_BAKE_BYTES
        || crate::particle_bake::hex(&crate::particle_bake::sha256(&bytes))
            != reference.sidecar_sha256
    {
        return false;
    }
    let Ok(bake) = crate::particle_bake::ParticleBake::decode(&bytes) else {
        return false;
    };
    reference.format_version == crate::particle_bake::FORMAT_VERSION
        && reference.algorithm_version == bake.algorithm_version
        && reference.start_frame == bake.start_frame
        && reference.end_frame_exclusive == bake.end_frame_exclusive
        && reference.fps == bake.fps
        && reference.width == bake.width
        && reference.height == bake.height
        && reference.fingerprint_sha256 == crate::particle_bake::hex(&bake.fingerprint)
}

pub fn restore(path: &Path) -> Result<Document> {
    let parent = path.parent().unwrap_or(Path::new("."));
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if parent.file_name().is_some_and(|name| name == ARCHIVE_NAME)
        && is_managed_archive_filename(&name)
    {
        let recovery_root = parent.parent().unwrap_or(parent);
        storage::open_with_base(path, recovery_root)
    } else {
        storage::open(path)
    }
}

fn checkpoint_entries(dir: &Path) -> Result<Vec<PathBuf>> {
    if !real_directory_or_absent(dir)? {
        return Ok(vec![]);
    }
    let mut result = Vec::new();
    for entry in fs::read_dir(dir).map_err(ioerr)? {
        let entry = entry.map_err(ioerr)?;
        if entry.file_type().map_err(ioerr)?.is_file()
            && is_recovery_filename(&entry.file_name().to_string_lossy())
        {
            result.push(entry.path());
        }
    }
    Ok(result)
}

fn active_checkpoint_count(root: &Path) -> Result<usize> {
    Ok(checkpoint_entries(root)?.len())
}

fn is_checkpoint_filename(name: &str) -> bool {
    let Some(body) = name
        .strip_prefix("recovery-")
        .and_then(|s| s.strip_suffix(".afp"))
    else {
        return false;
    };
    let Some((key, slot)) = body.rsplit_once('-') else {
        return false;
    };
    !key.is_empty()
        && key.len() <= 128
        && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && matches!(slot, "0" | "1" | "2")
}

fn is_recovery_filename(name: &str) -> bool {
    name.starts_with("recovery-") && Path::new(name).extension().is_some_and(|ext| ext == "afp")
}

fn is_managed_archive_filename(name: &str) -> bool {
    if is_checkpoint_filename(name) {
        return true;
    }
    let Some(body) = name
        .strip_prefix("recovery-")
        .and_then(|s| s.strip_suffix(".afp"))
    else {
        return false;
    };
    let Some((checkpoint, collision)) = body.rsplit_once("-archived-") else {
        return false;
    };
    let original = format!("recovery-{checkpoint}.afp");
    is_checkpoint_filename(&original)
        && collision.split_once('-').is_some_and(|(attempt, nonce)| {
            !attempt.is_empty()
                && !nonce.is_empty()
                && attempt.bytes().all(|b| b.is_ascii_digit())
                && nonce.bytes().all(|b| b.is_ascii_digit())
        })
}

fn oldest_verified_checkpoint(root: &Path) -> Result<Option<PathBuf>> {
    let mut eligible = Vec::new();
    for path in checkpoint_entries(root)? {
        if !is_checkpoint_filename(
            path.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .as_ref(),
        ) {
            continue;
        }
        // Open against the recovery root so relative assets and bake references
        // are validated with the same base they will use after archive restore.
        if storage::open_with_base(&path, root).is_ok() {
            let modified = fs::metadata(&path)
                .and_then(|m| m.modified())
                .unwrap_or(UNIX_EPOCH);
            eligible.push((modified, path));
        }
    }
    eligible.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    Ok(eligible.into_iter().next().map(|(_, path)| path))
}

fn ensure_private_directory(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_dir() => Ok(()),
        Ok(_) => Err(error(
            "INVALID_PATH",
            "recovery",
            "Recovery subfolder is not a directory",
        )),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => fs::create_dir(path).map_err(ioerr),
        Err(e) => Err(ioerr(e)),
    }
}

fn real_directory_or_absent(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) => Ok(meta.file_type().is_dir()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(ioerr(e)),
    }
}

fn pending_path(dir: &Path, key: &str, sequence: u64) -> PathBuf {
    let nonce = TEMP.fetch_add(1, Ordering::Relaxed);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    dir.join(format!(
        ".pending-{key}-{sequence}-{now}-{}-{nonce}.afp",
        std::process::id()
    ))
}

fn stage(path: &Path, bytes: &[u8], fault: storage::Fault) -> Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(ioerr)?;
    let result = (|| {
        if fault == storage::Fault::DuringWrite {
            file.write_all(&bytes[..bytes.len() / 2]).map_err(ioerr)?;
            return Err(error(
                "IO_ERROR",
                "temp.write",
                "injected partial write failure",
            ));
        }
        file.write_all(bytes).map_err(ioerr)?;
        file.sync_all().map_err(ioerr)?;
        drop(file);
        if fault == storage::Fault::BeforeReplace {
            return Err(error("IO_ERROR", "replace", "injected replacement failure"));
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(path);
    }
    result
}

fn recovery_bytes(root: &Path) -> Result<u64> {
    regular_file_bytes(root)
}

fn regular_file_bytes(dir: &Path) -> Result<u64> {
    if !real_directory_or_absent(dir)? {
        return Ok(0);
    }
    let mut total = 0u64;
    let mut pending = vec![(dir.to_path_buf(), 0usize)];
    let mut entries = 0usize;
    while let Some((current, depth)) = pending.pop() {
        if depth >= 64 {
            return Err(error(
                "LIMIT_EXCEEDED",
                "recovery",
                "Recovery folder nesting exceeds the safety limit",
            ));
        }
        for entry in fs::read_dir(current).map_err(ioerr)? {
            entries = entries.saturating_add(1);
            if entries > MAX_ACCOUNTED_ENTRIES {
                return Err(error(
                    "LIMIT_EXCEEDED",
                    "recovery",
                    "Recovery folder contains too many entries to inspect safely",
                ));
            }
            let entry = entry.map_err(ioerr)?;
            let path = entry.path();
            let metadata = fs::symlink_metadata(&path).map_err(ioerr)?;
            let kind = metadata.file_type();
            if kind.is_symlink() {
                continue;
            }
            if kind.is_file() {
                total = total.saturating_add(metadata.len());
            } else if kind.is_dir() {
                pending.push((path, depth + 1));
            }
        }
    }
    Ok(total)
}

fn move_to_archive(source: &Path, archive: &Path) -> Result<PathBuf> {
    let name = source
        .file_name()
        .ok_or_else(|| error("INVALID_PATH", "recovery", "Checkpoint name required"))?;
    for attempt in 0..u32::MAX {
        let destination = if attempt == 0 {
            archive.join(name)
        } else {
            let nonce = TEMP.fetch_add(1, Ordering::Relaxed);
            let stem = name
                .to_string_lossy()
                .strip_suffix(".afp")
                .unwrap_or("recovery")
                .to_owned();
            archive.join(format!("{stem}-archived-{attempt}-{nonce}.afp"))
        };
        match fs::hard_link(source, &destination) {
            Ok(()) => {
                if let Err(e) = fs::remove_file(source) {
                    let _ = fs::remove_file(&destination);
                    return Err(ioerr(e));
                }
                return Ok(destination);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(ioerr(e)),
        }
    }
    Err(error(
        "RECOVERY_IO",
        "recovery",
        "Could not choose an archive filename",
    ))
}

fn move_back_from_archive(archived: &Path, original: &Path) -> Result<()> {
    fs::hard_link(archived, original).map_err(ioerr)?;
    fs::remove_file(archived).map_err(ioerr)
}

fn ioerr(e: std::io::Error) -> crate::Error {
    error("RECOVERY_IO", "recovery", &e.to_string())
}
