use aetherflow_headless::{
    document::{Document, Key, Time, Track},
    editor, effects, gpu_effects,
    gpu_frame::GpuFrame,
    plugin_api::{self, BUILTIN_HUE_SATURATION_ID, BUILTIN_LEVELS_ID},
    render::{Image, ImageRole},
};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    sync::{atomic::AtomicBool, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

static TEST_LOCK: Mutex<()> = Mutex::new(());

struct TempPackages(PathBuf);

impl Drop for TempPackages {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn gpu_package_root(ids: &[&str]) -> TempPackages {
    let source_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/plugins");
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "aetherflow-levels-gpu-{}-{nonce}",
        std::process::id()
    ));
    fs::create_dir(&root).unwrap();
    let temp = TempPackages(root.clone());
    for id in ids {
        let source = fs::read_dir(&source_root)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|directory| {
                fs::read(directory.join(plugin_api::MANIFEST_FILE))
                    .ok()
                    .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
                    .is_some_and(|manifest| {
                        manifest["id"].as_str() == Some(id)
                            && manifest["gpu"]["shaderPath"].as_str().is_some()
                    })
            })
            .unwrap_or_else(|| panic!("missing GPU package {id}"));
        let manifest_path = source.join(plugin_api::MANIFEST_FILE);
        let manifest_bytes = fs::read(&manifest_path).unwrap();
        let manifest: serde_json::Value = serde_json::from_slice(&manifest_bytes).unwrap();
        let shader_path = manifest["gpu"]["shaderPath"].as_str().unwrap();
        let destination = root.join(format!(
            "package-{}",
            ids.iter().position(|candidate| candidate == id).unwrap()
        ));
        fs::create_dir(&destination).unwrap();
        fs::copy(manifest_path, destination.join(plugin_api::MANIFEST_FILE)).unwrap();
        fs::copy(source.join(shader_path), destination.join(shader_path)).unwrap();
    }
    temp
}

