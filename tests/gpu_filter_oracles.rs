use aetherflow_headless::{
    document::{Effect, Time},
    effects, gpu_effects,
    gpu_frame::GpuFrame,
    plugin_api,
    render::{Image, ImageRole},
};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

static GPU_TEST_LOCK: Mutex<()> = Mutex::new(());

struct TempPackage(PathBuf);

impl Drop for TempPackage {
    fn drop(&mut self) {
        let empty = self.0.join("empty");
        let _ = fs::create_dir_all(&empty);
        let _ = plugin_api::configure_external_effects(empty, BTreeSet::new());
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run_gpu(id: &str, image: &mut Image, effect: &Effect, hdr: bool) {
    let _ = run_gpu_at_depth(id, image, effect, hdr, 32);
}

fn run_gpu_at_depth(
    id: &str,
    image: &mut Image,
    effect: &Effect,
    hdr: bool,
    depth: u32,
) -> aetherflow_headless::gpu_effects::GpuEffectReport {
    let source_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/plugins");
    let source = fs::read_dir(&source_root)
        .unwrap()
        .map(|entry| entry.unwrap())
        .map(|entry| entry.path())
        .find(|directory| {
            fs::read(directory.join(plugin_api::MANIFEST_FILE))
                .ok()
                .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
                .is_some_and(|manifest| {
                    manifest["id"].as_str() == Some(id)
                        && manifest["gpu"]["shaderPath"].as_str().is_some()
                })
        })
        .unwrap_or_else(|| panic!("missing package {id}"));
    let manifest_path = source.join(plugin_api::MANIFEST_FILE);
    let manifest_bytes = fs::read(&manifest_path).unwrap();
    let manifest: serde_json::Value = serde_json::from_slice(&manifest_bytes).unwrap();
    let shader_path = manifest["gpu"]["shaderPath"].as_str().unwrap();
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let temp = std::env::temp_dir().join(format!(
        "aetherflow-filter-oracle-{}-{nonce}",
        std::process::id()
    ));
    fs::create_dir(&temp).unwrap();
    let _guard = TempPackage(temp.clone());
    let package = temp.join("package");
    fs::create_dir(&package).unwrap();
    fs::copy(manifest_path, package.join(plugin_api::MANIFEST_FILE)).unwrap();
    fs::copy(source.join(shader_path), package.join(shader_path)).unwrap();
    plugin_api::configure_external_effects(&temp, BTreeSet::from([id.to_owned()])).unwrap();
    let report =
        aetherflow_headless::gpu_effects::apply_effect(image, effect, hdr, depth, &|| false)
            .unwrap();
    let empty = temp.join("empty");
    fs::create_dir(&empty).unwrap();
    plugin_api::configure_external_effects(empty, BTreeSet::new()).unwrap();
    report
}

fn run_gpu_chain(ids: &[&str], source: &Image, chain: &[Effect], hdr: bool, depth: u8) -> Image {
    let source_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/plugins");
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let temp = std::env::temp_dir().join(format!(
        "aetherflow-filter-chain-oracle-{}-{nonce}",
        std::process::id()
    ));
    fs::create_dir(&temp).unwrap();
    let _guard = TempPackage(temp.clone());
    let mut enabled = BTreeSet::new();
    for id in ids {
        let package_source = fs::read_dir(&source_root)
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
            .unwrap_or_else(|| panic!("missing package {id}"));
        let manifest_path = package_source.join(plugin_api::MANIFEST_FILE);
        let manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
        let shader_path = manifest["gpu"]["shaderPath"].as_str().unwrap();
        let package = temp.join(id.rsplit('.').next().unwrap());
        fs::create_dir(&package).unwrap();
        fs::copy(&manifest_path, package.join(plugin_api::MANIFEST_FILE)).unwrap();
        fs::copy(package_source.join(shader_path), package.join(shader_path)).unwrap();
        enabled.insert((*id).to_owned());
    }
    plugin_api::configure_external_effects(&temp, enabled).unwrap();
    let input = GpuFrame::upload_image(source, depth, hdr).unwrap();
    let (output, _) =
        gpu_effects::apply_chain_frame(&input, chain, hdr, u32::from(depth), &|| false).unwrap();
    let (repeated, _) =
        gpu_effects::apply_chain_frame(&input, chain, hdr, u32::from(depth), &|| false).unwrap();
    assert!(
        gpu_effects::apply_chain_frame(&input, chain, hdr, u32::from(depth), &|| true).is_err()
    );
    assert!(gpu_effects::apply_chain_frame(&input, chain, hdr, 24, &|| false).is_err());
    output.wait_for_gpu_completion().unwrap();
    repeated.wait_for_gpu_completion().unwrap();
    let result = output.readback_image().unwrap();
    let repeated = repeated.readback_image().unwrap();
    assert_pixels(
        &repeated.pixels,
        &result.pixels,
        "repeated resident source",
        0.0,
    );
    let empty = temp.join("empty");
    fs::create_dir(&empty).unwrap();
    plugin_api::configure_external_effects(empty, BTreeSet::new()).unwrap();
    result
}

fn image(width: u32, height: u32, time: Time) -> Image {
    let mut pixels = Vec::with_capacity((width * height) as usize);
    for y in 0..height {
        for x in 0..width {
            let alpha = 0.3 + ((x + 2 * y) % 5) as f32 * 0.13;
            let r = ((x * 3 + y) % 9) as f32 / 10.0;
            let g = ((x + y * 2) % 7) as f32 / 8.0;
            let b = ((x * 2 + y * 3) % 11) as f32 / 12.0;
            pixels.push([r * alpha, g * alpha, b * alpha, alpha]);
        }
    }
    Image {
        role: ImageRole::Color,
        width,
        height,
        time,
        pixels,
    }
}

fn assert_pixels(actual: &[[f32; 4]], expected: &[[f32; 4]], name: &str, tolerance: f32) {
    assert_eq!(actual.len(), expected.len());
    for (index, (a, e)) in actual.iter().zip(expected).enumerate() {
        for channel in 0..4 {
            assert!(
                (a[channel] - e[channel]).abs() <= tolerance,
                "{name} pixel {index} channel {channel}: {} != {}",
                a[channel],
                e[channel]
            );
        }
    }
}

fn box_pass(
    input: &[[f32; 4]],
    width: usize,
    height: usize,
    radius: i32,
    horizontal: bool,
) -> Vec<[f32; 4]> {
    let mut output = vec![[0.0; 4]; input.len()];
    let span = (2 * radius + 1) as f32;
    for y in 0..height {
        for x in 0..width {
            let mut sum = [0.0; 4];
            for offset in -radius..=radius {
                let sx = if horizontal {
                    x as i32 + offset
                } else {
                    x as i32
                };
                let sy = if horizontal {
                    y as i32
                } else {
                    y as i32 + offset
                };
                if sx >= 0 && sy >= 0 && sx < width as i32 && sy < height as i32 {
                    let pixel = input[sy as usize * width + sx as usize];
                    for c in 0..4 {
                        sum[c] += pixel[c];
                    }
                }
            }
            for value in &mut sum {
                *value /= span;
            }
            output[y * width + x] = sum;
        }
    }
    output
}

fn sample_bilinear(input: &Image, x: f32, y: f32) -> [f32; 4] {
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = x - ix as f32;
    let fy = y - iy as f32;
    let weights = [
        (1.0 - fx) * (1.0 - fy),
        fx * (1.0 - fy),
        (1.0 - fx) * fy,
        fx * fy,
    ];
    let offsets = [(0, 0), (1, 0), (0, 1), (1, 1)];
    let mut result = [0.0; 4];
    for (index, (dx, dy)) in offsets.into_iter().enumerate() {
        let sx = ix + dx;
        let sy = iy + dy;
        if sx >= 0 && sy >= 0 && sx < input.width as i32 && sy < input.height as i32 {
            let source = input.pixels[sy as usize * input.width as usize + sx as usize];
            for channel in 0..4 {
                result[channel] += source[channel] * weights[index];
            }
        }
    }
    result
}

fn hash_noise(x: i32, y: i32, seed: u32) -> f32 {
    let mut value = (x as i64 as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ (y as i64 as u64).wrapping_mul(0xbf58_476d_1ce4_e5b9)
        ^ u64::from(seed);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^= value >> 31;
    ((value >> 32) as u32) as f32 / 4_294_967_296.0
}

fn noise2(x: f32, y: f32, seed: u32) -> f32 {
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = x - ix as f32;
    let fy = y - iy as f32;
    let sx = fx * fx * (3.0 - 2.0 * fx);
    let sy = fy * fy * (3.0 - 2.0 * fy);
    let top = hash_noise(ix, iy, seed) * (1.0 - sx) + hash_noise(ix + 1, iy, seed) * sx;
    let bottom = hash_noise(ix, iy + 1, seed) * (1.0 - sx) + hash_noise(ix + 1, iy + 1, seed) * sx;
    top * (1.0 - sy) + bottom * sy
}

fn fractal(x: f32, y: f32, seed: u32) -> f32 {
    (noise2(x, y, seed)
        + noise2(x * 2.0, y * 2.0, seed + 1) * 0.5
        + noise2(x * 4.0, y * 4.0, seed + 2) * 0.25
        + noise2(x * 8.0, y * 8.0, seed + 3) * 0.125)
        / 1.875
}

fn smooth(value: f32) -> f32 {
    let t = value.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn key_reference(source: [f32; 4], chroma: bool, params: &[(&str, f64)]) -> [f32; 4] {
    let get = |name: &str| {
        params.iter().find(|(key, _)| *key == name).map_or_else(
            || match name {
                "amount" => 1.0,
                "screenG" => 1.0,
                "similarity" => 0.12,
                "softness" => {
                    if chroma {
                        0.12
                    } else {
                        0.1
                    }
                }
                "white" | "gamma" => 1.0,
                "despill" => 0.75,
                "balance" => 1.0,
                "upper" => 16.0,
                _ => 0.0,
            },
            |(_, value)| *value,
        ) as f32
    };
    let alpha = source[3];
    let mut rgb = if alpha > 1.0e-8 {
        [source[0] / alpha, source[1] / alpha, source[2] / alpha]
    } else {
        [0.0; 3]
    };
    let raw = if alpha <= 1.0e-8 {
        0.0
    } else if chroma {
        let encode = |v: f32| {
            let x = v.max(0.0);
            if x <= 0.0031308 {
                x * 12.92
            } else {
                1.055 * x.powf(1.0 / 2.4) - 0.055
            }
        };
        let encoded = [encode(rgb[0]), encode(rgb[1]), encode(rgb[2])];
        let total = encoded.iter().sum::<f32>();
        if total < 1.0e-5 {
            1.0
        } else {
            let chromaticity = encoded.map(|v| v / total);
            let screen = [get("screenR"), get("screenG"), get("screenB")];
            let screen_sum = screen.iter().sum::<f32>().max(1.0e-6);
            let key = screen.map(|v| v / screen_sum);
            let distance = ((chromaticity[0] - key[0]).powi(2)
                + (chromaticity[1] - key[1]).powi(2)
                + (chromaticity[2] - key[2]).powi(2))
            .sqrt();
            smooth((distance - get("similarity")) / get("softness").max(1.0e-4))
        }
    } else {
        let luminance = rgb[0] * 0.2126 + rgb[1] * 0.7152 + rgb[2] * 0.0722;
        let lower = get("lower").min(get("upper"));
        let upper = get("lower").max(get("upper"));
        let softness = get("softness");
        let mut value = if softness <= 0.0 {
            if luminance >= lower && luminance <= upper {
                1.0
            } else {
                0.0
            }
        } else {
            smooth((luminance - lower + softness) / softness)
                * (1.0 - smooth((luminance - upper) / softness))
        };
        if get("invert") >= 0.5 {
            value = 1.0 - value;
        }
        value
    };
    let clipped = ((raw - get("black").min(get("white")))
        / (get("white") - get("black")).abs().max(1.0e-4))
    .clamp(0.0, 1.0)
    .powf(1.0 / get("gamma").max(0.1));
    let matte = clipped;
    if chroma && alpha > 1.0e-8 {
        let others = [rgb[0], rgb[2]];
        let target = (others[0] + others[1]) * 0.5 * (1.0 - get("balance"))
            + others[0].max(others[1]) * get("balance");
        rgb[1] -= (rgb[1] - target).max(0.0) * get("despill") * (1.0 - raw);
    }
    let keyed_alpha = alpha * matte;
    let keyed = [
        rgb[0] * keyed_alpha,
        rgb[1] * keyed_alpha,
        rgb[2] * keyed_alpha,
        keyed_alpha,
    ];
    let amount = get("amount");
    std::array::from_fn(|channel| source[channel] * (1.0 - amount) + keyed[channel] * amount)
}

#[test]
#[ignore = "requires native GPU; run from GPU validation"]
fn filters_keyers_and_spatial_shaders_match_independent_references() {
    let _lock = GPU_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);

    for (id, radius, amount) in [
        ("com.aetherflow.builtin.blur", 2, 1.0),
        ("com.aetherflow.example.box-blur", 1, 0.65),
    ] {
        let mut input = image(5, 4, Time::new(0, 1).unwrap());
        let mut effect = effects::default_effect(id);
        if id.ends_with("box-blur") {
            effect.amount = amount;
            effect.params.insert("radius".into(), radius as f64);
        } else {
            effect.amount = radius as f64;
        }
        let original = input.pixels.clone();
        let horizontal = box_pass(&original, 5, 4, radius, true);
        let blurred = box_pass(&horizontal, 5, 4, radius, false);
        let expected = if id.ends_with("box-blur") {
            original
                .iter()
                .zip(blurred)
                .map(|(source, blur)| {
                    std::array::from_fn(|c| {
                        source[c] * (1.0 - amount as f32) + blur[c] * amount as f32
                    })
                })
                .collect()
        } else {
            blurred
        };
        run_gpu(id, &mut input, &effect, true);
        assert_pixels(&input.pixels, &expected, id, 3.0e-6);
    }

    for (id, chroma) in [
        ("com.aetherflow.builtin.chroma-key", true),
        ("com.aetherflow.builtin.luma-key", false),
    ] {
        let mut input = image(3, 1, Time::new(0, 1).unwrap());
        input.pixels = vec![
            [0.025, 0.4, 0.01, 0.5],
            [0.3, 0.06, 0.05, 0.6],
            [0.05, 0.12, 0.3, 0.75],
        ];
        let mut effect = effects::default_effect(id);
        effect.amount = 0.85;
        let values = if chroma {
            vec![
                ("similarity", 0.09),
                ("softness", 0.22),
                ("despill", 0.65),
                ("balance", 0.3),
                ("black", 0.02),
                ("white", 0.98),
                ("gamma", 1.3),
            ]
        } else {
            vec![
                ("lower", 0.18),
                ("upper", 0.62),
                ("softness", 0.16),
                ("black", 0.03),
                ("white", 0.94),
                ("gamma", 1.2),
            ]
        };
        for (name, value) in &values {
            effect.params.insert((*name).into(), *value);
        }
        let expected: Vec<_> = input
            .pixels
            .iter()
            .map(|pixel| key_reference(*pixel, chroma, &values))
            .collect();
        run_gpu(id, &mut input, &effect, true);
        assert_pixels(&input.pixels, &expected, id, 8.0e-5);
    }

    for (id, fractal_distort) in [
        ("com.aetherflow.builtin.wave-distort", false),
        ("com.aetherflow.builtin.fractal-distort", true),
    ] {
        let mut input = image(7, 5, Time::new(1, 2).unwrap());
        let mut effect = effects::default_effect(id);
        effect.amount = 1.7;
        effect.params.insert("scale".into(), 3.4);
        effect.params.insert("speed".into(), 0.45);
        effect.params.insert("seed".into(), 19.0);
        let amount = 1.7_f32;
        let scale = 3.4_f32;
        let speed = 0.45_f32;
        let phase = input.time.seconds() as f32 * speed;
        let expected = (0..input.height)
            .flat_map(|y| {
                let input = &input;
                (0..input.width).map(move |x| {
                    let (dx, dy) = if fractal_distort {
                        let fx = x as f32 / scale;
                        let fy = y as f32 / scale;
                        (
                            fractal(fx + phase, fy, 19) * 2.0 - 1.0,
                            fractal(fx, fy + phase, 50) * 2.0 - 1.0,
                        )
                    } else {
                        let row_phase = (y as f32 / scale) * 6.2831855 + phase;
                        (row_phase.sin(), 0.0)
                    };
                    let (sample_x, sample_y) = if fractal_distort {
                        (x as f32 + dx * amount, y as f32 + dy * amount)
                    } else {
                        (x as f32 + dx * amount, y as f32)
                    };
                    sample_bilinear(input, sample_x, sample_y)
                })
            })
            .collect::<Vec<_>>();
        run_gpu(id, &mut input, &effect, true);
        assert_pixels(&input.pixels, &expected, id, 1.2e-4);
    }
}

#[test]
#[ignore = "requires native GPU; run from GPU validation"]
fn resident_chain_keeps_multi_pass_effect_start_after_single_pass_predecessor() {
    let _lock = GPU_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let first_id = "studio.aetherflow.invert";
    let second_id = "com.aetherflow.builtin.blur";
    let first = effects::default_effect("invert");
    let mut second = effects::default_effect(second_id);
    second.amount = 2.0;
    for hdr in [false, true] {
        let mut source = image(13, 9, Time::new(0, 1).unwrap());
        if hdr {
            for pixel in &mut source.pixels {
                pixel[0] *= 1.75;
                pixel[1] *= 1.5;
                pixel[2] *= 1.25;
            }
        }
        let depth = if hdr { 16 } else { 32 };
        let mut sequential = source.clone();
        run_gpu_at_depth(first_id, &mut sequential, &first, hdr, u32::from(depth));
        run_gpu_at_depth(second_id, &mut sequential, &second, hdr, u32::from(depth));
        let chained = run_gpu_chain(
            &[first_id, second_id],
            &source,
            &[first.clone(), second.clone()],
            hdr,
            depth,
        );
        assert_pixels(&chained.pixels, &sequential.pixels, "effect chain", 1.0e-6);
    }
}

#[test]
#[ignore = "requires native GPU; run from GPU validation"]
fn migrated_color_shaders_match_independent_linear_rgba_goldens() {
    let _lock = GPU_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let cases = [
        ("studio.aetherflow.color-gain", 2.0, [0.2, 0.4, 0.5, 0.5]),
        ("studio.aetherflow.invert", 1.0, [0.4, 0.3, 0.2, 0.5]),
        ("studio.aetherflow.exposure", 1.0, [0.2, 0.4, 0.5, 0.5]),
        (
            "studio.aetherflow.grayscale",
            1.0,
            [0.18596, 0.18596, 0.18596, 0.5],
        ),
        ("studio.aetherflow.contrast", 2.0, [0.0, 0.15, 0.35, 0.5]),
        (
            "studio.aetherflow.saturation",
            0.0,
            [0.18596, 0.18596, 0.18596, 0.5],
        ),
        ("studio.aetherflow.hue", 120.0, [0.3, 0.1, 0.2, 0.5]),
    ];
    for (id, amount, expected) in cases {
        let mut effect = effects::default_effect(id);
        effect.amount = amount;
        let mut image = Image {
            role: ImageRole::Color,
            width: 1,
            height: 1,
            time: Time::new(0, 1).unwrap(),
            pixels: vec![[0.1, 0.2, 0.3, 0.5]],
        };
        run_gpu(id, &mut image, &effect, false);
        assert_pixels(&image.pixels, &[expected], id, 2.0e-5);
    }

    for id in [
        "studio.example.channel-gain",
        "studio.example.channel-gain-persistent",
    ] {
        let mut effect = effects::default_effect(id);
        effect.params.insert("gain".into(), 2.0);
        let mut image = Image {
            role: ImageRole::Color,
            width: 1,
            height: 1,
            time: Time::new(0, 1).unwrap(),
            pixels: vec![[0.1, 0.2, 0.3, 0.5]],
        };
        run_gpu(id, &mut image, &effect, false);
        assert_pixels(&image.pixels, &[[0.2, 0.4, 0.5, 0.5]], id, 2.0e-5);
    }

    let id = "studio.aetherflow.tint";
    let effect = effects::default_effect(id);
    let mut image = Image {
        role: ImageRole::Color,
        width: 1,
        height: 1,
        time: Time::new(0, 1).unwrap(),
        pixels: vec![[0.1, 0.2, 0.3, 0.5]],
    };
    run_gpu(id, &mut image, &effect, false);
    // Default tint maps all three channels to the source's linear luminance.
    assert_pixels(
        &image.pixels,
        &[[0.18596, 0.18596, 0.18596, 0.5]],
        id,
        2.0e-5,
    );
}

#[test]
#[ignore = "requires native GPU; run from GPU validation"]
fn precision_boundaries_and_hdr_signed_color_preserve_expected_alpha() {
    let _lock = GPU_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for (depth, levels) in [(8_u32, 255.0_f32), (16_u32, 65535.0_f32)] {
        let mut image = Image {
            role: ImageRole::Color,
            width: 2,
            height: 1,
            time: Time::new(0, 1).unwrap(),
            pixels: vec![[0.1, 0.2, 0.3, 0.5], [0.0; 4]],
        };
        let effect = effects::default_effect("studio.aetherflow.color-gain");
        let report = run_gpu_at_depth(
            "studio.aetherflow.color-gain",
            &mut image,
            &effect,
            false,
            depth,
        );
        assert_eq!(report.precision_passes, 1);
        let alpha = (0.5_f32 * levels + 0.5).floor() / levels;
        let expected = [
            ((0.1_f32 / 0.5 * levels + 0.5).floor() / levels) * alpha,
            ((0.2_f32 / 0.5 * levels + 0.5).floor() / levels) * alpha,
            ((0.3_f32 / 0.5 * levels + 0.5).floor() / levels) * alpha,
            alpha,
        ];
        assert_pixels(
            &image.pixels,
            &[expected, [0.0; 4]],
            "color gain precision",
            1.0e-6,
        );
    }

    let mut hdr_image = Image {
        role: ImageRole::Color,
        width: 1,
        height: 1,
        time: Time::new(0, 1).unwrap(),
        pixels: vec![[2.0, -0.5, 3.0, 1.5]],
    };
    let mut gain = effects::default_effect("studio.aetherflow.color-gain");
    gain.amount = 2.0;
    run_gpu("studio.aetherflow.color-gain", &mut hdr_image, &gain, true);
    assert_pixels(
        &hdr_image.pixels,
        &[[4.0, -1.0, 6.0, 1.5]],
        "HDR signed color gain",
        2.0e-5,
    );
}

#[test]
#[ignore = "requires native GPU; run from GPU validation"]
fn fractal_distort_hdr_transparent_edges_animation_and_invalid_controls_match_reference() {
    let _lock = GPU_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    const ID: &str = "com.aetherflow.builtin.fractal-distort";

    let mut input = Image {
        role: ImageRole::Color,
        width: 5,
        height: 4,
        time: Time::new(1, 2).unwrap(),
        pixels: vec![[0.0; 4]; 20],
    };
    input.pixels[6] = [1.6, 0.1, 0.0, 0.5];
    input.pixels[7] = [0.0, 0.25, 1.0, 0.5];
    input.pixels[8] = [0.2, 0.4, 0.6, 1.0];
    // A transparent interior texel must contribute zero to a fractional tap.
    input.pixels[2 * 5 + 3] = [0.0; 4];
    input.pixels[3 * 5 + 4] = [0.75, 0.3, 0.0, 0.75];

    let mut effect = effects::default_effect("fractal_distort");
    effect.amount = 2.0;
    effect.params.insert("scale".into(), 2.0);
    effect.params.insert("speed".into(), -10.0);
    effect.params.insert("seed".into(), 65_535.0);
    effect.animation.insert(
        "amount".into(),
        aetherflow_headless::document::Track {
            property: "amount".into(),
            interpolation: "linear".into(),
            keys: vec![
                aetherflow_headless::document::Key {
                    time: Time::new(0, 1).unwrap(),
                    value: 2.0.into(),
                    tangents: None,
                },
                aetherflow_headless::document::Key {
                    time: Time::new(1, 1).unwrap(),
                    value: 5.0.into(),
                    tangents: None,
                },
            ],
        },
    );
    let sampled = effects::animated(&effect, input.time);
    assert_eq!(
        sampled.amount, 3.5,
        "amount track is sampled at rational image time"
    );

    // Independent scalar oracle: deterministic signed-coordinate noise and
    // transparent-outside bilinear sampling, as specified by the effect.
    let scale = 2.0_f32;
    let speed = -10.0_f32;
    let amount = 3.5_f32;
    let seed = 65_535_u32;
    let phase = input.time.seconds() as f32 * speed;
    let expected = (0..input.height)
        .flat_map(|y| {
            let input = &input;
            (0..input.width).map(move |x| {
                let fx = x as f32 / scale;
                let fy = y as f32 / scale;
                let dx = fractal(fx + phase, fy, seed) * 2.0 - 1.0;
                let dy = fractal(fx, fy + phase, seed + 31) * 2.0 - 1.0;
                sample_bilinear(input, x as f32 + dx * amount, y as f32 + dy * amount)
            })
        })
        .collect::<Vec<_>>();

    // CPU-only anchors were calculated from the scalar hash/tap equations,
    // independently of the WGSL pipeline.
    for (x, y, expected_anchor) in [
        (0, 0, [0.0, 0.0, 0.0, 0.0]),
        (1, 1, [0.21490606, 0.01343163, 0.0, 0.06715815]),
        (2, 1, [0.05322237, 0.190_802_1, 0.497_096_5, 0.43482655]),
        (3, 3, [0.31567207, 0.12626883, 0.0, 0.31567207]),
    ] {
        let pixel = expected[y * input.width as usize + x];
        for channel in 0..4 {
            assert!(
                (pixel[channel] - expected_anchor[channel]).abs() < 1.2e-4,
                "scalar anchor ({x},{y}) channel {channel}: {} != {}",
                pixel[channel],
                expected_anchor[channel]
            );
        }
    }
    assert_eq!(input.pixels[2 * 5 + 3], [0.0; 4]);
    assert!(expected[input.width as usize + 2][2] > expected[input.width as usize + 2][3]);

    // Register only the shipped GPU source under test; no worker or CPU pixel
    // fallback participates in this comparison.
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("examples/plugins/external-builtin-fractal_distort");
    let manifest_path = source.join(plugin_api::MANIFEST_FILE);
    let manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    assert_eq!(manifest["id"].as_str(), Some(ID));
    let shader_path = manifest["gpu"]["shaderPath"].as_str().unwrap();
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let temp = std::env::temp_dir().join(format!(
        "aetherflow-fractal-hdr-oracle-{}-{nonce}",
        std::process::id()
    ));
    fs::create_dir(&temp).unwrap();
    let _guard = TempPackage(temp.clone());
    let package = temp.join("fractal-distort");
    fs::create_dir(&package).unwrap();
    fs::copy(&manifest_path, package.join(plugin_api::MANIFEST_FILE)).unwrap();
    fs::copy(source.join(shader_path), package.join(shader_path)).unwrap();
    plugin_api::configure_external_effects(&temp, BTreeSet::from([ID.to_owned()])).unwrap();

    plugin_api::reset_cpu_effect_worker_stats();
    aetherflow_headless::render::reset_cpu_pixel_path_counters();
    let mut actual = input.clone();
    gpu_effects::apply_effect(&mut actual, &effect, true, 32, &|| false).unwrap();
    assert_pixels(&actual.pixels, &expected, ID, 1.2e-4);
    assert_eq!(actual.time, input.time);
    let worker_stats = plugin_api::cpu_effect_worker_stats();
    assert_eq!(worker_stats.successful_starts, 0);
    assert_eq!(worker_stats.successful_requests, 0);
    assert_eq!(
        aetherflow_headless::render::cpu_pixel_path_counters(),
        aetherflow_headless::render::CpuPixelPathCounters::default()
    );

    for invalid_effect in [
        {
            let mut invalid = effect.clone();
            invalid.params.insert("seed".into(), 65_536.0);
            invalid
        },
        {
            let mut invalid = effect.clone();
            invalid.animation.remove("amount");
            invalid.amount = f64::NAN;
            invalid
        },
    ] {
        let mut unchanged = input.clone();
        let original_pixels = unchanged.pixels.clone();
        let error = gpu_effects::apply_effect(&mut unchanged, &invalid_effect, true, 32, &|| false)
            .expect_err("invalid effect controls must be refused before mutation");
        assert_eq!(error.code, "INVALID_VALUE");
        assert_eq!(unchanged.pixels, original_pixels);
        assert_eq!(unchanged.time, input.time);
    }
}
