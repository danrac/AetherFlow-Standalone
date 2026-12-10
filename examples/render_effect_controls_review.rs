//! Generate modest deterministic host/external comparison PNGs for recent
//! Curves, Turbulence, and Voronoi control changes.
use aetherflow_headless::{
    document::{Effect, Time},
    effects,
    plugin_api::{configure_external_effects, external_replacement_for_legacy_effect},
    render::{self, Image, ImageRole},
};
use std::{
    collections::BTreeSet,
    env, fs,
    path::{Path, PathBuf},
};

const WIDTH: u32 = 224;
const HEIGHT: u32 = 144;

fn source(name: &str) -> Image {
    let pixels = (0..HEIGHT)
        .flat_map(|y| {
            (0..WIDTH).map(move |x| {
                let alpha = 0.25 + 0.75 * x as f32 / (WIDTH - 1) as f32;
                let red = x as f32 / (WIDTH - 1) as f32;
                let green = y as f32 / (HEIGHT - 1) as f32;
                let blue = 0.5 + 0.5 * ((x as f32 / 18.0).sin() * (y as f32 / 13.0).cos());
                if name == "Curves · alpha channel" {
                    let gray = 0.1 + 0.85 * (x as f32 / (WIDTH - 1) as f32);
                    [gray * alpha, gray * alpha, gray * alpha, alpha]
                } else {
                    [red * alpha, green * alpha, blue * alpha, alpha]
                }
            })
        })
        .collect();
    Image {
        role: ImageRole::Color,
        width: WIDTH,
        height: HEIGHT,
        time: Time::new(1, 2).unwrap(),
        pixels,
    }
}

fn curve_effect(name: &str) -> Effect {
    let mut effect = effects::default_effect("studio.aetherflow.curves");
    effect.amount = 1.0;
    match name {
        "Curves · untreated source" => effect.amount = 0.0,
        "Curves · master contrast" => {
            effect.params.insert("curve_master_count".into(), 4.0);
            effect.params.insert("curve_master_x0".into(), 0.32);
            effect.params.insert("curve_master_y0".into(), 0.16);
            effect.params.insert("curve_master_x1".into(), 0.68);
            effect.params.insert("curve_master_y1".into(), 0.84);
        }
        "Curves · red channel" => {
            effect.params.insert("curve_red_count".into(), 3.0);
            effect.params.insert("curve_red_x0".into(), 0.5);
            effect.params.insert("curve_red_y0".into(), 0.08);
        }
        "Curves · green channel" => {
            effect.params.insert("curve_green_count".into(), 3.0);
            effect.params.insert("curve_green_x0".into(), 0.5);
            effect.params.insert("curve_green_y0".into(), 0.92);
        }
        "Curves · blue channel" => {
            effect.params.insert("curve_blue_count".into(), 3.0);
            effect.params.insert("curve_blue_x0".into(), 0.5);
            effect.params.insert("curve_blue_y0".into(), 0.08);
        }
        "Curves · alpha channel" => {
            effect.params.insert("curve_alpha_count".into(), 3.0);
            effect.params.insert("curve_alpha_x0".into(), 0.5);
            effect.params.insert("curve_alpha_y0".into(), 0.08);
        }
        _ => unreachable!(),
    }
    effect
}

fn turbulence_effect(name: &str) -> Effect {
    let mut effect = effects::default_effect("turbulence_noise");
    effect.amount = 0.8;
    effect.params.insert("scale".into(), 34.0);
    effect.params.insert("speed".into(), 0.0);
    effect.params.insert("seed".into(), 23.0);
    if name != "Turbulence · identity" {
        effect.params.insert("offset_x".into(), 28.0);
        effect.params.insert("offset_y".into(), -16.0);
        effect.params.insert("rotation".into(), 32.0);
        effect.params.insert("phase".into(), 0.4);
    }
    effect
}

fn voronoi_effect(name: &str) -> Effect {
    let mut effect = effects::default_effect("voronoi");
    effect.amount = 0.86;
    effect.params.insert("scale".into(), 32.0);
    effect.params.insert("seed".into(), 23.0);
    effect.params.insert("speed".into(), 0.0);
    match name {
        "Voronoi · legacy identity" => {}
        "Voronoi · transformed" => {
            effect.params.insert("offset_x".into(), 24.0);
            effect.params.insert("offset_y".into(), -12.0);
            effect.params.insert("rotation".into(), 28.0);
            effect.params.insert("phase".into(), 0.35);
        }
        "Voronoi · low jitter" => {
            effect.params.insert("offset_x".into(), 24.0);
            effect.params.insert("offset_y".into(), -12.0);
            effect.params.insert("rotation".into(), 28.0);
            effect.params.insert("phase".into(), 0.35);
            effect.params.insert("jitter".into(), 0.18);
        }
        _ => unreachable!(),
    }
    effect
}

