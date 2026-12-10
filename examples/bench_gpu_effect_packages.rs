//! Profile every shipped GPU effect package on deterministic HD/UHD inputs.
//!
//! Run in an immutable source snapshot with `cargo run --release --example
//! bench_gpu_effect_packages -- <output.json>`. The benchmark exercises the
//! resident production `apply_chain_frame` route; source upload and one final
//! output readback are measured separately from warm dispatch/completion.

use aetherflow_headless::{
    document::Time,
    effects, gpu_context, gpu_effects,
    gpu_frame::GpuFrame,
    gpu_particles::{self, ParticleDrawInstance},
    plugin_api::{self, GPU_EFFECT_KIND, GPU_PARTICLE_RENDER_KIND},
    render::{Image, ImageRole},
};
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

const WARMUPS: usize = 3;
const SAMPLES: usize = 7;
const EFFECT_LIST: &str = include_str!("../native/gpu/effects.tsv");
const EFFECT_AMOUNT_FRACTIONS: &[(&str, f64)] = &[
    ("com.aetherflow.example.box-blur", 0.31),
    ("com.aetherflow.builtin.blur", 0.28),
    ("com.aetherflow.builtin.chroma-key", 0.57),
    ("com.aetherflow.builtin.directional-blur", 20.0 / 128.0),
    ("com.aetherflow.builtin.drop-shadow", 0.50),
    ("com.aetherflow.builtin.fractal-distort", 0.37),
    ("com.aetherflow.builtin.glow", 0.43),
    ("com.aetherflow.builtin.gradient", 0.62),
    ("com.aetherflow.builtin.luma-key", 0.54),
    ("com.aetherflow.builtin.noise", 0.3),
    ("com.aetherflow.builtin.sharpen", 60.0 / 4000.0),
    ("com.aetherflow.builtin.gaussian-blur", 4.0 / 50.0),
    ("com.aetherflow.builtin.fast-box-blur", 4.0 / 50.0),
    ("com.aetherflow.builtin.turbulence-noise", 0.46),
    ("com.aetherflow.builtin.turbulence-distort", 0.39),
    ("com.aetherflow.builtin.voronoi-noise", 0.41),
    ("com.aetherflow.builtin.wave-distort", 0.36),
    ("com.aetherflow.builtin.fast-radial-blur", 0.8),
    ("com.aetherflow.builtin.variable-radial-blur", 0.7),
    ("com.aetherflow.builtin.flexible-bend", 0.65),
    ("studio.aetherflow.color-gain", 0.64),
    ("studio.aetherflow.contrast", 0.58),
    ("studio.aetherflow.curves", 0.63),
    ("studio.aetherflow.exposure", 0.61),
    ("studio.aetherflow.grayscale", 0.67),
    ("studio.aetherflow.hue", 0.56),
    ("studio.aetherflow.hue-saturation", 0.52),
    ("studio.aetherflow.invert", 0.66),
    ("studio.aetherflow.saturation", 0.55),
    ("studio.aetherflow.tint", 0.53),
];

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn fnv64(image: &Image) -> String {
    let mut hash = 0xcbf29ce484222325u64;
    for value in image.pixels.iter().flatten() {
        for byte in value.to_bits().to_le_bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
    }
    format!("{hash:016x}")
}

fn distribution(values: &[f64]) -> Value {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    json!({
        "n": sorted.len(),
        "medianMs": if sorted.len().is_multiple_of(2) {
            (sorted[sorted.len()/2 - 1] + sorted[sorted.len()/2]) / 2.0
        } else { sorted[sorted.len()/2] },
        "p95Ms": sorted[((sorted.len() as f64 * 0.95).ceil() as usize).saturating_sub(1)],
        "maxMs": sorted.last().copied().unwrap_or_default(),
    })
}

fn make_image(width: u32, height: u32, hdr: bool) -> Result<Image, Box<dyn std::error::Error>> {
    let time = Time::new(38, 24)?;
    let pixels = (0..height as usize)
        .flat_map(|y| {
            (0..width as usize).map(move |x| {
                let alpha = if (x * 17 + y * 31) % 127 == 0 {
                    0.0
                } else {
                    0.18 + ((x * 7 + y * 11) % 83) as f32 / 100.0
                };
                let scale = if hdr && (x + 3 * y) % 11 == 0 {
                    2.75
                } else {
                    1.0
                };
                let red = ((x * 13 + y * 5) % 251) as f32 / 250.0;
                let green = ((x * 3 + y * 19) % 241) as f32 / 240.0;
                let blue = ((x * 23 + y * 7) % 239) as f32 / 238.0;
                [
                    red * alpha * scale,
                    green * alpha * scale,
                    blue * alpha * scale,
                    alpha,
                ]
            })
        })
        .collect();
    Ok(Image {
        role: ImageRole::Color,
        width,
        height,
        time,
        pixels,
    })
}

