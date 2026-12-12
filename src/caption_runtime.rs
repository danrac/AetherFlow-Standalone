//! Verified installation of the grouped caption runtime.
//!
//! The app bundle carries an immutable install source. Installation copies that
//! exact flattened tree to the app-support root and verifies every byte before
//! atomically making it active. Explicit download actions enroll the same receipt.
use crate::particle_bake::sha256;
mod download;
pub use download::{
    automatic_download_available, automatic_download_bytes, prepare_downloaded_component_source,
    PreparedSource,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

// The measured Windows PyAV/CPU runtime plus pinned models has 621 entries
// and 411,720,204 bytes. Keep its bounded envelope separate from the Mac one.
#[cfg(target_os = "windows")]
pub const MAX_ENTRIES: usize = 1024;
#[cfg(not(target_os = "windows"))]
pub const MAX_ENTRIES: usize = 512;
#[cfg(target_os = "windows")]
pub const MAX_BYTES: u64 = 512 * 1024 * 1024;
#[cfg(not(target_os = "windows"))]
pub const MAX_BYTES: u64 = 350 * 1024 * 1024;
const MANIFEST_NAME: &str = "install-manifest.json";
const MANIFEST_MAX_BYTES: u64 = 1024 * 1024;
const MAX_REPAIR_DEPTH: usize = 64;
const LEGACY_FORMAT: u32 = 1;
const FORMAT: u32 = 2;
static TEMP_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ManagedState {
    Absent,
    /// A verified private receipt records that both optional components were
    /// explicitly removed. It suppresses legacy roots while allowing install.
    Empty,
    Valid {
        bytes: u64,
    },
    Repairable {
        bytes: u64,
        components: Vec<CaptionComponent>,
    },
    Damaged,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RepairOutcome {
    pub bytes: u64,
    pub components: Vec<CaptionComponent>,
    /// Cleanup did not remove every known archived path. Preserved contents
    /// may be a partial damaged copy if cleanup stopped after removing entries.
    pub previous_copy_retained: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackageAssessment {
    pub payload_available: bool,
    pub managed: ManagedState,
    pub installed_components: Vec<CaptionComponent>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq, Ord, PartialOrd)]
#[serde(rename_all = "snake_case")]
pub enum CaptionComponent {
    Transcribe,
    Translate,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
enum EntryOwner {
    Shared,
    Transcribe,
    Translate,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackageStatus {
    pub payload_present: bool,
    pub payload_available: bool,
    pub managed: ManagedState,
    pub installed_components: Vec<CaptionComponent>,
    pub busy: bool,
}

impl PackageStatus {
    pub fn can_install(&self) -> bool {
        self.payload_available
            && !self.busy
            && matches!(self.managed, ManagedState::Absent | ManagedState::Empty)
    }
    pub fn can_remove(&self) -> bool {
        !self.busy
            && matches!(
                self.managed,
                ManagedState::Valid { .. } | ManagedState::Empty
            )
    }

    pub fn has_component(&self, component: CaptionComponent) -> bool {
        self.installed_components.contains(&component)
    }

    pub fn can_install_component(&self, component: CaptionComponent) -> bool {
        self.payload_available
            && !self.busy
            && !matches!(
                self.managed,
                ManagedState::Damaged | ManagedState::Repairable { .. }
            )
            && !self.has_component(component)
    }

    pub fn can_remove_component(&self, component: CaptionComponent) -> bool {
        !self.busy
            && matches!(self.managed, ManagedState::Valid { .. })
            && self.has_component(component)
    }

    pub fn can_repair(&self) -> bool {
        self.payload_available
            && !self.busy
            && matches!(self.managed, ManagedState::Repairable { .. })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
struct Manifest {
    format: u32,
    package: String,
    target_os: String,
    target_arch: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    components: Vec<CaptionComponent>,
    entries: Vec<Entry>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
struct Entry {
    path: String,
    kind: String,
    size: u64,
    mode: u32,
    sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    owner: Option<EntryOwner>,
}

/// Read and validate an install manifest and its adjacent flattened payload.
pub fn validate_payload(payload: &Path, manifest_path: &Path) -> Result<u64, String> {
    let manifest = read_manifest(manifest_path)?;
    verify_tree(payload, &manifest, false)
}

/// Inspect the managed destination without changing it. Symlinks and unknown
/// contents are classified as damaged so runtime resolution can fail closed.
pub fn managed_state(root: &Path) -> ManagedState {
    match managed_info(root) {
        Ok((_, components)) if components.is_empty() => ManagedState::Empty,
        Ok((bytes, _)) => ManagedState::Valid { bytes },
        Err(_) if matches!(fs::symlink_metadata(root), Err(ref error) if error.kind() == std::io::ErrorKind::NotFound) => {
            ManagedState::Absent
        }
        Err(_) => ManagedState::Damaged,
    }
}

/// Install a complete package using a same-directory staging tree and rename.
/// `busy` is supplied by the language job coordinator; tests inject it directly.
pub fn install_at(
    payload: &Path,
    manifest_path: &Path,
    destination: &Path,
    busy: bool,
) -> Result<u64, String> {
    install_with_hook(payload, manifest_path, destination, busy, |_| Ok(()))
}

/// Install or replace one operation's files while preserving the other
/// verified component and shared runtime files.
pub fn install_component_at(
    payload: &Path,
    manifest_path: &Path,
    destination: &Path,
    component: CaptionComponent,
    busy: bool,
) -> Result<(u64, Vec<CaptionComponent>), String> {
    install_component_with_hook(payload, manifest_path, destination, component, busy, |_| {
        Ok(())
    })
}

/// Inspect package source and managed root once for the background Runtime
/// Manager status request. Repairability is only advertised against a payload
/// that passed full manifest and content verification.
pub fn assess_package(payload: Option<(&Path, &Path)>, root: Option<&Path>) -> PackageAssessment {
    let source_manifest =
        payload.and_then(|(root, manifest)| verified_payload_manifest(root, manifest).ok());
    let payload_available = source_manifest.is_some();
    let (managed, installed_components) = match root {
        None => (ManagedState::Absent, Vec::new()),
        Some(root) if matches!(fs::symlink_metadata(root), Err(ref error) if error.kind() == std::io::ErrorKind::NotFound) => {
            (ManagedState::Absent, Vec::new())
        }
        Some(root) => match managed_info(root) {
            Ok((_, components)) if components.is_empty() => (ManagedState::Empty, components),
            Ok((bytes, components)) => (ManagedState::Valid { bytes }, components),
            Err(_) => match source_manifest.as_ref() {
                Some(source) => match inspect_repairable_root(root, source) {
                    Ok((bytes, receipt)) => {
                        let components = receipt.components.clone();
                        (
                            ManagedState::Repairable {
                                bytes,
                                components: components.clone(),
                            },
                            components,
                        )
                    }
                    Err(_) => (ManagedState::Damaged, Vec::new()),
                },
                None => (ManagedState::Damaged, Vec::new()),
            },
        },
    };
    PackageAssessment {
        payload_available,
        managed,
        installed_components,
    }
}

/// Reconstruct all selected components from the verified payload. Ordinary
/// install stays strict; only an explicit Repair action calls this operation.
pub fn repair_managed_at(
    payload: &Path,
    manifest_path: &Path,
    destination: &Path,
    busy: bool,
) -> Result<RepairOutcome, String> {
    repair_managed_with_hook(payload, manifest_path, destination, busy, |_| Ok(()))
}

fn repair_managed_with_hook(
    payload: &Path,
    manifest_path: &Path,
    destination: &Path,
    busy: bool,
    mut hook: impl FnMut(bool) -> Result<(), String>,
) -> Result<RepairOutcome, String> {
    if busy {
        return Err("Caption jobs are active".into());
    }
    let source_manifest = verified_payload_manifest(payload, manifest_path)?;
    let (expected_bytes, receipt) = inspect_repairable_root(destination, &source_manifest)?;
    let components = receipt.components.clone();
    let repaired_manifest = manifest_for_components(&source_manifest, &components)?;

    let parent = destination
        .parent()
        .ok_or_else(|| "Invalid managed runtime destination".to_string())?;
    create_private_parent(parent)?;
    let staging = create_sibling_directory(destination, "repair")?;
    let result = (|| {
        copy_tree(payload, &staging, &repaired_manifest)?;
        let manifest_bytes = serde_json::to_vec(&repaired_manifest)
            .map_err(|_| "Could not serialize caption package inventory".to_string())?;
        write_new(&staging.join(MANIFEST_NAME), &manifest_bytes, 0o600)?;
        let bytes = verify_tree(&staging, &repaired_manifest, true)?;
        hook(false)?;

        // Re-read the receipt and re-walk immediately before moving the old
        // tree so additions or type changes during staging fail closed.
        let (current_bytes, current_receipt) =
            inspect_repairable_root(destination, &source_manifest)?;
        if current_bytes != expected_bytes || current_receipt != receipt {
            return Err("Managed caption package changed during repair; it was preserved".into());
        }
        let backup_container = create_sibling_directory(destination, "repair-previous")?;
        let backup = backup_container.join("package");
        if rename_directory_noreplace(destination, &backup).is_err() {
            let _ = fs::remove_dir(&backup_container);
            return Err("Could not stage the damaged caption package; it was preserved".into());
        }
        if inspect_repairable_root(&backup, &source_manifest).is_err() {
            let restored = rename_directory_noreplace(&backup, destination).is_ok();
            if restored {
                let _ = fs::remove_dir(&backup_container);
                return Err(
                    "Managed caption package changed during repair; it was restored".into(),
                );
            }
            return Err(
                "Managed caption package changed during repair; the previous copy was preserved"
                    .into(),
            );
        }
        if let Err(error) = hook(true) {
            let restored = rename_directory_noreplace(&backup, destination).is_ok();
            if restored {
                let _ = fs::remove_dir(&backup_container);
                return Err(error);
            }
            return Err("Repair was interrupted; the previous package copy was preserved".into());
        }
        if rename_directory_noreplace(&staging, destination).is_err() {
            let restored = rename_directory_noreplace(&backup, destination).is_ok();
            if restored {
                let _ = fs::remove_dir(&backup_container);
                return Err(
                    "Caption runtime repair could not be completed; the previous package was restored"
                        .into(),
                );
            }
            return Err(
                "Caption runtime repair could not be completed; the previous package was preserved"
                    .into(),
            );
        }
        let previous_copy_retained = retire_repair_backup(&backup, &backup_container, &receipt);
        Ok(RepairOutcome {
            bytes,
            components,
            previous_copy_retained,
        })
    })();
    if lexists(&staging) {
        let _ = remove_partial_stage(&staging, &repaired_manifest);
    }
    result
}

fn install_component_with_hook(
    payload: &Path,
    manifest_path: &Path,
    destination: &Path,
    component: CaptionComponent,
    busy: bool,
    hook: impl FnMut(bool) -> Result<(), String>,
) -> Result<(u64, Vec<CaptionComponent>), String> {
    install_component_source_with_hook(
        payload,
        manifest_path,
        destination,
        component,
        busy,
        false,
        hook,
    )
}

// Source-enrolled format-2 predecessor shipped before the notarizable app layout.
// Hashes cover normalized receipts (including model hashes), for each supported
// component subset. A self-authored receipt is not upgrade authorization.
const UPGRADE_PREDECESSORS: &[&str] = &[
    // Owner-published Windows 1.0.1; transcribe, translate, and combined receipts.
    "cf3a1378a7d1700c64ba2fe0b4f3375813c17ff2e85ff86071d2e8ef3f928008",
    "ed421a10b4e87bcff78b18bc4f6fd44974a0298f50eea98c564ed905f6225d25",
    "3114264209c5da40654decd1d0cefd3d313cbea75c1a3fd6774889201b850ad7",
    // Published Windows 1.0.0; transcribe, translate, and combined receipts.
    "40af8295d58ff5d61f0b46e0cccf8af74ed2d200c6e0e339ba7f7c73af1bd346",
    "5b91651f55f7edc1193410f590fe97e16f4bb528ea34685dbcb3339b90bbe91d",
    "991f04a01f9798b541315a215a388881e94cad3b253432d4f7ed463e3636dcb5",
    "5872660dd9f3dfcd3ddc9f9f965ffc249e3de28fad5c5e64a52126aaf642e76f",
    "f612dd502dbf9460badef9979bcf3d58b4e38238b0745c72afdac52800f67633",
    "4e99e91e492ad0bb732c760e9bb3c5c8ac47026cdab097fb014417c8f3c89b8b",
];

fn receipt_fingerprint(manifest: &Manifest) -> Result<String, String> {
    let bytes = serde_json::to_vec(manifest).map_err(|e| e.to_string())?;
    Ok(hex(&sha256(&bytes)))
}

fn verified_existing_receipt(destination: &Path) -> Result<Option<Manifest>, String> {
    if !lexists(destination) {
        return Ok(None);
    }
    ensure_private_managed_root(destination)?;
    let manifest = normalize_manifest(read_managed_manifest(destination)?)?;
    verify_tree(destination, &manifest, true)?;
    Ok(Some(manifest))
}

/// True only after verifying the complete installed tree against this build's
/// source-pinned catalog. Used to resume grouped downloads without redownloading.
pub fn managed_matches_current_catalog(destination: &Path) -> Result<bool, String> {
    let Some(installed) = verified_existing_receipt(destination)? else {
        return Ok(false);
    };
    if installed.components.is_empty() {
        return Ok(false);
    }
    let current = download::current_manifest()?;
    Ok(installed == manifest_for_components(&current, &installed.components)?)
}

fn automatic_upgrade_components(
    installed: Option<&Manifest>,
    offered: &Manifest,
    requested: CaptionComponent,
    predecessors: &[&str],
) -> Result<Option<Vec<CaptionComponent>>, String> {
    let Some(installed) = installed else {
        return Ok(None);
    };
    if installed.components.is_empty()
        || *installed == manifest_for_components(offered, &installed.components)?
    {
        return Ok(None);
    }
    let fingerprint = receipt_fingerprint(installed)?;
    if !predecessors.contains(&fingerprint.as_str()) {
        return Err(
            "This caption package is not an enrolled upgrade predecessor; its files were preserved"
                .into(),
        );
    }
    let mut components = installed.components.clone();
    if !components.contains(&requested) {
        components.push(requested);
        components.sort();
    }
    // Prove every retained component exists in the new source before download.
    manifest_for_components(offered, &components)?;
    Ok(Some(components))
}

/// Install one operation, upgrading an enrolled predecessor's complete selected
/// component set in one transaction. Downloads never modify the active tree.
pub fn install_automatic_component_at(
    destination: &Path,
    requested: CaptionComponent,
    cancel: &std::sync::atomic::AtomicBool,
    progress: impl Fn(crate::runtime_locations::InstallProgress),
) -> Result<(u64, Vec<CaptionComponent>), String> {
    crate::runtime_download::check_cancel(cancel)?;
    let offered = download::current_manifest()?;
    let before = verified_existing_receipt(destination)?;
    let union =
        automatic_upgrade_components(before.as_ref(), &offered, requested, UPGRADE_PREDECESSORS)?;
    let Some(components) = union else {
        let source =
            prepare_downloaded_component_source(requested, destination, cancel, &progress)?;
        return install_downloaded_component_at(
            &source.payload,
            &source.manifest,
            destination,
            requested,
            false,
            cancel,
        );
    };
    progress(crate::runtime_locations::InstallProgress {
        phase: "Preparing caption runtime upgrade; keeping installed operations".into(),
        bytes_done: 0,
        bytes_total: None,
    });
    let source = download::prepare_downloaded_components_source(
        &components,
        destination,
        cancel,
        &progress,
    )?;
    let selected = manifest_for_components(&offered, &components)?;
    upgrade_components_with_hook(
        &source.payload,
        destination,
        &selected,
        before.as_ref().expect("upgrade has predecessor"),
        |_| crate::runtime_download::check_cancel(cancel),
    )
}

fn upgrade_components_with_hook(
    payload: &Path,
    destination: &Path,
    selected: &Manifest,
    predecessor: &Manifest,
    mut hook: impl FnMut(bool) -> Result<(), String>,
) -> Result<(u64, Vec<CaptionComponent>), String> {
    hook(false)?;
    verify_tree(payload, selected, false)?;
    if verified_existing_receipt(destination)?.as_ref() != Some(predecessor) {
        return Err("Installed caption package changed during upgrade; it was preserved".into());
    }
    let staging = create_sibling_directory(destination, "upgrade")?;
    let result = (|| {
        for entry in &selected.entries {
            hook(false)?;
            copy_entry(payload, &staging, entry)?;
        }
        let manifest_bytes = serde_json::to_vec(selected).map_err(|e| e.to_string())?;
        write_new(&staging.join(MANIFEST_NAME), &manifest_bytes, 0o600)?;
        let bytes = verify_tree(&staging, selected, true)?;
        hook(false)?;
        if verified_existing_receipt(destination)?.as_ref() != Some(predecessor) {
            return Err(
                "Installed caption package changed during upgrade; it was preserved".into(),
            );
        }
        let container = create_sibling_directory(destination, "upgrade-previous")?;
        let backup = container.join("package");
        if rename_directory_noreplace(destination, &backup).is_err() {
            let _ = fs::remove_dir(&container);
            return Err("Could not stage the previous caption package; it was preserved".into());
        }
        let publish = (|| {
            if verified_existing_receipt(&backup)?.as_ref() != Some(predecessor) {
                return Err("Previous caption package changed during upgrade".to_string());
            }
            hook(true)?;
            rename_directory_noreplace(&staging, destination)
                .map_err(|_| "Could not activate the caption upgrade".to_string())
        })();
        if let Err(error) = publish {
            if rename_directory_noreplace(&backup, destination).is_ok() {
                let _ = fs::remove_dir(&container);
            }
            return Err(format!("{error}; the previous package was preserved"));
        }
        // Commit boundary: finish receipt/binding even if cancellation arrives
        // now. Cleanup refuses changed or unexpected backup entries.
        let _previous_copy_retained = retire_repair_backup(&backup, &container, predecessor);
        Ok((bytes, selected.components.clone()))
    })();
    if lexists(&staging) {
        let _ = remove_partial_stage(&staging, selected);
    }
    result
}

/// Install a downloaded component from a selected/shared source while using the
/// complete enrolled manifest to check compatibility with retained components.
/// Callers must supply the source-pinned catalog manifest, never remote metadata.
pub fn install_downloaded_component_at(
    payload: &Path,
    manifest_path: &Path,
    destination: &Path,
    component: CaptionComponent,
    busy: bool,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<(u64, Vec<CaptionComponent>), String> {
    install_component_source_with_hook(
        payload,
        manifest_path,
        destination,
        component,
        busy,
        true,
        |_| crate::runtime_download::check_cancel(cancel),
    )
}

#[allow(clippy::too_many_arguments)]
fn install_component_source_with_hook(
    payload: &Path,
    manifest_path: &Path,
    destination: &Path,
    component: CaptionComponent,
    busy: bool,
    selected_source: bool,
    mut hook: impl FnMut(bool) -> Result<(), String>,
) -> Result<(u64, Vec<CaptionComponent>), String> {
    if busy {
        return Err("Caption jobs are active".into());
    }
    let payload_bytes = read_bounded(manifest_path, MANIFEST_MAX_BYTES)?;
    let parsed_payload_manifest = parse_manifest(&payload_bytes)?;
    let payload_manifest = normalize_manifest(parsed_payload_manifest)?;
    if selected_source {
        let selected = manifest_for_components(&payload_manifest, &[component])?;
        verify_tree(payload, &selected, false)?;
    } else {
        verify_tree(payload, &payload_manifest, false)?;
    }
    if !payload_manifest.components.contains(&component) {
        return Err("The selected caption component is not available in this package".into());
    }
    ensure_real_directory(payload)?;

    let parent = destination
        .parent()
        .ok_or_else(|| "Invalid managed runtime destination".to_string())?;
    create_private_parent(parent)?;
    let existing_manifest = if lexists(destination) {
        ensure_private_managed_root(destination)?;
        let current = read_managed_manifest(destination)?;
        verify_tree(destination, &current, true)?;
        Some(normalize_manifest(current)?)
    } else {
        None
    };
    let present = existing_manifest
        .as_ref()
        .map(|manifest| manifest.components.clone())
        .unwrap_or_default();
    if let Some(current) = &existing_manifest {
        ensure_compatible_retained_entries(current, &payload_manifest, component)?;
    }

    let mut components = present;
    if !components.contains(&component) {
        components.push(component);
        components.sort();
    }
    let mut entries = Vec::new();
    for entry in &payload_manifest.entries {
        if entry.owner == Some(EntryOwner::Shared)
            || entry.owner == Some(owner_for_component(component))
        {
            entries.push(entry.clone());
        }
    }
    if let Some(current) = &existing_manifest {
        let keep_owner = owner_for_component(other_component(component));
        entries.extend(
            current
                .entries
                .iter()
                .filter(|entry| entry.owner == Some(keep_owner))
                .cloned(),
        );
    }
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    let manifest = Manifest {
        format: FORMAT,
        package: "aetherflow-caption-runtime".into(),
        target_os: std::env::consts::OS.into(),
        target_arch: std::env::consts::ARCH.into(),
        components,
        entries,
    };
    validate_manifest_ownership(&manifest)?;

    let staging = create_sibling_directory(destination, "install")?;
    let result = (|| {
        for entry in &manifest.entries {
            let source = if entry.owner == Some(EntryOwner::Shared)
                || entry.owner == Some(owner_for_component(component))
            {
                payload
            } else {
                destination
            };
            copy_entry(source, &staging, entry)?;
        }
        let manifest_bytes = serde_json::to_vec(&manifest)
            .map_err(|_| "Could not serialize caption package inventory".to_string())?;
        write_new(&staging.join(MANIFEST_NAME), &manifest_bytes, 0o600)?;
        let bytes = verify_tree(&staging, &manifest, true)?;
        hook(false)?;
        promote_staged(destination, &staging, &mut hook)?;
        Ok((bytes, manifest.components.clone()))
    })();
    if lexists(&staging) {
        let _ = remove_partial_stage(&staging, &manifest);
    }
    result
}

/// Remove one operation component and preserve shared files and the other
/// installed component. The last operation leaves a minimal verified receipt
/// so development or bundled roots cannot silently re-enable removed models.
pub fn remove_component_at(
    destination: &Path,
    component: CaptionComponent,
    busy: bool,
) -> Result<(u64, Vec<CaptionComponent>), String> {
    remove_component_with_hook(destination, component, busy, |_| Ok(()))
}

fn remove_component_with_hook(
    destination: &Path,
    component: CaptionComponent,
    busy: bool,
    mut hook: impl FnMut(bool) -> Result<(), String>,
) -> Result<(u64, Vec<CaptionComponent>), String> {
    if busy {
        return Err("Caption jobs are active".into());
    }
    ensure_private_managed_root(destination)?;
    let source_manifest = read_managed_manifest(destination)?;
    verify_tree(destination, &source_manifest, true)?;
    let source_manifest = normalize_manifest(source_manifest)?;
    if !source_manifest.components.contains(&component) {
        return Err("The selected caption component is not installed".into());
    }
    let components = source_manifest
        .components
        .iter()
        .copied()
        .filter(|value| *value != component)
        .collect::<Vec<_>>();
    let removed_owner = owner_for_component(component);
    let entries = if components.is_empty() {
        Vec::new()
    } else {
        source_manifest
            .entries
            .iter()
            .filter(|entry| entry.owner != Some(removed_owner))
            .cloned()
            .collect::<Vec<_>>()
    };
    let manifest = Manifest {
        format: FORMAT,
        package: source_manifest.package,
        target_os: source_manifest.target_os,
        target_arch: source_manifest.target_arch,
        components,
        entries,
    };
    validate_manifest_ownership(&manifest)?;
    let staging = create_sibling_directory(destination, "remove")?;
    let result = (|| {
        for entry in &manifest.entries {
            copy_entry(destination, &staging, entry)?;
        }
        let manifest_bytes = serde_json::to_vec(&manifest)
            .map_err(|_| "Could not serialize caption package inventory".to_string())?;
        write_new(&staging.join(MANIFEST_NAME), &manifest_bytes, 0o600)?;
        let bytes = verify_tree(&staging, &manifest, true)?;
        hook(false)?;
        promote_staged(destination, &staging, &mut hook)?;
        Ok((bytes, manifest.components.clone()))
    })();
    if lexists(&staging) {
        let _ = remove_partial_stage(&staging, &manifest);
    }
    result
}

fn install_with_hook(
    payload: &Path,
    manifest_path: &Path,
    destination: &Path,
    busy: bool,
    mut hook: impl FnMut(bool) -> Result<(), String>,
) -> Result<u64, String> {
    if busy {
        return Err("Caption jobs are active".into());
    }
    let manifest_bytes = read_bounded(manifest_path, MANIFEST_MAX_BYTES)?;
    let manifest = parse_manifest(&manifest_bytes)?;
    let bytes = verify_tree(payload, &manifest, false)?;
    ensure_real_directory(payload)?;
    let parent = destination
        .parent()
        .ok_or_else(|| "Invalid managed runtime destination".to_string())?;
    create_private_parent(parent)?;
    if lexists(destination) {
        validate_managed(destination).map_err(|_| {
            "Existing caption runtime is not a verified app-managed package".to_string()
        })?;
    }

    let staging = create_sibling_directory(destination, "install")?;
    let result = (|| {
        copy_tree(payload, &staging, &manifest)?;
        write_new(&staging.join(MANIFEST_NAME), &manifest_bytes, 0o600)?;
        verify_tree(&staging, &manifest, true)?;
        hook(false)?;

        let had_previous = lexists(destination);
        if had_previous {
            validate_managed(destination).map_err(|_| {
                "Existing caption runtime is not a verified app-managed package".to_string()
            })?;
        }
        let backup_container = if had_previous {
            Some(create_sibling_directory(destination, "previous")?)
        } else {
            None
        };
        let backup = backup_container
            .as_ref()
            .map(|container| container.join("package"));
        if had_previous {
            if validate_managed(destination).is_err() {
                if let Some(container) = &backup_container {
                    let _ = fs::remove_dir(container);
                }
                return Err("Existing caption runtime changed during installation".into());
            }
            if fs::rename(destination, backup.as_ref().expect("backup allocated")).is_err() {
                if let Some(container) = &backup_container {
                    let _ = fs::remove_dir(container);
                }
                return Err("Could not stage the existing caption runtime".into());
            }
        }
        if let Err(error) = hook(true) {
            if let Some(backup) = &backup {
                if !lexists(destination) && fs::rename(backup, destination).is_ok() {
                    if let Some(container) = &backup_container {
                        let _ = fs::remove_dir(container);
                    }
                }
            }
            return Err(error);
        }
        if fs::rename(&staging, destination).is_err() {
            if let Some(backup) = &backup {
                if !lexists(destination) && fs::rename(backup, destination).is_ok() {
                    if let Some(container) = &backup_container {
                        let _ = fs::remove_dir(container);
                    }
                }
            }
            return Err("Caption runtime installation could not be completed; the previous package was preserved".into());
        }
        if let (Some(backup), Some(container)) = (&backup, &backup_container) {
            // The old tree was verified both before and immediately before rename.
            validate_managed(backup).map_err(|_| {
                "New caption runtime installed, but the previous verified copy could not be retired".to_string()
            })?;
            fs::remove_dir_all(backup).map_err(|_| {
                "New caption runtime installed; the previous verified copy remains archived"
                    .to_string()
            })?;
            fs::remove_dir(container).map_err(|_| {
                "Caption package installed; an unrelated file remains beside the previous copy"
                    .to_string()
            })?;
        }
        Ok(bytes)
    })();
    if lexists(&staging) {
        let _ = remove_partial_stage(&staging, &manifest);
    }
    result
}

/// Remove only an exact, manifest-verified managed package. Unknown additions,
/// links, malformed markers, and active inference jobs are preserved.
pub fn remove_at(destination: &Path, busy: bool) -> Result<(), String> {
    if busy {
        return Err("Caption jobs are active".into());
    }
    let manifest = read_managed_manifest(destination)?;
    verify_tree(destination, &manifest, true)?;
    let quarantine = create_sibling_directory(destination, "remove")?;
    let quarantined_package = quarantine.join("package");
    if fs::rename(destination, &quarantined_package).is_err() {
        let _ = fs::remove_dir(&quarantine);
        return Err("Could not stage the verified caption package for removal".into());
    }
    if verify_tree(&quarantined_package, &manifest, true).is_err() {
        let _ = fs::rename(&quarantined_package, destination);
        let _ = fs::remove_dir(&quarantine);
        return Err("Caption package changed during removal; the package was preserved".into());
    }
    if fs::remove_dir_all(&quarantined_package).is_err() {
        if verify_tree(&quarantined_package, &manifest, true).is_ok() {
            if !lexists(destination) && fs::rename(&quarantined_package, destination).is_ok() {
                let _ = fs::remove_dir(&quarantine);
                return Err(
                    "Could not remove the caption package; the verified copy was restored".into(),
                );
            }
            return Err(
                "Could not complete caption package removal; the verified copy remains preserved"
                    .into(),
            );
        }
        return Err(
            "Caption package removal stopped after files changed; remaining files were preserved"
                .into(),
        );
    }
    fs::remove_dir(&quarantine)
        .map_err(|_| "Caption package removed; unrelated files remain beside it".to_string())?;
    Ok(())
}

pub fn validate_managed(root: &Path) -> Result<u64, String> {
    managed_info(root).map(|(bytes, _)| bytes)
}

pub fn managed_info(root: &Path) -> Result<(u64, Vec<CaptionComponent>), String> {
    ensure_private_managed_root(root)?;
    let manifest = read_managed_manifest(root)?;
    let bytes = verify_tree(root, &manifest, true)?;
    let components = normalize_manifest(manifest)?.components;
    Ok((bytes, components))
}

pub fn managed_components(root: &Path) -> Result<Vec<CaptionComponent>, String> {
    managed_info(root).map(|(_, components)| components)
}

fn verified_payload_manifest(payload: &Path, manifest_path: &Path) -> Result<Manifest, String> {
    let manifest = read_manifest(manifest_path)?;
    verify_tree(payload, &manifest, false)?;
    normalize_manifest(manifest)
}

fn manifest_for_components(
    payload: &Manifest,
    components: &[CaptionComponent],
) -> Result<Manifest, String> {
    if components.is_empty()
        || components.windows(2).any(|pair| pair[0] >= pair[1])
        || components
            .iter()
            .any(|component| !payload.components.contains(component))
    {
        return Err("Managed caption component selection is invalid".into());
    }
    let selected: std::collections::BTreeSet<_> = components.iter().copied().collect();
    let entries = payload
        .entries
        .iter()
        .filter(|entry| match entry.owner {
            Some(EntryOwner::Shared) => true,
            Some(EntryOwner::Transcribe) => selected.contains(&CaptionComponent::Transcribe),
            Some(EntryOwner::Translate) => selected.contains(&CaptionComponent::Translate),
            None => false,
        })
        .cloned()
        .collect::<Vec<_>>();
    let manifest = Manifest {
        format: FORMAT,
        package: payload.package.clone(),
        target_os: payload.target_os.clone(),
        target_arch: payload.target_arch.clone(),
        components: components.to_vec(),
        entries,
    };
    validate_manifest_ownership(&manifest)?;
    Ok(manifest)
}

fn inspect_repairable_root(root: &Path, payload: &Manifest) -> Result<(u64, Manifest), String> {
    ensure_private_managed_root(root)?;
    let receipt = normalize_manifest(read_managed_manifest(root)?)?;
    if receipt.components.is_empty()
        || receipt.package != payload.package
        || receipt.target_os != payload.target_os
        || receipt.target_arch != payload.target_arch
    {
        return Err("Managed caption receipt does not match this app payload".into());
    }
    let expected = manifest_for_components(payload, &receipt.components)?;
    if receipt.entries != expected.entries {
        return Err("Managed caption receipt is incompatible with this app payload".into());
    }
    let expected_by_path = receipt
        .entries
        .iter()
        .map(|entry| (entry.path.as_str(), entry))
        .collect::<BTreeMap<_, _>>();
    let mut count = 0usize;
    let mut actual_bytes = 0u64;
    walk_repair_namespace(
        root,
        root,
        &expected_by_path,
        &mut count,
        &mut actual_bytes,
        0,
    )?;
    let expected_bytes = receipt
        .entries
        .iter()
        .filter(|entry| entry.kind == "file")
        .try_fold(0u64, |sum, entry| sum.checked_add(entry.size))
        .filter(|sum| *sum <= MAX_BYTES)
        .ok_or("Caption package exceeds the size limit")?;
    Ok((expected_bytes, receipt))
}

fn walk_repair_namespace(
    root: &Path,
    current: &Path,
    expected: &BTreeMap<&str, &Entry>,
    count: &mut usize,
    total_bytes: &mut u64,
    depth: usize,
) -> Result<(), String> {
    if depth > MAX_REPAIR_DEPTH {
        return Err("Managed caption package directory nesting exceeds the repair limit".into());
    }
    for item in fs::read_dir(current)
        .map_err(|_| "Could not inspect managed caption package".to_string())?
    {
        let path = item
            .map_err(|_| "Could not inspect managed caption package entry".to_string())?
            .path();
        let relative = path
            .strip_prefix(root)
            .map_err(|_| "Invalid managed caption path".to_string())?;
        let text = relative
            .to_str()
            .ok_or("Managed caption path is not UTF-8")?
            .replace(std::path::MAIN_SEPARATOR, "/");
        validate_relative_path(&text)?;
        if text == MANIFEST_NAME {
            continue;
        }
        let entry = expected
            .get(text.as_str())
            .ok_or("Managed caption package contains an unknown entry")?;
        let metadata = fs::symlink_metadata(&path)
            .map_err(|_| "Could not inspect managed caption package entry".to_string())?;
        if metadata.file_type().is_symlink() {
            return Err("Managed caption package contains a symbolic link".into());
        }
        let is_dir = metadata.file_type().is_dir();
        let is_file = metadata.file_type().is_file();
        if (entry.kind == "dir" && !is_dir) || (entry.kind == "file" && !is_file) {
            return Err("Managed caption package entry has an unexpected type".into());
        }
        if !is_dir && !is_file {
            return Err("Managed caption package contains a special file".into());
        }
        *count = (*count)
            .checked_add(1)
            .filter(|count| *count <= MAX_ENTRIES)
            .ok_or("Managed caption package has too many entries")?;
        if is_file {
            *total_bytes = total_bytes
                .checked_add(metadata.len())
                .filter(|size| *size <= MAX_BYTES)
                .ok_or("Managed caption package exceeds the size limit")?;
        }
        if is_dir {
            walk_repair_namespace(root, &path, expected, count, total_bytes, depth + 1)?;
        }
    }
    Ok(())
}

fn retire_repair_backup(backup: &Path, container: &Path, receipt: &Manifest) -> bool {
    let Ok(actual_receipt) = read_managed_manifest(backup).and_then(normalize_manifest) else {
        return true;
    };
    if actual_receipt != *receipt || audit_repair_namespace(backup, receipt).is_err() {
        return true;
    }
    retire_repair_backup_with_hook(backup, container, receipt, || Ok(())).is_err()
}

fn retire_repair_backup_with_hook(
    backup: &Path,
    container: &Path,
    receipt: &Manifest,
    after_open: impl FnMut() -> Result<(), String>,
) -> Result<(), String> {
    #[cfg(unix)]
    {
        let mut after_open = after_open;
        use std::os::fd::AsRawFd;
        let root = open_directory_nofollow(backup)?;
        let container_parent = open_directory_nofollow(
            container
                .parent()
                .ok_or_else(|| "Invalid managed caption container".to_string())?,
        )?;
        let container_fd = open_directory_nofollow(container)?;
        if mode(
            &root
                .metadata()
                .map_err(|_| "Could not inspect archived package".to_string())?,
        ) != 0o700
            || mode(
                &container_fd
                    .metadata()
                    .map_err(|_| "Could not inspect repair container".to_string())?,
            ) != 0o700
        {
            return Err("Repair archive permissions changed during cleanup".into());
        }
        ensure_child_directory_is_fd(&container_fd, "package", &root)?;
        after_open()?;
        ensure_child_directory_is_fd(&container_fd, "package", &root)?;

        // Re-scan after acquiring descriptors and immediately before deleting.
        // All subsequent path walks are relative to held directory descriptors.
        audit_repair_namespace(backup, receipt)?;
        for entry in receipt.entries.iter().filter(|entry| entry.kind == "file") {
            unlink_expected_at(root.as_raw_fd(), &entry.path, false, MAX_BYTES)?;
        }

        let mut directories = receipt
            .entries
            .iter()
            .filter(|entry| entry.kind == "dir")
            .collect::<Vec<_>>();
        directories.sort_by_key(|entry| std::cmp::Reverse(entry.path.matches('/').count()));
        for entry in directories {
            unlink_expected_at(root.as_raw_fd(), &entry.path, true, 0)?;
        }
        audit_repair_namespace(backup, receipt)?;
        remove_manifest_at(root.as_raw_fd(), receipt)?;

        // Verify the package name still denotes the held directory before
        // unlinking it. The container itself is private and opened without
        // following links; if a concurrent entry remains, removal fails closed.
        ensure_child_directory_is_fd(&container_fd, "package", &root)?;
        if unsafe {
            libc::unlinkat(
                container_fd.as_raw_fd(),
                c"package".as_ptr(),
                libc::AT_REMOVEDIR,
            )
        } != 0
        {
            return Err("Previous package directory changed during cleanup".into());
        }
        drop(root);
        let container_name = container
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| "Invalid managed caption container".to_string())?;
        ensure_child_directory_is_fd(&container_parent, container_name, &container_fd)?;
        let container_name = std::ffi::CString::new(container_name)
            .map_err(|_| "Invalid managed caption container".to_string())?;
        if unsafe {
            libc::unlinkat(
                container_parent.as_raw_fd(),
                container_name.as_ptr(),
                libc::AT_REMOVEDIR,
            )
        } != 0
        {
            return Err("Previous package container changed during cleanup".into());
        }
        drop(container_fd);
        drop(container_parent);
        Ok(())
    }
    #[cfg(not(unix))]
    {
        let _ = (backup, container, receipt, after_open);
        Err("Safe managed package cleanup is unavailable on this platform".into())
    }
}

#[cfg(unix)]
fn open_directory_nofollow(path: &Path) -> Result<File, String> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut options = OpenOptions::new();
    options
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC);
    let file = options
        .open(path)
        .map_err(|_| "Could not open managed caption directory safely".to_string())?;
    if !file
        .metadata()
        .map_err(|_| "Could not inspect managed caption directory".to_string())?
        .is_dir()
    {
        return Err("Managed caption path is not a directory".into());
    }
    Ok(file)
}

#[cfg(unix)]
fn open_directory_at(
    parent_fd: libc::c_int,
    name: &std::ffi::CStr,
) -> Result<Option<File>, String> {
    use std::os::fd::FromRawFd;
    let fd = unsafe {
        libc::openat(
            parent_fd,
            name.as_ptr(),
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        )
    };
    if fd < 0 {
        if std::io::Error::last_os_error().kind() == std::io::ErrorKind::NotFound {
            return Ok(None);
        }
        return Err("Managed caption directory changed during cleanup".into());
    }
    Ok(Some(unsafe { File::from_raw_fd(fd) }))
}

#[cfg(unix)]
fn open_parent_at(
    root_fd: libc::c_int,
    relative: &str,
) -> Result<Option<(File, std::ffi::CString)>, String> {
    use std::{
        ffi::CString,
        os::fd::{AsRawFd, FromRawFd},
    };
    validate_relative_path(relative)?;
    let mut parts = relative.split('/').collect::<Vec<_>>();
    let leaf = parts
        .pop()
        .ok_or_else(|| "Invalid managed caption path".to_string())?;
    let leaf = CString::new(leaf).map_err(|_| "Invalid managed caption path".to_string())?;
    let duplicate = unsafe { libc::dup(root_fd) };
    if duplicate < 0 {
        return Err("Could not hold managed caption directory".into());
    }
    let mut parent = unsafe { File::from_raw_fd(duplicate) };
    for part in parts {
        let name = CString::new(part).map_err(|_| "Invalid managed caption path".to_string())?;
        let Some(next) = open_directory_at(parent.as_raw_fd(), &name)? else {
            return Ok(None);
        };
        parent = next;
    }
    Ok(Some((parent, leaf)))
}

#[cfg(unix)]
fn stat_at(parent_fd: libc::c_int, name: &std::ffi::CStr) -> Result<libc::stat, String> {
    let mut stat = std::mem::MaybeUninit::<libc::stat>::uninit();
    if unsafe {
        libc::fstatat(
            parent_fd,
            name.as_ptr(),
            stat.as_mut_ptr(),
            libc::AT_SYMLINK_NOFOLLOW,
        )
    } != 0
    {
        return Err("Managed caption entry changed during cleanup".into());
    }
    Ok(unsafe { stat.assume_init() })
}

#[cfg(unix)]
fn unlink_expected_at(
    root_fd: libc::c_int,
    relative: &str,
    directory: bool,
    max_size: u64,
) -> Result<(), String> {
    use std::os::fd::AsRawFd;
    let Some((parent, name)) = open_parent_at(root_fd, relative)? else {
        return Ok(());
    };
    let mut stat = std::mem::MaybeUninit::<libc::stat>::uninit();
    if unsafe {
        libc::fstatat(
            parent.as_raw_fd(),
            name.as_ptr(),
            stat.as_mut_ptr(),
            libc::AT_SYMLINK_NOFOLLOW,
        )
    } != 0
    {
        if std::io::Error::last_os_error().kind() == std::io::ErrorKind::NotFound {
            return Ok(());
        }
        return Err("Managed caption entry changed during cleanup".into());
    }
    let stat = unsafe { stat.assume_init() };
    let kind = stat.st_mode & libc::S_IFMT;
    let expected_kind = if directory {
        libc::S_IFDIR
    } else {
        libc::S_IFREG
    };
    if kind != expected_kind || (!directory && (stat.st_size < 0 || stat.st_size as u64 > max_size))
    {
        return Err("Managed caption entry changed during cleanup".into());
    }
    let flags = if directory { libc::AT_REMOVEDIR } else { 0 };
    if unsafe { libc::unlinkat(parent.as_raw_fd(), name.as_ptr(), flags) } != 0 {
        return Err("Could not remove managed caption entry safely".into());
    }
    Ok(())
}

#[cfg(unix)]
fn ensure_child_directory_is_fd(parent: &File, name: &str, child: &File) -> Result<(), String> {
    use std::{ffi::CString, os::fd::AsRawFd};
    let name = CString::new(name).map_err(|_| "Invalid managed caption directory".to_string())?;
    let named = stat_at(parent.as_raw_fd(), &name)?;
    let opened = child
        .metadata()
        .map_err(|_| "Could not inspect managed caption directory".to_string())?;
    use std::os::unix::fs::MetadataExt;
    if named.st_mode & libc::S_IFMT != libc::S_IFDIR
        || named.st_dev as u64 != opened.dev()
        || named.st_ino != opened.ino()
    {
        return Err("Managed caption directory changed during cleanup".into());
    }
    Ok(())
}

#[cfg(unix)]
fn remove_manifest_at(root_fd: libc::c_int, receipt: &Manifest) -> Result<(), String> {
    use std::os::{fd::FromRawFd, unix::fs::MetadataExt};
    let name = std::ffi::CString::new(MANIFEST_NAME).expect("constant has no NUL");
    let fd = unsafe {
        libc::openat(
            root_fd,
            name.as_ptr(),
            libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        )
    };
    if fd < 0 {
        return Err("Could not read managed caption receipt safely".into());
    }
    let mut file = unsafe { File::from_raw_fd(fd) };
    let metadata = file
        .metadata()
        .map_err(|_| "Could not inspect managed caption receipt".to_string())?;
    if !metadata.is_file()
        || metadata.len() == 0
        || metadata.len() > MANIFEST_MAX_BYTES
        || mode(&metadata) != 0o600
    {
        return Err("Invalid managed caption receipt".into());
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    Read::take(&mut file, MANIFEST_MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Could not read managed caption receipt".to_string())?;
    if bytes.len() as u64 != metadata.len()
        || bytes.len() as u64 > MANIFEST_MAX_BYTES
        || normalize_manifest(parse_manifest(&bytes)?)? != *receipt
    {
        return Err("Managed caption receipt changed during cleanup".into());
    }
    let named = stat_at(root_fd, &name)?;
    if named.st_mode & libc::S_IFMT != libc::S_IFREG
        || named.st_dev as u64 != metadata.dev()
        || named.st_ino != metadata.ino()
    {
        return Err("Managed caption receipt changed during cleanup".into());
    }
    if unsafe { libc::unlinkat(root_fd, name.as_ptr(), 0) } != 0 {
        return Err("Could not remove managed caption receipt safely".into());
    }
    Ok(())
}

fn audit_repair_namespace(root: &Path, receipt: &Manifest) -> Result<(), String> {
    ensure_private_managed_root(root)?;
    let expected = receipt
        .entries
        .iter()
        .map(|entry| (entry.path.as_str(), entry))
        .collect::<BTreeMap<_, _>>();
    let mut count = 0usize;
    let mut total_bytes = 0u64;
    walk_repair_namespace(root, root, &expected, &mut count, &mut total_bytes, 0)
}

fn read_managed_manifest(root: &Path) -> Result<Manifest, String> {
    ensure_real_directory(root)?;
    let path = root.join(MANIFEST_NAME);
    let metadata =
        fs::symlink_metadata(&path).map_err(|_| "Missing managed manifest".to_string())?;
    if !metadata.file_type().is_file()
        || is_reparse_point(&metadata)
        || metadata.len() == 0
        || metadata.len() > MANIFEST_MAX_BYTES
    {
        return Err("Invalid managed manifest".into());
    }
    // Windows inherits ACLs; the portable mode adapter deliberately returns 0.
    // Requiring Unix owner-only permission bits there rejects our own receipt.
    #[cfg(unix)]
    if mode(&metadata) != 0o600 {
        return Err("Invalid managed manifest".into());
    }
    parse_manifest(&read_bounded(&path, MANIFEST_MAX_BYTES)?)
}

fn read_manifest(path: &Path) -> Result<Manifest, String> {
    parse_manifest(&read_bounded(path, MANIFEST_MAX_BYTES)?)
}

fn parse_manifest(bytes: &[u8]) -> Result<Manifest, String> {
    let manifest: Manifest =
        serde_json::from_slice(bytes).map_err(|_| "Invalid package manifest".to_string())?;
    if !matches!(manifest.format, LEGACY_FORMAT | FORMAT)
        || manifest.package != "aetherflow-caption-runtime"
        || manifest.target_os != std::env::consts::OS
        || manifest.target_arch != std::env::consts::ARCH
        || (manifest.entries.is_empty()
            && !(manifest.format == FORMAT && manifest.components.is_empty()))
        || manifest.entries.len() > MAX_ENTRIES
    {
        return Err("Unsupported or oversized caption package manifest".into());
    }
    match manifest.format {
        LEGACY_FORMAT => {
            if !manifest.components.is_empty()
                || manifest.entries.iter().any(|entry| entry.owner.is_some())
            {
                return Err("Invalid legacy caption package ownership data".into());
            }
        }
        FORMAT => validate_manifest_ownership(&manifest)?,
        _ => unreachable!(),
    }
    let mut previous: Option<&str> = None;
    let mut total_bytes = 0u64;
    for entry in &manifest.entries {
        validate_relative_path(&entry.path)?;
        if entry.path == MANIFEST_NAME || previous.is_some_and(|path| path >= entry.path.as_str()) {
            return Err("Caption package manifest paths are not unique and sorted".into());
        }
        previous = Some(&entry.path);
        match entry.kind.as_str() {
            "file" if entry.sha256.as_deref().is_some_and(valid_digest) => {
                total_bytes = total_bytes
                    .checked_add(entry.size)
                    .ok_or("Caption package size overflow")?;
                if total_bytes > MAX_BYTES {
                    return Err(format!(
                        "Caption package exceeds the {} MiB limit",
                        MAX_BYTES / (1024 * 1024)
                    ));
                }
            }
            "dir" if entry.size == 0 && entry.sha256.is_none() => {}
            _ => return Err("Invalid caption package entry".into()),
        }
    }
    Ok(manifest)
}

fn owner_for_component(component: CaptionComponent) -> EntryOwner {
    match component {
        CaptionComponent::Transcribe => EntryOwner::Transcribe,
        CaptionComponent::Translate => EntryOwner::Translate,
    }
}

fn other_component(component: CaptionComponent) -> CaptionComponent {
    match component {
        CaptionComponent::Transcribe => CaptionComponent::Translate,
        CaptionComponent::Translate => CaptionComponent::Transcribe,
    }
}

/// Exhaustive ownership map for this package's canonical flattened payload.
/// New paths must be deliberately assigned before package generation succeeds.
fn canonical_owner(path: &str) -> Option<EntryOwner> {
    match path {
        "models" => Some(EntryOwner::Shared),
        "models/whisper-tiny" | "afs-movie" => Some(EntryOwner::Transcribe),
        "models/opus-en-es" => Some(EntryOwner::Translate),
        "afs-language"
        | "notices"
        | "dependencies.json"
        | "model-sources.json"
        | "requirements.lock"
        | "faster-whisper-lazy-audio.patch" => Some(EntryOwner::Shared),
        _ if path.starts_with("models/whisper-tiny/") => Some(EntryOwner::Transcribe),
        _ if path.starts_with("models/opus-en-es/") => Some(EntryOwner::Translate),
        _ if path.starts_with("afs-language/") || path.starts_with("notices/") => {
            Some(EntryOwner::Shared)
        }
        _ => None,
    }
}

fn normalize_manifest(mut manifest: Manifest) -> Result<Manifest, String> {
    match manifest.format {
        LEGACY_FORMAT => {
            if !manifest.components.is_empty()
                || manifest.entries.iter().any(|entry| entry.owner.is_some())
            {
                return Err("Invalid legacy caption package ownership data".into());
            }
            for entry in &mut manifest.entries {
                entry.owner = Some(
                    canonical_owner(&entry.path)
                        .ok_or("Legacy caption package contains an unowned path")?,
                );
            }
            manifest.format = FORMAT;
            manifest.components = vec![CaptionComponent::Transcribe, CaptionComponent::Translate];
        }
        FORMAT => {}
        _ => return Err("Unsupported caption package format".into()),
    }
    validate_manifest_ownership(&manifest)?;
    Ok(manifest)
}

fn validate_manifest_ownership(manifest: &Manifest) -> Result<(), String> {
    if manifest.format != FORMAT
        || manifest.entries.len() > MAX_ENTRIES
        || manifest
            .components
            .windows(2)
            .any(|pair| pair[0] >= pair[1])
        || (manifest.components.is_empty() && !manifest.entries.is_empty())
    {
        return Err("Invalid caption component inventory".into());
    }
    let installed: std::collections::BTreeSet<_> = manifest.components.iter().copied().collect();
    for entry in &manifest.entries {
        let Some(expected_owner) = canonical_owner(&entry.path) else {
            return Err("Caption package contains an unowned path".into());
        };
        if entry.owner != Some(expected_owner) {
            return Err("Caption package path has an incorrect owner".into());
        }
        match expected_owner {
            EntryOwner::Shared => {}
            EntryOwner::Transcribe if installed.contains(&CaptionComponent::Transcribe) => {}
            EntryOwner::Translate if installed.contains(&CaptionComponent::Translate) => {}
            _ => return Err("Caption package includes an unselected component".into()),
        }
    }
    Ok(())
}

fn ensure_compatible_retained_entries(
    installed: &Manifest,
    payload: &Manifest,
    replacing: CaptionComponent,
) -> Result<(), String> {
    let retained_owner = owner_for_component(other_component(replacing));
    for installed_entry in installed.entries.iter().filter(|entry| {
        entry.owner == Some(EntryOwner::Shared) || entry.owner == Some(retained_owner)
    }) {
        let offered = payload
            .entries
            .iter()
            .find(|entry| entry.path == installed_entry.path);
        if offered != Some(installed_entry) {
            return Err(
                "Installed caption runtime is incompatible with this package; remove it before installing a different package".into(),
            );
        }
    }
    Ok(())
}

fn verify_tree(root: &Path, manifest: &Manifest, installed: bool) -> Result<u64, String> {
    ensure_real_directory(root)?;
    let expected: BTreeMap<&str, &Entry> = manifest
        .entries
        .iter()
        .map(|entry| (entry.path.as_str(), entry))
        .collect();
    let mut observed = Vec::new();
    scan_tree(root, root, &mut observed, installed)?;
    if observed.len() != manifest.entries.len() {
        return Err("Caption package inventory does not match its manifest".into());
    }
    if manifest.format == FORMAT && manifest.components.is_empty() {
        if !installed || !manifest.entries.is_empty() {
            return Err("Empty caption receipts are valid only in managed installs".into());
        }
        return Ok(0);
    }
    let mut total = 0u64;
    for actual in observed {
        let entry = expected
            .get(actual.path.as_str())
            .ok_or("Unexpected caption package file")?;
        if entry.kind != actual.kind || entry.size != actual.size || entry.mode != actual.mode {
            return Err("Caption package metadata does not match its manifest".into());
        }
        if entry.kind == "file" {
            total = total
                .checked_add(actual.size)
                .ok_or("Caption package size overflow")?;
            if total > MAX_BYTES
                || hash_file(&root.join(&actual.path))? != entry.sha256.as_deref().unwrap_or("")
            {
                return Err("Caption package content does not match its manifest".into());
            }
        }
    }
    if manifest.format == LEGACY_FORMAT
        && manifest
            .entries
            .iter()
            .any(|entry| canonical_owner(&entry.path).is_none())
    {
        return Err("Legacy caption package contains an unowned path".into());
    }
    validate_required_files(manifest)?;
    Ok(total)
}

#[derive(Clone)]
struct Observed {
    path: String,
    kind: String,
    size: u64,
    mode: u32,
}

fn scan_tree(
    root: &Path,
    current: &Path,
    result: &mut Vec<Observed>,
    installed: bool,
) -> Result<(), String> {
    for item in fs::read_dir(current).map_err(|_| "Could not read caption package".to_string())? {
        let item = item.map_err(|_| "Could not read caption package entry".to_string())?;
        let path = item.path();
        let relative = path
            .strip_prefix(root)
            .map_err(|_| "Invalid caption package path".to_string())?;
        let text = relative
            .to_str()
            .ok_or("Caption package path is not UTF-8")?
            .replace(std::path::MAIN_SEPARATOR, "/");
        validate_relative_path(&text)?;
        if installed && text == MANIFEST_NAME {
            let metadata =
                fs::symlink_metadata(&path).map_err(|_| "Invalid managed manifest".to_string())?;
            if !metadata.file_type().is_file()
                || is_reparse_point(&metadata)
                || metadata.len() > MANIFEST_MAX_BYTES
            {
                return Err("Invalid managed manifest".into());
            }
            continue;
        }
        let metadata = fs::symlink_metadata(&path)
            .map_err(|_| "Could not inspect caption package entry".to_string())?;
        if metadata.file_type().is_symlink() || is_reparse_point(&metadata) {
            return Err("Caption packages cannot contain symbolic links".into());
        }
        let kind = if metadata.file_type().is_dir() {
            "dir"
        } else if metadata.file_type().is_file() {
            "file"
        } else {
            return Err("Caption packages cannot contain special files".into());
        };
        result.push(Observed {
            path: text,
            kind: kind.into(),
            size: if kind == "file" { metadata.len() } else { 0 },
            mode: mode(&metadata),
        });
        if result.len() > MAX_ENTRIES {
            return Err("Caption package has too many entries".into());
        }
        if kind == "dir" {
            scan_tree(root, &path, result, installed)?;
        }
    }
    result.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(())
}

fn copy_tree(source: &Path, destination: &Path, manifest: &Manifest) -> Result<(), String> {
    set_mode(destination, 0o700)?;
    for entry in &manifest.entries {
        let from = source.join(&entry.path);
        let to = destination.join(&entry.path);
        match entry.kind.as_str() {
            "dir" => {
                fs::create_dir_all(&to)
                    .map_err(|_| "Could not stage caption package directories".to_string())?;
                set_mode(&to, entry.mode)?;
            }
            "file" => {
                if let Some(parent) = to.parent() {
                    fs::create_dir_all(parent)
                        .map_err(|_| "Could not stage caption package files".to_string())?;
                }
                let input = open_regular(&from)?;
                let mut output = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&to)
                    .map_err(|_| "Could not stage caption package file".to_string())?;
                let copied = std::io::copy(&mut input.take(entry.size + 1), &mut output)
                    .map_err(|_| "Could not copy caption package file".to_string())?;
                if copied != entry.size {
                    return Err("Caption package file changed during staging".into());
                }
                output
                    .flush()
                    .map_err(|_| "Could not flush caption package file".to_string())?;
                output
                    .sync_all()
                    .map_err(|_| "Could not save caption package file".to_string())?;
                set_mode(&to, entry.mode)?;
            }
            _ => return Err("Invalid caption package entry".into()),
        }
    }
    validate_required_files(manifest)?;
    Ok(())
}

fn validate_required_files(manifest: &Manifest) -> Result<(), String> {
    let windows = manifest.target_os == "windows";
    let worker = if windows {
        "afs-language/afs-language.exe"
    } else {
        "afs-language/afs-language"
    };
    let components = if manifest.format == LEGACY_FORMAT {
        vec![CaptionComponent::Transcribe, CaptionComponent::Translate]
    } else {
        manifest.components.clone()
    };
    let mut required = vec![
        (worker, EntryOwner::Shared),
        ("dependencies.json", EntryOwner::Shared),
        ("model-sources.json", EntryOwner::Shared),
        ("requirements.lock", EntryOwner::Shared),
    ];
    if !windows {
        required.push(("faster-whisper-lazy-audio.patch", EntryOwner::Shared));
    }
    if components.contains(&CaptionComponent::Transcribe) {
        if !windows {
            required.push(("afs-movie", EntryOwner::Transcribe));
        }
        required.extend([
            ("models/whisper-tiny/config.json", EntryOwner::Transcribe),
            ("models/whisper-tiny/model.bin", EntryOwner::Transcribe),
            ("models/whisper-tiny/tokenizer.json", EntryOwner::Transcribe),
            ("models/whisper-tiny/vocabulary.txt", EntryOwner::Transcribe),
        ]);
    }
    if components.contains(&CaptionComponent::Translate) {
        required.extend([
            ("models/opus-en-es/config.json", EntryOwner::Translate),
            ("models/opus-en-es/model.bin", EntryOwner::Translate),
            (
                "models/opus-en-es/shared_vocabulary.json",
                EntryOwner::Translate,
            ),
            ("models/opus-en-es/source.spm", EntryOwner::Translate),
            ("models/opus-en-es/target.spm", EntryOwner::Translate),
        ]);
    }
    for (path, owner) in required {
        let entry = manifest
            .entries
            .iter()
            .find(|entry| entry.path == path && entry.kind == "file")
            .ok_or("Caption package is missing a required runtime component")?;
        if manifest.format == FORMAT && entry.owner != Some(owner) {
            return Err("Caption package required file has the wrong owner".into());
        }
        if entry.size == 0 {
            return Err("Caption package contains an empty required runtime component".into());
        }
        if !windows && (path == worker || path == "afs-movie") && entry.mode & 0o111 == 0 {
            return Err("Caption package worker permissions are invalid".into());
        }
    }
    if !manifest
        .entries
        .iter()
        .any(|entry| entry.path == "notices" && entry.kind == "dir")
    {
        return Err("Caption package is missing its redistribution notices".into());
    }
    Ok(())
}

fn remove_partial_stage(root: &Path, manifest: &Manifest) -> Result<(), String> {
    let expected: BTreeMap<&str, &Entry> = manifest
        .entries
        .iter()
        .map(|entry| (entry.path.as_str(), entry))
        .collect();
    let mut observed = Vec::new();
    scan_tree(root, root, &mut observed, true)?;
    for entry in observed {
        let Some(expected) = expected.get(entry.path.as_str()) else {
            return Err("Refusing to clean an unexpected staging entry".into());
        };
        if expected.kind != entry.kind {
            return Err("Refusing to clean a changed staging entry".into());
        }
    }
    // This is an exclusively created private staging directory. The subset
    // check above proves every present entry has a package-owned name/type.
    fs::remove_dir_all(root).map_err(|_| "Could not clean caption package staging".into())
}

fn valid_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

fn validate_relative_path(value: &str) -> Result<(), String> {
    let path = Path::new(value);
    if value.is_empty()
        || value.contains('\\')
        || value.split('/').any(|part| {
            part.is_empty()
                || part.ends_with(['.', ' '])
                || part
                    .chars()
                    .any(|c| c.is_control() || "<>:\"|?*".contains(c))
                || matches!(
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
        || path.is_absolute()
        || path
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
    {
        return Err("Invalid caption package path".into());
    }
    Ok(())
}

fn read_bounded(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let meta = fs::symlink_metadata(path)
        .map_err(|_| "Caption package file is unavailable".to_string())?;
    if !meta.file_type().is_file() || meta.len() == 0 || meta.len() > limit {
        return Err("Caption package file has an invalid size or type".into());
    }
    let file = open_regular(path)?;
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Could not read caption package file".to_string())?;
    if bytes.len() as u64 != meta.len() || bytes.len() as u64 > limit {
        return Err("Caption package file changed while reading".into());
    }
    Ok(bytes)
}

fn hash_file(path: &Path) -> Result<String, String> {
    let file = open_regular(path)?;
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Could not read caption package file".to_string())?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("Caption package file exceeds the size limit".into());
    }
    Ok(hex(&sha256(&bytes)))
}

fn open_regular(path: &Path) -> Result<File, String> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Inspect reparse points themselves rather than following a junction
        // or symbolic link into an unrelated user directory.
        options.custom_flags(0x0020_0000); // FILE_FLAG_OPEN_REPARSE_POINT
    }
    let file = options
        .open(path)
        .map_err(|_| "Could not open caption package file safely".to_string())?;
    let metadata = file
        .metadata()
        .map_err(|_| "Could not inspect caption package file".to_string())?;
    if !metadata.is_file() || is_reparse_point(&metadata) {
        return Err("Caption package entries must be regular files".into());
    }
    Ok(file)
}

fn ensure_real_directory(path: &Path) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|_| "Caption package directory is unavailable".to_string())?;
    if !metadata.file_type().is_dir() || is_reparse_point(&metadata) {
        return Err("Caption package directories cannot be links or special files".into());
    }
    Ok(())
}

fn is_reparse_point(metadata: &fs::Metadata) -> bool {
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

fn ensure_private_managed_root(path: &Path) -> Result<(), String> {
    ensure_real_directory(path)?;
    #[cfg(unix)]
    if mode(
        &fs::symlink_metadata(path)
            .map_err(|_| "Caption package directory is unavailable".to_string())?,
    ) != 0o700
    {
        return Err("Managed caption package directory permissions changed".into());
    }
    Ok(())
}

fn create_private_parent(path: &Path) -> Result<(), String> {
    if !lexists(path) {
        fs::create_dir_all(path)
            .map_err(|_| "Could not create caption package storage".to_string())?;
    }
    ensure_real_directory(path)?;
    Ok(())
}

fn create_sibling_directory(destination: &Path, label: &str) -> Result<PathBuf, String> {
    create_sibling_directory_with(destination, label, || {
        TEMP_ID.fetch_add(1, Ordering::Relaxed)
    })
}

fn create_sibling_directory_with(
    destination: &Path,
    label: &str,
    mut next_id: impl FnMut() -> u64,
) -> Result<PathBuf, String> {
    let parent = destination
        .parent()
        .ok_or("Invalid managed runtime destination")?;
    let name = destination
        .file_name()
        .ok_or("Invalid managed runtime destination")?
        .to_string_lossy();
    for _ in 0..64 {
        let id = next_id();
        let candidate = parent.join(format!(".{name}-{label}-{}-{id}", std::process::id()));
        match fs::create_dir(&candidate) {
            Ok(()) => {
                if set_mode(&candidate, 0o700).is_err() {
                    let _ = fs::remove_dir(&candidate);
                    return Err("Could not secure caption package staging".into());
                }
                return Ok(candidate);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return Err("Could not allocate caption package staging".into()),
        }
    }
    Err("Could not allocate caption package staging".into())
}

fn write_new(path: &Path, bytes: &[u8], mode: u32) -> Result<(), String> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|_| "Could not write caption package manifest".to_string())?;
    file.write_all(bytes)
        .map_err(|_| "Could not write caption package manifest".to_string())?;
    file.sync_all()
        .map_err(|_| "Could not save caption package manifest".to_string())?;
    set_mode(path, mode)
}

fn copy_entry(source: &Path, destination: &Path, entry: &Entry) -> Result<(), String> {
    let from = source.join(&entry.path);
    let to = destination.join(&entry.path);
    match entry.kind.as_str() {
        "dir" => {
            fs::create_dir_all(&to)
                .map_err(|_| "Could not stage caption package directories".to_string())?;
            set_mode(&to, entry.mode)
        }
        "file" => {
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent)
                    .map_err(|_| "Could not stage caption package files".to_string())?;
            }
            let input = open_regular(&from)?;
            let mut output = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&to)
                .map_err(|_| "Could not stage caption package file".to_string())?;
            let copied = std::io::copy(&mut input.take(entry.size + 1), &mut output)
                .map_err(|_| "Could not copy caption package file".to_string())?;
            if copied != entry.size {
                return Err("Caption package file changed during staging".into());
            }
            output
                .flush()
                .and_then(|()| output.sync_all())
                .map_err(|_| "Could not save caption package file".to_string())?;
            set_mode(&to, entry.mode)
        }
        _ => Err("Invalid caption package entry".into()),
    }
}

fn promote_staged(
    destination: &Path,
    staging: &Path,
    hook: &mut impl FnMut(bool) -> Result<(), String>,
) -> Result<(), String> {
    let had_previous = lexists(destination);
    if had_previous {
        validate_managed(destination).map_err(|_| {
            "Existing caption runtime is not a verified app-managed package".to_string()
        })?;
    }
    let backup_container = if had_previous {
        Some(create_sibling_directory(destination, "previous")?)
    } else {
        None
    };
    let backup = backup_container
        .as_ref()
        .map(|container| container.join("package"));
    if had_previous {
        validate_managed(destination)
            .map_err(|_| "Existing caption runtime changed during installation".to_string())?;
        if fs::rename(destination, backup.as_ref().expect("backup allocated")).is_err() {
            if let Some(container) = &backup_container {
                let _ = fs::remove_dir(container);
            }
            return Err("Could not stage the existing caption runtime".into());
        }
    }
    if let Err(error) = hook(true) {
        restore_previous(destination, backup.as_deref(), backup_container.as_deref());
        return Err(error);
    }
    if fs::rename(staging, destination).is_err() {
        restore_previous(destination, backup.as_deref(), backup_container.as_deref());
        return Err(
            "Caption runtime update could not be completed; the previous package was preserved"
                .into(),
        );
    }
    if let (Some(backup), Some(container)) = (&backup, &backup_container) {
        validate_managed(backup).map_err(|_| {
            "Caption runtime updated, but the previous verified copy could not be retired"
                .to_string()
        })?;
        fs::remove_dir_all(backup).map_err(|_| {
            "Caption runtime updated; the previous verified copy remains archived".to_string()
        })?;
        fs::remove_dir(container).map_err(|_| {
            "Caption runtime updated; unrelated files remain beside the previous copy".to_string()
        })?;
    }
    Ok(())
}

fn restore_previous(destination: &Path, backup: Option<&Path>, container: Option<&Path>) {
    if let Some(backup) = backup {
        if !lexists(destination) && fs::rename(backup, destination).is_ok() {
            if let Some(container) = container {
                let _ = fs::remove_dir(container);
            }
        }
    }
}

fn lexists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

/// Atomically move a directory only when its destination name is unused.
/// Repair must never replace an entry created by another process between its
/// last namespace check and promotion (including an empty directory).
fn rename_directory_noreplace(source: &Path, destination: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::{ffi::CString, os::unix::ffi::OsStrExt};
        let source = CString::new(source.as_os_str().as_bytes())
            .map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
        let destination = CString::new(destination.as_os_str().as_bytes())
            .map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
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
            return Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "atomic no-replace directory rename is unavailable",
            ));
        };
        if result == 0 {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error())
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn MoveFileExW(existing: *const u16, new: *const u16, flags: u32) -> i32;
        }
        let wide = |path: &Path| -> std::io::Result<Vec<u16>> {
            let mut value: Vec<u16> = path.as_os_str().encode_wide().collect();
            if value.contains(&0) {
                return Err(std::io::ErrorKind::InvalidInput.into());
            }
            value.push(0);
            Ok(value)
        };
        let source = wide(source)?;
        let destination = wide(destination)?;
        // No REPLACE_EXISTING or COPY_ALLOWED: one same-volume move, refusing
        // every pre-existing destination, including empty directories.
        if unsafe { MoveFileExW(source.as_ptr(), destination.as_ptr(), 0) } != 0 {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error())
        }
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (source, destination);
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "atomic no-replace directory rename is unavailable",
        ))
    }
}

