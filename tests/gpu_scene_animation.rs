//! Exercise the same resident scene and PNG pack paths as `afs render`.
//! Set AF_SCENE_PROOFS to a new directory to retain the project and frames.
use aetherflow_headless::{
    document::{Document, Key, Time, Track},
    editor, evaluate, export, gpu_context, gpu_scene, lighting, media, mesh_texture, primitives,
    render, storage,
};
use image::{Rgba, RgbaImage};
use std::{fs, path::Path, sync::atomic::AtomicBool, time::Instant};

fn scene(root: &Path) -> (Document, String) {
    let mut base = editor::blank();
    let c = base.composition_mut();
    c.layers.clear();
    c.layer_order.clear();
    c.width = 256;
    c.height = 144;
    c.fps = Time::new(12, 1).unwrap();
    let (mut doc, id) = primitives::add(&base, "sphere").unwrap();
    let sphere = &mut doc.composition_mut().layers[0];
    sphere.size = [144.; 2];
    sphere.tracks.push(Track {
        property: "objectPositionX".into(),
        interpolation: "linear".into(),
        keys: [(0, 72), (1, 184)]
            .map(|(t, x)| Key {
                time: Time::new(t, 1).unwrap(),
                value: x.into(),
                tangents: None,
            })
            .into(),
    });
    for (name, colors) in [
        ("paint", [[245, 108, 32, 255], [39, 168, 226, 255]]),
        ("normal", [[192, 128, 238, 255], [64, 128, 238, 255]]),
        ("height", [[42, 42, 42, 255], [214, 214, 214, 255]]),
    ] {
        let file = root.join(format!("{name}.png"));
        RgbaImage::from_fn(32, 16, |x, y| Rgba(colors[((x / 4 + y / 4) % 2) as usize]))
            .save(&file)
            .unwrap();
        doc.assets
            .push(media::import(&file, &root.join("Media"), name.into()).unwrap());
    }
    editor::feature(&mut doc, "media-sources.v1");
    let surface = lighting::Surface {
        model: lighting::Model::MetallicRoughness,
        smooth: true,
        color: [1.; 3],
        texture: Some("paint".into()),
        filter: mesh_texture::Filter::Trilinear,
        maps: lighting::Maps {
            normal: Some("normal".into()),
            height: Some("height".into()),
            displacement: 0.3,
            ..Default::default()
        },
        ..Default::default()
    };
    lighting::set(&mut doc, &id, surface, lighting::Light::default()).unwrap();
    (doc, id)
}

fn draw(doc: &Document, root: &Path, name: &str, n: i64) -> (RgbaImage, usize) {
    let t = evaluate::frame_time(doc.composition(), n).unwrap();
    gpu_scene::take_used();
    let start = Instant::now();
    let frame = render::at_time_gpu_cancelable(doc, t, &|| false).unwrap();
    assert!(
        gpu_scene::take_used(),
        "{name}: {:?}",
        gpu_scene::last_error()
    );
    let triangles = gpu_scene::last_scene_triangle_count();
    assert!(triangles > 0);
    let png = export::gpu_image_bytes(
        &frame,
        export::ImageFormat::Png8,
        None,
        &AtomicBool::new(false),
    )
    .unwrap();
    eprintln!(
        "{name}: {triangles} triangles, render + pack + PNG {:.2} ms",
        start.elapsed().as_secs_f64() * 1000.
    );
    fs::write(root.join(format!("{name}.png")), &png).unwrap();
    let image = image::load_from_memory(&png).unwrap().into_rgba8();
    assert_eq!(image.dimensions(), (256, 144));
    (image, triangles)
}

#[test]
#[ignore = "requires a native GPU, reports actual adapter and scene memory counters"]
fn animated_pbr_sphere_reopens_and_exports_real_map_variants() {
    let ctx = gpu_context::shared().unwrap();
    eprintln!("Adapter: {:?}", ctx.adapter_info);
    let proofs = std::env::var_os("AF_SCENE_PROOFS");
    let root = proofs
        .as_ref()
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join(format!("af-scene-{}", uuid::Uuid::new_v4())));
    fs::create_dir(&root).unwrap();
    let (doc, id) = scene(&root);
    let file = root.join("sphere.afp");
    storage::SaveTarget::new(file.clone())
        .unwrap()
        .save(&doc, storage::Fault::None)
        .unwrap();
    let reopened = storage::open(&file).unwrap();
    render::reset_cpu_pixel_path_counters();
    let (reference, triangles) = draw(&doc, &root, "original", 6);
    for n in 0..=12 {
        let (image, _) = draw(&reopened, &root, &format!("frame-{n:02}"), n);
        if n == 6 {
            assert!(image == reference, "reopened midpoint changed");
        }
        // The projected alpha centroid should follow the two authored keys.
        // Allow a small perspective shift from the camera and displaced surface.
        let mut sum = 0.;
        let mut count = 0;
        for (x, _, p) in image.enumerate_pixels() {
            if p[3] > 127 {
                sum += f64::from(x) + 0.5;
                count += 1;
            }
        }
        assert!(count > 1000);
        let center = sum / f64::from(count);
        let expected = 72. + 112. * n as f64 / 12.;
        assert!(
            (center - expected).abs() < 4.,
            "frame {n} center {center} vs {expected}"
        );
    }
    for map in ["normal", "texture", "height"] {
        let mut variant = reopened.clone();
        let mut surface = lighting::surface(&variant, &id).unwrap();
        match map {
            "normal" => surface.maps.normal = None,
            "texture" => surface.texture = None,
            _ => {
                surface.maps.height = None;
                surface.maps.displacement = 0.;
            }
        }
        lighting::set(&mut variant, &id, surface, lighting::light(&reopened)).unwrap();
        let (control, faces) = draw(&variant, &root, &format!("without-{map}"), 6);
        if map == "height" {
            assert!(faces < triangles, "height must refine actual geometry");
        } else {
            assert_eq!(faces, triangles);
            assert!(control
                .pixels()
                .zip(reference.pixels())
                .all(|(a, b)| a[3] == b[3]));
        }
        let changed = control
            .pixels()
            .zip(reference.pixels())
            .filter(|(a, b)| (0..3).any(|i| a[i].abs_diff(b[i]) > 8))
            .count();
        eprintln!("{map} changed {changed} pixels by more than 8 RGB levels");
        assert!(changed > 100, "missing {map} contribution");
    }
    ctx.ensure_healthy().unwrap();
    eprintln!("Logical GPU usage: {:?}", ctx.gpu_resource_usage().unwrap());
    assert_eq!(
        render::cpu_pixel_path_counters(),
        render::CpuPixelPathCounters::default()
    );
    if proofs.is_none() {
        fs::remove_dir_all(root).unwrap();
    }
}
