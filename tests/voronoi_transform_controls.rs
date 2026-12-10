use aetherflow_headless::{
    document::{Effect, Time},
    effects, gpu_effects,
    node_graph::{self, Graph},
    plugin_api::{configure_external_effects, external_replacement_for_legacy_effect},
    render::{self, Image, ImageRole},
};
use std::{collections::BTreeSet, fs, path::Path};

#[path = "gpu_test_support.rs"]
mod gpu_test_support;

fn reference_hash(x: i64, y: i64, seed: u64) -> f64 {
    let mut value = (x as u64).wrapping_mul(0x9e3779b97f4a7c15)
        ^ (y as u64).wrapping_mul(0xbf58476d1ce4e5b9)
        ^ seed;
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
    ((value ^ (value >> 31)) >> 11) as f64 / (1_u64 << 53) as f64
}

fn reference_distance(nx: f64, ny: f64, seed: u64, jitter: f64) -> f64 {
    let cell_x = nx.floor() as i64;
    let cell_y = ny.floor() as i64;
    let mut nearest = f64::INFINITY;
    for row in -1..=1 {
        for column in -1..=1 {
            let x = cell_x + column;
            let y = cell_y + row;
            let random_x = reference_hash(x, y, seed);
            let random_y = reference_hash(x, y, seed + 19);
            let feature_x = if jitter == 1.0 {
                random_x
            } else {
                (1.0 - jitter) * 0.5 + jitter * random_x
            };
            let feature_y = if jitter == 1.0 {
                random_y
            } else {
                (1.0 - jitter) * 0.5 + jitter * random_y
            };
            let dx = nx - (x as f64 + feature_x);
            let dy = ny - (y as f64 + feature_y);
            nearest = nearest.min((dx * dx + dy * dy).sqrt());
        }
    }
    nearest.min(1.0)
}

fn reference(image: &Image, effect: &Effect) -> Vec<[f32; 4]> {
    let scale = effects::parameter(effect, "scale").max(1.0);
    let speed = effects::parameter(effect, "speed");
    let phase = effects::parameter(effect, "phase");
    let jitter = effects::parameter(effect, "jitter").clamp(0.0, 1.0);
    let offset_x = effects::parameter(effect, "offset_x").clamp(-100_000.0, 100_000.0);
    let offset_y = effects::parameter(effect, "offset_y").clamp(-100_000.0, 100_000.0);
    let rotation = effects::parameter(effect, "rotation").clamp(-360.0, 360.0);
    let angle = rotation.to_radians();
    let (sine, cosine) = angle.sin_cos();
    let center_x = image.width as f64 / 2.0;
    let center_y = image.height as f64 / 2.0;
    let time = image.time.seconds();
    image
        .pixels
        .iter()
        .enumerate()
        .map(|(index, pixel)| {
            let x = (index % image.width as usize) as f64;
            let y = (index / image.width as usize) as f64;
            let identity = offset_x == 0.0 && offset_y == 0.0 && rotation == 0.0;
            let (sample_x, sample_y) = if identity {
                (x / scale + time * speed + phase, y / scale)
            } else {
                let dx = x - center_x;
                let dy = y - center_y;
                (
                    (dx * cosine - dy * sine + center_x + offset_x) / scale + time * speed + phase,
                    (dx * sine + dy * cosine + center_y + offset_y) / scale,
                )
            };
            let value = reference_distance(
                sample_x,
                sample_y,
                effects::parameter(effect, "seed") as u64,
                jitter,
            ) as f32;
            let mut output = *pixel;
            for channel in 0..3 {
                output[channel] = pixel[channel] * (1.0 - effect.amount as f32)
                    + value * pixel[3] * effect.amount as f32;
            }
            output
        })
        .collect()
}

fn image() -> Image {
    let (width, height) = (23, 13);
    Image {
        role: ImageRole::Color,
        width,
        height,
        time: Time::new(7, 24).unwrap(),
        pixels: (0..(width * height) as usize)
            .map(|index| {
                let alpha = [0.0, 0.2, 0.55, 1.0][index % 4];
                [1.3 * alpha, 0.7 * alpha, 0.2 * alpha, alpha]
            })
            .collect(),
    }
}

