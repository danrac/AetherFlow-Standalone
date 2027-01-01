use aetherflow_headless::{
    document::{Document, Time},
    editor, effects, lighting, primitives, render, scene3d,
    scene_lights::{self, Kind},
    session::Session,
    storage,
};

fn animated(d: Document, id: &str, property: &str, start: f64, end: f64) -> Document {
    let mut session = Session::new(d.clone()).unwrap();
    for (t, v) in [(0, start), (1, end)] {
        let snap = session.snapshot();
        let layer = snap
            .document
            .composition()
            .layers
            .iter()
            .find(|l| l.id == id)
            .unwrap();
        session
            .apply(
                snap.revision,
                &[editor::property(
                    layer,
                    property,
                    serde_json::json!(v),
                    Time::new(t, 1).unwrap(),
                    true,
                )],
            )
            .unwrap();
    }
    let edited = session.snapshot().document;
    let reread = storage::parse_project(&edited.serialize().unwrap()).unwrap();
    assert_eq!(reread, edited);
    session.undo(session.revision()).unwrap();
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, d);
    reread
}
fn fixture() -> Document {
    let mut d = editor::blank();
    let c = d.composition_mut();
    c.width = 128;
    c.height = 96;
    c.layers.clear();
    c.layer_order.clear();
    let (mut d, id) = primitives::add(&d, "cube").unwrap();
    let t = d
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap()
        .object_transform
        .as_mut()
        .unwrap();
    t.position = [64., 48., 0.];
    t.rotation = [0.; 3];
    t.scale = [0.2, 0.24, 0.01];
    lighting::set(
        &mut d,
        &id,
        lighting::Surface {
            color: [0.5; 3],
            specular: 0.,
            ..Default::default()
        },
        lighting::Light {
            ambient: 0.,
            intensity: 0.,
            fill: None,
            ..Default::default()
        },
    )
    .unwrap();
    editor::feature(&mut d, "render-engine-properties.v1");
    d
}
#[test]
#[ignore = "requires native GPU"]
fn animated_ambient_and_displaced_camera_obey_keyframes() {
    let (mut d, id) = scene_lights::create(&fixture(), Kind::Ambient).unwrap();
    d.composition_mut().render_engine.preview.direct_lights = false;
    let d = animated(d, &id, "lightIntensity", 0., 1.);
    let draw = |doc: &Document, frame, preview| {
        let time = Time::new(frame, 2).unwrap();
        let f = if preview {
            render::at_time_gpu_preview_cancelable(doc, time, 1, &|| false)
        } else {
            render::at_time_gpu_cancelable(doc, time, &|| false)
        }
        .unwrap();
        f.readback_image().unwrap()
    };
    for i in 0..=2 {
        let center = draw(&d, i, false).pixels[48 * 128 + 64][0];
        eprintln!("ambient {i}/2 = {center}");
        assert!((center - 0.25 * i as f32).abs() < 0.0001);
        assert_eq!(draw(&d, i, true).pixels[48 * 128 + 64][0], 0.);
    }
    let (mut d, cam) = scene3d::add_camera(&d).unwrap();
    d.composition_mut().render_engine.final_render.lens =
        aetherflow_headless::scene_render_settings::Lens {
            radius: 10,
            focus_distance: 96,
            samples: 16,
        };
    let d = animated(d, &cam, "objectRotationZ", 0., 30.);
    let mut energy = vec![];
    for i in 0..=2 {
        let im = draw(&d, i, false);
        let sum = im.pixels.iter().map(|p| p[3]).sum::<f32>();
        let cx = im
            .pixels
            .iter()
            .enumerate()
            .map(|(j, p)| p[3] * ((j % 128) as f32 + 0.5))
            .sum::<f32>()
            / sum;
        let partial = im
            .pixels
            .iter()
            .filter(|p| p[3] > 0.01 && p[3] < 0.99)
            .count();
        eprintln!(
            "roll {} alpha sum {sum}, centroid {cx}, partial pixels {partial}",
            15 * i
        );
        assert!((cx - 64.).abs() < 0.25 && partial > 500);
        energy.push(sum);
        if let Some(dir) = std::env::var_os("AF_SPOT_IMAGES") {
            std::fs::write(
                std::path::PathBuf::from(dir).join(format!("roll-{i}.png")),
                render::png_bytes(&im).unwrap(),
            )
            .unwrap();
        }
    }
    assert!(energy.iter().all(|e| (e / energy[0] - 1.).abs() < 0.025));
}
#[test]
fn reject_illegal_medium_and_cpu_lens_or_bounce() {
    let mut d = fixture();
    let id = d.composition().layers[0].id.clone();
    let bad = lighting::Surface {
        transmission: 1.,
        transmission_roughness: 0.4,
        model: lighting::Model::MetallicRoughness,
        metallic: 1.,
        ..Default::default()
    };
    assert!(lighting::set(&mut d, &id, bad, Default::default()).is_err());
    for lens in [true, false] {
        let mut d = fixture();
        let q = &mut d.composition_mut().render_engine.final_render;
        if lens {
            q.lens.radius = 6;
        } else {
            q.diffuse_bounce = true;
        }
        let layers = d.composition().layers.iter().collect::<Vec<_>>();
        let err = scene3d::composite_cpu(
            &d,
            &layers,
            Time::new(0, 1).unwrap(),
            &mut vec![[0.; 4]; 128 * 96],
            0,
        )
        .unwrap_err();
        assert_eq!(err.code, "GPU_UNSUPPORTED");
    }
}
#[test]
#[ignore = "requires native GPU"]
fn finite_aperture_and_ambient_refuse_atmospheric_paths() {
    for kind in ["particles3d", "density3d"] {
        for lens in [true, false] {
            let mut d = if lens {
                editor::blank()
            } else {
                scene_lights::create(&editor::blank(), Kind::Ambient)
                    .unwrap()
                    .0
            };
            for f in [
                "image-effects.v1",
                "color-effects.v1",
                "render-engine-properties.v1",
            ] {
                editor::feature(&mut d, f);
            }
            let c = d.composition_mut();
            if lens {
                c.render_engine.preview.lens.radius = 4;
                c.render_engine.final_render.lens.radius = 4;
            }
            c.layers
                .iter_mut()
                .find(|l| !l.scene_3d)
                .unwrap()
                .effects
                .push(effects::default_effect(kind));
            d.validate().unwrap();
            let t = Time::new(1, 2).unwrap();
            for result in [
                render::at_time_gpu_cancelable(&d, t, &|| false),
                render::at_time_gpu_preview_cancelable(&d, t, 1, &|| false),
            ] {
                let err = result.err().expect("unsupported path must fail explicitly");
                eprintln!("{kind} {err:?}");
                assert_eq!(err.code, "GPU_UNSUPPORTED");
                assert!(err
                    .message
                    .contains(if lens { "apertures" } else { "Ambient" }));
            }
        }
    }
}

