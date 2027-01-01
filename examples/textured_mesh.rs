use aetherflow_headless::{
    editor, gpu_scene, lighting, render,
    session::{Command, Session},
    storage,
};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::path::PathBuf::from(std::env::args().nth(1).ok_or("output folder required")?);
    std::fs::create_dir_all(&out)?;
    let mut d = storage::open(std::path::Path::new("examples/native-primitives.afp"))?;
    let source = d
        .assets
        .iter()
        .find(|a| a.primitive.as_ref().is_some_and(|p| p.kind == "sphere"))
        .unwrap()
        .id
        .clone();
    let item = d.assets.iter_mut().find(|a| a.id == source).unwrap();
    item.primitive = None;
    item.path = Some(
        std::fs::canonicalize("examples/mesh-texture/quad.obj")?
            .to_string_lossy()
            .into_owned(),
    );
    let mut image = item.clone();
    image.id = "texture-chart".into();
    image.name = "UV chart".into();
    image.kind = "image".into();
    image.size = [2., 2.];
    image.path = Some(
        std::fs::canonicalize("examples/mesh-texture/chart.png")?
            .to_string_lossy()
            .into_owned(),
    );
    d.assets.push(image);
    editor::feature(&mut d, "media-sources.v1");
    let layer = d
        .composition()
        .layers
        .iter()
        .find(|l| l.source.as_ref() == Some(&source))
        .unwrap()
        .id
        .clone();
    d.composition_mut().scene_samples = 4;
    editor::feature(&mut d, "scene-antialias.v1");
    let mut s = Session::new(d)?;
    s.apply(
        s.revision(),
        &[Command::Material {
            layer,
            surface: lighting::Surface {
                color: [1.; 3],
                texture: Some("texture-chart".into()),
                ..Default::default()
            },
            light: lighting::Light {
                ambient: 1.,
                intensity: 0.,
                ..Default::default()
            },
        }],
    )?;
    let doc = s.snapshot().document;
    let mut cases = Vec::new();
    for mode in [
        "opaque",
        "alpha",
        "hdr",
        "multiple",
        "shared-image",
        "large-texture",
        "repeat",
        "mirror",
        "native-cube",
        "native-sphere",
        "native-cylinder",
        "mip-checker",
        "mip-alpha",
        "mip-npot",
        "mip-gradient",
    ] {
        let mut d = doc.clone();
        if let Some(kind) = mode.strip_prefix("native-") {
            let item = d.assets.iter_mut().find(|a| a.id == source).unwrap();
            item.path = None;
            item.primitive = Some(aetherflow_headless::primitives::Primitive {
            geometry: None,
                source: None,
                version: 1,
                kind: kind.into(),
                segments: 32,
            });
            editor::feature(&mut d, "primitive-textures.v1");
        }
        if mode != "opaque" {
            let path = out.join(format!("{mode}.exr"));
            let hi = if mode == "hdr" { 4. } else { 1. };
            let data = vec![
                hi, 0., 0., 1., 0., 1., 0., 0., 0., 0., hi, 0.5, hi, 1., 1., 1.,
            ];
            if mode == "large-texture" {
                image::Rgba32FImage::from_fn(512, 512, |x, y| {
                    image::Rgba([x as f32 / 511., y as f32 / 511., 1., 1.])
                })
                .save(&path)?;
                d.composition_mut().width = 1920;
                d.composition_mut().height = 1080;
            } else {
                image::Rgba32FImage::from_raw(2, 2, data)
                    .unwrap()
                    .save(&path)?;
            }
            d.assets
                .iter_mut()
                .find(|a| a.id == "texture-chart")
                .unwrap()
                .path = Some(std::fs::canonicalize(&path)?.to_string_lossy().into_owned());
            aetherflow_headless::precision::set(&mut d, 32)?;
        }
        if mode == "multiple" || mode == "shared-image" {
            let mut image = d
                .assets
                .iter()
                .find(|a| a.id == "texture-chart")
                .unwrap()
                .clone();
            image.id = "texture-second".into();
            image.path = Some(
                std::fs::canonicalize("examples/mesh-texture/chart.png")?
                    .to_string_lossy()
                    .into_owned(),
            );
            d.assets.push(image);
            let source = d
                .assets
                .iter()
                .find(|a| a.primitive.as_ref().is_some_and(|p| p.kind == "cube"))
                .unwrap()
                .id
                .clone();
            let item = d.assets.iter_mut().find(|a| a.id == source).unwrap();
            item.primitive = None;
            item.path = Some(
                std::fs::canonicalize("examples/mesh-texture/quad.obj")?
                    .to_string_lossy()
                    .into_owned(),
            );
            let id = d
                .composition()
                .layers
                .iter()
                .find(|l| l.source.as_ref() == Some(&source))
                .unwrap()
                .id
                .clone();
            let light = lighting::light(&d);
            lighting::set(
                &mut d,
                &id,
                lighting::Surface {
                    color: [1.; 3],
                    texture: Some(
                        if mode == "shared-image" {
                            "texture-chart"
                        } else {
                            "texture-second"
                        }
                        .into(),
                    ),
                    ..Default::default()
                },
                light,
            )?;
        }
        if ["repeat", "mirror", "shared-image"].contains(&mode) {
            let id = d
                .composition()
                .layers
                .iter()
                .find(|l| l.source.as_ref() == Some(&source))
                .unwrap()
                .id
                .clone();
            let mut surface = lighting::surface(&d, &id).unwrap();
            surface.mapping = aetherflow_headless::mesh_texture::Mapping {
                address: if mode == "mirror" {
                    aetherflow_headless::mesh_texture::Address::Mirror
                } else {
                    aetherflow_headless::mesh_texture::Address::Repeat
                },
                scale: [2.5, -1.5],
                offset: [-0.3, 0.25],
                ..Default::default()
            };
            let light = lighting::light(&d);
            lighting::set(&mut d, &id, surface, light)?;
        }
        if mode.starts_with("mip-") {
            let path = out.join(format!("{mode}.exr"));
            let size = if mode == "mip-npot" { 255 } else { 256 };
            image::Rgba32FImage::from_fn(size, size, |x, y| {
                if mode == "mip-gradient" {
                    return image::Rgba([
                        x as f32 / 255.,
                        y as f32 / 255.,
                        (x % 8) as f32 / 7.,
                        1.,
                    ]);
                }
                let on = (x + y) % 2 == 0;
                if mode == "mip-alpha" {
                    if on {
                        image::Rgba([4., 0., 0., 1.])
                    } else {
                        image::Rgba([0., 1., 0., 0.])
                    }
                } else {
                    let v = if on { 1. } else { 0. };
                    image::Rgba([v, v, v, 1.])
                }
            })
            .save(&path)?;
            d.assets
                .iter_mut()
                .find(|a| a.id == "texture-chart")
                .unwrap()
                .path = Some(std::fs::canonicalize(path)?.to_string_lossy().into_owned());
            let id = d
                .composition()
                .layers
                .iter()
                .find(|l| l.source.as_ref() == Some(&source))
                .unwrap()
                .id
                .clone();
            let mut surface = lighting::surface(&d, &id).unwrap();
            surface.filter = aetherflow_headless::mesh_texture::Filter::Trilinear;
            surface.mapping.scale = if mode == "mip-gradient" {
                [0.8, 0.8]
            } else {
                [8., 8.]
            };
            surface.mapping.address = aetherflow_headless::mesh_texture::Address::Repeat;
            let light = lighting::light(&d);
            lighting::set(&mut d, &id, surface, light)?;
        }
        d.validate()?;
        let c = d.composition();
        let layers: Vec<_> = c
            .layer_order
            .iter()
            .filter_map(|id| c.layers.iter().find(|l| &l.id == id && l.scene_3d))
            .collect();
        let mut cpu = vec![[0.; 4]; c.width as usize * c.height as usize];
        let start = std::time::Instant::now();
        aetherflow_headless::scene3d::composite_cpu(
            &d,
            &layers,
            aetherflow_headless::document::Time::new(0, 1)?,
            &mut cpu,
            0,
        )?;
        let cpu_ms = start.elapsed().as_secs_f64() * 1000.;
        let mut times = vec![];
        let mut peak = 0f32;
        let mut mean = 0f64;
        let mut coverage = 0usize;
        gpu_scene::purge();
        let mut uploads = Vec::new();
        for iteration in 0..4 {
            let mut gpu = vec![[0.; 4]; cpu.len()];
            gpu_scene::take_used();
            let start = std::time::Instant::now();
            aetherflow_headless::scene3d::composite(
                &d,
                &layers,
                aetherflow_headless::document::Time::new(0, 1)?,
                &mut gpu,
                0,
            )?;
            times.push(start.elapsed().as_secs_f64() * 1000.);
            assert!(
                gpu_scene::take_used(),
                "Actual GPU required: {:?}",
                gpu_scene::last_error()
            );
            let uploaded = gpu_scene::last_texture_upload_bytes();
            uploads.push(uploaded);
            if iteration == 0 {
                assert!(uploaded > 0);
            } else {
                assert_eq!(uploaded, 0);
            }
            if mode == "mip-checker" || mode == "mip-alpha" {
                let expected = if mode == "mip-alpha" {
                    [2., 0., 0., 0.5]
                } else {
                    [0.5, 0.5, 0.5, 1.]
                };
                let measured = gpu[180 * c.width as usize + 320];
                for i in 0..4 {
                    assert!(
                        (measured[i] - expected[i]).abs() < 0.0002,
                        "{mode}: independent mean {measured:?}"
                    );
                }
            }
            peak = 0.;
            mean = 0.;
            coverage = 0;
            for (a, b) in cpu.iter().zip(&gpu) {
                if (a[3] == 0.) != (b[3] == 0.) {
                    coverage += 1;
                }
                for i in 0..4 {
                    let delta = (a[i] - b[i]).abs();
                    peak = peak.max(delta);
                    mean += delta as f64;
                }
            }
            mean /= (cpu.len() * 4) as f64;
            // Declared before results: existing scene tolerances; no CPU fallback passes.
            assert!(
                peak <= 0.002 && mean <= 0.00005 && coverage as f64 / cpu.len() as f64 <= 0.001,
                "{mode}: peak={peak}, mean={mean}, coverage={coverage}"
            );
        }
        if mode == "repeat"
            || mode == "mirror"
            || mode.starts_with("native-")
            || mode.starts_with("mip-")
        {
            let path = out.join(format!("{mode}.afp"));
            storage::atomic_write(
                &path,
                &storage::project_bytes(&d, &path)?,
                storage::Fault::None,
            )?;
            let image = render::at_frame(&d, 0)?;
            storage::atomic_write(
                &out.join(format!("{mode}.png")),
                &render::png_bytes(&image)?,
                storage::Fault::None,
            )?;
        }
        cases.push(serde_json::json!({"mode":mode,"texture_upload_bytes":uploads,"size":[c.width,c.height],"cpu_ms":cpu_ms,"gpu_with_planning_upload_readback_ms":times,"max_channel_error":peak,"mean_channel_error":mean,"coverage_disagreement":coverage}));
    }
    gpu_scene::take_used();
    let image = render::at_frame(&doc, 0)?;
    assert!(gpu_scene::take_used());
    storage::atomic_write(
        &out.join("textured.png"),
        &render::png_bytes(&image)?,
        storage::Fault::None,
    )?;
    // Same-size different pixels must replace the upload without a purge.
    let mut changed = doc.clone();
    changed
        .assets
        .iter_mut()
        .find(|a| a.id == "texture-chart")
        .unwrap()
        .path = Some(
        std::fs::canonicalize(out.join("hdr.exr"))?
            .to_string_lossy()
            .into_owned(),
    );
    let replacement = render::at_frame(&changed, 0)?;
    assert!(gpu_scene::take_used());
    assert_ne!(replacement.pixels, image.pixels);
    assert!(gpu_scene::last_texture_upload_bytes() > 0);
    assert_eq!(render::at_frame(&doc, 0)?.pixels, image.pixels);
    assert!(gpu_scene::last_texture_upload_bytes() > 0);
    assert_eq!(render::at_frame(&doc, 0)?.pixels, image.pixels);
    assert_eq!(gpu_scene::last_texture_upload_bytes(), 0);
    let project = out.join("textured.afp");
    storage::atomic_write(
        &project,
        &storage::project_bytes(&doc, &project)?,
        storage::Fault::None,
    )?;
    let reopened = storage::open(&project)?;
    aetherflow_headless::media::purge_caches();
    assert_eq!(render::at_frame(&reopened, 0)?.pixels, image.pixels);
    assert!(gpu_scene::last_texture_upload_bytes() > 0);
    println!(
        "{}",
        serde_json::json!({"status":"pass","backend":"actual GPU required; no fallback accepted","size":[image.width,image.height],"cases":cases,"reopen":"exact pixels","content_replacement":"changed and restored without purge","native_ui":"NOT RUN"})
    );
    Ok(())
}