fn representative_effect(
    id: &str,
) -> Result<aetherflow_headless::document::Effect, Box<dyn std::error::Error>> {
    let mut effect = effects::default_effect(id);
    let Some(plugin) = plugin_api::external_effect_manifest(id) else {
        return Err(format!("missing plugin manifest for {id}").into());
    };
    let fraction = EFFECT_AMOUNT_FRACTIONS
        .iter()
        .find_map(|(candidate, value)| (*candidate == id).then_some(*value));
    let mut amount_seen = false;
    for parameter in &plugin.parameters {
        if parameter.id != "amount" {
            continue;
        }
        let fraction = fraction.ok_or_else(|| format!("no curated amount for {id}"))?;
        amount_seen = true;
        if !matches!(parameter.value_type.as_str(), "number" | "integer") {
            return Err(format!(
                "unsupported amount schema type for {id}: {}",
                parameter.value_type
            )
            .into());
        }
        let min = parameter
            .minimum
            .as_ref()
            .and_then(Value::as_f64)
            .ok_or_else(|| format!("missing numeric amount minimum for {id}"))?;
        let max = parameter
            .maximum
            .as_ref()
            .and_then(Value::as_f64)
            .ok_or_else(|| format!("missing numeric amount maximum for {id}"))?;
        if !(min.is_finite() && max.is_finite() && max > min) {
            return Err(format!("invalid amount bounds for {id}").into());
        }
        let mut value = min + (max - min) * fraction;
        if parameter.value_type == "integer" {
            value = value.round();
        }
        if !(min..=max).contains(&value) || !value.is_finite() {
            panic!("curated amount outside {} schema bounds", id);
        }
        effect.amount = value;
    }
    if amount_seen != fraction.is_some() {
        return Err(format!("amount map/schema mismatch for {id}").into());
    }
    let curated: &[(&str, f64)] = match id {
        effects::CHANNEL_MIXER_ID => &[("rg", 25.)],
        effects::ARITHMETIC_ID => &[("red", 64.), ("green", 32.)],
        effects::GAMMA_PEDESTAL_GAIN_ID => &[("red_gamma", 1.2), ("black_stretch", 0.4)],
        effects::PHOTO_FILTER_ID => &[("density", 50.)],
        effects::STROBE_LIGHT_ID => &[("duration", 1.)],
        effects::SCATTER_ID => &[("spread", 20.)],
        effects::GAUSSIAN_BLUR_LEGACY_ID => &[("radius", 8.)],
        effects::PAGE_CURL_ID => &[("fold_x", 0.55), ("fold_y", 0.5), ("radius", 60.)],
        effects::CARD_WIPE_ID => &[("completion", 50.)],
        effects::DETAIL_UPSCALE_ID => &[("scale", 200.)],
        effects::COLOR_PROFILE_CONVERTER_ID => &[("output_gamut", 1.), ("output_transfer", 1.)],
        effects::BEZIER_WARP_ID => &[("top_left_tangent_y", 0.15), ("top_right_tangent_y", 0.15)],
        effects::PIXEL_SCATTER_ID => &[("scatter", 45.), ("spacing", 6.), ("size", 90.)],
        effects::SURFACE_SPOTLIGHT_ID => &[("height", 60.), ("cone", 48.), ("softness", 25.)],
        effects::BASIC_3D_ID => &[("swivel", 35.), ("tilt", 12.), ("distance", 80.)],
        effects::COLOR_GRADING_ID => &[("temperature", 30.), ("exposure", 0.6), ("vibrance", 20.)],
        effects::ADD_GRAIN_ID => &[("intensity", 1.5), ("softness", 30.)],
        effects::REMOVE_GRAIN_ID => &[("strength", 3.)],
        effects::VR_BLUR_ID => &[("blurriness", 8.)],
        effects::VR_DENOISE_ID => &[("noise_level", 30.)],
        effects::VR_GLOW_ID => &[("threshold", 35.), ("radius", 6.)],
        effects::VR_FRACTAL_NOISE_ID => &[("complexity", 4.), ("speed", 0.25)],
        effects::BEVEL_ALPHA_ID => &[("thickness", 6.)],
        effects::RADIAL_SHADOW_ID => &[("distance", 25.), ("softness", 8.)],
        effects::BRUSH_STROKES_ID => &[("stroke_length", 12.), ("density", 1.25)],
        effects::CARTOON_ID => &[("detail_radius", 4.), ("shading_steps", 6.)],
        effects::VR_ROTATE_SPHERE_ID => &[("tilt", 8.), ("pan", 45.)],
        effects::VR_SHARPEN_ID => &[("sharpen_amount", 40.)],
        effects::WARP_ID => &[("style", 8.), ("bend", 35.), ("horizontal", 8.)],
        effects::WARP_DISSOLVE_ID => &[("completion", 45.), ("warp_amount", 16.)],
        effects::BLOCK_REVEAL_ID => &[("completion", 45.)],
        effects::LUMINANCE_IMAGE_WIPE_ID => &[("completion", 45.), ("blur", 4.)],
        effects::SERRATED_WIPE_ID | effects::TWIST_WIPE_ID | effects::GLASS_WIPE_ID => {
            &[("completion", 45.)]
        }
        effects::FILM_BURN_ID => &[("burn", 40.)],
        effects::MEDIAN_LEGACY_ID => &[("radius", 1.)],
        effects::COLOR_KEY_ID => &[("tolerance", 72.), ("thin", 1.), ("feather", 2.)],
        effects::KEY_CLEANER_ID => &[("radius", 3.), ("contrast", 170.), ("smooth_alpha", 1.)],
        effects::COLOR_RANGE_ID => &[("space", 2.), ("fuzziness", 25.), ("max_l", 90.)],
        effects::COLOR_DIFFERENCE_KEY_ID => &[
            ("keyg", 1.),
            ("keyb", 0.),
            ("matte_black", 32.),
            ("matte_white", 210.),
        ],
        effects::SPILL_SUPPRESSOR_ID => &[("accuracy", 1.), ("suppression", 70.)],
        effects::ADVANCED_SPILL_SUPPRESSOR_ID => {
            &[("method", 1.), ("tolerance", 70.), ("luma", 25.)]
        }
        effects::EXTRACT_ID => &[
            ("black_point", 42.),
            ("white_point", 195.),
            ("black_softness", 20.),
            ("white_softness", 30.),
        ],
        effects::LINEAR_COLOR_KEY_ID => &[("tolerance", 30.), ("softness", 15.)],
        effects::VARIABLE_RADIAL_BLUR_ID => &[("type", 4.), ("quality", 65.)],
        effects::CAMERA_LENS_BLUR_ID => &[
            ("radius", 20.),
            ("aspect", 1.25),
            ("gain", 25.),
            ("threshold", 180.),
        ],
        effects::SELECTIVE_COLOR_ID => &[
            ("reds_cyan", 15.),
            ("greens_black", -15.),
            ("neutrals_magenta", 12.),
        ],
        effects::COLORAMA_ID => &[("palette", 2.), ("cycles", 2.), ("phase_shift", 45.)],
        effects::WAVE_WARP_ID => &[
            ("height", 30.),
            ("width", 90.),
            ("direction", 75.),
            ("pinning", 1.),
        ],
        effects::EYEDROPPER_FILL_ID => &[("radius", 30.), ("average", 3.), ("blend_original", 30.)],
        effects::RADIO_WAVES_ID => &[("frequency", 3.), ("sides", 8.), ("expansion", 420.)],
        effects::PERSPECTIVE_PIN_ID => &[
            ("ul_x", 0.1),
            ("ll_y", 0.95),
            ("ur_x", 0.9),
            ("perspective", 75.),
        ],
        effects::WOVEN_THREADS_ID => &[("direction", 17.), ("width", 30.), ("height", 27.)],
        effects::FRACTAL_ID => &[("palette", 1.), ("iterations", 64.)],
        effects::DUAL_LENS_WARP_ID => &[("strength_1", 70.), ("strength_2", -75.)],
        effects::LIGHT_RAYS_ID => &[("intensity", 110.), ("radius", 450.), ("softness", 25.)],
        effects::RADIAL_LIGHT_BURST_ID => {
            &[("intensity", 120.), ("ray_length", 65.), ("burst", 1.)]
        }
        effects::LENS_FLARE_ID => &[("brightness", 80.), ("spike_rotation", 30.)],
        effects::CELL_PATTERN_ID => &[("pattern", 2.), ("size", 80.), ("tiling", 1.)],
        effects::FLEXIBLE_BEND_ID => &[("style", 3.)],
        effects::TWO_POINT_BEND_ID => &[("bend", 55.), ("distort", 1.)],
        effects::DIRECTIONAL_SMEAR_ID => &[("reach", 80.), ("radius", 480.)],
        effects::SPLIT_WARP_ID => &[("split", 50.)],
        effects::DUAL_SPLIT_WARP_ID => &[("split_1", 50.), ("split_2", 20.)],
        effects::COLOR_NEUTRALIZER_ID => &[
            ("shadow_balancer", 0.1),
            ("highlight_balanceb", 0.9),
            ("pinning", 30.),
        ],
        effects::SHADOW_HIGHLIGHT_ID => &[("shadow_amount", 30.), ("highlight_amount", 20.)],
        effects::CHANNEL_BLUR_ID => &[("red_blur", 2.), ("blue_blur", 3.), ("repeat_edge", 1.)],
        effects::CROSS_BLUR_ID => &[("radius_x", 4.), ("radius_y", 3.), ("repeat_edge", 1.)],
        effects::BILATERAL_BLUR_ID => &[("radius", 3.), ("threshold", 25.)],
        effects::SMART_BLUR_ID => &[("radius", 2.), ("threshold", 20.), ("mode", 2.)],
        effects::TWIRL_LEGACY_ID => &[("angle", 180.), ("radius", 90.)],
        effects::SLANT_ID => &[("slant", 30.), ("height", 80.), ("set_color", 1.)],
        effects::REDUCE_INTERLACE_FLICKER_ID => &[("softness", 1.)],
        effects::PULSED_RIPPLE_ID => &[
            ("pulse_level", 75.),
            ("time_span", 1.75),
            ("render_bump", 1.),
        ],
        effects::TRANSFORM_EFFECT_ID => &[("rotation", 20.), ("height", 90.), ("skew", 15.)],
        effects::CORNER_PIN_ID => &[
            ("ul_x", 0.1),
            ("ur_x", 0.9),
            ("ur_y", 0.08),
            ("lr_x", 0.95),
            ("lr_y", 0.96),
        ],
        effects::OPTICS_COMPENSATION_ID => &[("fov", 75.), ("reverse", 1.), ("optimal_pixels", 1.)],
        effects::TILE_GRID_ID => &[("rotation", 20.), ("cut_tiles", 1.)],
        effects::MAGNIFY_ID => &[("size", 750.), ("feather", 25.)],

        effects::CHANGE_TO_COLOR_ID => &[
            ("hue_tolerance", 100.),
            ("lightness_tolerance", 100.),
            ("saturation_tolerance", 100.),
        ],
        effects::LEVELS_INDIVIDUAL_ID => &[
            ("rgb_gamma", 1.2),
            ("blue_gamma", 1.4),
            ("alpha_gamma", 1.1),
        ],
        effects::OCIO_CDL_TRANSFORM_ID => &[("sloper", 1.2), ("offsetg", 0.02), ("powerb", 0.9)],

        effects::CHANGE_COLOR_ID => &[("hue", 90.), ("softness", 15.)],
        effects::BROADCAST_COLORS_ID => &[("ire", 92.)],
        effects::LIGHT_SWEEP_ID => &[("width", 260.), ("edge_thickness", 6.)],
        effects::RIPPLE_ID => &[("radius", 80.), ("phase", 15.)],
        effects::BEAM_ID => &[("length", 70.), ("travel", 40.), ("start_width", 150.)],
        effects::ELLIPSE_ID => &[("width", 750.), ("height", 450.), ("thickness", 35.)],
        effects::CIRCLE_ID => &[("radius", 350.), ("edge", 2.), ("thickness", 80.)],
        effects::TWIRL_ID => &[("angle", 120.), ("radius", 50.)],
        effects::SPHERIZE_ID => &[("radius", 960.)],
        effects::BULGE_ID => &[("radius_x", 800.), ("radius_y", 650.)],
        effects::OFFSET_ID => &[("shift_x", 0.66), ("shift_y", 0.73)],
        effects::POLAR_COORDINATES_ID => &[("interpolation", 80.)],
        effects::HDR_COMPANDER_ID => &[("gain", 2.), ("gamma", 1.5)],
        effects::SCALE_WIPE_ID => &[("stretch", 10.)],
        effects::RADIAL_SCALE_WIPE_ID | effects::LIGHT_WIPE_ID => &[("completion", 45.)],
        effects::NOISE_HLS_ID | effects::NOISE_HLS_AUTO_ID => {
            &[("lightness", 30.), ("hue", 15.), ("noise", 2.)]
        }
        effects::NOISE_ALPHA_ID => &[("strength", 40.), ("original_alpha", 2.)],
        effects::MEDIAN_ID => &[("radius", 2.)],
        effects::BLOCK_DISSOLVE_ID => &[
            ("completion", 45.),
            ("block_width", 12.),
            ("block_height", 12.),
        ],
        effects::GRID_WIPE_ID | effects::LINE_SWEEP_ID => &[("completion", 45.)],
        effects::IRIS_WIPE_ID => &[("outer", 250.), ("feather", 6.)],
        effects::CONVOLUTION_KERNEL_ID => &[
            ("k2", -1.),
            ("k5", 5.),
            ("k4", -1.),
            ("k6", -1.),
            ("k8", -1.),
        ],
        effects::MOSAIC_ID => &[("horizontal", 100.), ("vertical", 70.)],
        effects::SIMPLE_CHOKER_ID => &[("choke", 2.)],
        effects::CHANNEL_OFFSET_ID => &[("red_phase", 90.), ("blue_phase", -75.)],
        effects::LEAVE_COLOR_ID => &[("decolor", 85.)],
        effects::VIDEO_LIMITER_ID => &[("clip_level", 0.)],
        effects::RADIAL_BLUR_ID => &[("strength", 20.)],
        effects::MINIMAX_ID => &[("radius", 4.), ("channel", 2.)],
        effects::UNSHARP_MASK_ID => &[("radius", 2.), ("strength", 60.)],
        effects::VIGNETTE_ID => &[("intensity", 68.)],
        effects::REMOVE_COLOR_MATTING_ID => &[("backgroundr", 0.2)],
        effects::BRIGHTNESS_CONTRAST_ID => &[("brightness", 18.), ("contrast", 25.)],
        effects::VIBRANCE_ID => &[("vibrance", 45.), ("saturation", 15.)],
        effects::COLOR_BALANCE_ID => &[("midtonered", 35.)],
        effects::COLOR_BALANCE_HLS_ID => &[("hue", 30.), ("saturation", 20.)],
        effects::LINEAR_WIPE_ID | effects::RADIAL_WIPE_ID | effects::VENETIAN_BLINDS_ID => {
            &[("completion", 40.)]
        }
        effects::SHIFT_CHANNELS_ID => &[("red_from", 3.), ("blue_from", 1.)],
        effects::GRADIENT_PACKAGE_ID => &[("ramp_shape", 2.), ("ramp_scatter", 25.)],
        "studio.aetherflow.levels" => &[
            ("rgbInputBlack", 0.05),
            ("rgbInputWhite", 0.90),
            ("rgbGamma", 1.20),
        ],
        "studio.aetherflow.curves" => &[("shadow", 0.18), ("mid", 0.60), ("light", 0.86)],
        "studio.example.channel-gain" | "studio.example.channel-gain-persistent" => {
            &[("gain", 1.65)]
        }
        _ => &[],
    };
    for (parameter_id, value) in curated {
        let schema = plugin
            .parameters
            .iter()
            .find(|parameter| parameter.id == *parameter_id)
            .ok_or_else(|| format!("curated parameter {parameter_id} missing from {id}"))?;
        if !matches!(schema.value_type.as_str(), "number" | "integer") {
            return Err(format!("unsupported schema type for {id}.{parameter_id}").into());
        }
        let min = schema
            .minimum
            .as_ref()
            .and_then(Value::as_f64)
            .ok_or_else(|| format!("missing minimum for {id}.{parameter_id}"))?;
        let max = schema
            .maximum
            .as_ref()
            .and_then(Value::as_f64)
            .ok_or_else(|| format!("missing maximum for {id}.{parameter_id}"))?;
        if !value.is_finite()
            || *value < min
            || *value > max
            || (schema.value_type == "integer" && value.fract() != 0.0)
        {
            return Err(format!("curated value outside schema for {id}.{parameter_id}").into());
        }
        effect.params.insert((*parameter_id).to_owned(), *value);
    }
    if id == effects::WRITE_ON_ID {
        use aetherflow_headless::document::{Key, Track};
        effect.animation.insert(
            "brush_x".into(),
            Track {
                property: "brush_x".into(),
                interpolation: "linear".into(),
                keys: vec![
                    Key {
                        time: Time::new(0, 1)?,
                        value: json!(0.15),
                        tangents: None,
                    },
                    Key {
                        time: Time::new(3, 2)?,
                        value: json!(0.85),
                        tangents: None,
                    },
                ],
            },
        );
    }
    if amount_seen && (!effect.amount.is_finite() || effect.amount == 0.0) {
        return Err(format!("{id} amount must exercise the effect").into());
    }
    Ok(effect)
}

