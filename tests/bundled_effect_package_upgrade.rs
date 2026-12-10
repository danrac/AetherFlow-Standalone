use aetherflow_headless::plugin_api::{
    bundled_effect_package_ids_exact_match, synchronize_bundled_effect_packages,
    EffectPluginRegistry,
};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

static FIXTURE_ROOT_ID: AtomicU64 = AtomicU64::new(0);

fn copy_tree(source: &Path, destination: &Path) {
    fs::create_dir_all(destination).unwrap();
    for entry in fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let metadata = fs::symlink_metadata(entry.path()).unwrap();
        assert!(
            !metadata.file_type().is_symlink(),
            "test package fixture has symlink"
        );
        let target = destination.join(entry.file_name());
        if metadata.file_type().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn fixture_root() -> PathBuf {
    let parent = std::env::temp_dir();
    for _ in 0..128 {
        let id = FIXTURE_ROOT_ID.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(
            "aetherflow-bundled-upgrade-{}-{id}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        match fs::create_dir(&candidate) {
            Ok(()) => return candidate,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => panic!("create test fixture root {}: {error}", candidate.display()),
        }
    }
    panic!("could not allocate a unique bundled-upgrade test root")
}

#[test]
fn captured_1_02_21_user_layout_refreshes_to_current_package_set() {
    let root = fixture_root();
    let bundled = root.join("bundle/Effects");
    let installed = root.join("user/Effects");
    let old_fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/bundled_effects_v1_02_21");
    copy_tree(&old_fixture, &installed);

    let repo = Path::new(env!("CARGO_MANIFEST_DIR"));
    let plugins = repo.join("examples/plugins");
    let mut package_names = include_str!("../native/sandbox/workers.tsv")
        .lines()
        .filter(|line| !line.trim().is_empty() && !line.trim_start().starts_with('#'))
        .map(|line| line.split('|').nth(1).expect("package folder").to_owned())
        .collect::<Vec<_>>();
    package_names.extend(
        include_str!("../native/gpu/effects.tsv")
            .lines()
            .filter(|line| !line.trim().is_empty() && !line.trim_start().starts_with('#'))
            .map(|line| {
                line.split('|')
                    .nth(1)
                    .expect("GPU package folder")
                    .to_owned()
            }),
    );
    package_names.extend(["camera-solver-job".into(), "roto-brush".into()]);
    for name in &package_names {
        copy_tree(&plugins.join(name), &bundled.join(name));
    }

    // These three sample packages are present in the current package set
    // folder but were not part of the captured 1.02.21 first-party bundle.
    // They are kept as exact current copies to exercise non-upgrade adoption.
    for name in [
        "channel-gain",
        "channel-gain-persistent",
        "external-box-blur",
    ] {
        copy_tree(&plugins.join(name), &installed.join(name));
    }

    let bundled_ids = |path: &Path| {
        EffectPluginRegistry::load_directory(path)
            .unwrap()
            .iter()
            .map(|plugin| plugin.manifest.id.clone())
            .collect::<BTreeSet<_>>()
    };
    let old_ids = bundled_ids(&installed);
    let bundle_ids = bundled_ids(&bundled);
    assert_eq!(bundle_ids.len(), package_names.len());
    let expected_installed = bundle_ids
        .difference(&old_ids)
        .cloned()
        .collect::<BTreeSet<_>>();
    assert!(expected_installed.contains("com.aetherflow.builtin.directional-blur"));
    assert!(expected_installed.contains("studio.aetherflow.levels"));

    let result = synchronize_bundled_effect_packages(&bundled, &installed).unwrap();
    let expected_updated = [
        "com.aetherflow.builtin.blur",
        "com.aetherflow.builtin.camera-tracker",
        "com.aetherflow.builtin.chroma-key",
        "com.aetherflow.builtin.fractal-distort",
        "com.aetherflow.builtin.glow",
        "com.aetherflow.builtin.gradient",
        "com.aetherflow.builtin.luma-key",
        "com.aetherflow.builtin.particles",
        "com.aetherflow.builtin.roto-brush",
        "com.aetherflow.builtin.turbulence-distort",
        "com.aetherflow.builtin.turbulence-noise",
        "com.aetherflow.builtin.voronoi-noise",
        "com.aetherflow.builtin.wave-distort",
        "studio.aetherflow.color-gain",
        "studio.aetherflow.contrast",
        "studio.aetherflow.curves",
        "studio.aetherflow.exposure",
        "studio.aetherflow.grayscale",
        "studio.aetherflow.hue",
        "studio.aetherflow.invert",
        "studio.aetherflow.saturation",
        "studio.aetherflow.tint",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect::<BTreeSet<_>>();
    assert_eq!(
        result.updated.into_iter().collect::<BTreeSet<_>>(),
        expected_updated
    );
    assert_eq!(
        result.installed.into_iter().collect::<BTreeSet<_>>(),
        expected_installed
    );
    assert!(
        result.conflicts.is_empty(),
        "unexpected conflicts: {:?}",
        result.conflicts
    );

    let registry = EffectPluginRegistry::load_directory(&installed).unwrap();
    assert_eq!(registry.iter().count(), bundle_ids.len());
    let current_bundled_set = registry
        .iter()
        .map(|plugin| plugin.manifest.id.clone())
        .collect::<BTreeSet<_>>();
    assert_eq!(
        bundled_effect_package_ids_exact_match(&bundled, &installed).unwrap(),
        current_bundled_set
    );
    for entry in fs::read_dir(&bundled).unwrap() {
        let source = entry.unwrap().path();
        let manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(source.join("aetherflow-effect.json")).unwrap())
                .unwrap();
        let id = manifest["id"].as_str().unwrap();
        let installed_plugin = registry.get(id).expect("updated package is discoverable");
        assert_eq!(
            installed_plugin.manifest.version,
            manifest["version"].as_str().unwrap()
        );
    }
    let _ = fs::remove_dir_all(root);
}

#[test]
fn owned_prechange_turbulence_package_upgrades_to_current_bundle() {
    let root = fixture_root();
    let bundled = root.join("bundle/Effects");
    let installed = root.join("user/Effects");
    let repo = Path::new(env!("CARGO_MANIFEST_DIR"));
    let old_fixture =
        repo.join("tests/fixtures/turbulence_sync_prechange/external-builtin-turbulence");
    let bundle_copy = bundled.join("external-builtin-turbulence");
    let user_copy = installed.join("external-builtin-turbulence");
    copy_tree(&old_fixture, &bundle_copy);
    copy_tree(&old_fixture, &user_copy);

    let first = synchronize_bundled_effect_packages(&bundled, &installed).unwrap();
    assert!(first.updated.is_empty());
    assert!(first.conflicts.is_empty());

    // Now publish the source tree that contains the candidate manifest/shader.
    fs::remove_dir_all(&bundle_copy).unwrap();
    copy_tree(
        &repo.join("examples/plugins/external-builtin-turbulence"),
        &bundle_copy,
    );
    let upgraded_shader = fs::read(bundle_copy.join("turbulence_noise.wgsl")).unwrap();
    let second = synchronize_bundled_effect_packages(&bundled, &installed).unwrap();
    assert_eq!(second.updated, ["com.aetherflow.builtin.turbulence-noise"]);
    assert!(second.conflicts.is_empty());
    assert_eq!(
        fs::read(user_copy.join("turbulence_noise.wgsl")).unwrap(),
        upgraded_shader
    );
    let _ = fs::remove_dir_all(root);
}

#[test]
fn edited_owned_turbulence_package_conflicts_without_overwrite() {
    let root = fixture_root();
    let bundled = root.join("bundle/Effects");
    let installed = root.join("user/Effects");
    let repo = Path::new(env!("CARGO_MANIFEST_DIR"));
    let old_fixture =
        repo.join("tests/fixtures/turbulence_sync_prechange/external-builtin-turbulence");
    let bundle_copy = bundled.join("external-builtin-turbulence");
    let user_copy = installed.join("external-builtin-turbulence");
    copy_tree(&old_fixture, &bundle_copy);
    copy_tree(&old_fixture, &user_copy);
    let first = synchronize_bundled_effect_packages(&bundled, &installed).unwrap();
    assert!(first.conflicts.is_empty());

    let shader = user_copy.join("turbulence_noise.wgsl");
    let edited_shader = [fs::read(&shader).unwrap(), b"\n// user edit\n".to_vec()].concat();
    fs::write(&shader, &edited_shader).unwrap();
    let edited_manifest = fs::read(user_copy.join("aetherflow-effect.json")).unwrap();
    fs::remove_dir_all(&bundle_copy).unwrap();
    copy_tree(
        &repo.join("examples/plugins/external-builtin-turbulence"),
        &bundle_copy,
    );

    let result = synchronize_bundled_effect_packages(&bundled, &installed).unwrap();
    assert!(result.updated.is_empty());
    assert_eq!(
        result.conflicts,
        ["com.aetherflow.builtin.turbulence-noise"]
    );
    assert_eq!(fs::read(&shader).unwrap(), edited_shader);
    assert_eq!(
        fs::read(user_copy.join("aetherflow-effect.json")).unwrap(),
        edited_manifest
    );
    let _ = fs::remove_dir_all(root);
}

#[test]
fn modified_captured_wave_package_remains_a_conflict() {
    let root = fixture_root();
    let bundled = root.join("bundle/Effects");
    let installed = root.join("user/Effects");
    let repo = Path::new(env!("CARGO_MANIFEST_DIR"));
    copy_tree(
        &repo.join("examples/plugins/external-builtin-wave"),
        &bundled.join("external-builtin-wave"),
    );
    let old_wave = repo.join("tests/fixtures/bundled_effects_v1_02_21/external-builtin-wave");
    copy_tree(&old_wave, &installed.join("external-builtin-wave"));
    let worker = installed.join("external-builtin-wave/distort_worker.py");
    fs::write(
        &worker,
        [fs::read(&worker).unwrap(), b"\n# user edit\n".to_vec()].concat(),
    )
    .unwrap();
    let edited_bytes = fs::read(&worker).unwrap();

    let result = synchronize_bundled_effect_packages(&bundled, &installed).unwrap();
    assert!(result.updated.is_empty());
    assert_eq!(result.conflicts, ["com.aetherflow.builtin.wave-distort"]);
    assert_eq!(fs::read(worker).unwrap(), edited_bytes);
    let _ = fs::remove_dir_all(root);
}