fn sample_image(pixel: [f32; 4], time: Time) -> Image {
    Image {
        role: ImageRole::Color,
        width: 1,
        height: 1,
        time,
        pixels: vec![pixel],
    }
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn levels_and_hue_saturation_dispatch_on_gpu_without_worker_processes() {
    let _lock = TEST_LOCK.lock().unwrap();
    let packages = gpu_package_root(&[BUILTIN_LEVELS_ID, BUILTIN_HUE_SATURATION_ID]);
    plugin_api::configure_external_effects(
        &packages.0,
        [
            BUILTIN_LEVELS_ID.to_owned(),
            BUILTIN_HUE_SATURATION_ID.to_owned(),
        ]
        .into_iter()
        .collect(),
    )
    .unwrap();
    plugin_api::reset_cpu_effect_worker_stats();

    let mut levels = effects::default_effect(BUILTIN_LEVELS_ID);
    levels.params.insert("rgbInputBlack".into(), 0.25);
    levels.params.insert("alphaOutputBlack".into(), 0.25);
    let mut rendered = sample_image([0.125, 0.25, 0.375, 0.5], Time::new(1, 24).unwrap());
    let report = gpu_effects::apply_effect(&mut rendered, &levels, false, 32, &|| false).unwrap();
    assert_eq!(report.effects, [BUILTIN_LEVELS_ID]);
    assert_eq!(report.effect_passes, 1);
    let pixel = rendered.pixels[0];
    assert!((pixel[0] - 0.0).abs() < 2e-5, "{pixel:?}");
    assert!((pixel[1] - 0.20833334).abs() < 2e-5, "{pixel:?}");
    assert!((pixel[2] - 0.41666666).abs() < 2e-5, "{pixel:?}");
    assert!((pixel[3] - 0.625).abs() < 2e-5, "{pixel:?}");

    let mut colorize = effects::default_effect(BUILTIN_HUE_SATURATION_ID);
    colorize.params.insert("colorize".into(), 1.0);
    colorize.params.insert("colorizeHue".into(), 240.0);
    colorize.params.insert("colorizeSaturation".into(), 100.0);
    let mut gray = sample_image([0.1, 0.1, 0.1, 0.5], Time::new(0, 1).unwrap());
    gpu_effects::apply_effect(&mut gray, &colorize, false, 32, &|| false).unwrap();
    assert!(gray.pixels[0][0].abs() < 2e-5, "{:?}", gray.pixels[0]);
    assert!(gray.pixels[0][1].abs() < 2e-5, "{:?}", gray.pixels[0]);
    assert!(
        (gray.pixels[0][2] - 0.2).abs() < 2e-5,
        "{:?}",
        gray.pixels[0]
    );
    assert!(
        (gray.pixels[0][3] - 0.5).abs() < 2e-5,
        "{:?}",
        gray.pixels[0]
    );

    let mut animated = effects::default_effect(BUILTIN_HUE_SATURATION_ID);
    animated.animation.insert(
        "amount".into(),
        Track {
            property: "amount".into(),
            interpolation: "linear".into(),
            keys: vec![
                Key {
                    tangents: None,
                    time: Time::new(0, 1).unwrap(),
                    value: serde_json::json!(0.0),
                },
                Key {
                    tangents: None,
                    time: Time::new(1, 1).unwrap(),
                    value: serde_json::json!(120.0),
                },
            ],
        },
    );
    let mut red = sample_image([0.5, 0.0, 0.0, 0.5], Time::new(1, 2).unwrap());
    gpu_effects::apply_effect(&mut red, &animated, false, 32, &|| false).unwrap();
    assert!((red.pixels[0][0] - 0.5).abs() < 2e-5, "{:?}", red.pixels[0]);
    assert!((red.pixels[0][1] - 0.5).abs() < 2e-5, "{:?}", red.pixels[0]);
    assert!(red.pixels[0][2].abs() < 2e-5, "{:?}", red.pixels[0]);
    assert!((red.pixels[0][3] - 0.5).abs() < 2e-5, "{:?}", red.pixels[0]);

    let stats = plugin_api::cpu_effect_worker_stats();
    assert_eq!(stats.successful_starts, 0);
    assert_eq!(stats.successful_requests, 0);
    let empty = packages.0.join("empty");
    fs::create_dir(&empty).unwrap();
    plugin_api::configure_external_effects(empty, BTreeSet::new()).unwrap();
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn levels_and_hue_saturation_reject_out_of_schema_values_before_dispatch() {
    let _lock = TEST_LOCK.lock().unwrap();
    let packages = gpu_package_root(&[BUILTIN_LEVELS_ID, BUILTIN_HUE_SATURATION_ID]);
    plugin_api::configure_external_effects(
        &packages.0,
        [
            BUILTIN_LEVELS_ID.to_owned(),
            BUILTIN_HUE_SATURATION_ID.to_owned(),
        ]
        .into_iter()
        .collect(),
    )
    .unwrap();
    plugin_api::reset_cpu_effect_worker_stats();

    let cases = [
        (BUILTIN_LEVELS_ID, "rgbGamma", 0.0),
        (BUILTIN_LEVELS_ID, "alphaClipBlack", 0.5),
        (BUILTIN_HUE_SATURATION_ID, "redCenter", 361.0),
        (BUILTIN_HUE_SATURATION_ID, "colorize", 0.5),
        (BUILTIN_HUE_SATURATION_ID, "unknownHueControl", 0.0),
    ];
    for (kind, name, invalid) in cases {
        let mut effect = effects::default_effect(kind);
        effect.params.insert(name.to_owned(), invalid);
        let initial = [0.1, 0.2, 0.3, 0.5];
        let mut image = sample_image(initial, Time::new(1, 3).unwrap());
        let error = gpu_effects::apply_effect(&mut image, &effect, false, 32, &|| false)
            .expect_err("out-of-schema effect values must be refused");
        assert_eq!(error.code, "INVALID_VALUE", "{kind}.{name}");
        assert_eq!(
            image.pixels,
            [initial],
            "refusal must leave source unchanged"
        );
    }

    let mut invalid_amount = effects::default_effect(BUILTIN_HUE_SATURATION_ID);
    invalid_amount.amount = 181.0;
    let initial = [0.1, 0.2, 0.3, 0.5];
    let mut image = sample_image(initial, Time::new(1, 3).unwrap());
    let error = gpu_effects::apply_effect(&mut image, &invalid_amount, false, 32, &|| false)
        .expect_err("the sampled Effect.amount must be schema-validated");
    assert_eq!(error.code, "INVALID_VALUE");
    assert_eq!(image.pixels, [initial]);

    // The complete effect list is prepared before command submission; a bad
    // later effect must not partially replace the caller's CPU source image.
    let valid = effects::default_effect(BUILTIN_LEVELS_ID);
    let mut invalid = effects::default_effect(BUILTIN_HUE_SATURATION_ID);
    invalid.params.insert("redCenter".into(), -1.0);
    let initial = [0.1, 0.2, 0.3, 0.5];
    let mut image = sample_image(initial, Time::new(1, 3).unwrap());
    let error = gpu_effects::apply_chain(&mut image, &[valid, invalid], false, 32, &|| false)
        .expect_err("invalid later effect must refuse the whole chain");
    assert_eq!(error.code, "INVALID_VALUE");
    assert_eq!(image.pixels, [initial]);

    let stats = plugin_api::cpu_effect_worker_stats();
    assert_eq!(stats.successful_starts, 0);
    assert_eq!(stats.successful_requests, 0);
    let empty = packages.0.join("empty");
    fs::create_dir(&empty).unwrap();
    plugin_api::configure_external_effects(empty, BTreeSet::new()).unwrap();
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn legacy_turbulence_controls_are_normalized_before_gpu_schema_validation() {
    let _lock = TEST_LOCK.lock().unwrap();
    let package_id = "com.aetherflow.builtin.turbulence-noise";
    let packages = gpu_package_root(&[package_id]);
    plugin_api::configure_external_effects(
        &packages.0,
        [package_id.to_owned()].into_iter().collect(),
    )
    .unwrap();
    plugin_api::reset_cpu_effect_worker_stats();

    let time = Time::new(1, 3).unwrap();
    let initial = [0.25, 0.5, 0.75, 1.0];
    let mut legacy = effects::default_effect("turbulence_noise");
    legacy.params.insert("octaves".into(), 4.6);
    legacy.params.insert("lacunarity".into(), 9.0);
    legacy.params.insert("persistence".into(), -0.5);
    let mut normalized = effects::default_effect("turbulence_noise");
    normalized.params.insert("octaves".into(), 5.0);
    normalized.params.insert("lacunarity".into(), 4.0);
    normalized.params.insert("persistence".into(), 0.0);
    let mut legacy_image = sample_image(initial, time);
    let mut normalized_image = sample_image(initial, time);
    gpu_effects::apply_effect(&mut legacy_image, &legacy, false, 32, &|| false).unwrap();
    gpu_effects::apply_effect(&mut normalized_image, &normalized, false, 32, &|| false).unwrap();
    assert_eq!(legacy_image.pixels, normalized_image.pixels);

    let mut omitted_defaults = effects::default_effect("turbulence_noise");
    for id in ["octaves", "lacunarity", "persistence"] {
        omitted_defaults.params.remove(id);
    }
    let mut explicit_defaults = effects::default_effect("turbulence_noise");
    explicit_defaults.params.insert("octaves".into(), 4.0);
    explicit_defaults.params.insert("lacunarity".into(), 2.0);
    explicit_defaults.params.insert("persistence".into(), 0.5);
    let mut omitted_image = sample_image(initial, time);
    let mut explicit_image = sample_image(initial, time);
    gpu_effects::apply_effect(&mut omitted_image, &omitted_defaults, false, 32, &|| false).unwrap();
    gpu_effects::apply_effect(&mut explicit_image, &explicit_defaults, false, 32, &|| {
        false
    })
    .unwrap();
    assert_eq!(omitted_image.pixels, explicit_image.pixels);

    for invalid_octaves in [f64::NAN, f64::INFINITY] {
        let mut nonfinite = effects::default_effect("turbulence_noise");
        nonfinite.params.insert("octaves".into(), invalid_octaves);
        let mut unchanged = sample_image(initial, time);
        let error = gpu_effects::apply_effect(&mut unchanged, &nonfinite, false, 32, &|| false)
            .expect_err("nonfinite legacy controls must not normalize into defaults");
        assert_eq!(error.code, "INVALID_VALUE");
        assert_eq!(unchanged.pixels, [initial]);
    }
    let mut shadowed_nonfinite = effects::default_effect("turbulence_noise");
    shadowed_nonfinite.params.insert("amount".into(), f64::NAN);
    let mut unchanged = sample_image(initial, time);
    let error =
        gpu_effects::apply_effect(&mut unchanged, &shadowed_nonfinite, false, 32, &|| false)
            .expect_err("a nonfinite shadowed parameter must not be hidden by Effect.amount");
    assert_eq!(error.code, "INVALID_VALUE");
    assert_eq!(unchanged.pixels, [initial]);

    let mut nonfinite_amount = effects::default_effect("turbulence_noise");
    nonfinite_amount.amount = f64::INFINITY;
    let mut unchanged = sample_image(initial, time);
    let error = gpu_effects::apply_effect(&mut unchanged, &nonfinite_amount, false, 32, &|| false)
        .expect_err("a nonfinite dispatched Effect.amount must be rejected");
    assert_eq!(error.code, "INVALID_VALUE");
    assert_eq!(unchanged.pixels, [initial]);

    let stats = plugin_api::cpu_effect_worker_stats();
    assert_eq!(stats.successful_starts, 0);
    assert_eq!(stats.successful_requests, 0);
    let empty = packages.0.join("empty");
    fs::create_dir(&empty).unwrap();
    plugin_api::configure_external_effects(empty, BTreeSet::new()).unwrap();
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn levels_channel_alpha_hdr_and_hue_wrap_goldens_dispatch_without_workers() {
    let _lock = TEST_LOCK.lock().unwrap();
    let packages = gpu_package_root(&[BUILTIN_LEVELS_ID, BUILTIN_HUE_SATURATION_ID]);
    plugin_api::configure_external_effects(
        &packages.0,
        [
            BUILTIN_LEVELS_ID.to_owned(),
            BUILTIN_HUE_SATURATION_ID.to_owned(),
        ]
        .into_iter()
        .collect(),
    )
    .unwrap();
    plugin_api::reset_cpu_effect_worker_stats();

    // Red-only level mapping: input .5 maps through (.5-.25)/(.75) = 1/3,
    // sqrt(1/3), then [.1,.9], while G/B and alpha remain untouched.
    let mut levels = effects::default_effect(BUILTIN_LEVELS_ID);
    levels.params.extend([
        ("redInputBlack".into(), 0.25),
        ("redGamma".into(), 2.0),
        ("redOutputBlack".into(), 0.1),
        ("redOutputWhite".into(), 0.9),
    ]);
    let mut image = sample_image([0.25, 0.125, 0.0625, 0.5], Time::new(1, 3).unwrap());
    gpu_effects::apply_effect(&mut image, &levels, false, 32, &|| false).unwrap();
    let expected_red = (0.1 + 0.8 * (1.0f32 / 3.0).sqrt()) * 0.5;
    assert!(
        (image.pixels[0][0] - expected_red).abs() < 3e-5,
        "{:?}",
        image.pixels[0]
    );
    assert!(
        (image.pixels[0][1] - 0.125).abs() < 2e-5,
        "{:?}",
        image.pixels[0]
    );
    assert!(
        (image.pixels[0][2] - 0.0625).abs() < 2e-5,
        "{:?}",
        image.pixels[0]
    );
    assert!(
        (image.pixels[0][3] - 0.5).abs() < 2e-5,
        "{:?}",
        image.pixels[0]
    );

    let mut step_levels = effects::default_effect(BUILTIN_LEVELS_ID);
    step_levels.params.extend([
        ("greenInputBlack".into(), 0.5),
        ("greenInputWhite".into(), 0.5),
        ("greenOutputBlack".into(), 0.2),
        ("greenOutputWhite".into(), 0.8),
    ]);
    let mut step_pixel = sample_image([0.1, 0.25, 0.05, 0.5], Time::new(1, 3).unwrap());
    gpu_effects::apply_effect(&mut step_pixel, &step_levels, false, 32, &|| false).unwrap();
    assert!(
        (step_pixel.pixels[0][1] - 0.4).abs() < 2e-5,
        "{:?}",
        step_pixel.pixels[0]
    );

    let mut reversed_levels = effects::default_effect(BUILTIN_LEVELS_ID);
    reversed_levels.params.extend([
        ("redInputBlack".into(), 0.75),
        ("redInputWhite".into(), 0.25),
    ]);
    let mut reversed_pixel = sample_image([0.125, 0.0, 0.0, 0.5], Time::new(1, 3).unwrap());
    gpu_effects::apply_effect(&mut reversed_pixel, &reversed_levels, false, 32, &|| false).unwrap();
    assert!(
        (reversed_pixel.pixels[0][0] - 0.5).abs() < 2e-5,
        "{:?}",
        reversed_pixel.pixels[0]
    );

    for (kind, hdr, original) in [
        (BUILTIN_LEVELS_ID, false, [-0.0, 0.125, 0.375, 0.5]),
        (BUILTIN_HUE_SATURATION_ID, true, [-0.0, 2.0, -1.0, 0.5]),
    ] {
        let effect = effects::default_effect(kind);
        let mut unchanged = sample_image(original, Time::new(1, 3).unwrap());
        gpu_effects::apply_effect(&mut unchanged, &effect, hdr, 32, &|| false).unwrap();
        assert_eq!(
            unchanged.pixels[0].map(f32::to_bits),
            original.map(f32::to_bits),
            "identity must preserve every channel bit for {kind}"
        );
    }

    let mut alpha_levels = effects::default_effect(BUILTIN_LEVELS_ID);
    alpha_levels.params.extend([
        ("alphaInputBlack".into(), 0.25),
        ("alphaInputWhite".into(), 0.75),
        ("alphaOutputBlack".into(), 0.2),
        ("alphaOutputWhite".into(), 0.8),
    ]);
    let mut alpha = sample_image([0.075, 0.15, 0.3, 0.375], Time::new(1, 3).unwrap());
    gpu_effects::apply_effect(&mut alpha, &alpha_levels, false, 32, &|| false).unwrap();
    assert!(
        (alpha.pixels[0][0] - 0.07).abs() < 2e-5,
        "{:?}",
        alpha.pixels[0]
    );
    assert!(
        (alpha.pixels[0][1] - 0.14).abs() < 2e-5,
        "{:?}",
        alpha.pixels[0]
    );
    assert!(
        (alpha.pixels[0][2] - 0.28).abs() < 2e-5,
        "{:?}",
        alpha.pixels[0]
    );
    assert!(
        (alpha.pixels[0][3] - 0.35).abs() < 2e-5,
        "{:?}",
        alpha.pixels[0]
    );

    let mut hdr_levels = effects::default_effect(BUILTIN_LEVELS_ID);
    hdr_levels
        .params
        .extend([("rgbOutputWhite".into(), 2.0), ("rgbClipWhite".into(), 0.0)]);
    let mut hdr_pixel = sample_image([1.5, 0.25, 0.0, 0.5], Time::new(1, 3).unwrap());
    gpu_effects::apply_effect(&mut hdr_pixel, &hdr_levels, true, 32, &|| false).unwrap();
    assert!(
        (hdr_pixel.pixels[0][0] - 3.0).abs() < 3e-5,
        "{:?}",
        hdr_pixel.pixels[0]
    );
    assert!(
        (hdr_pixel.pixels[0][1] - 0.5).abs() < 3e-5,
        "{:?}",
        hdr_pixel.pixels[0]
    );
    assert_eq!(hdr_pixel.pixels[0][2], 0.0);
    assert!(
        (hdr_pixel.pixels[0][3] - 0.5).abs() < 2e-5,
        "{:?}",
        hdr_pixel.pixels[0]
    );

    let mut hdr_hue = effects::default_effect(BUILTIN_HUE_SATURATION_ID);
    hdr_hue.amount = 120.0;
    let mut hdr_rgb = sample_image([1.5, 0.25, 0.0, 0.5], Time::new(1, 3).unwrap());
    gpu_effects::apply_effect(&mut hdr_rgb, &hdr_hue, true, 32, &|| false).unwrap();
    assert!(hdr_rgb.pixels[0][0].abs() < 3e-5, "{:?}", hdr_rgb.pixels[0]);
    assert!(
        (hdr_rgb.pixels[0][1] - 1.5).abs() < 3e-5,
        "{:?}",
        hdr_rgb.pixels[0]
    );
    assert!(
        (hdr_rgb.pixels[0][2] - 0.25).abs() < 3e-5,
        "{:?}",
        hdr_rgb.pixels[0]
    );
    assert!(
        (hdr_rgb.pixels[0][3] - 0.5).abs() < 2e-5,
        "{:?}",
        hdr_rgb.pixels[0]
    );

    // A wrapped red selection centered at 350 degrees includes hue zero.
    // A 120-degree red-range adjustment therefore maps pure red to green.
    let mut hue = effects::default_effect(BUILTIN_HUE_SATURATION_ID);
    hue.params.extend([
        ("redHue".into(), 120.0),
        ("redCenter".into(), 350.0),
        ("redWidth".into(), 20.0),
        ("redFeatherLeft".into(), 0.0),
        ("redFeatherRight".into(), 0.0),
    ]);
    let mut red = sample_image([0.5, 0.0, 0.0, 0.5], Time::new(2, 5).unwrap());
    gpu_effects::apply_effect(&mut red, &hue, false, 32, &|| false).unwrap();
    assert!(red.pixels[0][0].abs() < 2e-5, "{:?}", red.pixels[0]);
    assert!((red.pixels[0][1] - 0.5).abs() < 2e-5, "{:?}", red.pixels[0]);
    assert!(red.pixels[0][2].abs() < 2e-5, "{:?}", red.pixels[0]);
    assert!((red.pixels[0][3] - 0.5).abs() < 2e-5, "{:?}", red.pixels[0]);

    let mut feathered = effects::default_effect(BUILTIN_HUE_SATURATION_ID);
    feathered.params.extend([
        ("redHue".into(), 120.0),
        ("redCenter".into(), 30.0),
        ("redWidth".into(), 20.0),
        ("redFeatherLeft".into(), 40.0),
        ("redFeatherRight".into(), 0.0),
    ]);
    let mut feather_pixel = sample_image([1.0, 0.0, 0.0, 1.0], Time::new(1, 3).unwrap());
    gpu_effects::apply_effect(&mut feather_pixel, &feathered, false, 32, &|| false).unwrap();
    assert!(
        (feather_pixel.pixels[0][0] - 1.0).abs() < 2e-5,
        "{:?}",
        feather_pixel.pixels[0]
    );
    assert!(
        (feather_pixel.pixels[0][1] - 1.0).abs() < 2e-5,
        "{:?}",
        feather_pixel.pixels[0]
    );
    assert!(
        feather_pixel.pixels[0][2].abs() < 2e-5,
        "{:?}",
        feather_pixel.pixels[0]
    );

    let mut feathered_right = effects::default_effect(BUILTIN_HUE_SATURATION_ID);
    feathered_right.params.extend([
        ("redHue".into(), 120.0),
        ("redCenter".into(), 330.0),
        ("redWidth".into(), 20.0),
        ("redFeatherLeft".into(), 0.0),
        ("redFeatherRight".into(), 40.0),
    ]);
    let mut feather_right_pixel = sample_image([1.0, 0.0, 0.0, 1.0], Time::new(1, 3).unwrap());
    gpu_effects::apply_effect(
        &mut feather_right_pixel,
        &feathered_right,
        false,
        32,
        &|| false,
    )
    .unwrap();
    assert!((feather_right_pixel.pixels[0][0] - 1.0).abs() < 2e-5);
    assert!((feather_right_pixel.pixels[0][1] - 1.0).abs() < 2e-5);
    assert!(feather_right_pixel.pixels[0][2].abs() < 2e-5);

    // Colorize works on gray and keeps alpha; transparent input clears RGB
    // when a nonidentity effect is applied.
    let mut colorize = effects::default_effect(BUILTIN_HUE_SATURATION_ID);
    colorize.params.extend([
        ("colorize".into(), 1.0),
        ("colorizeHue".into(), 240.0),
        ("colorizeSaturation".into(), 100.0),
    ]);
    let mut gray = sample_image([0.1, 0.1, 0.1, 0.5], Time::new(1, 7).unwrap());
    gpu_effects::apply_effect(&mut gray, &colorize, false, 32, &|| false).unwrap();
    assert!(gray.pixels[0][0].abs() < 2e-5, "{:?}", gray.pixels[0]);
    assert!(gray.pixels[0][1].abs() < 2e-5, "{:?}", gray.pixels[0]);
    assert!(
        (gray.pixels[0][2] - 0.2).abs() < 2e-5,
        "{:?}",
        gray.pixels[0]
    );
    assert!(
        (gray.pixels[0][3] - 0.5).abs() < 2e-5,
        "{:?}",
        gray.pixels[0]
    );
    let mut transparent = sample_image([0.2, 0.1, 0.05, 0.0], Time::new(1, 7).unwrap());
    gpu_effects::apply_effect(&mut transparent, &colorize, false, 32, &|| false).unwrap();
    assert_eq!(transparent.pixels[0], [0.0, 0.0, 0.0, 0.0]);

    let stats = plugin_api::cpu_effect_worker_stats();
    assert_eq!(stats.successful_starts, 0);
    assert_eq!(stats.successful_requests, 0);
    let empty = packages.0.join("empty");
    fs::create_dir(&empty).unwrap();
    plugin_api::configure_external_effects(empty, BTreeSet::new()).unwrap();
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn levels_gpu_output_feeds_histogram_without_mutating_resident_source() {
    let _lock = TEST_LOCK.lock().unwrap();
    let packages = gpu_package_root(&[BUILTIN_LEVELS_ID]);
    plugin_api::configure_external_effects(&packages.0, [BUILTIN_LEVELS_ID.to_owned()].into())
        .unwrap();
    plugin_api::reset_cpu_effect_worker_stats();
    let time = Time::new(1, 24).unwrap();
    let source = Image {
        role: ImageRole::Color,
        width: 5,
        height: 1,
        time,
        pixels: vec![
            [0.0, 0.0, 0.0, 1.0],
            [0.25, 0.25, 0.25, 1.0],
            [0.5, 0.5, 0.5, 1.0],
            [0.75, 0.75, 0.75, 1.0],
            [1.0, 1.0, 1.0, 1.0],
        ],
    };
    let resident = GpuFrame::upload_image(&source, 32, false).unwrap();
    let before = resident.readback_image().unwrap();
    let mut levels = effects::default_effect(BUILTIN_LEVELS_ID);
    levels.params.extend([
        ("rgbInputBlack".into(), 0.25),
        ("rgbInputWhite".into(), 0.75),
    ]);
    let (output, _) =
        gpu_effects::apply_chain_frame(&resident, &[levels], false, 32, &|| false).unwrap();
    let pixels = output.readback_image().unwrap();
    let after = resident.readback_image().unwrap();
    assert_eq!(
        (after.role, after.width, after.height, after.time),
        (before.role, before.width, before.height, before.time)
    );
    assert_eq!(after.pixels.len(), before.pixels.len());
    for (index, (actual, expected)) in after.pixels.iter().zip(&before.pixels).enumerate() {
        for channel in 0..4 {
            assert_eq!(
                actual[channel].to_bits(),
                expected[channel].to_bits(),
                "resident source changed at pixel {index}, channel {channel}"
            );
        }
    }
    for channel in 0..3 {
        assert_eq!(pixels.pixels[0][channel], 0.0);
        assert_eq!(pixels.pixels[1][channel], 0.0);
        assert!((pixels.pixels[2][channel] - 0.5).abs() < 2e-5);
        assert_eq!(pixels.pixels[3][channel], 1.0);
        assert_eq!(pixels.pixels[4][channel], 1.0);
    }
    let result = aetherflow_headless::gpu_histogram::compute(
        &output,
        aetherflow_headless::gpu_histogram::HistogramKey {
            session_id: 1,
            revision: 2,
            owner: "levels-test".into(),
            time,
            width: 5,
            height: 1,
            depth: 32,
            effect_identity: 3,
            channel: aetherflow_headless::gpu_histogram::HistogramChannel::Red,
        },
        aetherflow_headless::gpu_histogram::TransparentRgbPolicy::Ignore,
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(result.channels[0][0], 2);
    assert_eq!(result.channels[0][128], 1);
    assert_eq!(result.channels[0][255], 2);
    assert_eq!(result.samples[0], 5);
    assert_eq!(plugin_api::cpu_effect_worker_stats().successful_requests, 0);
    let empty = packages.0.join("empty");
    fs::create_dir(&empty).unwrap();
    plugin_api::configure_external_effects(empty, BTreeSet::new()).unwrap();
}

#[test]
fn gpu_effect_ids_remain_valid_in_saved_projects_without_enabling_packages() {
    let _lock = TEST_LOCK.lock().unwrap();
    let packages = gpu_package_root(&[BUILTIN_LEVELS_ID, BUILTIN_HUE_SATURATION_ID]);
    let registered = plugin_api::configure_external_effects(&packages.0, BTreeSet::new()).unwrap();
    assert!(registered
        .iter()
        .any(|plugin| plugin.manifest.id == BUILTIN_LEVELS_ID));
    assert!(registered
        .iter()
        .any(|plugin| plugin.manifest.id == BUILTIN_HUE_SATURATION_ID));
    assert!(!plugin_api::external_effect_is_enabled(BUILTIN_LEVELS_ID));
    assert!(!plugin_api::external_effect_is_enabled(
        BUILTIN_HUE_SATURATION_ID
    ));

    let mut project = editor::blank();
    editor::feature(&mut project, "color-effects.v1");
    editor::feature(&mut project, "image-effects.v1");
    project.composition_mut().layers[0].effects.extend([
        effects::default_effect(BUILTIN_LEVELS_ID),
        effects::default_effect(BUILTIN_HUE_SATURATION_ID),
    ]);
    project.validate().unwrap();
    let bytes = project.serialize().unwrap();
    assert_eq!(Document::parse(&bytes).unwrap(), project);
}