fn max_pixel_delta(a: &Image, b: &Image) -> f32 {
    a.pixels
        .iter()
        .zip(&b.pixels)
        .flat_map(|(left, right)| left.iter().zip(right).map(|(x, y)| (x - y).abs()))
        .fold(0.0, f32::max)
}

fn configure_packages(
) -> Result<(Temp, Vec<plugin_api::RegisteredPlugin>), Box<dyn std::error::Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let id = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let directory =
        std::env::temp_dir().join(format!("aetherflow-gpu-bench-{}-{id}", std::process::id()));
    fs::create_dir(&directory)?;
    let temporary = Temp(directory.clone());
    let shipped = root.join("examples/plugins");
    let mut expected = BTreeSet::new();
    for line in EFFECT_LIST
        .lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
    {
        let mut fields = line.split('|');
        let id = fields.next().ok_or("invalid effects.tsv row")?;
        fields.next().ok_or("invalid effects.tsv row")?;
        fields.next().ok_or("invalid effects.tsv row")?;
        expected.insert(id.to_owned());
    }
    let mut enabled = BTreeSet::new();
    for entry in fs::read_dir(&shipped)? {
        let entry = entry?;
        let package = entry.path();
        let manifest_path = package.join(plugin_api::MANIFEST_FILE);
        if !manifest_path.is_file() {
            continue;
        }
        let manifest: Value = serde_json::from_slice(&fs::read(&manifest_path)?)?;
        let id = manifest["id"]
            .as_str()
            .ok_or("GPU package lacks id")?
            .to_owned();
        if !expected.contains(&id) {
            continue;
        }
        let Some(shader_rel) = manifest["gpu"]["shaderPath"].as_str() else {
            // Shipped host metadata may share the same effect ID as its
            // registered external GPU package; only the latter carries WGSL.
            continue;
        };
        let kind = manifest["implementation"]["kind"]
            .as_str()
            .unwrap_or_default();
        if !matches!(kind, GPU_EFFECT_KIND | GPU_PARTICLE_RENDER_KIND) {
            return Err(format!("effect list package {id} is not GPU implemented").into());
        }
        let destination = directory.join(entry.file_name());
        fs::create_dir(&destination)?;
        fs::copy(&manifest_path, destination.join(plugin_api::MANIFEST_FILE))?;
        let shader_destination = destination.join(shader_rel);
        fs::create_dir_all(
            shader_destination
                .parent()
                .ok_or("shader path has no parent")?,
        )?;
        fs::copy(package.join(shader_rel), shader_destination)?;
        enabled.insert(id);
    }
    if enabled != expected {
        let missing: Vec<_> = expected.difference(&enabled).cloned().collect();
        return Err(format!("effect catalog/package mismatch; missing {missing:?}").into());
    }
    let registered = plugin_api::configure_external_effects(&directory, enabled)?;
    if registered.len() != expected.len() {
        return Err(format!(
            "expected {} shipped GPU packages, found {}",
            expected.len(),
            registered.len()
        )
        .into());
    }
    Ok((temporary, registered))
}