#[test]
fn text_region_rejects_mesh_only_transport_before_and_after_assignment() {
    use aetherflow_headless::{
        document::ProjectItem,
        session::Command,
        text3d::{self, materials, Extrusion},
    };
    let (doc, id) = {
        let mut doc = editor::blank();
        let item = ProjectItem {
            id: "test-text".into(),
            name: "O".into(),
            kind: "text".into(),
            size: [100., 100.],
            color_linear: [1.; 4],
            path: Some(format!(
                "{}/examples/text3d/counter.svg",
                env!("CARGO_MANIFEST_DIR")
            )),
            primitive: None,
            path_geometry: None,
            shape: None,
            duration: None,
        };
        doc.assets.push(item);
        for feature in ["project-items.v1", "media-sources.v1", "live-text.v1"] {
            editor::feature(&mut doc, feature);
        }
        doc.extensions.insert(aetherflow_headless::text::EXT.into(),serde_json::json!({"test-text":aetherflow_headless::text::TextSource {content:"O".into(),..Default::default()}}));
        let (id, Command::ReplaceDocument { document }) =
            editor::instance(&doc, "test-text").unwrap()
        else {
            panic!()
        };
        (document, id)
    };
    let doc = text3d::set(&doc, &id, Some(Extrusion::default())).unwrap();
    let surfaces = [
        lighting::Surface {
            subsurface: 0.5,
            ..Default::default()
        },
        lighting::Surface {
            model: lighting::Model::MetallicRoughness,
            transmission: 1.,
            transmission_roughness: 0.4,
            ..Default::default()
        },
    ];
    for s in surfaces {
        let material = materials::Material {
            name: "Solid".into(),
            graph: None,
            surface: s,
        };
        let d = materials::set(&doc, "solid", Some(material.clone())).unwrap();
        assert!(materials::assign(&d, std::slice::from_ref(&id), Some(0), "solid").is_err());
        let d = materials::set(&doc, "solid", Some(materials::default_material())).unwrap();
        let d = materials::assign(&d, std::slice::from_ref(&id), Some(0), "solid").unwrap();
        assert!(materials::used_on_text_region(&d, "solid"));
        assert!(materials::set(&d, "solid", Some(material)).is_err());
    }
}

#[test]
#[ignore = "requires native GPU"]
fn lens_reveals_real_background_with_premultiplied_conservation() {
    let d = fixture();
    let front = d.composition().layers[0].id.clone();
    let (mut d, back) = primitives::add(&d, "cube").unwrap();
    let dark = lighting::Light {
        ambient: 0.,
        intensity: 0.,
        fill: None,
        ..Default::default()
    };
    for (id, color) in [(&front, [1., 0., 0.]), (&back, [0., 0., 1.])] {
        if id == &back {
            let t = d
                .composition_mut()
                .layers
                .iter_mut()
                .find(|l| l.id == *id)
                .unwrap()
                .object_transform
                .as_mut()
                .unwrap();
            t.position = [64., 48., -80.];
            t.rotation = [0.; 3];
            t.scale = [2., 2., 0.01];
        }
        lighting::set(
            &mut d,
            id,
            lighting::Surface {
                color,
                emission: 1.,
                specular: 0.,
                ..Default::default()
            },
            dark.clone(),
        )
        .unwrap();
    }
    let draw = |focus_distance| {
        let mut d = d.clone();
        d.composition_mut().render_engine.final_render.lens =
            aetherflow_headless::scene_render_settings::Lens {
                radius: 16,
                focus_distance,
                samples: 16,
            };
        d.validate().unwrap();
        let image = render::at_time_gpu_cancelable(&d, Time::new(0, 1).unwrap(), &|| false)
            .unwrap()
            .readback_image()
            .unwrap();
        if let Some(dir) = std::env::var_os("AF_SPOT_IMAGES") {
            let dir = std::path::PathBuf::from(dir);
            std::fs::write(
                dir.join(format!("occlusion-{focus_distance}.png")),
                render::png_bytes(&image).unwrap(),
            )
            .unwrap();
            std::fs::write(
                dir.join(format!("occlusion-{focus_distance}.afp")),
                d.serialize().unwrap(),
            )
            .unwrap();
        }
        let mut partial = 0;
        for p in image.pixels {
            assert!((p[0] + p[2] - 1.).abs() < 0.0001 && p[1] == 0. && p[3] == 1.);
            if p[0] > 0.01 && p[2] > 0.01 {
                partial += 1;
            }
        }
        eprintln!("focus {focus_distance} mixed foreground and background pixels {partial}");
        partial
    };
    assert!(draw(96) > draw(191) + 1000);
}