fn effect() -> Effect {
    let mut effect = effects::default_effect("voronoi");
    effect.amount = 0.73;
    for (key, value) in [
        ("scale", 8.5),
        ("speed", 0.37),
        ("seed", 37.0),
        ("offset_x", 0.0),
        ("offset_y", 0.0),
        ("rotation", 0.0),
        ("phase", 0.0),
        ("jitter", 1.0),
    ] {
        effect.params.insert(key.into(), value);
    }
    effect
}

fn assert_close(actual: &[[f32; 4]], expected: &[[f32; 4]], label: &str) {
    for (index, (actual, expected)) in actual.iter().zip(expected).enumerate() {
        for channel in 0..4 {
            assert!(
                actual[channel].is_finite(),
                "{label}: non-finite pixel {index} channel {channel}"
            );
            assert!(
                (actual[channel] - expected[channel]).abs() < 2e-6,
                "{label}: pixel {index}, channel {channel}: {} != {}",
                actual[channel],
                expected[channel]
            );
        }
    }
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn voronoi_defaults_transform_jitter_and_worker_match_independent_samples() {
    let manifest: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../examples/plugins/external-builtin-voronoi/aetherflow-effect.json"
    ))
    .unwrap();
    assert_eq!(manifest["version"], "1.1.0");
    for (id, default, minimum, maximum) in [
        ("offset_x", 0.0, -100_000.0, 100_000.0),
        ("offset_y", 0.0, -100_000.0, 100_000.0),
        ("rotation", 0.0, -360.0, 360.0),
        ("phase", 0.0, -1000.0, 1000.0),
        ("jitter", 1.0, 0.0, 1.0),
    ] {
        let host = effects::parameters("voronoi")
            .into_iter()
            .find(|parameter| parameter.0 == id)
            .unwrap();
        assert_eq!((host.2, host.3, host.4), (default, minimum, maximum));
        let plugin = manifest["parameters"]
            .as_array()
            .unwrap()
            .iter()
            .find(|parameter| parameter["id"] == id)
            .unwrap();
        assert_eq!(plugin["default"].as_f64(), Some(default));
        assert_eq!(plugin["minimum"].as_f64(), Some(minimum));
        assert_eq!(plugin["maximum"].as_f64(), Some(maximum));
    }

    let image = image();
    let empty = std::env::temp_dir().join(format!("afs-voronoi-empty-{}", std::process::id()));
    fs::create_dir_all(&empty).unwrap();
    let replacement = external_replacement_for_legacy_effect("voronoi").unwrap();
    let registry = gpu_test_support::GpuRegistry::new(&[replacement]);
    configure_external_effects(&empty, BTreeSet::new()).unwrap();

    // Projects with no new fields and explicit identity fields use the exact legacy branch.
    let mut old = effect();
    for key in ["offset_x", "offset_y", "rotation", "phase", "jitter"] {
        old.params.remove(key);
    }
    let mut identity = old.clone();
    for (key, value) in [
        ("offset_x", 0.0),
        ("offset_y", 0.0),
        ("rotation", 0.0),
        ("phase", 0.0),
        ("jitter", 1.0),
    ] {
        identity.params.insert(key.into(), value);
    }
    let mut old_output = image.clone();
    effects::try_apply_precision(&mut old_output, std::slice::from_ref(&old), true).unwrap();
    let mut identity_output = image.clone();
    effects::try_apply_precision(&mut identity_output, std::slice::from_ref(&identity), true)
        .unwrap();
    assert_eq!(old_output.pixels, identity_output.pixels);
    assert_close(
        &old_output.pixels,
        &reference(&image, &old),
        "old independent reference",
    );

    for controls in [
        [0.0, 0.0, 0.0, 0.0, 1.0],
        [12.0, -7.0, 31.0, 0.4, 0.25],
        [-18.0, 20.0, -47.0, -0.65, 0.0],
    ] {
        let mut configured = effect();
        for (key, value) in [
            ("offset_x", controls[0]),
            ("offset_y", controls[1]),
            ("rotation", controls[2]),
            ("phase", controls[3]),
            ("jitter", controls[4]),
        ] {
            configured.params.insert(key.into(), value);
        }
        configure_external_effects(&empty, BTreeSet::new()).unwrap();
        let mut host = image.clone();
        effects::try_apply_precision(&mut host, std::slice::from_ref(&configured), true).unwrap();
        let reference = reference(&image, &configured);
        assert_close(
            &host.pixels,
            &reference,
            "independent transformed reference",
        );
        registry.enable(&[replacement]);
        let mut gpu = image.clone();
        gpu_effects::apply_effect(&mut gpu, &configured, true, 32, &|| false).unwrap();
        assert_close(&gpu.pixels, &host.pixels, "GPU parity");
    }

    // Published samples pin the algorithm independently of the Rust and Python implementations.
    for (x, y, expected) in [
        (4, 3, 0.29097576999959074),
        (12, 6, 0.08120171636714342),
        (22, 12, 0.15992102773941755),
    ] {
        let value = reference_distance(x as f64 / 8.5 + 7.0 / 24.0 * 0.37, y as f64 / 8.5, 37, 1.0);
        assert!((value - expected).abs() < 1e-12);
    }

    for (x, y, expected) in [
        (4, 3, 0.272446398132102),
        (12, 6, 0.4301310084793509),
        (22, 12, 0.47087195249373315),
    ] {
        let transformed = effect_with_controls([12.0, -7.0, 31.0, 0.4, 0.25]);
        let (nx, ny) = reference_coords(x, y, &transformed, 23, 13);
        let value = reference_distance(nx, ny, 37, 0.25);
        assert!((value - expected).abs() < 1e-12);
    }

    fs::remove_dir_all(empty).unwrap();
}