fn mode(metadata: &fs::Metadata) -> u32 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.permissions().mode() & 0o777
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        0
    }
}

fn set_mode(path: &Path, mode: u32) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(mode & 0o777))
            .map_err(|_| "Could not preserve caption package permissions".to_string())
    }
    #[cfg(not(unix))]
    {
        let _ = (path, mode);
        Ok(())
    }
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut result = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        result.push(DIGITS[(byte >> 4) as usize] as char);
        result.push(DIGITS[(byte & 15) as usize] as char);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    static TEST_ID: AtomicU64 = AtomicU64::new(1);
    const TEST_WORKER: &str = if cfg!(windows) {
        "afs-language/afs-language.exe"
    } else {
        "afs-language/afs-language"
    };

    #[test]
    fn package_paths_refuse_windows_device_stream_and_alias_names_on_every_host() {
        for path in [
            "afs-language/NUL.dll",
            "models/CON",
            "notices/a:b",
            "notices/a.",
            "notices/a ",
            "notices//file",
            "notices/LPT1.txt",
            "notices/a\u{0}b",
        ] {
            assert!(validate_relative_path(path).is_err(), "{path:?}");
        }
        for path in [
            "afs-language/afs-language.exe",
            "afs-language/_internal/a.dll",
            "models/whisper-tiny/model.bin",
            "notices/LICENSE.txt",
        ] {
            validate_relative_path(path).unwrap();
        }
    }

    #[test]
    fn windows_caption_layout_requires_native_executable_and_no_mac_decoder() {
        let parent = root("windows-layout-policy");
        let (payload, _) = fixture_package(&parent);
        let mut manifest = make_manifest(&payload);
        manifest.target_os = "windows".into();
        for entry in &mut manifest.entries {
            if entry.path == TEST_WORKER {
                entry.path = "afs-language/afs-language.exe".into();
            }
            entry.mode = 0;
        }
        manifest.entries.retain(|entry| entry.path != "afs-movie");
        validate_required_files(&manifest).unwrap();
        manifest
            .entries
            .retain(|entry| entry.path != "afs-language/afs-language.exe");
        assert!(validate_required_files(&manifest).is_err());
        fs::remove_dir_all(parent).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn windows_caption_layout_reopens_and_reinstalls_a_managed_package() {
        let parent = root("windows-managed-receipt");
        let (payload, manifest_path) = fixture_package(&parent);
        fs::remove_file(payload.join("afs-movie")).unwrap();
        write_manifest(&manifest_path, &make_manifest(&payload));
        let destination = parent.join("installed");
        let bytes = install_at(&payload, &manifest_path, &destination, false).unwrap();
        let (managed_bytes, components) = managed_info(&destination).unwrap();
        assert_eq!(managed_bytes, bytes);
        assert_eq!(
            components,
            [CaptionComponent::Transcribe, CaptionComponent::Translate]
        );
        assert_eq!(
            install_at(&payload, &manifest_path, &destination, false).unwrap(),
            bytes
        );
        fs::remove_dir_all(parent).unwrap();
    }

    fn root(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "caption-package-{label}-{}-{}",
            std::process::id(),
            TEST_ID.fetch_add(1, Ordering::Relaxed)
        ))
    }
    fn fixture_package(parent: &Path) -> (PathBuf, PathBuf) {
        let payload = parent.join("payload");
        fs::create_dir_all(payload.join("afs-language")).unwrap();
        fs::create_dir_all(payload.join("notices")).unwrap();
        let files = [
            TEST_WORKER,
            "afs-movie",
            "models/whisper-tiny/config.json",
            "models/whisper-tiny/model.bin",
            "models/whisper-tiny/tokenizer.json",
            "models/whisper-tiny/vocabulary.txt",
            "models/opus-en-es/config.json",
            "models/opus-en-es/model.bin",
            "models/opus-en-es/shared_vocabulary.json",
            "models/opus-en-es/source.spm",
            "models/opus-en-es/target.spm",
            "dependencies.json",
            "model-sources.json",
            "requirements.lock",
            "faster-whisper-lazy-audio.patch",
        ];
        for name in files {
            let path = payload.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let contents: &[u8] = if name == "afs-movie" {
                b"helper bytes"
            } else if name == TEST_WORKER {
                b"worker bytes"
            } else {
                b"model bytes"
            };
            fs::write(path, contents).unwrap();
        }
        fs::write(payload.join("notices/runtime.txt"), b"notice").unwrap();
        #[cfg(unix)]
        for file in [TEST_WORKER, "afs-movie"] {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(payload.join(file), fs::Permissions::from_mode(0o755)).unwrap();
        }
        let manifest = make_manifest(&payload);
        let path = parent.join("manifest.json");
        fs::write(&path, serde_json::to_vec(&manifest).unwrap()).unwrap();
        (payload, path)
    }
    fn make_manifest(root: &Path) -> Manifest {
        fn walk(root: &Path, at: &Path, entries: &mut Vec<Entry>) {
            for item in fs::read_dir(at).unwrap() {
                let path = item.unwrap().path();
                let relative = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .replace(std::path::MAIN_SEPARATOR, "/");
                let meta = fs::symlink_metadata(&path).unwrap();
                if meta.is_dir() {
                    entries.push(Entry {
                        path: relative.clone(),
                        kind: "dir".into(),
                        size: 0,
                        mode: mode(&meta),
                        sha256: None,
                        owner: Some(canonical_owner(&relative).expect("fixture path owner")),
                    });
                    walk(root, &path, entries);
                } else {
                    entries.push(Entry {
                        path: relative.clone(),
                        kind: "file".into(),
                        size: meta.len(),
                        mode: mode(&meta),
                        sha256: Some(hash_file(&path).unwrap()),
                        owner: Some(canonical_owner(&relative).expect("fixture path owner")),
                    });
                }
            }
        }
        let mut entries = Vec::new();
        walk(root, root, &mut entries);
        entries.sort_by(|a, b| a.path.cmp(&b.path));
        Manifest {
            format: FORMAT,
            package: "aetherflow-caption-runtime".into(),
            target_os: std::env::consts::OS.into(),
            target_arch: std::env::consts::ARCH.into(),
            components: vec![CaptionComponent::Transcribe, CaptionComponent::Translate],
            entries,
        }
    }

    fn as_legacy(mut manifest: Manifest) -> Manifest {
        manifest.format = LEGACY_FORMAT;
        manifest.components.clear();
        for entry in &mut manifest.entries {
            entry.owner = None;
        }
        manifest
    }

    fn write_manifest(path: &Path, manifest: &Manifest) {
        fs::write(path, serde_json::to_vec(manifest).unwrap()).unwrap();
    }

    #[test]
    fn operation_components_install_add_remove_and_last_remove_preserve_owned_files() {
        let base = root("component-lifecycle");
        fs::create_dir_all(&base).unwrap();
        let (payload, manifest_path) = fixture_package(&base);
        let destination = base.join("managed/runtime");

        install_component_at(
            &payload,
            &manifest_path,
            &destination,
            CaptionComponent::Transcribe,
            false,
        )
        .unwrap();
        assert_eq!(
            managed_components(&destination).unwrap(),
            vec![CaptionComponent::Transcribe]
        );
        assert!(destination.join("models/whisper-tiny/model.bin").exists());
        assert!(!destination.join("models/opus-en-es/model.bin").exists());
        let speech_before = fs::read(destination.join("models/whisper-tiny/model.bin")).unwrap();
        let worker_before = fs::read(destination.join(TEST_WORKER)).unwrap();

        install_component_at(
            &payload,
            &manifest_path,
            &destination,
            CaptionComponent::Translate,
            false,
        )
        .unwrap();
        assert_eq!(
            managed_components(&destination).unwrap(),
            vec![CaptionComponent::Transcribe, CaptionComponent::Translate]
        );
        assert_eq!(
            fs::read(destination.join("models/whisper-tiny/model.bin")).unwrap(),
            speech_before
        );
        assert_eq!(
            fs::read(destination.join(TEST_WORKER)).unwrap(),
            worker_before
        );
        let translation_before = fs::read(destination.join("models/opus-en-es/model.bin")).unwrap();

        let failed_remove = remove_component_with_hook(
            &destination,
            CaptionComponent::Transcribe,
            false,
            |after_backup| {
                if after_backup {
                    Err("injected removal promotion failure".into())
                } else {
                    Ok(())
                }
            },
        );
        assert!(failed_remove.is_err());
        assert_eq!(
            managed_components(&destination).unwrap(),
            vec![CaptionComponent::Transcribe, CaptionComponent::Translate]
        );
        assert_eq!(
            fs::read(destination.join("models/opus-en-es/model.bin")).unwrap(),
            translation_before
        );

        remove_component_at(&destination, CaptionComponent::Transcribe, false).unwrap();
        assert_eq!(
            managed_components(&destination).unwrap(),
            vec![CaptionComponent::Translate]
        );
        assert!(!destination.join("models/whisper-tiny/model.bin").exists());
        assert!(!destination.join("afs-movie").exists());
        assert_eq!(
            fs::read(destination.join("models/opus-en-es/model.bin")).unwrap(),
            translation_before
        );
        assert_eq!(
            fs::read(destination.join(TEST_WORKER)).unwrap(),
            worker_before
        );

        remove_component_at(&destination, CaptionComponent::Translate, false).unwrap();
        assert_eq!(managed_state(&destination), ManagedState::Empty);
        assert_eq!(fs::read_dir(&destination).unwrap().count(), 1);
        assert!(destination.join(MANIFEST_NAME).is_file());
        assert!(!destination.join("afs-language").exists());
        assert!(managed_components(&destination).unwrap().is_empty());

        install_component_at(
            &payload,
            &manifest_path,
            &destination,
            CaptionComponent::Translate,
            false,
        )
        .unwrap();
        assert_eq!(
            managed_components(&destination).unwrap(),
            vec![CaptionComponent::Translate]
        );
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn published_windows_100_receipt_lineage_is_explicit_and_content_bound() {
        assert_published_windows_receipt_lineage(include_str!(
            "../native/language/windows-predecessor-1.0.0.json"
        ));
    }

    #[test]
    fn published_windows_101_receipt_lineage_is_explicit_and_content_bound() {
        assert_published_windows_receipt_lineage(include_str!(
            "../native/language/windows-predecessor-1.0.1.json"
        ));
    }

    fn assert_published_windows_receipt_lineage(source: &str) {
        // Deserialize directly so Mac also checks the immutable Windows
        // inventories without applying Mac's smaller package-size limits.
        let published: Manifest = serde_json::from_str(source).unwrap();
        assert_eq!(published.target_os, "windows");
        assert_eq!(published.target_arch, "x86_64");
        for components in [
            vec![CaptionComponent::Transcribe],
            vec![CaptionComponent::Translate],
            vec![CaptionComponent::Transcribe, CaptionComponent::Translate],
        ] {
            let mut selected = published.clone();
            selected.components = components.clone();
            selected.entries.retain(|entry| match entry.owner.unwrap() {
                EntryOwner::Shared => true,
                EntryOwner::Transcribe => components.contains(&CaptionComponent::Transcribe),
                EntryOwner::Translate => components.contains(&CaptionComponent::Translate),
            });
            assert!(
                UPGRADE_PREDECESSORS.contains(&receipt_fingerprint(&selected).unwrap().as_str())
            );
            #[cfg(windows)]
            {
                let mut next = published.clone();
                next.entries
                    .iter_mut()
                    .find(|entry| entry.path == TEST_WORKER)
                    .unwrap()
                    .sha256 = Some("a".repeat(64));
                let union = automatic_upgrade_components(
                    Some(&selected),
                    &next,
                    CaptionComponent::Translate,
                    UPGRADE_PREDECESSORS,
                )
                .unwrap()
                .unwrap();
                assert!(components.iter().all(|component| union.contains(component)));
                assert!(union.contains(&CaptionComponent::Translate));
            }
            selected
                .entries
                .iter_mut()
                .find(|entry| entry.kind == "file")
                .unwrap()
                .sha256 = Some("b".repeat(64));
            assert!(
                !UPGRADE_PREDECESSORS.contains(&receipt_fingerprint(&selected).unwrap().as_str())
            );
        }
    }

    #[test]
    fn managed_receipt_survives_install_and_rejects_changed_content() {
        let base = root("installed-managed-receipt");
        fs::create_dir_all(&base).unwrap();
        let (payload, manifest_path) = fixture_package(&base);
        let destination = base.join("managed/runtime");
        install_at(&payload, &manifest_path, &destination, false).unwrap();
        let manifest = read_managed_manifest(&destination).unwrap();
        let (bytes, components) = managed_info(&destination).unwrap();
        assert_eq!(
            bytes,
            manifest.entries.iter().map(|entry| entry.size).sum::<u64>()
        );
        assert_eq!(
            components,
            vec![CaptionComponent::Transcribe, CaptionComponent::Translate]
        );
        let receipt = destination.join(MANIFEST_NAME);
        #[cfg(windows)]
        assert_eq!(mode(&fs::symlink_metadata(&receipt).unwrap()), 0);
        #[cfg(unix)]
        {
            set_mode(&receipt, 0o644).unwrap();
            assert!(read_managed_manifest(&destination).is_err());
            set_mode(&receipt, 0o600).unwrap();
        }
        assert!(managed_info(&destination).is_ok());
        // A readable receipt does not authorize changed installed model bytes.
        fs::write(
            destination.join("models/whisper-tiny/model.bin"),
            b"modified",
        )
        .unwrap();
        assert!(managed_info(&destination).is_err());
        fs::write(&receipt, b"").unwrap();
        assert!(read_managed_manifest(&destination).is_err());
        fs::write(&receipt, b"{}").unwrap();
        assert!(read_managed_manifest(&destination).is_err());
        fs::remove_file(&receipt).unwrap();
        fs::create_dir(&receipt).unwrap();
        assert!(read_managed_manifest(&destination).is_err());
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn legacy_grouped_manifest_migrates_on_component_change_and_keeps_unselected_model() {
        let base = root("legacy-component-upgrade");
        fs::create_dir_all(&base).unwrap();
        let (payload, manifest_path) = fixture_package(&base);
        let legacy = as_legacy(make_manifest(&payload));
        write_manifest(&manifest_path, &legacy);
        let destination = base.join("managed/runtime");
        install_at(&payload, &manifest_path, &destination, false).unwrap();
        let translation_before = fs::read(destination.join("models/opus-en-es/model.bin")).unwrap();
        assert_eq!(
            managed_components(&destination).unwrap(),
            vec![CaptionComponent::Transcribe, CaptionComponent::Translate]
        );

        remove_component_at(&destination, CaptionComponent::Transcribe, false).unwrap();

        assert_eq!(
            managed_components(&destination).unwrap(),
            vec![CaptionComponent::Translate]
        );
        let manifest = read_managed_manifest(&destination).unwrap();
        assert_eq!(manifest.format, FORMAT);
        assert_eq!(
            fs::read(destination.join("models/opus-en-es/model.bin")).unwrap(),
            translation_before
        );
        assert!(!destination.join("models/whisper-tiny/model.bin").exists());
        let fresh_destination = base.join("managed/from-legacy-payload");
        install_component_at(
            &payload,
            &manifest_path,
            &fresh_destination,
            CaptionComponent::Transcribe,
            false,
        )
        .unwrap();
        assert_eq!(
            managed_components(&fresh_destination).unwrap(),
            vec![CaptionComponent::Transcribe]
        );
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn empty_receipt_is_managed_state_only_and_cannot_be_an_install_payload() {
        let base = root("empty-receipt");
        fs::create_dir_all(&base).unwrap();
        let (payload, manifest_path) = fixture_package(&base);
        let mut receipt = make_manifest(&payload);
        receipt.components.clear();
        receipt.entries.clear();

        let empty_payload = base.join("empty-payload");
        fs::create_dir(&empty_payload).unwrap();
        let empty_manifest_path = base.join("empty-manifest.json");
        write_manifest(&empty_manifest_path, &receipt);
        assert!(validate_payload(&empty_payload, &empty_manifest_path).is_err());

        let managed = base.join("managed/receipt");
        fs::create_dir_all(&managed).unwrap();
        #[cfg(unix)]
        set_mode(&managed, 0o700).unwrap();
        write_manifest(&managed.join(MANIFEST_NAME), &receipt);
        #[cfg(unix)]
        set_mode(&managed.join(MANIFEST_NAME), 0o600).unwrap();
        assert_eq!(managed_state(&managed), ManagedState::Empty);
        assert!(managed_components(&managed).unwrap().is_empty());
        assert!(read_manifest(&manifest_path).is_ok());
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn component_install_refuses_shared_version_mismatch_and_rolls_back_failed_promotion() {
        let base = root("component-compatibility");
        fs::create_dir_all(&base).unwrap();
        let (payload, manifest_path) = fixture_package(&base);
        let destination = base.join("managed/runtime");
        install_component_at(
            &payload,
            &manifest_path,
            &destination,
            CaptionComponent::Transcribe,
            false,
        )
        .unwrap();
        let before = fs::read(destination.join("install-manifest.json")).unwrap();

        fs::write(payload.join("dependencies.json"), b"changed shared runtime").unwrap();
        let incompatible_manifest = make_manifest(&payload);
        let incompatible_path = base.join("incompatible.json");
        write_manifest(&incompatible_path, &incompatible_manifest);
        assert!(install_component_at(
            &payload,
            &incompatible_path,
            &destination,
            CaptionComponent::Translate,
            false
        )
        .is_err());
        assert_eq!(
            fs::read(destination.join("install-manifest.json")).unwrap(),
            before
        );

        // Restore an identical payload, then fail after the old root is staged.
        fs::write(payload.join("dependencies.json"), b"model bytes").unwrap();
        let compatible_manifest = make_manifest(&payload);
        let compatible_path = base.join("compatible.json");
        write_manifest(&compatible_path, &compatible_manifest);
        let result = install_component_with_hook(
            &payload,
            &compatible_path,
            &destination,
            CaptionComponent::Translate,
            false,
            |after_backup| {
                if after_backup {
                    Err("injected promotion failure".into())
                } else {
                    Ok(())
                }
            },
        );
        assert!(result.is_err());
        assert_eq!(
            fs::read(destination.join("install-manifest.json")).unwrap(),
            before
        );
        assert_eq!(
            managed_components(&destination).unwrap(),
            vec![CaptionComponent::Transcribe]
        );
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn install_verify_and_remove_use_exact_owned_tree() {
        let base = root("roundtrip");
        fs::create_dir_all(&base).unwrap();
        let (payload, manifest) = fixture_package(&base);
        let source_manifest_before = fs::read(&manifest).unwrap();
        let source_inventory_before = make_manifest(&payload);
        let destination = base.join("managed/captions-runtime");
        let bytes = install_at(&payload, &manifest, &destination, false).unwrap();
        assert!(bytes > 0);
        assert!(matches!(
            managed_state(&destination),
            ManagedState::Valid { .. }
        ));
        assert_eq!(
            fs::read(destination.join("afs-movie")).unwrap(),
            b"helper bytes"
        );
        assert_eq!(make_manifest(&payload), source_inventory_before);
        assert_eq!(fs::read(&manifest).unwrap(), source_manifest_before);
        assert!(validate_payload(&payload, &manifest).is_ok());
        assert!(remove_at(&destination, true).is_err());
        assert!(destination.exists());
        remove_at(&destination, false).unwrap();
        assert_eq!(managed_state(&destination), ManagedState::Absent);
        assert!(payload.exists());
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn package_validation_rejects_links_extras_hash_changes_and_busy_operations() {
        let base = root("reject");
        fs::create_dir_all(&base).unwrap();
        let (payload, manifest) = fixture_package(&base);
        let destination = base.join("managed/runtime");
        assert!(install_at(&payload, &manifest, &destination, true).is_err());
        fs::write(payload.join("extra.bin"), b"foreign").unwrap();
        assert!(validate_payload(&payload, &manifest).is_err());
        fs::remove_file(payload.join("extra.bin")).unwrap();
        fs::write(payload.join("afs-movie"), b"changed").unwrap();
        assert!(validate_payload(&payload, &manifest).is_err());
        let _ = fs::remove_dir_all(base);
    }

    #[cfg(unix)]
    #[test]
    fn source_symlinks_are_refused_without_following_them() {
        use std::os::unix::fs::symlink;
        let base = root("symlink");
        fs::create_dir_all(&base).unwrap();
        let (payload, manifest) = fixture_package(&base);
        let outside = base.join("outside");
        fs::write(&outside, b"do not copy").unwrap();
        fs::remove_file(payload.join("afs-movie")).unwrap();
        symlink(&outside, payload.join("afs-movie")).unwrap();
        assert!(validate_payload(&payload, &manifest).is_err());
        assert_eq!(fs::read(outside).unwrap(), b"do not copy");
        let _ = fs::remove_dir_all(base);
    }

    #[cfg(unix)]
    #[test]
    fn managed_root_symlink_is_damaged_and_never_removed() {
        use std::os::unix::fs::symlink;
        let base = root("managed-symlink");
        fs::create_dir_all(&base).unwrap();
        let (payload, manifest) = fixture_package(&base);
        let real = base.join("real-runtime");
        install_at(&payload, &manifest, &real, false).unwrap();
        let link = base.join("managed-runtime");
        symlink(&real, &link).unwrap();
        assert_eq!(managed_state(&link), ManagedState::Damaged);
        assert!(remove_at(&link, false).is_err());
        assert!(link.is_symlink());
        assert!(validate_managed(&real).is_ok());
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn malformed_or_foreign_managed_tree_is_preserved() {
        let base = root("foreign");
        fs::create_dir_all(&base).unwrap();
        let (payload, manifest) = fixture_package(&base);
        let destination = base.join("managed/runtime");
        fs::create_dir_all(&destination).unwrap();
        fs::write(destination.join("user.txt"), b"preserve me").unwrap();
        assert!(install_at(&payload, &manifest, &destination, false).is_err());
        assert!(remove_at(&destination, false).is_err());
        assert_eq!(
            fs::read(destination.join("user.txt")).unwrap(),
            b"preserve me"
        );
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn managed_package_with_unexpected_addition_is_not_removed() {
        let base = root("managed-extra");
        fs::create_dir_all(&base).unwrap();
        let (payload, manifest) = fixture_package(&base);
        let destination = base.join("managed/runtime");
        install_at(&payload, &manifest, &destination, false).unwrap();
        fs::write(destination.join("user.txt"), b"preserve").unwrap();
        assert_eq!(managed_state(&destination), ManagedState::Damaged);
        assert!(remove_at(&destination, false).is_err());
        assert_eq!(fs::read(destination.join("user.txt")).unwrap(), b"preserve");
        assert_eq!(
            fs::read(destination.join("afs-movie")).unwrap(),
            b"helper bytes"
        );
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn failed_precommit_steps_restore_the_previous_verified_package() {
        let base = root("rollback");
        fs::create_dir_all(&base).unwrap();
        let (payload, manifest) = fixture_package(&base);
        let destination = base.join("managed/runtime");
        install_at(&payload, &manifest, &destination, false).unwrap();
        let previous = fs::read(destination.join("afs-movie")).unwrap();

        fs::write(payload.join("afs-movie"), b"updated helper").unwrap();
        let updated_manifest = make_manifest(&payload);
        let updated_manifest_path = base.join("updated-manifest.json");
        fs::write(
            &updated_manifest_path,
            serde_json::to_vec(&updated_manifest).unwrap(),
        )
        .unwrap();
        let result = install_with_hook(
            &payload,
            &updated_manifest_path,
            &destination,
            false,
            |after_backup| {
                if after_backup {
                    Err("injected pre-promotion failure".into())
                } else {
                    Ok(())
                }
            },
        );
        assert!(result.is_err());
        assert_eq!(fs::read(destination.join("afs-movie")).unwrap(), previous);
        assert!(validate_managed(&destination).is_ok());
        assert!(!fs::read_dir(destination.parent().unwrap())
            .unwrap()
            .any(|entry| {
                entry
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .contains("previous-")
            }));
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn retirement_never_deletes_an_unexpected_backup_container_sibling() {
        let base = root("retire-sibling");
        fs::create_dir_all(&base).unwrap();
        let (payload, manifest) = fixture_package(&base);
        let destination = base.join("managed/runtime");
        install_at(&payload, &manifest, &destination, false).unwrap();
        fs::write(payload.join("afs-movie"), b"new helper").unwrap();
        let updated_manifest = make_manifest(&payload);
        let updated_manifest_path = base.join("updated-manifest.json");
        fs::write(
            &updated_manifest_path,
            serde_json::to_vec(&updated_manifest).unwrap(),
        )
        .unwrap();
        let parent = destination.parent().unwrap().to_path_buf();
        let result = install_with_hook(
            &payload,
            &updated_manifest_path,
            &destination,
            false,
            |after_backup| {
                if after_backup {
                    let container = fs::read_dir(&parent)
                        .unwrap()
                        .filter_map(Result::ok)
                        .find(|entry| entry.file_name().to_string_lossy().contains("previous-"))
                        .unwrap()
                        .path();
                    fs::write(container.join("user-file"), b"keep this").unwrap();
                }
                Ok(())
            },
        );
        assert!(result.is_err());
        assert_eq!(
            fs::read(destination.join("afs-movie")).unwrap(),
            b"new helper"
        );
        let container = fs::read_dir(&parent)
            .unwrap()
            .filter_map(Result::ok)
            .find(|entry| entry.file_name().to_string_lossy().contains("previous-"))
            .unwrap()
            .path();
        assert_eq!(fs::read(container.join("user-file")).unwrap(), b"keep this");
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn staging_directory_collision_does_not_replace_existing_contents() {
        let base = root("collision");
        fs::create_dir_all(&base).unwrap();
        let destination = base.join("runtime");
        let collision = base.join(format!(".runtime-install-{}-41", std::process::id()));
        fs::create_dir(&collision).unwrap();
        fs::write(collision.join("user.txt"), b"keep").unwrap();
        let mut ids = [41, 42].into_iter();
        let allocated =
            create_sibling_directory_with(&destination, "install", || ids.next().unwrap()).unwrap();
        assert_ne!(allocated, collision);
        assert_eq!(fs::read(collision.join("user.txt")).unwrap(), b"keep");
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn manifest_rejects_entry_and_total_byte_caps() {
        let entry = |path: String, size: u64| Entry {
            path,
            kind: "file".into(),
            size,
            mode: 0o644,
            sha256: Some("0".repeat(64)),
            owner: None,
        };
        let entries = (0..=MAX_ENTRIES)
            .map(|index| entry(format!("f{index:04}.bin"), 1))
            .collect();
        let too_many = Manifest {
            format: FORMAT,
            package: "aetherflow-caption-runtime".into(),
            target_os: std::env::consts::OS.into(),
            target_arch: std::env::consts::ARCH.into(),
            components: vec![],
            entries,
        };
        assert!(parse_manifest(&serde_json::to_vec(&too_many).unwrap()).is_err());

        let too_large = Manifest {
            format: FORMAT,
            package: "aetherflow-caption-runtime".into(),
            target_os: std::env::consts::OS.into(),
            target_arch: std::env::consts::ARCH.into(),
            components: vec![],
            entries: vec![entry("a.bin".into(), MAX_BYTES), entry("b.bin".into(), 1)],
        };
        assert!(parse_manifest(&serde_json::to_vec(&too_large).unwrap()).is_err());
    }

    #[test]
    fn explicit_repair_rebuilds_missing_expected_file_and_keeps_selection() {
        let base = root("repair-missing-file");
        fs::create_dir_all(&base).unwrap();
        let (payload, manifest_path) = fixture_package(&base);
        let destination = base.join("managed/runtime");
        install_component_at(
            &payload,
            &manifest_path,
            &destination,
            CaptionComponent::Translate,
            false,
        )
        .unwrap();
        let expected = fs::read(payload.join("models/opus-en-es/model.bin")).unwrap();
        fs::remove_file(destination.join("models/opus-en-es/model.bin")).unwrap();

        let assessment = assess_package(Some((&payload, &manifest_path)), Some(&destination));
        assert!(assessment.payload_available);
        assert_eq!(
            assessment.managed,
            ManagedState::Repairable {
                bytes: assessment_bytes(&payload, &manifest_path, &[CaptionComponent::Translate]),
                components: vec![CaptionComponent::Translate],
            }
        );
        let outcome = repair_managed_at(&payload, &manifest_path, &destination, false).unwrap();
        assert_eq!(outcome.components, vec![CaptionComponent::Translate]);
        assert!(!outcome.previous_copy_retained);
        assert_eq!(
            managed_state(&destination),
            ManagedState::Valid {
                bytes: outcome.bytes
            }
        );
        assert_eq!(
            fs::read(destination.join("models/opus-en-es/model.bin")).unwrap(),
            expected
        );
        let _ = fs::remove_dir_all(base);
    }

    fn assessment_bytes(
        payload: &Path,
        manifest_path: &Path,
        components: &[CaptionComponent],
    ) -> u64 {
        let manifest = verified_payload_manifest(payload, manifest_path).unwrap();
        manifest_for_components(&manifest, components)
            .unwrap()
            .entries
            .iter()
            .filter(|entry| entry.kind == "file")
            .map(|entry| entry.size)
            .sum()
    }

    #[test]
    fn repair_accepts_canonical_legacy_receipt_but_refuses_unowned_namespace_changes() {
        let base = root("repair-legacy-and-unknown");
        fs::create_dir_all(&base).unwrap();
        let (payload, _) = fixture_package(&base);
        let legacy_path = base.join("legacy-manifest.json");
        write_manifest(&legacy_path, &as_legacy(make_manifest(&payload)));
        let destination = base.join("managed/runtime");
        install_at(&payload, &legacy_path, &destination, false).unwrap();
        fs::write(destination.join("models/whisper-tiny/model.bin"), b"broken").unwrap();
        let assessment = assess_package(Some((&payload, &legacy_path)), Some(&destination));
        assert!(matches!(
            assessment.managed,
            ManagedState::Repairable { .. }
        ));
        repair_managed_at(&payload, &legacy_path, &destination, false).unwrap();
        assert_eq!(managed_components(&destination).unwrap().len(), 2);

        fs::write(destination.join("user-added.txt"), b"keep me").unwrap();
        let before = fs::read(destination.join(MANIFEST_NAME)).unwrap();
        assert_eq!(
            assess_package(Some((&payload, &legacy_path)), Some(&destination)).managed,
            ManagedState::Damaged
        );
        assert!(repair_managed_at(&payload, &legacy_path, &destination, false).is_err());
        assert_eq!(fs::read(destination.join(MANIFEST_NAME)).unwrap(), before);
        assert_eq!(
            fs::read(destination.join("user-added.txt")).unwrap(),
            b"keep me"
        );
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn repair_refuses_source_mismatch_and_symlink_without_touching_target() {
        let base = root("repair-refusals");
        fs::create_dir_all(&base).unwrap();
        let (payload, manifest_path) = fixture_package(&base);
        let destination = base.join("managed/runtime");
        install_component_at(
            &payload,
            &manifest_path,
            &destination,
            CaptionComponent::Transcribe,
            false,
        )
        .unwrap();
        fs::write(destination.join("afs-movie"), b"damaged").unwrap();
        let original_manifest = fs::read(destination.join(MANIFEST_NAME)).unwrap();

        fs::write(payload.join("dependencies.json"), b"changed source").unwrap();
        assert_eq!(
            assess_package(Some((&payload, &manifest_path)), Some(&destination)).managed,
            ManagedState::Damaged
        );
        assert!(repair_managed_at(&payload, &manifest_path, &destination, false).is_err());
        assert_eq!(
            fs::read(destination.join(MANIFEST_NAME)).unwrap(),
            original_manifest
        );
        fs::write(payload.join("dependencies.json"), b"model bytes").unwrap();

        #[cfg(unix)]
        {
            let outside = base.join("outside.txt");
            fs::write(&outside, b"preserve outside target").unwrap();
            fs::remove_file(destination.join("afs-movie")).unwrap();
            std::os::unix::fs::symlink(&outside, destination.join("afs-movie")).unwrap();
            assert_eq!(
                assess_package(Some((&payload, &manifest_path)), Some(&destination)).managed,
                ManagedState::Damaged
            );
            assert!(repair_managed_at(&payload, &manifest_path, &destination, false).is_err());
            assert_eq!(fs::read(&outside).unwrap(), b"preserve outside target");
            assert!(fs::symlink_metadata(destination.join("afs-movie"))
                .unwrap()
                .file_type()
                .is_symlink());
        }
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn repair_never_replaces_a_destination_created_during_promotion() {
        let base = root("repair-destination-race");
        fs::create_dir_all(&base).unwrap();
        let (payload, manifest_path) = fixture_package(&base);
        let destination = base.join("managed/runtime");
        install_component_at(
            &payload,
            &manifest_path,
            &destination,
            CaptionComponent::Translate,
            false,
        )
        .unwrap();
        fs::write(destination.join("models/opus-en-es/model.bin"), b"damaged").unwrap();
        let parent = destination.parent().unwrap().to_path_buf();
        let result = repair_managed_with_hook(
            &payload,
            &manifest_path,
            &destination,
            false,
            |after_backup| {
                if after_backup {
                    fs::create_dir(&destination).unwrap();
                    fs::write(destination.join("foreign.txt"), b"preserve").unwrap();
                }
                Ok(())
            },
        );
        assert!(result.is_err());
        assert_eq!(
            fs::read(destination.join("foreign.txt")).unwrap(),
            b"preserve"
        );
        let backup_container = fs::read_dir(&parent)
            .unwrap()
            .filter_map(Result::ok)
            .find(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .contains("repair-previous")
            })
            .unwrap()
            .path();
        assert_eq!(
            fs::read(backup_container.join("package/models/opus-en-es/model.bin")).unwrap(),
            b"damaged"
        );
        let _ = fs::remove_dir_all(base);
    }

    #[cfg(unix)]
    #[test]
    fn repair_retirement_does_not_follow_intermediate_symlink_swap() {
        let base = root("repair-retire-symlink-swap");
        fs::create_dir_all(&base).unwrap();
        let (payload, manifest_path) = fixture_package(&base);
        let destination = base.join("managed/runtime");
        install_at(&payload, &manifest_path, &destination, false).unwrap();
        let receipt = normalize_manifest(read_managed_manifest(&destination).unwrap()).unwrap();
        let container = create_sibling_directory(&destination, "repair-previous").unwrap();
        let backup = container.join("package");
        rename_directory_noreplace(&destination, &backup).unwrap();
        let outside = base.join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("marker"), b"must remain untouched").unwrap();
        let model_dir = backup.join("models/opus-en-es");
        let moved_model_dir = backup.join("models/retained-by-user");

        let result = retire_repair_backup_with_hook(&backup, &container, &receipt, || {
            fs::rename(&model_dir, &moved_model_dir).map_err(|error| error.to_string())?;
            std::os::unix::fs::symlink(&outside, &model_dir).map_err(|error| error.to_string())?;
            Ok(())
        });
        assert!(result.is_err());
        assert_eq!(
            fs::read(outside.join("marker")).unwrap(),
            b"must remain untouched"
        );
        assert_eq!(
            fs::read(moved_model_dir.join("model.bin")).unwrap(),
            b"model bytes"
        );
        assert!(fs::symlink_metadata(&model_dir)
            .unwrap()
            .file_type()
            .is_symlink());
        assert!(backup.join(MANIFEST_NAME).is_file());
        let _ = fs::remove_dir_all(base);
    }

    #[cfg(unix)]
    #[test]
    fn repair_retirement_does_not_follow_replaced_backup_root() {
        let base = root("repair-retire-root-swap");
        fs::create_dir_all(&base).unwrap();
        let (payload, manifest_path) = fixture_package(&base);
        let destination = base.join("managed/runtime");
        install_at(&payload, &manifest_path, &destination, false).unwrap();
        let receipt = normalize_manifest(read_managed_manifest(&destination).unwrap()).unwrap();
        let container = create_sibling_directory(&destination, "repair-previous").unwrap();
        let backup = container.join("package");
        rename_directory_noreplace(&destination, &backup).unwrap();
        let displaced = container.join("package-preserved");
        let outside = base.join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("marker"), b"must remain untouched").unwrap();

        let result = retire_repair_backup_with_hook(&backup, &container, &receipt, || {
            fs::rename(&backup, &displaced).map_err(|error| error.to_string())?;
            std::os::unix::fs::symlink(&outside, &backup).map_err(|error| error.to_string())?;
            Ok(())
        });
        assert!(result.is_err());
        assert_eq!(
            fs::read(outside.join("marker")).unwrap(),
            b"must remain untouched"
        );
        assert_eq!(
            fs::read(displaced.join("models/opus-en-es/model.bin")).unwrap(),
            b"model bytes"
        );
        assert!(fs::symlink_metadata(&backup)
            .unwrap()
            .file_type()
            .is_symlink());
        let _ = fs::remove_dir_all(base);
    }
    #[test]
    fn selected_download_sources_add_components_without_fetching_the_other_model() {
        let base = root("download-selected-components");
        fs::create_dir_all(&base).unwrap();
        let (payload, manifest_path) = fixture_package(&base);
        let manifest = normalize_manifest(read_manifest(&manifest_path).unwrap()).unwrap();
        let destination = base.join("managed/runtime");
        let cancel = std::sync::atomic::AtomicBool::new(false);
        for component in [CaptionComponent::Transcribe, CaptionComponent::Translate] {
            let selected_root = base.join(format!("selected-{component:?}"));
            fs::create_dir(&selected_root).unwrap();
            let selected = manifest_for_components(&manifest, &[component]).unwrap();
            copy_tree(&payload, &selected_root, &selected).unwrap();
            install_downloaded_component_at(
                &selected_root,
                &manifest_path,
                &destination,
                component,
                false,
                &cancel,
            )
            .unwrap();
        }
        assert_eq!(
            managed_components(&destination).unwrap(),
            vec![CaptionComponent::Transcribe, CaptionComponent::Translate]
        );
        assert_eq!(
            fs::read(destination.join("models/whisper-tiny/model.bin")).unwrap(),
            fs::read(payload.join("models/whisper-tiny/model.bin")).unwrap()
        );
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn cancelled_selected_download_install_never_publishes_a_receipt() {
        let base = root("download-selected-cancel");
        fs::create_dir_all(&base).unwrap();
        let (payload, manifest_path) = fixture_package(&base);
        let manifest = normalize_manifest(read_manifest(&manifest_path).unwrap()).unwrap();
        let selected_root = base.join("selected");
        fs::create_dir(&selected_root).unwrap();
        let selected = manifest_for_components(&manifest, &[CaptionComponent::Transcribe]).unwrap();
        copy_tree(&payload, &selected_root, &selected).unwrap();
        let destination = base.join("managed/runtime");
        let cancelled = std::sync::atomic::AtomicBool::new(true);
        assert!(install_downloaded_component_at(
            &selected_root,
            &manifest_path,
            &destination,
            CaptionComponent::Transcribe,
            false,
            &cancelled
        )
        .is_err());
        assert!(!destination.exists());
        fs::write(selected_root.join("unexpected"), b"unowned").unwrap();
        let active = std::sync::atomic::AtomicBool::new(false);
        assert!(install_downloaded_component_at(
            &selected_root,
            &manifest_path,
            &destination,
            CaptionComponent::Transcribe,
            false,
            &active
        )
        .is_err());
        assert!(!destination.exists());
        let _ = fs::remove_dir_all(base);
    }
    fn upgrade_fixture(
        name: &str,
        components: &[CaptionComponent],
    ) -> (PathBuf, PathBuf, PathBuf, Manifest, Manifest) {
        let base = root(name);
        fs::create_dir_all(&base).unwrap();
        let (payload, manifest_path) = fixture_package(&base);
        let destination = base.join("managed/runtime");
        let original = read_manifest(&manifest_path).unwrap();
        let predecessor = manifest_for_components(&original, components).unwrap();
        let selected_payload = base.join("selected-old");
        fs::create_dir(&selected_payload).unwrap();
        copy_tree(&payload, &selected_payload, &predecessor).unwrap();
        write_manifest(&manifest_path, &predecessor);
        install_at(&selected_payload, &manifest_path, &destination, false).unwrap();
        // Independent new worker and retained-model values ensure a shared-only
        // update or accidental old-model retention cannot satisfy the assertions.
        fs::write(payload.join(TEST_WORKER), b"new runtime bytes").unwrap();
        fs::write(
            payload.join("models/whisper-tiny/model.bin"),
            b"new speech bytes",
        )
        .unwrap();
        fs::write(
            payload.join("models/opus-en-es/model.bin"),
            b"new translation bytes",
        )
        .unwrap();
        let offered = make_manifest(&payload);
        (base, payload, destination, predecessor, offered)
    }

    #[test]
    fn automatic_upgrade_preserves_union_and_updates_shared_and_retained_models() {
        for (index, installed, requested, expected) in [
            (
                0,
                vec![CaptionComponent::Transcribe, CaptionComponent::Translate],
                CaptionComponent::Transcribe,
                vec![CaptionComponent::Transcribe, CaptionComponent::Translate],
            ),
            (
                1,
                vec![CaptionComponent::Translate],
                CaptionComponent::Transcribe,
                vec![CaptionComponent::Transcribe, CaptionComponent::Translate],
            ),
            (
                2,
                vec![CaptionComponent::Transcribe],
                CaptionComponent::Transcribe,
                vec![CaptionComponent::Transcribe],
            ),
        ] {
            let (base, payload, destination, old, offered) =
                upgrade_fixture(&format!("upgrade-union-{index}"), &installed);
            let digest = receipt_fingerprint(&old).unwrap();
            let planned = automatic_upgrade_components(Some(&old), &offered, requested, &[&digest])
                .unwrap()
                .unwrap();
            assert_eq!(planned, expected);
            let selected = manifest_for_components(&offered, &planned).unwrap();
            let source = base.join("new-selected");
            fs::create_dir(&source).unwrap();
            copy_tree(&payload, &source, &selected).unwrap();
            let (_, actual) =
                upgrade_components_with_hook(&source, &destination, &selected, &old, |_| Ok(()))
                    .unwrap();
            assert_eq!(actual, expected);
            assert_eq!(read_managed_manifest(&destination).unwrap(), selected);
            validate_managed(&destination).unwrap();
            assert_eq!(
                fs::read(destination.join(TEST_WORKER)).unwrap(),
                b"new runtime bytes"
            );
            assert_eq!(
                fs::read(destination.join("models/whisper-tiny/model.bin")).unwrap(),
                b"new speech bytes"
            );
            if expected.contains(&CaptionComponent::Translate) {
                assert_eq!(
                    fs::read(destination.join("models/opus-en-es/model.bin")).unwrap(),
                    b"new translation bytes"
                );
            } else {
                assert!(!destination.join("models/opus-en-es").exists());
            }
            assert_eq!(
                fs::read_dir(destination.parent().unwrap()).unwrap().count(),
                1
            );
            fs::remove_dir_all(base).unwrap();
        }
    }

    #[test]
    fn automatic_upgrade_refuses_unknown_receipt_and_reuses_compatible_install() {
        let (base, _, destination, old, offered) = upgrade_fixture(
            "upgrade-enrollment",
            &[CaptionComponent::Transcribe, CaptionComponent::Translate],
        );
        let before = fs::read(destination.join(MANIFEST_NAME)).unwrap();
        assert!(automatic_upgrade_components(
            Some(&old),
            &offered,
            CaptionComponent::Transcribe,
            UPGRADE_PREDECESSORS
        )
        .unwrap_err()
        .contains("not an enrolled"));
        assert_eq!(fs::read(destination.join(MANIFEST_NAME)).unwrap(), before);
        let mut forged = old.clone();
        forged
            .entries
            .iter_mut()
            .find(|entry| entry.path == "models/whisper-tiny/model.bin")
            .unwrap()
            .sha256 = Some("ab".repeat(32));
        assert!(
            ensure_compatible_retained_entries(&forged, &old, CaptionComponent::Transcribe).is_ok()
        );
        assert!(automatic_upgrade_components(
            Some(&forged),
            &old,
            CaptionComponent::Transcribe,
            UPGRADE_PREDECESSORS
        )
        .is_err());
        assert!(
            automatic_upgrade_components(Some(&old), &old, CaptionComponent::Transcribe, &[])
                .unwrap()
                .is_none()
        );
        assert!(
            automatic_upgrade_components(None, &offered, CaptionComponent::Transcribe, &[])
                .unwrap()
                .is_none()
        );
        let empty = Manifest {
            components: vec![],
            entries: vec![],
            ..old
        };
        assert!(automatic_upgrade_components(
            Some(&empty),
            &offered,
            CaptionComponent::Translate,
            &[]
        )
        .unwrap()
        .is_none());
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn automatic_upgrade_refuses_modified_extra_and_symlink_predecessors_untouched() {
        for variant in 0..3 {
            let (base, payload, destination, old, offered) = upgrade_fixture(
                &format!("upgrade-dirty-{variant}"),
                &[CaptionComponent::Transcribe, CaptionComponent::Translate],
            );
            let model = destination.join("models/opus-en-es/model.bin");
            match variant {
                0 => fs::write(&model, b"user modification").unwrap(),
                1 => fs::write(destination.join("user-notes.txt"), b"keep me").unwrap(),
                _ => {
                    fs::remove_file(&model).unwrap();
                    #[cfg(unix)]
                    std::os::unix::fs::symlink(payload.join("models/opus-en-es/model.bin"), &model)
                        .unwrap();
                }
            }
            let before = fs::read(destination.join(MANIFEST_NAME)).unwrap();
            assert!(verified_existing_receipt(&destination).is_err());
            assert!(
                upgrade_components_with_hook(&payload, &destination, &offered, &old, |_| Ok(()))
                    .is_err()
            );
            assert_eq!(fs::read(destination.join(MANIFEST_NAME)).unwrap(), before);
            if variant == 0 {
                assert_eq!(fs::read(&model).unwrap(), b"user modification");
            }
            if variant == 1 {
                assert_eq!(
                    fs::read(destination.join("user-notes.txt")).unwrap(),
                    b"keep me"
                );
            }
            #[cfg(unix)]
            if variant == 2 {
                assert!(fs::symlink_metadata(&model)
                    .unwrap()
                    .file_type()
                    .is_symlink());
            }
            fs::remove_dir_all(base).unwrap();
        }
    }

    #[test]
    fn automatic_upgrade_cancellation_and_stage_failure_preserve_complete_old_tree() {
        for variant in 0..3 {
            let (base, payload, destination, old, offered) = upgrade_fixture(
                &format!("upgrade-cancel-{variant}"),
                &[CaptionComponent::Transcribe, CaptionComponent::Translate],
            );
            let receipt = fs::read(destination.join(MANIFEST_NAME)).unwrap();
            let mut calls = 0;
            let outcome =
                upgrade_components_with_hook(&payload, &destination, &offered, &old, |moved| {
                    calls += 1;
                    if (variant == 0 && calls == 1)
                        || (variant == 1 && moved)
                        || (variant == 2 && calls == 4)
                    {
                        Err("injected cancellation or copy failure".into())
                    } else {
                        Ok(())
                    }
                });
            assert!(outcome.is_err());
            assert_eq!(read_managed_manifest(&destination).unwrap(), old);
            assert_eq!(fs::read(destination.join(MANIFEST_NAME)).unwrap(), receipt);
            validate_managed(&destination).unwrap();
            assert_eq!(
                fs::read(destination.join(TEST_WORKER)).unwrap(),
                b"worker bytes"
            );
            assert_eq!(
                fs::read_dir(destination.parent().unwrap()).unwrap().count(),
                1
            );
            fs::remove_dir_all(base).unwrap();
        }
    }

    #[test]
    fn automatic_upgrade_corrupt_new_payload_never_moves_old_tree() {
        let (base, payload, destination, old, offered) = upgrade_fixture(
            "upgrade-corrupt-source",
            &[CaptionComponent::Transcribe, CaptionComponent::Translate],
        );
        fs::write(payload.join("models/whisper-tiny/model.bin"), b"corrupt").unwrap();
        assert!(
            upgrade_components_with_hook(&payload, &destination, &offered, &old, |_| Ok(()))
                .is_err()
        );
        assert_eq!(read_managed_manifest(&destination).unwrap(), old);
        validate_managed(&destination).unwrap();
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn automatic_upgrade_publish_collision_preserves_unknown_entry_and_previous_backup() {
        let (base, payload, destination, old, offered) = upgrade_fixture(
            "upgrade-publish-collision",
            &[CaptionComponent::Transcribe, CaptionComponent::Translate],
        );
        assert!(
            upgrade_components_with_hook(&payload, &destination, &offered, &old, |moved| {
                if moved {
                    fs::create_dir(&destination).unwrap();
                    fs::write(destination.join("foreign.txt"), b"foreign content").unwrap();
                }
                Ok(())
            })
            .is_err()
        );
        assert_eq!(
            fs::read(destination.join("foreign.txt")).unwrap(),
            b"foreign content"
        );
        let previous = fs::read_dir(destination.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().path().join("package"))
            .find(|p| p.is_dir())
            .unwrap();
        assert_eq!(read_managed_manifest(&previous).unwrap(), old);
        validate_managed(&previous).unwrap();
        fs::remove_dir_all(base).unwrap();
    }
    #[test]
    #[ignore = "read-only acceptance against an explicit predecessor clone"]
    fn enrolled_predecessor_clone_is_verified_and_plans_both_components() {
        let root = PathBuf::from(
            std::env::var_os("AETHERFLOW_CAPTION_PREDECESSOR_ROOT")
                .expect("explicit predecessor clone"),
        );
        let installed = verified_existing_receipt(&root).unwrap().unwrap();
        assert_eq!(installed.entries.len(), 441);
        assert_eq!(
            receipt_fingerprint(&installed).unwrap(),
            UPGRADE_PREDECESSORS[2]
        );
        let offered = download::current_manifest().unwrap();
        assert_eq!(
            automatic_upgrade_components(
                Some(&installed),
                &offered,
                CaptionComponent::Transcribe,
                UPGRADE_PREDECESSORS
            )
            .unwrap()
            .unwrap(),
            vec![CaptionComponent::Transcribe, CaptionComponent::Translate]
        );
    }
}
