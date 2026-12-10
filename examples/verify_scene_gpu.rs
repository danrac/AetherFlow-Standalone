//! Real-device acceptance, never treats fallback as GPU evidence.
use aetherflow_headless::{
    document::Time, editor_camera, gpu_scene, lighting, render, scene3d, storage,
};
use serde_json::json;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::path::PathBuf::from(std::env::args().nth(1).ok_or("output folder required")?);
    std::fs::create_dir_all(&out)?;
    let base = storage::open(std::path::Path::new("examples/native-primitives.afp"))?;
    let time = Time::new(0, 1)?;
    let mut cases = Vec::new();
    // Limits declared before measurement: at most 0.1% silhouette disagreement;
    // max RGB error .002 on covered samples and mean absolute channel error .00005.
    for mode in [
        "environment-reflection",
        "environment-reflection-hdr",
        "environment-reflection-rough",
        "environment-white",
        "environment-gradient",
        "environment-rotated",
        "environment-hdr",
        "environment-off",
        "native-point",
        "native-animated",
        "native-directional",
        "native-shadow",
        "native-point-shadow",
        "native-unshadowed",
        "default",
        "orbit",
        "partial-alpha",
        "roughness-one",
        "highlights",
        "1080p",
        "antialias",
        "smooth",
        "smooth-scaled",
        "imported-normals",
        "fill-cool",
        "native-point-solid-shadow",
        "native-soft-shadow",
        "native-point-soft-shadow",
        "pbr-dielectric",
        "pbr-metal",
        "fine16",
        "ultra64",
        "fill-only",
        "fill-alpha",
        "fill-roughness-one",
        "controller-start",
        "controller-rotated",
    ] {
        if std::env::var("AFS_SCENE_CASE").is_ok_and(|filter| filter != mode) {
            continue;
        }
        let mut doc = base.clone();
        let time = if mode == "controller-rotated" || mode == "native-animated" {
            Time::new(1, 1)?
        } else {
            time
        };
        if mode == "orbit" {
            let mut nav = editor_camera::Navigation::frame(&doc, time, None);
            nav.orbit(100., 30.);
            doc = editor_camera::preview_document(&doc, &nav)?;
        }
        if mode.starts_with("pbr-") {
            let ids: Vec<_> = doc
                .composition()
                .layers
                .iter()
                .map(|l| l.id.clone())
                .collect();
            for id in ids {
                let mut surface = lighting::surface(&doc, &id).unwrap_or_default();
                surface.enabled = true;
                surface.model = lighting::Model::MetallicRoughness;
                surface.metallic = if mode == "pbr-metal" { 1. } else { 0. };
                surface.roughness = 0.5;
                let light = lighting::light(&doc);
                lighting::set(&mut doc, &id, surface, light)?;
            }
        }
        if mode == "fine16" {
            doc.composition_mut().scene_samples = 16;
            aetherflow_headless::editor::feature(&mut doc, "scene-antialias.v1");
            aetherflow_headless::editor::feature(&mut doc, "scene-quality.v1");
        }
        if mode == "ultra64" {
            doc.composition_mut().scene_samples = 64;
            aetherflow_headless::editor::feature(&mut doc, "scene-antialias.v1");
            aetherflow_headless::editor::feature(&mut doc, "scene-quality.v1");
        }
        if mode == "antialias" {
            doc.composition_mut().scene_samples = 4;
            aetherflow_headless::editor::feature(&mut doc, "scene-antialias.v1");
        }
        if mode == "1080p" {
            doc.composition_mut().width = 1920;
            doc.composition_mut().height = 1080;
        }
        if mode == "partial-alpha" {
            for l in &mut doc.composition_mut().layers {
                l.opacity = 0.4;
            }
        }
        if mode == "roughness-one" || mode == "highlights" {
            let ids: Vec<_> = doc
                .composition()
                .layers
                .iter()
                .map(|l| l.id.clone())
                .collect();
            for id in ids {
                if let Some(mut surface) = lighting::surface(&doc, &id) {
                    surface.roughness = if mode == "highlights" { 0.04 } else { 1. };
                    surface.emission = if mode == "highlights" { 3. } else { 0. };
                    let light = lighting::light(&doc);
                    lighting::set(&mut doc, &id, surface, light)?;
                }
            }
        }
        if mode.starts_with("smooth") {
            let ids: Vec<_> = doc
                .composition()
                .layers
                .iter()
                .filter(|l| {
                    l.source.as_ref().is_some_and(|id| {
                        doc.assets
                            .iter()
                            .any(|a| &a.id == id && a.primitive.is_some())
                    })
                })
                .map(|l| l.id.clone())
                .collect();
            for id in ids {
                let mut surface = lighting::surface(&doc, &id).unwrap_or_default();
                surface.smooth = true;
                let light = lighting::light(&doc);
                lighting::set(&mut doc, &id, surface, light)?;
                if mode == "smooth-scaled" {
                    doc.composition_mut()
                        .layers
                        .iter_mut()
                        .find(|l| l.id == id)
                        .unwrap()
                        .object_transform
                        .as_mut()
                        .unwrap()
                        .scale = [1.4, 0.7, 1.1];
                }
            }
            doc.composition_mut().scene_samples = 4;
            aetherflow_headless::editor::feature(&mut doc, "scene-antialias.v1");
        }
        if mode == "imported-normals" {
            aetherflow_headless::editor::feature(&mut doc, "media-sources.v1");
            let id = doc
                .assets
                .iter()
                .find(|a| a.primitive.as_ref().is_some_and(|p| p.kind == "sphere"))
                .unwrap()
                .id
                .clone();
            let asset = doc.assets.iter_mut().find(|a| a.id == id).unwrap();
            asset.primitive = None;
            asset.path = Some(
                std::fs::canonicalize("examples/mesh-normals/octahedron.obj")?
                    .to_string_lossy()
                    .into_owned(),
            );
            let layer = doc
                .composition()
                .layers
                .iter()
                .find(|l| l.source.as_ref() == Some(&id))
                .unwrap()
                .id
                .clone();
            let mut surface = lighting::surface(&doc, &layer).unwrap();
            surface.imported_normals = true;
            let light = lighting::light(&doc);
            lighting::set(&mut doc, &layer, surface, light)?;
            doc.composition_mut()
                .layers
                .iter_mut()
                .find(|l| l.id == layer)
                .unwrap()
                .object_transform
                .as_mut()
                .unwrap()
                .scale = [1.3, 0.7, 1.1];
        }
        if mode.starts_with("fill-") {
            let ids: Vec<_> = doc
                .composition()
                .layers
                .iter()
                .filter(|l| {
                    l.source.as_ref().is_some_and(|id| {
                        doc.assets
                            .iter()
                            .any(|a| &a.id == id && a.primitive.is_some())
                    })
                })
                .map(|l| l.id.clone())
                .collect();
            for id in ids {
                let mut surface = lighting::surface(&doc, &id).unwrap_or_default();
                surface.smooth = true;
                if mode == "fill-roughness-one" {
                    surface.roughness = 1.;
                }
                let mut light = lighting::light(&doc);
                light.ambient = 0.05;
                if mode == "fill-only" {
                    light.intensity = 0.;
                    light.ambient = 0.;
                }
                light.fill = Some(lighting::Directional {
                    color: [0.2, 0.5, 1.],
                    intensity: 1.4,
                    direction: [-0.8, 0.1, 0.5],
                });
                lighting::set(&mut doc, &id, surface, light)?;
            }
            if mode == "fill-alpha" {
                for layer in &mut doc.composition_mut().layers {
                    layer.opacity = 0.5;
                }
            }
            doc.composition_mut().scene_samples = 4;
            aetherflow_headless::editor::feature(&mut doc, "scene-antialias.v1");
        }
        if mode.starts_with("controller-") {
            let (created, id) = lighting::create_controller(&doc)?;
            let mut session = aetherflow_headless::session::Session::new(created)?;
            for (t, angle) in [(0, 0.), (1, 100.)] {
                session.apply(
                    session.revision(),
                    &[aetherflow_headless::editor::property(
                        session
                            .snapshot()
                            .document
                            .composition()
                            .layers
                            .iter()
                            .find(|l| l.id == id)
                            .unwrap(),
                        "objectRotationY",
                        json!(angle),
                        Time::new(t, 1)?,
                        true,
                    )],
                )?;
            }
            doc = session.snapshot().document;
        }
        if mode.starts_with("native-") {
            use aetherflow_headless::{
                scene_lights::{self, Kind},
                session::Session,
            };
            let (next, id) = scene_lights::create(
                &doc,
                if mode == "native-directional"
                    || mode == "native-soft-shadow"
                    || mode == "native-shadow"
                    || mode == "native-unshadowed"
                {
                    Kind::Directional
                } else {
                    Kind::Point
                },
            )?;
            doc = next;
            let light = doc
                .composition_mut()
                .layers
                .iter_mut()
                .find(|l| l.id == id)
                .unwrap();
            light.object_transform.as_mut().unwrap().position = [120., 40., 250.];
            light.object_transform.as_mut().unwrap().rotation = [0., 35., 0.];
            light.light.as_mut().unwrap().distance = 250.;
            light.light.as_mut().unwrap().shadows =
                mode.contains("shadow") && !mode.contains("unshadowed");
            if mode.contains("soft-shadow") {
                let source = light.light.as_mut().unwrap();
                source.softness = if mode.contains("point") { 30. } else { 5. };
                source.shadow_samples = 16;
            }
            if mode == "native-point-shadow" {
                light.object_transform.as_mut().unwrap().position = [500., 180., 300.];
            }
            if mode.contains("shadow") {
                // Broad receiver and raised cube: diagonal light produces a visible offset shadow.
                let ids: Vec<_> = doc
                    .composition()
                    .layers
                    .iter()
                    .filter(|l| {
                        l.source.as_ref().is_some_and(|id| {
                            doc.assets
                                .iter()
                                .any(|a| &a.id == id && a.primitive.is_some())
                        })
                    })
                    .map(|l| l.id.clone())
                    .collect();
                for (i, id) in ids.iter().enumerate() {
                    let l = doc
                        .composition_mut()
                        .layers
                        .iter_mut()
                        .find(|l| &l.id == id)
                        .unwrap();
                    l.visible = i < 2;
                    let o = l.object_transform.as_mut().unwrap();
                    o.rotation = [0.; 3];
                    o.position = if i == 0 {
                        [320., 180., 0.]
                    } else {
                        [320., 180., 90.]
                    };
                    o.scale = if i == 0 {
                        [3., 3., 0.05]
                    } else {
                        [0.6, 0.6, 0.6]
                    };
                }
            }
            if mode == "native-point-solid-shadow" {
                let layer = doc
                    .composition_mut()
                    .layers
                    .iter_mut()
                    .find(|l| l.name == "3D cube")
                    .unwrap();
                let receiver = layer.id.clone();
                let source = layer.source.clone().unwrap();
                layer.object_transform.as_mut().unwrap().position = [0., 0., 0.];
                layer.object_transform.as_mut().unwrap().scale = [2., 1., 1.];
                let asset = doc.assets.iter_mut().find(|a| a.id == source).unwrap();
                asset.kind = "solid".into();
                asset.primitive = None;
                asset.color_linear = [0.5, 0.5, 0.5, 1.];
                doc.extensions
                    .get_mut("org.aetherflow.surface-lighting")
                    .unwrap()["materials"]
                    .as_object_mut()
                    .unwrap()
                    .remove(&receiver);
            }
            if mode.contains("soft-shadow") {
                aetherflow_headless::editor::feature(&mut doc, "soft-shadows.v1");
            }
            let mut session = Session::new(doc)?;
            for (t, intensity) in [(0, 0.8), (1, 1.8)] {
                let d = session.snapshot().document;
                let layer = d.composition().layers.iter().find(|l| l.id == id).unwrap();
                session.apply(
                    session.revision(),
                    &[aetherflow_headless::editor::property(
                        layer,
                        "lightIntensity",
                        json!(intensity),
                        Time::new(t, 1)?,
                        true,
                    )],
                )?;
            }
            doc = session.snapshot().document;
        }
        if mode.starts_with("environment-") {
            use aetherflow_headless::{
                environment::Environment,
                export::{self, ImageFormat},
            };
            let mut pixels = Vec::new();
            for y in 0..32 {
                for x in 0..64 {
                    let theta = (y as f64 + 0.5) / 32. * std::f64::consts::PI;
                    let phi = ((x as f64 + 0.5) / 64. - 0.5) * std::f64::consts::TAU;
                    let rgb = if mode == "environment-hdr" || mode == "environment-reflection-hdr" {
                        [4., 2., 1.]
                    } else if mode == "environment-white" || mode == "environment-off" {
                        [1.; 3]
                    } else {
                        [
                            1. + 0.8 * theta.sin() * phi.cos(),
                            0.4,
                            1. + 0.8 * theta.sin() * phi.sin(),
                        ]
                    };
                    pixels.push([rgb[0] as f32, rgb[1] as f32, rgb[2] as f32, 1.]);
                }
            }
            let image = render::Image {
                role: Default::default(),
                width: 64,
                height: 32,
                time,
                pixels,
            };
            let path = out.join(format!("{mode}.exr"));
            storage::atomic_write(
                &path,
                &export::image_bytes(&image, ImageFormat::Exr32, None)?,
                storage::Fault::None,
            )?;
            let mut item = doc.assets[0].clone();
            item.id = "environment".into();
            item.name = "Environment radiance".into();
            item.kind = "image".into();
            item.primitive = None;
            item.size = [64., 32.];
            item.path = Some(std::fs::canonicalize(&path)?.display().to_string());
            doc.assets.push(item);
            aetherflow_headless::editor::feature(&mut doc, "media-sources.v1");
            aetherflow_headless::precision::set(&mut doc, 32)?;
            let mut light = lighting::light(&doc);
            light.ambient = 0.;
            light.intensity = 0.;
            light.fill = None;
            light.environment = if mode == "environment-off" {
                None
            } else {
                Some(Environment {
                    source: "environment".into(),
                    reflections: if mode.starts_with("environment-reflection") {
                        1.
                    } else {
                        0.
                    },
                    intensity: 1.,
                    rotation: if mode == "environment-rotated" {
                        90.
                    } else {
                        0.
                    },
                })
            };
            let ids: Vec<_> = doc
                .composition()
                .layers
                .iter()
                .filter(|l| l.scene_3d && l.source.is_some())
                .map(|l| l.id.clone())
                .collect();
            for id in ids {
                let mut surface = lighting::surface(&doc, &id).unwrap_or_default();
                surface.color = [0.5; 3];
                surface.specular = if mode.starts_with("environment-reflection") {
                    0.8
                } else {
                    0.
                };
                if mode.starts_with("environment-reflection") {
                    surface.roughness = if mode.ends_with("rough") { 0.7 } else { 0. };
                }
                lighting::set(&mut doc, &id, surface, light.clone())?;
            }
        }
        doc.validate()?;
        let c = doc.composition();
        let layers: Vec<_> = c
            .layer_order
            .iter()
            .filter_map(|id| c.layers.iter().find(|l| &l.id == id && l.scene_3d))
            .collect();
        let background = [0.1, 0.2, 0.3, 1.];
        let mut cpu = vec![background; c.width as usize * c.height as usize];
        let start = std::time::Instant::now();
        scene3d::composite_cpu(&doc, &layers, time, &mut cpu, 0)?;
        let cpu_ms = start.elapsed().as_secs_f64() * 1000.;
        let mut samples = Vec::new();
        let mut gpu = Vec::new();
        for _ in 0..4 {
            gpu = vec![background; cpu.len()];
            gpu_scene::take_used();
            let start = std::time::Instant::now();
            scene3d::composite(&doc, &layers, time, &mut gpu, 0)?;
            samples.push(start.elapsed().as_secs_f64() * 1000.);
            assert!(
                gpu_scene::take_used(),
                "{mode}: GPU failed/unsupported, NOT a pass: {:?}",
                gpu_scene::last_error()
            );
        }
        let mut disagreement = 0usize;
        let mut max = 0f32;
        let mut sum = 0f64;
        for (a, b) in cpu.iter().zip(&gpu) {
            let coverage_a = *a != background;
            let coverage_b = *b != background;
            if coverage_a != coverage_b {
                disagreement += 1;
                continue;
            }
            for i in 0..4 {
                let e = (a[i] - b[i]).abs();
                max = max.max(e);
                sum += e as f64;
            }
        }
        let mean = sum / (cpu.len() * 4) as f64;
        assert!(
            disagreement as f64 / cpu.len() as f64 <= 0.001,
            "{mode}: coverage {disagreement}"
        );
        if max > 0.002 {
            for (label, pixels) in [("cpu", cpu.clone()), ("gpu", gpu.clone())] {
                let image = render::Image {
                    role: Default::default(),
                    width: c.width,
                    height: c.height,
                    time,
                    pixels,
                };
                storage::atomic_write(
                    &out.join(format!("{mode}-{label}-failure.png")),
                    &render::png_bytes(&image)?,
                    storage::Fault::None,
                )?;
            }
            let errors: Vec<_> = cpu
                .iter()
                .zip(&gpu)
                .enumerate()
                .filter(|(_, (a, b))| a.iter().zip(b.iter()).any(|(a, b)| (a - b).abs() > 0.002))
                .take(20)
                .map(|(i, (a, b))| json!([i % c.width as usize, i / c.width as usize, a, b]))
                .collect();
            eprintln!("Mismatch pixels {errors:?}");
        }
        assert!(
            max <= 0.002 && mean <= 0.00005,
            "{mode}: max={max} mean={mean}"
        );
        if mode == "environment-reflection-hdr" {
            let brightest = gpu.iter().map(|p| p[0]).fold(0f32, f32::max);
            assert!(
                (brightest - 5.2).abs() < 0.005,
                "HDR reflection plus diffuse: {brightest}"
            );
        }
        if mode == "environment-hdr" {
            let brightest = gpu.iter().map(|p| p[0]).fold(0f32, f32::max);
            assert!(
                (brightest - 2.).abs() < 0.003,
                "Known uniform HDR environment must produce twice-unit red: {brightest}"
            );
        }
        let image = render::Image {
            role: Default::default(),
            width: c.width,
            height: c.height,
            time,
            pixels: gpu,
        };
        storage::atomic_write(
            &out.join(format!("{mode}.png")),
            &render::png_bytes(&image)?,
            storage::Fault::None,
        )?;
        if mode.starts_with("smooth")
            || mode == "imported-normals"
            || mode.starts_with("fill-")
            || mode.starts_with("controller-")
            || mode.starts_with("native-")
            || mode.starts_with("environment-")
            || mode.starts_with("pbr-")
            || mode == "fine16"
        {
            let path = out.join(format!("{mode}.afp"));
            storage::atomic_write(
                &path,
                &storage::project_bytes(&doc, &path)?,
                storage::Fault::None,
            )?;
        }
        // The normal preview/export entry must also use this rasterizer.
        gpu_scene::take_used();
        let normal = render::at_time(&doc, time)?;
        assert!(
            gpu_scene::take_used(),
            "normal render did not invoke GPU scene"
        );
        assert!(normal.pixels.iter().flatten().all(|v| v.is_finite()));
        if mode.starts_with("fill-")
            || mode.starts_with("controller-")
            || mode.starts_with("native-")
            || mode.starts_with("environment-")
            || mode.starts_with("pbr-")
            || mode == "fine16"
        {
            let reopened = storage::open(&out.join(format!("{mode}.afp")))?;
            aetherflow_headless::media::purge_caches();
            assert_eq!(render::at_time(&reopened, time)?.pixels, normal.pixels);
            assert!(gpu_scene::take_used());
        }
        if mode == "native-shadow" || mode == "native-point-solid-shadow" {
            let mut bypass = doc.clone();
            for l in &mut bypass.composition_mut().layers {
                if let Some(light) = &mut l.light {
                    light.shadows = false;
                }
            }
            let unshadowed = render::at_time(&bypass, time)?;
            let darker = normal
                .pixels
                .iter()
                .zip(&unshadowed.pixels)
                .filter(|(a, b)| b[0] - a[0] > 0.1)
                .count();
            assert!(
                darker > 100,
                "Shadow must visibly darken the receiver, not just match CPU"
            );
            let mut moved = doc.clone();
            let caster = moved
                .composition_mut()
                .layers
                .iter_mut()
                .find(|l| l.name == "3D sphere")
                .unwrap();
            caster.object_transform.as_mut().unwrap().position[0] += 70.;
            let changed = render::at_time(&moved, time)?;
            assert_ne!(changed.pixels, normal.pixels);
            assert!(gpu_scene::take_used());
            assert_eq!(
                render::at_time(&doc, time)?.pixels,
                normal.pixels,
                "Restoring geometry must not retain stale shadows"
            );
            cases.push(json!({"case":"shadow bypass and geometry cache invalidation","darkened_pixels":darker}));
        }
        cases.push(json!({"case":mode,"size":[c.width,c.height],"cpu_ms":cpu_ms,"gpu_including_plan_upload_readback_ms":samples,"coverage_disagreement":disagreement,"max_covered_error":max,"mean_channel_error":mean}));
    }
    // Independent depth expectation: red cube 100 world units nearer than blue.
    let (doc, front) =
        aetherflow_headless::primitives::add(&aetherflow_headless::editor::blank(), "cube")?;
    let (mut doc, back) = aetherflow_headless::primitives::add(&doc, "cube")?;
    for (id, z, color) in [(&front, 100., [1., 0., 0.]), (&back, 0., [0., 0., 1.])] {
        let layer = doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|l| &l.id == id)
            .unwrap();
        let tr = layer.object_transform.as_mut().unwrap();
        tr.position[2] = z;
        tr.rotation = [0.; 3];
        lighting::set(
            &mut doc,
            id,
            lighting::Surface {
                color,
                specular: 0.,
                ..Default::default()
            },
            lighting::Light {
                ambient: 1.,
                intensity: 0.,
                ..Default::default()
            },
        )?;
    }
    gpu_scene::take_used();
    let first = render::at_time(&doc, time)?;
    assert!(gpu_scene::take_used());
    let center = (first.height / 2 * first.width + first.width / 2) as usize;
    assert_eq!(first.pixels[center], [1., 0., 0., 1.]);
    let order = &mut doc.composition_mut().layer_order;
    let a = order.iter().position(|v| v == &front).unwrap();
    let b = order.iter().position(|v| v == &back).unwrap();
    order.swap(a, b);
    assert!(
        render::at_time(&doc, time)?.pixels == first.pixels,
        "depth depends on mesh layer order"
    );
    let path = out.join("depth-check.afp");
    storage::atomic_write(&path, &doc.serialize()?, storage::Fault::None)?;
    let reopened = storage::open(&path)?;
    aetherflow_headless::media::purge_caches();
    gpu_scene::take_used();
    assert!(
        render::at_time(&reopened, time)?.pixels == first.pixels,
        "reopen/purge changed pixels"
    );
    assert!(gpu_scene::take_used());
    cases.push(json!({"case":"independent depth/save-reopen/cache-purge","center":[1,0,0,1],"order_independent":true}));
    // Commit an editor view through the command API, then compare actual GPU output.
    let mut nav = editor_camera::Navigation::frame(&base, time, None);
    nav.orbit(65., 25.);
    let expected = render::at_time(&editor_camera::preview_document(&base, &nav)?, time)?;
    assert!(gpu_scene::take_used());
    let mut session = aetherflow_headless::session::Session::new(base.clone())?;
    session.apply(
        session.revision(),
        &[aetherflow_headless::session::Command::CameraFromView { view: nav }],
    )?;
    gpu_scene::take_used();
    let camera_image = render::at_time(&session.snapshot().document, time)?;
    assert!(gpu_scene::take_used());
    assert!(
        camera_image.pixels == expected.pixels,
        "Authored camera differs from editor view"
    );
    storage::atomic_write(
        &out.join("authored-camera.png"),
        &render::png_bytes(&camera_image)?,
        storage::Fault::None,
    )?;
    storage::atomic_write(
        &out.join("authored-camera.afp"),
        &session.snapshot().document.serialize()?,
        storage::Fault::None,
    )?;
    cases.push(json!({"case":"camera command/editor-view GPU agreement","exact_pixels":true}));
    let report = json!({"status":"pass","cases":cases,"backend":"actual wgpu Metal/DX12; fallback forbidden","limits":{"silhouette_fraction":0.001,"max_covered_rgb":0.002,"mean_channel":0.00005},"four_k":"NOT RUN: document pixel limit is 2073600","native_ui":"NOT RUN"});
    std::fs::write(out.join("report.json"), serde_json::to_vec_pretty(&report)?)?;
    println!("{report}");
    Ok(())
}