#[test]
fn voronoi_transform_controls_clamp_nonfinite_and_preserve_hdr_alpha() {
    let empty =
        std::env::temp_dir().join(format!("afs-voronoi-clamp-empty-{}", std::process::id()));
    fs::create_dir_all(&empty).unwrap();
    configure_external_effects(&empty, BTreeSet::new()).unwrap();
    let input = image();
    let mut malformed = effect();
    for (key, value) in [
        ("offset_x", f64::INFINITY),
        ("offset_y", -120_000.0),
        ("rotation", 720.0),
        ("phase", f64::NAN),
        ("jitter", 2.0),
    ] {
        malformed.params.insert(key.into(), value);
    }
    let mut bounded = effect();
    for (key, value) in [
        ("offset_x", 0.0),
        ("offset_y", -100_000.0),
        ("rotation", 360.0),
        ("phase", 0.0),
        ("jitter", 1.0),
    ] {
        bounded.params.insert(key.into(), value);
    }
    let mut output = input.clone();
    effects::try_apply_precision(&mut output, std::slice::from_ref(&malformed), true).unwrap();
    assert_close(
        &output.pixels,
        &reference(&input, &bounded),
        "bounded malformed controls",
    );
    assert!(output.pixels.iter().all(|pixel| pixel[3] <= 1.0));
    fs::remove_dir_all(empty).unwrap();
}