fn benchmark_effect(
    id: &str,
    width: u32,
    height: u32,
    depth: u8,
    hdr: bool,
) -> Result<Value, Box<dyn std::error::Error>> {
    let source_image = make_image(width, height, hdr)?;
    if source_image.pixels.iter().any(|pixel| {
        pixel.iter().any(|value| !value.is_finite()) || !(0.0..=1.0).contains(&pixel[3])
    }) {
        return Err("benchmark input violates finite premultiplied-alpha contract".into());
    }
    let upload_started = Instant::now();
    let source = GpuFrame::upload_image(&source_image, depth, hdr)?;
    let upload_submit_ms = upload_started.elapsed().as_secs_f64() * 1000.0;
    let upload_wait_started = Instant::now();
    source.wait_for_gpu_completion()?;
    let upload_wait_ms = upload_wait_started.elapsed().as_secs_f64() * 1000.0;
    let effect = representative_effect(id)?;
    let passes = [effect];
    let params = json!({"amount": passes[0].amount, "params": passes[0].params});
    let context = gpu_context::shared().map_err(|error| error.to_string())?;
    let timestamp_status = context.pass_timestamp_status();
    let mut cold_submission_ms = 0.0;
    let mut cold_completion_ms = 0.0;
    let mut cold_pass_ms = None;
    let mut cold_dispatch = None;
    for cold in [true, false] {
        let count = if cold { 1 } else { WARMUPS + SAMPLES };
        let mut submit = Vec::new();
        let mut completion = Vec::new();
        let mut pass_samples = Vec::new();
        let mut timestamp_resolve_samples = Vec::new();
        let mut total_wall_samples = Vec::new();
        let mut last_output = None;
        let mut report = None;
        for sample in 0..count {
            gpu_effects::clear_reports();
            let timestamp = context.begin_gpu_pass_timestamp_scope()?;
            let start = Instant::now();
            let (output, dispatch) =
                gpu_effects::apply_chain_frame(&source, &passes, hdr, depth as u32, &|| false)?;
            let submission_ms = start.elapsed().as_secs_f64() * 1000.0;
            let completion_start = Instant::now();
            output.wait_for_gpu_completion()?;
            let completion_ms = completion_start.elapsed().as_secs_f64() * 1000.0;
            let resolve_started = Instant::now();
            let timestamp_report = match timestamp {
                Some(scope) => Some(scope.finish()?),
                None => None,
            };
            let timestamp_resolve_ms = resolve_started.elapsed().as_secs_f64() * 1000.0;
            if cold {
                cold_pass_ms = timestamp_report.as_ref().map(|timing| {
                    timing
                        .samples
                        .iter()
                        .map(|entry| entry.elapsed_ms)
                        .sum::<f64>()
                });
            } else if sample >= WARMUPS {
                if let Some(timing) = timestamp_report.as_ref() {
                    pass_samples.push(
                        timing
                            .samples
                            .iter()
                            .map(|entry| entry.elapsed_ms)
                            .sum::<f64>(),
                    );
                    timestamp_resolve_samples.push(timestamp_resolve_ms);
                }
            }
            report = Some(dispatch);
            if cold {
                cold_submission_ms = submission_ms;
                cold_completion_ms = completion_ms;
            } else if sample >= WARMUPS {
                submit.push(submission_ms);
                completion.push(completion_ms);
                total_wall_samples.push(submission_ms + completion_ms);
            }
            last_output = Some(output);
        }
        if cold {
            // The cold invocation has already waited for its queue work; output
            // pixels are read back once after warm measurements below.
            cold_dispatch = report;
        } else {
            let dispatch = report.ok_or("missing dispatch report")?;
            let worker_stats = plugin_api::cpu_effect_worker_stats();
            if worker_stats.successful_starts != 0 || worker_stats.successful_requests != 0 {
                return Err(format!(
                    "CPU effect worker used during GPU benchmark: {worker_stats:?}"
                )
                .into());
            }
            let readback_started = Instant::now();
            let output_image = last_output
                .ok_or("effect produced no output frame")?
                .readback_image()?;
            let readback_ms = readback_started.elapsed().as_secs_f64() * 1000.0;
            if output_image
                .pixels
                .iter()
                .flatten()
                .any(|value| !value.is_finite())
            {
                return Err(format!("{id} produced non-finite pixels at {width}x{height}").into());
            }
            let output_delta = max_pixel_delta(&source_image, &output_image);
            if !output_delta.is_finite() || output_delta <= 1.0e-7 {
                return Err(format!("{id} selected parameters did not change the nonuniform input at {width}x{height}").into());
            }
            return Ok(json!({
                "id": id,
                "dimensions": [width, height],
                "depthBpc": depth,
                "hdr": hdr,
                "parameters": params,
                "maxInputOutputDelta": output_delta,
                "upload": {"submitWallMs": upload_submit_ms, "completionWaitWallMs": upload_wait_ms, "bytes": width as u64 * height as u64 * 16},
                "coldFirstInvocation": {
                    "submissionWallMs": cold_submission_ms,
                    "completionWaitWallMs": cold_completion_ms,
                    "gpuPassSum": cold_pass_ms,
                    "effectPasses": cold_dispatch.as_ref().map(|item| item.effect_passes),
                },
                "firstInvocationClassification": if width == 3840 || hdr { "pipeline warm; this effect shader was already dispatched on the HD SDR route" } else { "first package pipeline invocation after shared device initialization" },
                "warm": {
                    "warmups": WARMUPS,
                    "samples": SAMPLES,
                    "submissionWall": distribution(&submit),
                    "completionWaitWall": distribution(&completion),
                    "submissionPlusCompletionWall": distribution(&total_wall_samples),
                    "gpuPassSum": if pass_samples.len() == SAMPLES { Some(distribution(&pass_samples)) } else { None },
                    "timestampResolveWall": if timestamp_resolve_samples.len() == SAMPLES { Some(distribution(&timestamp_resolve_samples)) } else { None },
                },
                "inputFNV64": fnv64(&source_image),
                "finalReadbackBytes": width as u64 * height as u64 * 16,
                "finalReadbackWallMs": readback_ms,
                "outputFNV64": fnv64(&output_image),
                "logicalGpuResourceUsage": context.gpu_resource_usage()?,
                "adapter": dispatch.adapter,
                "timestampStatus": timestamp_status,
                "completionWaited": true,
                "cpuEffectWorkers": {"starts": worker_stats.successful_starts, "requests": worker_stats.successful_requests},
                "measurementScope": "resident apply_chain_frame; upload and final output readback separately labeled; submit, completion wait, and supported pass timestamps reported independently"
            }));
        }
    }
    Err("benchmark iteration did not complete".into())
}

