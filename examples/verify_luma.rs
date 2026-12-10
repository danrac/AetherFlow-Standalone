use aetherflow_headless::{
    chroma, document::Time, editor, effects, gpu::Gpu, gpu_chroma, media, render, storage,
};
use serde_json::json;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::path::PathBuf::from(std::env::args().nth(1).ok_or("output folder required")?);
    std::fs::create_dir_all(&out)?;
    let time = Time::new(0, 1)?;
    let mut gpu = Gpu::new()?;
    let mut cases = Vec::new();
    let input = render::Image {
        role: Default::default(),
        width: 128,
        height: 64,
        time,
        pixels: (0..128 * 64)
            .map(|i| {
                let alpha = if i % 17 == 0 { 0. } else { 0.6 };
                let v = (i % 128) as f32 / 127. * 2.;
                [v * alpha, v * alpha, v * alpha, alpha]
            })
            .collect(),
    };
    for (name, grow, feather, invert, width) in [
        ("soft", 0., 0., 0., 0.2),
        ("hard", 0., 0., 0., 0.),
        ("grow", 2., 3., 0., 0.2),
        ("invert-shrink", -2., 2., 1., 0.2),
    ] {
        let mut e = effects::default_effect("luma_key");
        e.params.extend([
            ("lower".into(), 0.4),
            ("upper".into(), 1.5),
            ("softness".into(), width),
            ("grow".into(), grow),
            ("feather".into(), feather),
            ("invert".into(), invert),
        ]);
        let mut cpu = input.clone();
        chroma::apply_cpu(&mut cpu, &e);
        let actual = gpu.chroma_layers(128, 64, time, [Ok((input.clone(), vec![e.clone()]))])?;
        let max = cpu
            .pixels
            .iter()
            .flatten()
            .zip(actual.pixels.iter().flatten())
            .map(|(a, b)| (a - b).abs())
            .fold(0f32, f32::max);
        assert!(max <= 0.00005, "{name}: {max}");
        assert!(actual.pixels.iter().flatten().all(|v| v.is_finite()));
        assert!(actual
            .pixels
            .iter()
            .zip(&input.pixels)
            .all(|(a, b)| a[3] <= b[3] + 1e-6));
        for background in [[0., 0., 0., 1.], [1., 1., 1., 1.], [1., 0., 0., 1.]] {
            for (a, b) in cpu.pixels.iter().zip(&actual.pixels) {
                for c in 0..3 {
                    assert!(
                        (a[c] + background[c] * (1. - a[3]) - b[c] - background[c] * (1. - b[3]))
                            .abs()
                            < 0.0001
                    );
                }
            }
        }
        storage::atomic_write(
            &out.join(format!("{name}.png")),
            &render::png_bytes(&actual)?,
            storage::Fault::None,
        )?;
        cases.push(json!({"case":name,"max_rgba_error":max}));
    }
    // Normal composition evaluation, save/reopen, collection-ready source and export.
    let file = out.join("ramp.png");
    storage::atomic_write(&file, &render::png_bytes(&input)?, storage::Fault::None)?;
    let mut doc = editor::blank();
    editor::materialize_sources(&mut doc)?;
    let mut layer = doc.composition().layers[0].clone();
    layer.source = Some("luma-plate".into());
    layer.position = [0.; 2];
    layer.size = [128., 64.];
    layer.opacity = 1.;
    layer.effects = vec![effects::default_effect("luma_key")];
    let mut item = doc.assets[0].clone();
    item.id = "luma-plate".into();
    item.name = "Luma plate".into();
    item.kind = "image".into();
    item.size = [128., 64.];
    item.primitive = None;
    item.path = Some(std::fs::canonicalize(&file)?.display().to_string());
    doc.assets.push(item);
    let c = doc.composition_mut();
    c.width = 128;
    c.height = 64;
    c.layer_order = vec![layer.id.clone()];
    c.layers = vec![layer];
    for f in ["image-effects.v1", "media-sources.v1", "color-effects.v1"] {
        editor::feature(&mut doc, f);
    }
    assert!(gpu_chroma::eligible(&doc));
    let normal = render::at_time(&doc, time)?;
    assert!(gpu_chroma::backend().starts_with("GPU"));
    let project = out.join("luma-key.afp");
    storage::atomic_write(
        &project,
        &storage::project_bytes(&doc, &project)?,
        storage::Fault::None,
    )?;
    let reopened = storage::open(&project)?;
    media::purge_caches();
    assert_eq!(normal.pixels, render::at_time(&reopened, time)?.pixels);
    storage::atomic_write(
        &out.join("composite.png"),
        &render::png_bytes(&normal)?,
        storage::Fault::None,
    )?;
    let report = json!({"status":"pass","backend":"actual wgpu keyer; no fallback accepted","cases":cases,"save_reopen_purge_exact":true,"native_ui":"NOT RUN"});
    std::fs::write(out.join("report.json"), serde_json::to_vec_pretty(&report)?)?;
    println!("{report}");
    Ok(())
}