#[test]
fn target_scaled_builtin_noise_shaders_are_valid_compute_entrypoints() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    for package in [
        "examples/plugins/external-builtin-voronoi",
        "examples/plugins/external-builtin-turbulence",
    ] {
        let package = root.join(package);
        let manifest_path = package.join("aetherflow-effect.json");
        let manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
        let gpu = &manifest["gpu"];
        assert_eq!(
            gpu["abi"],
            "rgba32f-effect.v1",
            "{}",
            manifest_path.display()
        );
        let shader_path = package.join(gpu["shaderPath"].as_str().unwrap());
        let source = fs::read_to_string(&shader_path).unwrap();
        let module = wgpu::naga::front::wgsl::parse_str(&source).unwrap_or_else(|error| {
            panic!(
                "{}: {}",
                shader_path.display(),
                error.emit_to_string(&source)
            )
        });
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap_or_else(|error| panic!("{}: {error:?}", shader_path.display()));

        let expected_workgroup: Vec<u32> = gpu["workgroupSize"]
            .as_array()
            .unwrap()
            .iter()
            .map(|dimension| dimension.as_u64().unwrap() as u32)
            .collect();
        let pass_names: Vec<&str> = gpu["passes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|pass| pass.as_str().unwrap())
            .collect();
        assert!(!pass_names.is_empty(), "{}", manifest_path.display());
        assert_eq!(
            module.entry_points.len(),
            pass_names.len(),
            "{}",
            shader_path.display()
        );
        for pass_name in pass_names {
            let entry = module
                .entry_points
                .iter()
                .find(|entry| entry.name == pass_name)
                .unwrap_or_else(|| panic!("{} is missing pass {pass_name}", shader_path.display()));
            assert_eq!(
                entry.stage,
                wgpu::naga::ShaderStage::Compute,
                "{}",
                shader_path.display()
            );
            assert_eq!(
                entry.workgroup_size.as_slice(),
                expected_workgroup.as_slice(),
                "{}:{pass_name}",
                shader_path.display()
            );
        }
    }
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn voronoi_minimum_authored_scale_survives_quarter_preview() {
    use aetherflow_headless::{document::Time, editor};

    const VORONOI: &str = "voronoi";
    let replacement = external_replacement_for_legacy_effect(VORONOI).unwrap();
    let packages = gpu_test_support::GpuRegistry::new(&[replacement]);
    packages.enable(&[replacement]);

    let mut doc = editor::blank();
    {
        let composition = doc.composition_mut();
        composition.width = 17;
        composition.height = 11;
        let layer = &mut composition.layers[0];
        layer.source = None;
        layer.position = [0.0, 0.0];
        layer.size = [17.0, 11.0];
        layer.color_linear = [0.0, 0.0, 0.0, 1.0];
        layer.tracks.clear();
    }
    let layer_id = doc.composition().layers[0].id.clone();
    let mut graph = Graph::default();
    let mut source = node_graph::new_node(&graph, "source");
    source.layer = Some(layer_id);
    let source_id = source.id.clone();
    graph.nodes.push(source);
    let mut effect_node = node_graph::new_node(&graph, "effect");
    effect_node.source = Some(source_id);
    let mut voronoi = effects::default_effect(VORONOI);
    voronoi.amount = 1.0;
    voronoi.params.insert("scale".into(), 2.0);
    voronoi.params.insert("speed".into(), 0.0);
    voronoi.params.insert("phase".into(), 0.0);
    voronoi.params.insert("seed".into(), 37.0);
    voronoi.params.insert("jitter".into(), 1.0);
    effect_node.effect = Some(voronoi.clone());
    let effect_id = effect_node.id.clone();
    graph.nodes.push(effect_node);
    let mut output = node_graph::new_node(&graph, "output");
    output.source = Some(effect_id);
    graph.nodes.push(output);
    graph.enabled = true;
    node_graph::store(&mut doc, &graph);
    doc.validate().unwrap();
    let serialized = doc.serialize().unwrap();

    let time = Time::new(0, 1).unwrap();
    let target = render::RenderTarget::for_composition(doc.composition(), 4).unwrap();
    assert_eq!(target.extent, [5, 3]);
    let reduced = render::at_time_gpu_preview_cancelable(&doc, time, 4, &|| false).unwrap();
    assert_eq!((reduced.width(), reduced.height()), (5, 3));
    let reduced = reduced.readback_image().unwrap();
    let reduced_scale = 2.0 * target.pixel_control_scale();
    for (x, y) in [(0, 0), (2, 1), (4, 2)] {
        let nx = (x as f64 - 2.5 + 2.5) / reduced_scale;
        let ny = (y as f64 - 1.5 + 1.5) / reduced_scale;
        let expected = reference_distance(nx, ny, 37, 1.0) as f32;
        let actual = reduced.pixels[y * 5 + x][0];
        assert!(
            (actual - expected).abs() < 2e-6,
            "quarter preview ({x},{y}) must use positive target-scaled minimum parameter {reduced_scale}: {actual} != {expected}"
        );
    }

    let full = render::at_time_gpu_cancelable(&doc, time, &|| false).unwrap();
    assert_eq!((full.width(), full.height()), (17, 11));
    let full = full.readback_image().unwrap();
    for (x, y) in [(0, 0), (8, 5), (16, 10)] {
        let expected = reference_distance(x as f64 / 2.0, y as f64 / 2.0, 37, 1.0) as f32;
        let actual = full.pixels[y * 17 + x][0];
        assert!(
            (actual - expected).abs() < 2e-6,
            "full-resolution authored scale must remain 2 at ({x},{y}): {actual} != {expected}"
        );
    }
    assert_eq!(doc.serialize().unwrap(), serialized);
    packages.disable();
}

fn effect_with_controls(controls: [f64; 5]) -> Effect {
    let mut effect = effect();
    for (key, value) in [
        ("offset_x", controls[0]),
        ("offset_y", controls[1]),
        ("rotation", controls[2]),
        ("phase", controls[3]),
        ("jitter", controls[4]),
    ] {
        effect.params.insert(key.into(), value);
    }
    effect
}

fn reference_coords(
    x: usize,
    y: usize,
    effect: &Effect,
    width: usize,
    height: usize,
) -> (f64, f64) {
    let scale = effects::parameter(effect, "scale").max(1.0);
    let offset_x = effects::parameter(effect, "offset_x");
    let offset_y = effects::parameter(effect, "offset_y");
    let angle = effects::parameter(effect, "rotation").to_radians();
    let (sine, cosine) = angle.sin_cos();
    let dx = x as f64 - width as f64 / 2.0;
    let dy = y as f64 - height as f64 / 2.0;
    (
        (dx * cosine - dy * sine + width as f64 / 2.0 + offset_x) / scale
            + 7.0 / 24.0 * effects::parameter(effect, "speed")
            + effects::parameter(effect, "phase"),
        (dx * sine + dy * cosine + height as f64 / 2.0 + offset_y) / scale,
    )
}

#[test]
#[ignore = "requires the native GPU backend and bundled noise packages"]
fn new_noise_is_static_until_evolution_speed_is_authored() {
    use aetherflow_headless::{document::Time, editor};

    let kinds = ["turbulence_noise", "voronoi"];
    let replacements = kinds.map(|kind| external_replacement_for_legacy_effect(kind).unwrap());
    let packages = gpu_test_support::GpuRegistry::new(&replacements);
    packages.enable(&replacements);
    for kind in kinds {
        let mut doc = editor::blank();
        let comp = doc.composition_mut();
        comp.width = 32;
        comp.height = 24;
        let layer = &mut comp.layers[0];
        layer.source = None;
        layer.position = [0., 0.];
        layer.size = [32., 24.];
        layer.tracks.clear();
        layer.effects = vec![effects::default_effect(kind)];
        editor::feature(&mut doc, "color-effects.v1");
        editor::feature(&mut doc, "image-effects.v1");
        let render_pixels = |doc: &_, time| {
            render::at_time_gpu_cancelable(doc, time, &|| false)
                .unwrap()
                .readback_image()
                .unwrap()
                .pixels
        };
        let start = Time::new(0, 1).unwrap();
        let later = Time::new(1, 2).unwrap();
        let static_pixels = render_pixels(&doc, start);
        assert_eq!(
            static_pixels,
            render_pixels(&doc, later),
            "{kind} moved at zero speed"
        );
        let effect = &mut doc.composition_mut().layers[0].effects[0];
        effect.params.insert("speed".into(), 1.);
        assert_ne!(
            static_pixels,
            render_pixels(&doc, later),
            "{kind} did not respond to speed"
        );
    }
    packages.disable();
}