fn packages(root: &Path) -> std::io::Result<()> {
    for (name, folder, files) in [
        (
            "curves",
            "external-curves",
            &["aetherflow-effect.json", "color_worker.py"][..],
        ),
        (
            "turbulence",
            "external-builtin-turbulence",
            &["aetherflow-effect.json", "generator_worker.py"][..],
        ),
        (
            "voronoi",
            "external-builtin-voronoi",
            &["aetherflow-effect.json", "generator_worker.py"][..],
        ),
    ] {
        let destination = root.join(name);
        fs::create_dir_all(&destination)?;
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("examples/plugins")
            .join(folder);
        for file in files {
            fs::copy(source.join(file), destination.join(file))?;
        }
    }
    Ok(())
}

fn effect_cases() -> Vec<(&'static str, Effect)> {
    [
        "Curves · untreated source",
        "Curves · master contrast",
        "Curves · red channel",
        "Curves · green channel",
        "Curves · blue channel",
        "Curves · alpha channel",
    ]
    .into_iter()
    .map(|name| (name, curve_effect(name)))
    .chain(
        [
            "Turbulence · identity",
            "Turbulence · offset / rotation / phase",
        ]
        .into_iter()
        .map(|name| (name, turbulence_effect(name))),
    )
    .chain(
        [
            "Voronoi · legacy identity",
            "Voronoi · transformed",
            "Voronoi · low jitter",
        ]
        .into_iter()
        .map(|name| (name, voronoi_effect(name))),
    )
    .collect()
}

fn render(
    name: &str,
    effect: &Effect,
    use_external: bool,
) -> Result<Image, Box<dyn std::error::Error>> {
    let mut image = source(name);
    effects::try_apply_precision(&mut image, std::slice::from_ref(effect), use_external)?;
    Ok(image)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let output = env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("out/review/effect-controls-20260927"));
    fs::create_dir_all(&output)?;
    let temp = env::temp_dir().join(format!("aetherflow-effect-review-{}", std::process::id()));
    let empty = temp.join("empty");
    let package_root = temp.join("Effects");
    fs::create_dir_all(&empty)?;
    packages(&package_root)?;
    let enabled: BTreeSet<_> = ["curves", "turbulence_noise", "voronoi"]
        .into_iter()
        .map(|kind| {
            external_replacement_for_legacy_effect(kind)
                .unwrap()
                .to_owned()
        })
        .collect();
    let cases = effect_cases();
    let mut host_outputs = Vec::with_capacity(cases.len());
    let mut report = Vec::new();
    configure_external_effects(&empty, BTreeSet::new())?;
    for (name, effect) in &cases {
        let host = render(name, effect, true)?;
        let host_png = render::png_bytes(&host)?;
        fs::write(output.join(format!("{}-host.png", slug(name))), &host_png)?;
        host_outputs.push(host);
        report.push(format!("{name}: host PNG bytes {}", host_png.len()));
    }
    configure_external_effects(&package_root, enabled)?;
    for (index, (name, effect)) in cases.iter().enumerate() {
        let worker = render(name, effect, true)?;
        let repeat = render(name, effect, true)?;
        if worker.pixels != repeat.pixels {
            return Err(format!("nondeterministic external render: {name}").into());
        }
        let worker_png = render::png_bytes(&worker)?;
        fs::write(
            output.join(format!("{}-external.png", slug(name))),
            &worker_png,
        )?;
        let host_png = render::png_bytes(&host_outputs[index])?;
        let host_pixels = image::load_from_memory(&host_png)?.to_rgba8();
        let worker_pixels = image::load_from_memory(&worker_png)?.to_rgba8();
        let (mut changed_channels, mut max_byte_delta) = (0_usize, 0_u8);
        for (host, worker) in host_pixels.as_raw().iter().zip(worker_pixels.as_raw()) {
            let delta = host.abs_diff(*worker);
            if delta != 0 {
                changed_channels += 1;
                max_byte_delta = max_byte_delta.max(delta);
            }
        }
        if max_byte_delta > 2 {
            return Err(format!(
                "host/external visual delta too large: {name}: {changed_channels} channels, max {max_byte_delta}/255"
            )
            .into());
        }
        let mut changed_float_channels = 0;
        let mut max_float_delta = 0.0_f32;
        for (host_pixel, worker_pixel) in host_outputs[index].pixels.iter().zip(&worker.pixels) {
            for (host, worker) in host_pixel.iter().zip(worker_pixel) {
                let delta = (host - worker).abs();
                if delta > 0.0 {
                    changed_float_channels += 1;
                    max_float_delta = max_float_delta.max(delta);
                }
            }
        }
        if max_float_delta > 2e-6 {
            return Err(format!(
                "host/external linear pixel delta too large: {name}: {changed_float_channels} channels, max {max_float_delta}"
            )
            .into());
        }
        report.push(format!(
            "{name}: external repeat exact; host/external linear changed channels {changed_float_channels}, max {max_float_delta:.2e}; display PNG changed channels {changed_channels}, max {max_byte_delta}/255",
        ));
    }
    fs::write(output.join("render-report.txt"), report.join("\n"))?;
    fs::remove_dir_all(temp)?;
    println!(
        "Wrote {} comparison panels to {}",
        cases.len(),
        output.display()
    );
    Ok(())
}

fn slug(name: &str) -> String {
    name.chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() {
                ch.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>()
        .split('-')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}