fn benchmark_particle(
    plugin: &plugin_api::RegisteredPlugin,
    width: u32,
    height: u32,
) -> Result<Value, Box<dyn std::error::Error>> {
    let source_image = make_image(width, height, false)?;
    let upload_start = Instant::now();
    let source = GpuFrame::upload_image(&source_image, 16, false)?;
    let upload_submit_ms = upload_start.elapsed().as_secs_f64() * 1000.0;
    let upload_wait_start = Instant::now();
    source.wait_for_gpu_completion()?;
    let upload_wait_ms = upload_wait_start.elapsed().as_secs_f64() * 1000.0;
    let shader = plugin_api::load_gpu_effect_shader(plugin)?;
    let instances: Vec<_> = (0..8192usize)
        .map(|index| {
            let x = (index * 7919 % width as usize) as f32 + 0.5;
            let y = (index * 104729 % height as usize) as f32 + 0.5;
            ParticleDrawInstance {
                center: [x, y],
                half_size: [2.0 + (index % 5) as f32, 2.0 + (index % 7) as f32],
                rotation_radians: (index % 31) as f32 * 0.013,
                opacity: 0.25 + (index % 4) as f32 * 0.2,
                color_multiplier: [0.4 + (index % 7) as f32 * 0.1, 0.8, 1.1],
                uv_rect: [0.0, 0.0, 1.0, 1.0],
                sprite_layer: 0,
                uses_sprite: false,
                pixel_center_clip: None,
                pixel_center_clip_legacy_uv: false,
            }
        })
        .collect();
    let context = source.context();
    let mut output = None;
    let mut cold_submission_ms = 0.0;
    let mut cold_wait_ms = 0.0;
    let mut submit = Vec::new();
    let mut wait = Vec::new();
    let mut report = None;
    for cold in [true, false] {
        let count = if cold { 1 } else { WARMUPS + SAMPLES };
        for sample in 0..count {
            let start = Instant::now();
            let (frame, dispatch) =
                gpu_particles::draw_frame(&source, &shader, &instances, None, true, 16, &|| false)?;
            let submission_ms = start.elapsed().as_secs_f64() * 1000.0;
            let wait_start = Instant::now();
            frame.wait_for_gpu_completion()?;
            let wait_ms = wait_start.elapsed().as_secs_f64() * 1000.0;
            if cold {
                cold_submission_ms = submission_ms;
                cold_wait_ms = wait_ms;
            } else if sample >= WARMUPS {
                submit.push(submission_ms);
                wait.push(wait_ms);
            }
            report = Some(dispatch);
            output = Some(frame);
        }
    }
    let image = output
        .ok_or("particle renderer produced no frame")?
        .readback_image()?;
    if image
        .pixels
        .iter()
        .flatten()
        .any(|value| !value.is_finite())
    {
        return Err("particle renderer produced non-finite pixels".into());
    }
    let report = report.ok_or("missing particle dispatch report")?;
    Ok(json!({
        "id": plugin.manifest.id,
        "dimensions": [width, height],
        "depthBpc": 16,
        "particles": report.particle_count,
        "coldFirstInvocation": {"submissionWallMs": cold_submission_ms, "completionWaitWallMs": cold_wait_ms},
        "upload": {"submitWallMs": upload_submit_ms, "completionWaitWallMs": upload_wait_ms, "bytes": width as u64 * height as u64 * 16},
        "warmups": WARMUPS,
        "samples": SAMPLES,
        "submissionWall": distribution(&submit),
        "completionWaitWall": distribution(&wait),
        "uploadBytes": width as u64 * height as u64 * 16 + report.upload_bytes,
        "outputReadbackBytes": report.readback_bytes,
        "inputFNV64": fnv64(&source_image),
        "outputFNV64": fnv64(&image),
        "logicalGpuResourceUsage": context.gpu_resource_usage()?,
        "adapter": report.adapter,
        "gpuTimestampStatus": "not instrumented by the particle renderer",
        "completionWaited": true,
    }))
}

