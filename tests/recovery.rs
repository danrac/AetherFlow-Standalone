use aetherflow_headless::{document::Time, particle_bake, particle_bake::ParticleBake};
use aetherflow_headless::{editor, recovery, storage};
fn root() -> std::path::PathBuf {
    // Wall-clock resolution does not guarantee unique paths for parallel tests.
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let serial = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let p = std::env::temp_dir().join(format!(
        "afs-recovery-{}-{}-{}",
        std::process::id(),
        serial,
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&p).unwrap();
    p
}

fn document_with_bake(source_root: &std::path::Path) -> aetherflow_headless::document::Document {
    use aetherflow_headless::particle_bake::{ParticleBake, ParticleBakeRef};
    let mut doc = aetherflow_headless::document::Document::parse(include_bytes!(
        "../examples/particle-system-v1-demo.aetherflow.json"
    ))
    .unwrap();
    editor::feature(&mut doc, "particle-bake.v1");
    let bake = ParticleBake {
        algorithm_version: particle_bake::ALGORITHM_VERSION,
        start_frame: 0,
        end_frame_exclusive: 1,
        fps: Time::new(24, 1).unwrap(),
        width: 2,
        height: 2,
        fingerprint: [7; 32],
        states: Vec::new(),
    };
    let uri = particle_bake::write_project_bake(source_root, &bake).unwrap();
    let mut reference = ParticleBakeRef::from_bake(uri, &bake, false).unwrap();
    reference.resolved_project_root = Some(source_root.to_path_buf());
    doc.compositions
        .iter_mut()
        .flat_map(|composition| &mut composition.layers)
        .flat_map(|layer| &mut layer.effects)
        .find(|effect| effect.kind == "particles")
        .unwrap()
        .simulation_bake = Some(reference);
    doc
}

fn first_bake_reference(
    doc: &aetherflow_headless::document::Document,
) -> &particle_bake::ParticleBakeRef {
    doc.compositions
        .iter()
        .flat_map(|composition| &composition.layers)
        .flat_map(|layer| &layer.effects)
        .find_map(|effect| effect.simulation_bake.as_ref())
        .unwrap()
}

fn recovery_bake_files(root: &std::path::Path) -> Vec<std::path::PathBuf> {
    let cache = root.join("Particle Cache");
    if !cache.exists() {
        return Vec::new();
    }
    std::fs::read_dir(cache)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "afspb"))
        .collect()
}
#[test]
fn failed_checkpoint_preserves_last_good_and_never_touches_original() {
    let root = root();
    let original = root.join("Original.afp");
    let mut doc = editor::blank();
    let bytes = storage::project_bytes(&doc, &original).unwrap();
    std::fs::write(&original, &bytes).unwrap();
    let recovery = root.join("Recovery");
    let path = recovery::checkpoint(&recovery, "session-a", 0, &doc, storage::Fault::None).unwrap();
    let good = std::fs::read(&path).unwrap();
    doc.composition_mut().name = "Edited".into();
    for fault in [storage::Fault::DuringWrite, storage::Fault::BeforeReplace] {
        assert!(recovery::checkpoint(&recovery, "session-a", 3, &doc, fault).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), good);
    }
    recovery::checkpoint(&recovery, "session-a", 3, &doc, storage::Fault::None).unwrap();
    assert_eq!(
        recovery::restore(&path).unwrap().composition().name,
        "Edited"
    );
    assert_eq!(std::fs::read(original).unwrap(), bytes);
    for n in 0..10 {
        recovery::checkpoint(&recovery, "session-a", n, &doc, storage::Fault::None).unwrap();
    }
    recovery::checkpoint(&recovery, "session-b", 0, &doc, storage::Fault::None).unwrap();
    assert_eq!(recovery::files(&recovery).unwrap().len(), 4);
    assert!(recovery::checkpoint(&recovery, "../escape", 0, &doc, storage::Fault::None).is_err());
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn recovery_retains_source_links_after_cache_purge_and_refuses_corruption() {
    let root = root();
    let mut doc = editor::blank();
    let source = root.join("plate.png");
    image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255]))
        .save(&source)
        .unwrap();
    let item =
        aetherflow_headless::media::import(&source, &root.join("Media"), "plate".into()).unwrap();
    let path = item.path.clone().unwrap();
    doc.assets.push(item);
    editor::feature(&mut doc, "project-items.v1");
    editor::feature(&mut doc, "media-sources.v1");
    let saved = recovery::checkpoint(
        &root.join("Recovery"),
        "session",
        0,
        &doc,
        storage::Fault::None,
    )
    .unwrap();
    aetherflow_headless::media::purge_caches();
    let restored = recovery::restore(&saved).unwrap();
    assert_eq!(restored.assets[0].path.as_deref(), Some(path.as_str()));
    assert!(std::path::Path::new(&path).exists());
    std::fs::write(&saved, b"AETHERFLOW PROJECT 1\n{broken").unwrap();
    assert!(recovery::restore(&saved).is_err());
    std::fs::remove_dir_all(root).unwrap();
}

