use aetherflow_headless::{
    document::{Document, Layer, Time},
    editor, export,
    lighting::{self, Model, Surface},
    primitives, render, scene_lights,
    session::{Command, Session},
    storage,
};
use std::{path::PathBuf, sync::atomic::AtomicBool, time::Instant};
fn layer<'a>(d: &'a mut Document, id: &str) -> &'a mut Layer {
    d.composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap()
}
fn draw(d: &Document, name: &str) -> Vec<[f32; 4]> {
    d.validate().unwrap();
    let start = Instant::now();
    let capture=aetherflow_headless::profile_capture::begin();
    let f = render::at_time_gpu_cancelable(d, Time::new(0, 1).unwrap(), &|| false).unwrap();
    f.wait_for_gpu_completion().unwrap();
    let gpu = start.elapsed();
    let profile=capture.finish_report();
    let (host, device) = aetherflow_headless::gpu_scene::last_scene_atlas_transfer_bytes();
    assert_eq!(host, 0);
    if name != "control-on" && name != "control-off" {
        assert!(device>0 || profile.counters.iter().any(|c|c.label=="3D resident atlas hit"&&c.sum>0));
    }

    let pixels = f.readback_image().unwrap().pixels;
    println!(
        "{name} render+wait {gpu:?} with readback {:?}",
        start.elapsed()
    );
    if let Ok(root) = std::env::var("PHOTO_EVIDENCE") {
        std::fs::write(
            PathBuf::from(root).join(format!("{name}.png")),
            export::gpu_image_bytes(&f, export::ImageFormat::Png8, None, &AtomicBool::new(false))
                .unwrap(),
        )
        .unwrap();
    }
    pixels
}
#[test]
#[ignore = "requires native GPU"]
fn projected_photo_planes() {
    let root = std::env::temp_dir().join(format!("afs-photo-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&root).unwrap();
    // The receiver is at z=0. A -45 degree Y rotation projects the card
    // 64 pixels right, centered at (154,72), clear of its visible image.
    let mut d = editor::blank();
    d.composition_mut().layers.clear();
    d.composition_mut().layer_order.clear();
    d.composition_mut().width = 256;
    d.composition_mut().height = 144;
    let (d, floor) = primitives::add(&d, "cube").unwrap();
    let (mut d, card) = primitives::add(&d, "cube").unwrap();
    editor::feature(&mut d, "media-sources.v1");
    for (id, size, pos) in [
        (&floor, [256., 144.], [128., 72., 0.]),
        (&card, [48., 48.], [90., 72., 64.]),
    ] {
        let path = root.join(format!("{id}.png"));
        image::RgbaImage::from_fn(size[0] as u32, size[1] as u32, |x, y| {
            let hole = id == &card && (14..34).contains(&x) && (14..34).contains(&y);
            image::Rgba([
                if id == &card { 200 } else { 140 },
                125,
                80,
                if hole {
                    0
                } else if id == &card && x < 10 {
                    128
                } else {
                    255
                },
            ])
        })
        .save(&path)
        .unwrap();
        let l = layer(&mut d, id);
        l.size = size;
        l.spatial_coordinates = true;
        l.spatial_anchor = size.map(|x| x / 2.);
        l.transform.anchor = size.map(|x| x / 2.);
        l.position = [128., 72.];
        let t = l.object_transform.as_mut().unwrap();
        t.position = pos;
        t.rotation = [0.; 3];
        t.scale = [1.; 3];
        let src = l.source.clone().unwrap();
        let a = d.assets.iter_mut().find(|a| a.id == src).unwrap();
        a.kind = "image".into();
        a.primitive = None;
        a.path = Some(path.to_str().unwrap().into());
        a.size = size;
    }
    editor::feature(&mut d, "spatial-coordinates.v1");
    let (mut d, key) = scene_lights::create(&d, scene_lights::Kind::Directional).unwrap();
    let k = layer(&mut d, &key);
    k.object_transform.as_mut().unwrap().rotation = [0., -45., 0.];
    k.light.as_mut().unwrap().intensity = 1.4;
    let mat = Surface {
        enabled: true,
        color: [1.; 3],
        model: Model::MetallicRoughness,
        roughness: 0.6,
        ..Default::default()
    };
    for id in [&floor, &card] {
        lighting::set(&mut d, id, mat.clone(), Default::default()).unwrap();
    }
    for (name, image_floor, image_card) in [
        ("control", false, false),
        ("receive", true, false),
        ("cast", false, true),
        ("both", true, true),
    ] {
        let mut scene = d.clone();
        for (id, photo) in [(&floor, image_floor), (&card, image_card)] {
            if !photo {
                let l = layer(&mut scene, id);
                l.source = None;
                l.color_linear = [1.; 4];
            }
        }
        layer(&mut scene, &key).light.as_mut().unwrap().shadows = false;
        let off = draw(&scene, &format!("{name}-off"));
        layer(&mut scene, &key).light.as_mut().unwrap().shadows = true;
        let on = draw(&scene, &format!("{name}-on"));
        let delta = |x: usize, y: usize| off[y * 256 + x][0] - on[y * 256 + x][0];
        let changes = off.iter().zip(&on).filter(|(a, b)| a != b).count();
        println!(
            "{name}: {changes} changed, ring {} hole {} half {}",
            delta(172, 72),
            delta(154, 72),
            delta(135, 72)
        );
        assert!(delta(172, 72) > 0.025 && delta(154, 90) > 0.025);
        assert_eq!(delta(154, 72) == 0., image_card);
        assert_eq!(delta(181, 72), 0.);
        if image_card {
            assert!((delta(135, 72) / delta(172, 72) - 0.5).abs() < 0.08);
        }
        if name == "both" {
            let mut soft = scene.clone();
            editor::feature(&mut soft, "soft-shadows.v1");
            let light = layer(&mut soft, &key).light.as_mut().unwrap();
            light.softness = 1.;
            light.shadow_samples = 8;
            let softened = draw(&soft, "soft");
            assert_ne!(softened, on);
            assert_eq!(softened[72 * 256 + 154], off[72 * 256 + 154]);
            assert!(softened[72 * 256 + 172][0] < off[72 * 256 + 172][0] - 0.025);
            let mut legacy = scene.clone();
            lighting::set(
                &mut legacy,
                &card,
                Surface {
                    enabled: false,
                    ..mat.clone()
                },
                Default::default(),
            )
            .unwrap();
            let legacy_on = draw(&legacy, "disabled-on");
            layer(&mut legacy, &key).light.as_mut().unwrap().shadows = false;
            assert_eq!(legacy_on, draw(&legacy, "disabled-off"));

            for (label, opacity, transmission) in [
                ("opacity", 0.5, 0.),
                ("transmission", 1., 0.5),
                ("clear", 1., 1.),
            ] {
                let mut v = scene.clone();
                layer(&mut v, &card).opacity = opacity;
                lighting::set(
                    &mut v,
                    &card,
                    Surface {
                        transmission,
                        ..mat.clone()
                    },
                    Default::default(),
                )
                .unwrap();
                let p = draw(&v, label);
                assert!(
                    ((off[72 * 256 + 172][0] - p[72 * 256 + 172][0]) / delta(172, 72)
                        - opacity as f32 * (1. - transmission as f32))
                        .abs()
                        < 0.04
                );
            }
        }
    }
    layer(&mut d, &floor).visible = false;
    let lit = draw(&d, "lit");
    let mut session = Session::new(d.clone()).unwrap();
    let command = |surface| Command::Material {
        layer: card.clone(),
        surface,
        light: Default::default(),
    };
    let r = session
        .apply(
            0,
            &[command(Surface {
                enabled: false,
                ..mat.clone()
            })],
        )
        .unwrap();
    let unlit = draw(session.document(), "unlit");
    assert_ne!(unlit, lit);
    assert!(lit.iter().any(|a| a[3] == 0.));
    assert!(lit.iter().any(|a| (a[3] - 0.5).abs() < 0.01));
    assert!(lit.iter().any(|a| a[3] == 1.));
    assert_eq!(lit[72 * 256 + 82][3], 0.);

    assert!(lit.iter().zip(&unlit).all(|(a, b)| a[3] == b[3]));
    let r = session.undo(r).unwrap();
    assert_eq!(draw(session.document(), "undo"), lit);
    session.redo(r).unwrap();
    assert_eq!(draw(session.document(), "redo"), unlit);
    let path = root.join("photo.afp");
    storage::SaveTarget::new(path.clone())
        .unwrap()
        .save(&d, storage::Fault::None)
        .unwrap();
    assert_eq!(draw(&storage::open(&path).unwrap(), "reopened"), lit);
    let source = layer(&mut d, &floor).source.clone();
    let mut invalid = mat.clone();
    invalid.maps.normal = Some("missing-image".into());
    assert!(lighting::set(&mut d, &card, invalid, Default::default()).is_err());
    assert_eq!(lighting::surface(&d, &card).unwrap(), mat);
    for name in [
        "normal",
        "roughness",
        "metallic",
        "scalar-roughness",
        "scalar-metallic",
        "tint",
        "emission",
        "backlight",
    ] {
        let mut v = d.clone();
        let mut m = mat.clone();
        match name {
            "normal" => m.maps.normal = source.clone(),
            "roughness" => m.maps.roughness = source.clone(),
            "metallic" => m.maps.metallic = source.clone(),
            "scalar-roughness" => m.roughness = 0.2,
            "scalar-metallic" => m.metallic = 0.85,
            "tint" => m.color = [0.2, 0.6, 0.9],
            "emission" => m.emission = 0.5,
            _ => {
                layer(&mut v, &key)
                    .object_transform
                    .as_mut()
                    .unwrap()
                    .rotation = [0., 135., 0.]
            }
        }
        lighting::set(&mut v, &card, m, Default::default()).unwrap();
        let p = draw(&v, name);
        assert!(
            lit.iter()
                .zip(&p)
                .any(|(a, b)| (a[0] - b[0]).abs() > 0.0001),
            "{name}"
        );
        assert!(lit.iter().zip(&p).all(|(a, b)| a[3] == b[3]));
    }
    std::fs::remove_dir_all(root).unwrap();
}