fn persist_progress(
    output: &Path,
    state: &str,
    results: &[Value],
    particle_results: &[Value],
) -> Result<(), Box<dyn std::error::Error>> {
    let report = json!({
        "status": state,
        "scope": "native shipped GPU effect package profiling; not an independent color-parity oracle or GUI cadence result",
        "computeMeasurements": results,
        "particleMeasurements": particle_results,
        "completedMeasurementCount": results.len() + particle_results.len(),
    });
    fs::write(output, serde_json::to_vec_pretty(&report)?)?;
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let output = PathBuf::from(
        args.next()
            .ok_or("usage: bench_gpu_effect_packages <output.json> [compute-effect-id ...]")?,
    );
    let requested: BTreeSet<String> = args.collect();
    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(
        &output,
        br#"{"status":"in_progress","completedMeasurementCount":0}"#,
    )?;
    let (temporary, registered) = configure_packages()?;
    let _temporary = temporary;
    let compute_ids: Vec<_> = registered
        .iter()
        .filter(|plugin| plugin.manifest.implementation.kind == GPU_EFFECT_KIND)
        .map(|plugin| plugin.manifest.id.clone())
        .collect();
    for id in &requested {
        if !compute_ids.contains(id) {
            return Err(format!("unknown compute effect {id}").into());
        }
    }
    let particle = registered
        .iter()
        .find(|plugin| plugin.manifest.implementation.kind == GPU_PARTICLE_RENDER_KIND)
        .ok_or("missing particle renderer package")?;
    let mut results = Vec::new();
    let mut particle_results = Vec::new();
    plugin_api::reset_cpu_effect_worker_stats();
    for (width, height) in [(1920, 1080), (3840, 2160)] {
        for id in compute_ids
            .iter()
            .filter(|id| requested.is_empty() || requested.contains(*id))
        {
            results.push(benchmark_effect(id, width, height, 16, false)?);
            persist_progress(&output, "in_progress", &results, &particle_results)?;
        }
        if requested.is_empty() {
            particle_results.push(benchmark_particle(particle, width, height)?);
            persist_progress(&output, "in_progress", &results, &particle_results)?;
        }
    }
    // Selected HDR-capable color effects use the same deterministic source at
    // 32 bpc. This extends the matrix without multiplying the UHD workload.
    for id in [
        "studio.aetherflow.color-gain",
        "studio.aetherflow.exposure",
        "studio.aetherflow.contrast",
        "com.aetherflow.builtin.gradient",
        "studio.aetherflow.hue",
        "studio.aetherflow.hue-saturation",
        "studio.aetherflow.saturation",
        "studio.aetherflow.tint",
    ] {
        if requested.is_empty() || requested.contains(id) {
            results.push(benchmark_effect(id, 1920, 1080, 32, true)?);
            persist_progress(&output, "in_progress", &results, &particle_results)?;
        }
    }
    let workers = plugin_api::cpu_effect_worker_stats();
    if workers.successful_starts != 0 || workers.successful_requests != 0 {
        return Err(format!("CPU worker counters are nonzero: {workers:?}").into());
    }
    let report = json!({
        "status": "pass",
        "scope": "native shipped GPU effect package profiling; not an independent color-parity oracle or GUI cadence result",
        "packageCount": registered.len(),
        "computePackageCount": compute_ids.len(),
        "particlePackage": requested.is_empty().then_some(&particle.manifest.id),
        "requestedComputeEffects": requested,
        "computeMeasurements": results,
        "particleMeasurements": particle_results,
        "cpuEffectWorkers": {"starts": workers.successful_starts, "requests": workers.successful_requests},
    });
    fs::write(&output, serde_json::to_vec_pretty(&report)?)?;
    println!(
        "{}",
        serde_json::to_string_pretty(
            &json!({"status":"pass","output":output,"effects":results.len()})
        )?
    );
    Ok(())
}
