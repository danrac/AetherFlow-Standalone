//! Numeric scalar material maps through real CPU/GPU rendering, no simulated shader.
//! Bright GGX highlights need relative float32 tolerance: normalized max 0.4%,
//! absolute mean 5e-5. Report absolute peaks too; do not hide HDR disagreements.
use aetherflow_headless::{
    document::Time,
    editor, gpu_scene, lighting, media, mesh_texture, render, scene3d,
    session::{Command, Session},
    storage,
};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::path::PathBuf::from(std::env::args().nth(1).ok_or("output directory")?);
    std::fs::create_dir_all(&out)?;
    let mut doc = storage::open(std::path::Path::new("examples/native-primitives.afp"))?;
    let layer = doc
        .composition()
        .layers
        .iter()
        .find(|l| {
            l.source.as_ref().is_some_and(|id| {
                doc.assets.iter().any(|a| {
                    &a.id == id && a.primitive.as_ref().is_some_and(|p| p.kind == "sphere")
                })
            })
        })
        .unwrap()
        .id
        .clone();
    for (id, values) in [
        ("rough-map", [8000, 58000]),
        ("metal-map", [0, 65535]),
        ("ao-map", [18000, 65535]),
    ] {
        let image = image::ImageBuffer::from_fn(32, 16, |x, y| {
            image::Rgba([values[((x / 8 + y / 4) % 2) as usize] as u16, 0, 0, 65535])
        });
        let file = out.join(format!("{id}.png"));
        image.save(&file)?;
        doc.assets
            .push(media::import(&file, &out.join("Media"), id.into())?);
    }
    let file = out.join("normal-map.png");
    image::ImageBuffer::from_fn(32, 16, |x, y| {
        image::Rgba([
            if (x / 8 + y / 4) % 2 == 0 {
                49151u16
            } else {
                16384
            },
            32768,
            61165,
            65535,
        ])
    })
    .save(&file)?;
    doc.assets.push(media::import(
        &file,
        &out.join("Media"),
        "normal-map".into(),
    )?);
    editor::feature(&mut doc, "media-sources.v1");
    let mut session = Session::new(doc.clone())?;
    session.apply(
        0,
        &[Command::Material {
            layer: layer.clone(),
            surface: lighting::Surface {
                model: lighting::Model::MetallicRoughness,
                color: [0.8, 0.35, 0.08],
                smooth: true,
                maps: lighting::Maps {
                    recipes: Default::default(),
                    workflow: Default::default(),
                    normal: Some("normal-map".into()),
                    roughness: Some("rough-map".into()),
                    metallic: Some("metal-map".into()),
                    cavity_strength: None,
                    occlusion: Some("ao-map".into()),
                    height: None,
                    displacement: 0.,
                    displacement_direction: Default::default(),
                },
                filter: mesh_texture::Filter::Trilinear,
                ..Default::default()
            },
            light: lighting::Light {
                ambient: 0.4,
                ..Default::default()
            },
        }],
    )?;
    doc = session.snapshot().document;
    let path = out.join("normal-maps.afp");
    storage::atomic_write(
        &path,
        &storage::project_bytes(&doc, &path)?,
        storage::Fault::None,
    )?;
    let reopened = storage::open(&path)?;
    let time = Time::new(0, 1)?;
    let mut cases = vec![];
    let mut mapped_pixels: Option<Vec<[f32; 4]>> = None;
    for mode in ["maps", "without-base", "normal-only", "no-maps"] {
        let mut d = reopened.clone();
        let mut surface = lighting::surface(&d, &layer).unwrap();
        if mode == "normal-only" {
            surface.maps.roughness = None;
            surface.maps.metallic = None;
            surface.maps.occlusion = None;
        }
        if mode == "no-maps" {
            surface.maps = Default::default();
        }
        if mode == "maps" {
            surface.texture = Some("rough-map".into());
        }
        let light = lighting::light(&d);
        lighting::set(&mut d, &layer, surface, light)?;
        let c = d.composition();
        let layers = c
            .layer_order
            .iter()
            .filter_map(|id| c.layers.iter().find(|l| &l.id == id && l.scene_3d))
            .collect::<Vec<_>>();
        let mut cpu = vec![[0.; 4]; c.width as usize * c.height as usize];
        scene3d::composite_cpu(&d, &layers, time, &mut cpu, 0)?;
        let mut gpu = vec![[0.; 4]; cpu.len()];
        gpu_scene::take_used();
        scene3d::composite(&d, &layers, time, &mut gpu, 0)?;
        assert!(gpu_scene::take_used(), "{:?}", gpu_scene::last_error());
        let mut max = 0f32;
        let mut sum = 0f64;
        let mut relative = 0f32;
        for (a, b) in cpu.iter().flatten().zip(gpu.iter().flatten()) {
            let e = (a - b).abs();
            max = max.max(e);
            relative = relative.max(e / a.abs().max(b.abs()).max(1.));
            sum += e as f64;
        }
        let mean = sum / (cpu.len() * 4) as f64;
        if max >= 0.003 {
            let (i, (a, b)) = cpu
                .iter()
                .zip(&gpu)
                .enumerate()
                .max_by(|(_, (a, b)), (_, (c, d))| {
                    let x = a
                        .iter()
                        .zip(*b)
                        .map(|(x, y)| (x - y).abs())
                        .fold(0f32, f32::max);
                    let y = c
                        .iter()
                        .zip(*d)
                        .map(|(x, y)| (x - y).abs())
                        .fold(0f32, f32::max);
                    x.total_cmp(&y)
                })
                .unwrap();
            eprintln!(
                "worst {mode} at {},{} CPU {:?} GPU {:?}",
                i % c.width as usize,
                i / c.width as usize,
                a,
                b
            );
        }

        assert!(relative < 0.004 && mean < 0.00005, "{mode}: {max} {mean}");
        if mode == "normal-only" {
            mapped_pixels = Some(gpu.clone());
        }
        if mode == "no-maps" {
            assert!(
                mapped_pixels
                    .as_ref()
                    .unwrap()
                    .iter()
                    .flatten()
                    .zip(gpu.iter().flatten())
                    .any(|(a, b)| (a - b).abs() > 0.05),
                "data maps must visibly change the material"
            );
        }
        let img = render::Image {
            role: render::ImageRole::Color,
            width: c.width,
            height: c.height,
            time,
            pixels: gpu,
        };
        std::fs::write(out.join(format!("{mode}.png")), render::png_bytes(&img)?)?;
        cases.push(
            serde_json::json!({"case":mode,"maximum_channel_error":max,"maximum_normalized_error":relative,"mean_channel_error":mean}),
        );
    }
    media::purge_caches();
    assert_eq!(
        render::at_frame(&doc, 0)?.pixels,
        render::at_frame(&reopened, 0)?.pixels
    );
    println!(
        "{}",
        serde_json::json!({"status":"pass","cases":cases,"reopen_and_cache_purge":"pass"})
    );
    Ok(())
}