fn fill_recovery(root: &std::path::Path, first: &aetherflow_headless::document::Document) {
    let recovery = root.join("Recovery");
    std::fs::create_dir_all(&recovery).unwrap();
    for n in 0..recovery::MAX_FILES {
        let key = if n == 0 {
            "oldest".to_owned()
        } else {
            format!("filled{n}")
        };
        let mut doc = if n == 0 {
            first.clone()
        } else {
            editor::blank()
        };
        doc.composition_mut().name = if n == 0 {
            "Oldest checkpoint".into()
        } else {
            format!("Checkpoint {n}")
        };
        let path = recovery.join(format!("recovery-{key}-0.afp"));
        let bytes = storage::project_bytes(&doc, &path).unwrap();
        std::fs::write(path, bytes).unwrap();
        if n == 0 {
            // Give the intended oldest file an unambiguous age across filesystems.
            let status = std::process::Command::new("touch")
                .args(["-t", "200001010000"])
                .arg(recovery.join("recovery-oldest-0.afp"))
                .status()
                .unwrap();
            assert!(status.success());
        }
    }
}

#[test]
fn full_recovery_archives_oldest_and_archive_restore_keeps_relative_media() {
    let root = root();
    let recovery_dir = root.join("Recovery");
    let media_dir = recovery_dir.join("Media");
    std::fs::create_dir_all(&media_dir).unwrap();
    let source = root.join("plate.png");
    image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255]))
        .save(&source)
        .unwrap();
    let item = aetherflow_headless::media::import(&source, &media_dir, "plate".into()).unwrap();
    let asset_path = item.path.clone().unwrap();
    let mut oldest = editor::blank();
    oldest.assets.push(item);
    editor::feature(&mut oldest, "project-items.v1");
    editor::feature(&mut oldest, "media-sources.v1");
    fill_recovery(&root, &oldest);
    let oldest_path = recovery_dir.join("recovery-oldest-0.afp");
    let oldest_bytes = std::fs::read(&oldest_path).unwrap();
    let mut other_contents = Vec::new();
    for entry in std::fs::read_dir(&recovery_dir).unwrap() {
        let path = entry.unwrap().path();
        if path != oldest_path && path.is_file() {
            other_contents.push((path.clone(), std::fs::read(path).unwrap()));
        }
    }

    let current = editor::blank();
    let created = recovery::checkpoint(
        &recovery_dir,
        "new-session",
        0,
        &current,
        storage::Fault::None,
    )
    .unwrap();
    assert!(created.exists());
    let archived = recovery_dir.join("Archive/recovery-oldest-0.afp");
    assert!(archived.exists());
    assert_eq!(std::fs::read(&archived).unwrap(), oldest_bytes);
    for (path, bytes) in other_contents {
        assert_eq!(std::fs::read(path).unwrap(), bytes);
    }
    let listed = recovery::files(&recovery_dir).unwrap();
    assert_eq!(listed.len(), recovery::MAX_FILES + 1);
    assert!(listed.contains(&archived));
    assert_eq!(
        recovery::restore(&archived).unwrap().assets[0]
            .path
            .as_deref(),
        Some(asset_path.as_str())
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn archive_collision_and_full_folder_failures_preserve_existing_files() {
    let root = root();
    let recovery_dir = root.join("Recovery");
    let doc = editor::blank();
    fill_recovery(&root, &doc);
    let archive = recovery_dir.join("Archive");
    std::fs::create_dir_all(&archive).unwrap();
    let collision = archive.join("recovery-oldest-0.afp");
    std::fs::write(&collision, b"hand-placed checkpoint").unwrap();

    let result =
        recovery::checkpoint(&recovery_dir, "new-session", 0, &doc, storage::Fault::None).unwrap();
    assert!(result.exists());
    assert_eq!(
        std::fs::read(&collision).unwrap(),
        b"hand-placed checkpoint"
    );
    let archived_collision = recovery::files(&recovery_dir)
        .unwrap()
        .into_iter()
        .find(|path| {
            path.parent() == Some(archive.as_path())
                && path.file_name().unwrap() != "recovery-oldest-0.afp"
        })
        .unwrap();
    assert_eq!(
        recovery::restore(&archived_collision)
            .unwrap()
            .composition()
            .name,
        "Oldest checkpoint"
    );

    // A failed staged write must not archive another checkpoint.
    let before = recovery::files(&recovery_dir).unwrap();
    let err = recovery::checkpoint(
        &recovery_dir,
        "new-session",
        1,
        &doc,
        storage::Fault::DuringWrite,
    )
    .unwrap_err();
    assert_eq!(err.code, "IO_ERROR");
    assert_eq!(recovery::files(&recovery_dir).unwrap(), before);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn full_folder_with_only_malformed_or_symlink_entries_is_untouched() {
    let root = root();
    let recovery_dir = root.join("Recovery");
    std::fs::create_dir_all(&recovery_dir).unwrap();
    for n in 0..recovery::MAX_FILES {
        std::fs::write(
            recovery_dir.join(format!("recovery-manual{n}.afp")),
            b"not an app checkpoint",
        )
        .unwrap();
    }
    let unknown = recovery_dir.join("recovery-user-backup-0.afp");
    std::fs::write(&unknown, b"user bytes").unwrap();
    #[cfg(unix)]
    {
        let target = recovery_dir.join("untouched-target");
        std::fs::write(&target, b"symlink target").unwrap();
        std::os::unix::fs::symlink(&target, recovery_dir.join("recovery-link-0.afp")).unwrap();
    }
    let before = recovery::files(&recovery_dir).unwrap();
    let before_unknown = std::fs::read(&unknown).unwrap();
    let err = recovery::checkpoint(
        &recovery_dir,
        "new-session",
        0,
        &editor::blank(),
        storage::Fault::None,
    )
    .unwrap_err();
    assert_eq!(err.code, "RECOVERY_FULL");
    assert_eq!(recovery::files(&recovery_dir).unwrap(), before);
    assert_eq!(std::fs::read(&unknown).unwrap(), before_unknown);
    #[cfg(unix)]
    assert_eq!(
        std::fs::read(recovery_dir.join("untouched-target")).unwrap(),
        b"symlink target"
    );
    assert!(!recovery_dir.join("Archive").exists());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn malformed_existing_slot_is_never_replaced_or_left_with_pending_data() {
    let root = root();
    let recovery_dir = root.join("Recovery");
    std::fs::create_dir_all(&recovery_dir).unwrap();
    let slot = recovery_dir.join("recovery-session-0.afp");
    std::fs::write(&slot, b"user's malformed file").unwrap();
    let before = std::fs::read(&slot).unwrap();
    let error = recovery::checkpoint(
        &recovery_dir,
        "session",
        0,
        &editor::blank(),
        storage::Fault::None,
    )
    .unwrap_err();
    assert_eq!(error.code, "INVALID_PATH");
    assert_eq!(std::fs::read(&slot).unwrap(), before);
    assert!(!recovery_dir.join(".pending").exists());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn total_recovery_bytes_are_bounded_without_archiving_or_deleting_user_files() {
    let root = root();
    let recovery_dir = root.join("Recovery");
    std::fs::create_dir_all(&recovery_dir).unwrap();
    let user_file = recovery_dir.join("user-notes.bin");
    let file = std::fs::File::create(&user_file).unwrap();
    file.set_len(recovery::MAX_FILES as u64 * aetherflow_headless::document::MAX_JSON_BYTES as u64)
        .unwrap();
    let error = recovery::checkpoint(
        &recovery_dir,
        "session",
        0,
        &editor::blank(),
        storage::Fault::None,
    )
    .unwrap_err();
    assert_eq!(error.code, "RECOVERY_FULL");
    assert_eq!(
        std::fs::metadata(&user_file).unwrap().len(),
        file_size_limit()
    );
    assert!(!recovery_dir.join(".pending").exists());
    assert!(!recovery_dir.join("Archive").exists());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn ordinary_projects_inside_archive_keep_their_own_relative_reference_base() {
    let root = root();
    let recovery_dir = root.join("Recovery");
    let archive = recovery_dir.join("Archive");
    let media_dir = archive.join("Media");
    std::fs::create_dir_all(&media_dir).unwrap();
    let source = root.join("archive-plate.png");
    image::RgbaImage::from_pixel(2, 2, image::Rgba([0, 255, 0, 255]))
        .save(&source)
        .unwrap();
    let item =
        aetherflow_headless::media::import(&source, &media_dir, "archive-plate".into()).unwrap();
    let asset_path = item.path.clone().unwrap();
    let mut doc = editor::blank();
    doc.assets.push(item);
    editor::feature(&mut doc, "project-items.v1");
    editor::feature(&mut doc, "media-sources.v1");

    for name in ["ordinary.afp", "recovery-not-managed.afp"] {
        let project = archive.join(name);
        let bytes = storage::project_bytes(&doc, &project).unwrap();
        std::fs::write(&project, bytes).unwrap();
        assert_eq!(
            recovery::restore(&project).unwrap().assets[0]
                .path
                .as_deref(),
            Some(asset_path.as_str())
        );
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn recovery_copies_bakes_once_and_restores_after_source_removal() {
    let root = root();
    let source = root.join("Source Project");
    let recovery_dir = root.join("Recovery");
    std::fs::create_dir_all(&source).unwrap();
    let doc = document_with_bake(&source);
    let original_ref = first_bake_reference(&doc).clone();
    let saved =
        recovery::checkpoint_with_status(&recovery_dir, "baked", 0, &doc, storage::Fault::None)
            .unwrap();
    assert_eq!(saved.unavailable_bakes, 0);
    recovery::checkpoint_with_status(&recovery_dir, "baked", 3, &doc, storage::Fault::None)
        .unwrap();
    assert_eq!(recovery_bake_files(&recovery_dir).len(), 1);
    assert_eq!(first_bake_reference(&doc), &original_ref);

    std::fs::remove_dir_all(&source).unwrap();
    let reused =
        recovery::checkpoint_with_status(&recovery_dir, "baked", 6, &doc, storage::Fault::None)
            .unwrap();
    assert_eq!(reused.unavailable_bakes, 0);
    assert_eq!(recovery_bake_files(&recovery_dir).len(), 1);
    let restored = recovery::restore(&saved.path).unwrap();
    let reference = first_bake_reference(&restored);
    assert_eq!(
        reference.path,
        format!("Particle Cache/bake-{}.afspb", original_ref.sidecar_sha256)
    );
    assert_eq!(
        *particle_bake::load_reference(&recovery_dir, reference).unwrap(),
        ParticleBake {
            algorithm_version: particle_bake::ALGORITHM_VERSION,
            start_frame: 0,
            end_frame_exclusive: 1,
            fps: Time::new(24, 1).unwrap(),
            width: 2,
            height: 2,
            fingerprint: [7; 32],
            states: Vec::new(),
        }
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn missing_source_bake_does_not_block_checkpointing_edits() {
    let root = root();
    let source = root.join("Removed Project");
    let recovery_dir = root.join("Recovery");
    std::fs::create_dir_all(&source).unwrap();
    let mut doc = document_with_bake(&source);
    let source_reference = first_bake_reference(&doc).clone();
    doc.composition_mut().name = "Latest authoring edits".into();
    std::fs::remove_dir_all(&source).unwrap();

    let saved = recovery::checkpoint_with_status(
        &recovery_dir,
        "missing-bake",
        0,
        &doc,
        storage::Fault::None,
    )
    .unwrap();
    assert_eq!(saved.unavailable_bakes, 1);
    let restored = recovery::restore(&saved.path).unwrap();
    assert_eq!(restored.composition().name, "Latest authoring edits");
    assert_eq!(first_bake_reference(&restored).path, source_reference.path);
    assert!(recovery_bake_files(&recovery_dir).is_empty());

    let corrupt_source = root.join("Corrupt Project");
    std::fs::create_dir_all(&corrupt_source).unwrap();
    let corrupt_doc = document_with_bake(&corrupt_source);
    let corrupt_reference = first_bake_reference(&corrupt_doc);
    let corrupt_path = corrupt_source.join(&corrupt_reference.path);
    std::fs::write(corrupt_path, b"corrupt source sidecar").unwrap();
    let corrupt = recovery::checkpoint_with_status(
        &recovery_dir,
        "corrupt-bake",
        0,
        &corrupt_doc,
        storage::Fault::None,
    )
    .unwrap();
    assert_eq!(corrupt.unavailable_bakes, 1);
    assert_eq!(
        recovery::restore(&corrupt.path).unwrap().composition().name,
        corrupt_doc.composition().name
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn archived_recovery_keeps_bake_available_after_source_removal() {
    let root = root();
    let recovery_dir = root.join("Recovery");
    let source = root.join("Source Project");
    std::fs::create_dir_all(&source).unwrap();
    let baked = document_with_bake(&source);
    recovery::checkpoint(&recovery_dir, "oldbake", 0, &baked, storage::Fault::None).unwrap();
    for n in 1..recovery::MAX_FILES {
        recovery::checkpoint(
            &recovery_dir,
            &format!("fill{n}"),
            0,
            &editor::blank(),
            storage::Fault::None,
        )
        .unwrap();
    }
    let oldest = recovery_dir.join("recovery-oldbake-0.afp");
    let touched = std::process::Command::new("touch")
        .args(["-t", "200001010000"])
        .arg(&oldest)
        .status()
        .unwrap();
    assert!(touched.success());
    std::fs::remove_dir_all(&source).unwrap();

    recovery::checkpoint(
        &recovery_dir,
        "newest",
        0,
        &editor::blank(),
        storage::Fault::None,
    )
    .unwrap();
    let archived = recovery_dir.join("Archive/recovery-oldbake-0.afp");
    let restored = recovery::restore(&archived).unwrap();
    assert_eq!(
        *particle_bake::load_reference(&recovery_dir, first_bake_reference(&restored)).unwrap(),
        ParticleBake {
            algorithm_version: particle_bake::ALGORITHM_VERSION,
            start_frame: 0,
            end_frame_exclusive: 1,
            fps: Time::new(24, 1).unwrap(),
            width: 2,
            height: 2,
            fingerprint: [7; 32],
            states: Vec::new(),
        }
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn nested_cache_bytes_count_toward_quota_before_checkpoint_replacement() {
    let root = root();
    let recovery_dir = root.join("Recovery");
    let original = recovery::checkpoint(
        &recovery_dir,
        "session",
        0,
        &editor::blank(),
        storage::Fault::None,
    )
    .unwrap();
    let original_bytes = std::fs::read(&original).unwrap();
    let nested = recovery_dir.join("Particle Cache/foreign.bin");
    std::fs::create_dir_all(nested.parent().unwrap()).unwrap();
    let file = std::fs::File::create(&nested).unwrap();
    file.set_len(
        recovery::MAX_FILES as u64 * aetherflow_headless::document::MAX_JSON_BYTES as u64
            - original_bytes.len() as u64,
    )
    .unwrap();

    let mut edited = editor::blank();
    edited.composition_mut().name = "must not replace old checkpoint".into();
    let error = recovery::checkpoint(&recovery_dir, "session", 3, &edited, storage::Fault::None)
        .unwrap_err();
    assert_eq!(error.code, "RECOVERY_FULL");
    assert_eq!(std::fs::read(&original).unwrap(), original_bytes);
    assert!(recovery_dir.join("Particle Cache/foreign.bin").exists());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn conflicting_hash_destination_preserves_existing_checkpoint() {
    let root = root();
    let recovery_dir = root.join("Recovery");
    let old = recovery::checkpoint(
        &recovery_dir,
        "session",
        0,
        &editor::blank(),
        storage::Fault::None,
    )
    .unwrap();
    let old_bytes = std::fs::read(&old).unwrap();
    let source = root.join("Source Project");
    std::fs::create_dir_all(&source).unwrap();
    let doc = document_with_bake(&source);
    let reference = first_bake_reference(&doc);
    let conflict = recovery_dir.join(format!(
        "Particle Cache/bake-{}.afspb",
        reference.sidecar_sha256
    ));
    std::fs::create_dir_all(conflict.parent().unwrap()).unwrap();
    std::fs::write(&conflict, b"foreign content").unwrap();

    let error =
        recovery::checkpoint(&recovery_dir, "session", 3, &doc, storage::Fault::None).unwrap_err();
    assert_eq!(error.code, "CACHE_CONFLICT");
    assert_eq!(std::fs::read(old).unwrap(), old_bytes);
    assert_eq!(std::fs::read(conflict).unwrap(), b"foreign content");
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn symlink_hash_destination_is_never_followed_or_replaced() {
    let root = root();
    let recovery_dir = root.join("Recovery");
    let source = root.join("Source Project");
    std::fs::create_dir_all(&source).unwrap();
    let doc = document_with_bake(&source);
    let reference = first_bake_reference(&doc);
    let cache = recovery_dir.join("Particle Cache");
    std::fs::create_dir_all(&cache).unwrap();
    let target = root.join("foreign.bin");
    std::fs::write(&target, b"foreign target").unwrap();
    let link = cache.join(format!("bake-{}.afspb", reference.sidecar_sha256));
    std::os::unix::fs::symlink(&target, &link).unwrap();

    let error =
        recovery::checkpoint(&recovery_dir, "session", 0, &doc, storage::Fault::None).unwrap_err();
    assert_eq!(error.code, "INVALID_PATH");
    assert_eq!(std::fs::read(&target).unwrap(), b"foreign target");
    assert!(std::fs::symlink_metadata(link)
        .unwrap()
        .file_type()
        .is_symlink());
    assert!(recovery::files(&recovery_dir).unwrap().is_empty());
    std::fs::remove_dir_all(root).unwrap();
}

fn file_size_limit() -> u64 {
    recovery::MAX_FILES as u64 * aetherflow_headless::document::MAX_JSON_BYTES as u64
}
