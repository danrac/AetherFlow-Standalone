use aetherflow_headless::plugin_api::{
    self, AnalysisJob, AnalysisJobRequest, EffectPluginRegistry, PersistentEffectWorker,
    PluginExecutionPolicy, WorkerRequest,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

fn temp_dir(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "aetherflow-plugin-sandbox-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&path).unwrap();
    path
}

fn manifest_for(folder: &str, package: &Path, marker: &Path) -> PathBuf {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR"));
    let source = if folder == "channel-gain" {
        repo.join("tests/fixtures/bundled_effects_v1_02_21/external-color-gain")
    } else {
        repo.join("examples/plugins").join(folder)
    };
    fs::copy(
        source.join(plugin_api::MANIFEST_FILE),
        package.join(plugin_api::MANIFEST_FILE),
    )
    .unwrap();
    let manifest_path = package.join(plugin_api::MANIFEST_FILE);
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    manifest["implementation"]["command"] = serde_json::json!("python3");
    manifest["implementation"]["args"] = serde_json::json!([
        "-c",
        format!(
            "from pathlib import Path; Path({:?}).write_text('launched')",
            marker
        )
    ]);
    fs::write(&manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    manifest_path
}

#[test]
fn strict_policy_refuses_manifest_launches_and_analysis_jobs() {
    // A pure read must not prevent startup from selecting required mode.
    assert_eq!(
        plugin_api::plugin_execution_policy(),
        PluginExecutionPolicy::LegacyUnrestricted
    );
    let args = [
        "aetherflow-studio".into(),
        "--plugin-sandbox=required".into(),
        "--plugin-sandbox=legacy".into(),
    ];
    assert!(plugin_api::requested_plugin_execution_policy(&args, false).is_err());
    assert_eq!(
        plugin_api::requested_plugin_execution_policy(&args, true).unwrap(),
        PluginExecutionPolicy::MacOsSandboxRequired
    );
    plugin_api::initialize_plugin_execution_policy(PluginExecutionPolicy::MacOsSandboxRequired)
        .unwrap();
    assert_eq!(
        plugin_api::plugin_execution_policy(),
        PluginExecutionPolicy::MacOsSandboxRequired
    );
    assert!(plugin_api::initialize_plugin_execution_policy(
        PluginExecutionPolicy::LegacyUnrestricted
    )
    .is_err());

    let root = temp_dir("frame");
    let package = root.join("channel-gain");
    fs::create_dir_all(&package).unwrap();
    let marker = root.join("manifest-command-ran");
    let manifest_path = manifest_for("channel-gain", &package, &marker);
    let mut registry = EffectPluginRegistry::default();
    registry.register_manifest(&manifest_path).unwrap();
    let frame_plugin = registry.get("studio.aetherflow.color-gain").unwrap();
    let request = WorkerRequest {
        width: 1,
        height: 1,
        time_num: 0,
        time_den: 1,
        hdr: false,
        params: [("gain".into(), 1.)].into_iter().collect(),
        pixels: vec![[0.25; 4]],
        baked_particle_positions: None,
        particle_sprite: None,
        particle_sprite_atlas: None,
        particle_appearance: None,
        particle_over_life_appearance: None,
    };

    // Outside a signed packaged app, helper verification must fail before a
    // manifest command starts. The marker also detects accidental direct
    // launches in either the one-shot or persistent APIs.
    assert!(plugin_api::run_effect_worker(frame_plugin, &request).is_err());
    assert!(PersistentEffectWorker::start(frame_plugin, Duration::from_millis(100)).is_err());
    assert!(
        !marker.exists(),
        "strict worker launched the manifest command"
    );
    // Registration is only discovery/configuration. The strict execution
    // policy must still refuse the package before its command runs.
    plugin_api::configure_external_effects(
        &root,
        BTreeSet::from(["studio.example.channel-gain".into()]),
    )
    .unwrap();
    let mut image = aetherflow_headless::render::Image {
        role: aetherflow_headless::render::ImageRole::Color,
        width: 1,
        height: 1,
        time: aetherflow_headless::document::Time::new(0, 1).unwrap(),
        pixels: vec![[0.25; 4]],
    };
    assert!(plugin_api::apply_enabled_external_image_effect(
        "studio.example.channel-gain",
        &mut image,
        BTreeMap::new(),
    )
    .is_err());
    assert_eq!(image.pixels, vec![[0.25; 4]]);
    assert!(
        !marker.exists(),
        "strict worker launched the manifest command"
    );

    let analysis_root = temp_dir("analysis");
    let analysis_package = analysis_root.join("analysis-job-example");
    fs::create_dir_all(&analysis_package).unwrap();
    let analysis_marker = analysis_root.join("analysis-command-ran");
    let analysis_manifest =
        manifest_for("analysis-job-example", &analysis_package, &analysis_marker);
    let mut analysis_registry = EffectPluginRegistry::default();
    analysis_registry
        .register_manifest(&analysis_manifest)
        .unwrap();
    let analysis_plugin = analysis_registry
        .get("studio.example.analysis-job")
        .unwrap();
    let analysis_request = AnalysisJobRequest {
        source_uri: "/private/source.mov".into(),
        source_fingerprint: "fixture".into(),
        start_frame: 0,
        end_frame: 1,
        frame_rate_num: 24,
        frame_rate_den: 1,
        parameters: Default::default(),
        context: serde_json::Value::Null,
    };
    assert!(AnalysisJob::start(analysis_plugin, analysis_request.clone()).is_err());
    assert!(plugin_api::start_enabled_analysis_job(
        "studio.example.analysis-job",
        analysis_request
    )
    .is_err());
    assert!(
        !analysis_marker.exists(),
        "strict analysis path launched the manifest command"
    );

    fs::remove_dir_all(root).unwrap();
    fs::remove_dir_all(analysis_root).unwrap();
}
