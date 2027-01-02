//! Actual saved artist-scene witness, never modifies the supplied source.
use aetherflow_headless as af;
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
#[test]
#[ignore = "exclusive native Metal actual saved city facade edit"]
fn actual_city_facade_replacement_full_pressure_stage() {
    af::plugin_api::configure_external_effects_from_user_preferences().unwrap();
    let path = PathBuf::from(std::env::var_os("AF_R87_CITY_WORKING_SET_PROJECT").unwrap());
    let original = std::fs::read(&path).unwrap();
    let d = af::storage::open(&path).unwrap();
    assert_eq!(d.composition().id, "comp-001");
    assert_eq!(
        [d.composition().width, d.composition().height],
        [1920, 1080]
    );
    let edit:af::creative::workflow::Edit=serde_json::from_value(serde_json::json!({
        "workflowId":"hero-facade-close-right","textureResolution":[384,576],
        "actions":[{"action":"bindItem","nodeId":"albedo","assetId":"solid-61"},{"action":"bindItem","nodeId":"mask","assetId":"solid-62"}]
    })).unwrap();
    let candidate = af::creative::workflow::apply(&d, "comp-001", &edit).unwrap();
    let draw = |doc: &af::document::Document| {
        let start = Instant::now();
        let profile = af::profile_capture::begin();
        let _ = af::gpu_scene::take_used();
        let image = af::render::at_time_gpu_preview_cancelable(
            doc,
            af::document::Time::new(0, 1).unwrap(),
            1,
            &|| start.elapsed() > Duration::from_secs(120),
        )
        .unwrap()
        .readback_image()
        .unwrap();
        let report = profile.finish_report();
        assert!(af::gpu_scene::take_used());
        eprintln!(
            "actual Full {:.3}s {}",
            start.elapsed().as_secs_f64(),
            serde_json::to_string(&report.counters).unwrap()
        );
        (image.pixels, report)
    };
    let (before, _) = draw(&d);
    let (after, proof) = draw(&candidate);
    assert_ne!(before, after);
    let metric = |label: &str| {
        proof
            .counters
            .iter()
            .find(|x| x.label == label)
            .map_or(0, |x| x.sum)
    };
    assert!(
        metric("3D automatic exact atlas pressure retry success") > 0
            || metric("3D automatic exact atlas demand hint success") > 0,
        "actual pressure route did not participate"
    );
    assert!(metric("3D staged exact retained background admission") > 0);
    assert_eq!(after, draw(&candidate).0);
    assert_eq!(before, draw(&d).0);
    assert_eq!(std::fs::read(path).unwrap(), original);
}
