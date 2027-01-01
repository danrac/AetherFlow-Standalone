#[path = "gpu_test_support.rs"]
mod gpu_test_support;
use aetherflow_headless::{
    document::{Document, Effect, Mask, Shape, Time},
    editor, evaluate, render,
    session::{Command, Session},
    storage,
};
fn small() -> Document {
    let mut d = editor::blank();
    let c = d.composition_mut();
    c.width = 4;
    c.height = 4;
    let l = &mut c.layers[0];
    l.position = [0., 0.];
    l.size = [4., 4.];
    l.color_linear = [1., 0., 0., 1.];
    l.opacity = 1.;
    l.tracks.clear();
    d
}
#[test]
fn ellipse_and_inverted_mask_have_independent_pixel_oracle() {
    let mut d = small();
    editor::feature(&mut d, "shape-masks.v1");
    let l = &mut d.composition_mut().layers[0];
    l.shape = Some(Shape {
        kind: "ellipse".into(),
        points: vec![[0., 0.], [4., 4.]],
    });
    l.masks.push(Mask {
        id: None,
        name: None,
        shape: Shape {
            kind: "rectangle".into(),
            points: vec![[0., 0.], [2., 4.]],
        },
        inverted: true,
        enabled: true,
        mode: "intersect".into(),
        opacity: 1.,
        feather: 0.,
        feather_y: None,
        expansion: 0.,
    });
    let image = render::at_frame(&d, 0).unwrap();
    for y in 0..4 {
        for x in 0..4 {
            // Independent area integral of the circle intersected with the right half-plane.
            let mut covered = 0;
            for sy in 0..128 {
                for sx in 0..128 {
                    let px = x as f64 + (sx as f64 + 0.5) / 128.;
                    let py = y as f64 + (sy as f64 + 0.5) / 128.;
                    if px >= 2. && (px - 2.).powi(2) + (py - 2.).powi(2) <= 4. {
                        covered += 1;
                    }
                }
            }
            let expected = covered as f32 / (128. * 128.);
            assert!(
                (image.pixels[y * 4 + x][3] - expected).abs() < 0.035,
                "{x},{y}: {} vs {expected}",
                image.pixels[y * 4 + x][3]
            );
        }
    }
    assert!(!aetherflow_headless::gpu::supports(&d));
}

fn rect_mask(x0: f64, x1: f64, mode: &str, opacity: f64) -> Mask {
    Mask {
        id: None,
        name: None,
        shape: Shape {
            kind: "rectangle".into(),
            points: vec![[x0, 0.], [x1, 4.]],
        },
        inverted: false,
        enabled: true,
        mode: mode.into(),
        opacity,
        feather: 0.,
        feather_y: None,
        expansion: 0.,
    }
}

#[test]
fn mask_stack_modes_and_opacity_change_rendered_coverage() {
    let mut d = small();
    editor::feature(&mut d, "shape-masks.v1");
    d.composition_mut().layers[0].masks =
        vec![rect_mask(0., 2., "add", 1.), rect_mask(2., 4., "add", 1.)];
    let added = render::at_frame(&d, 0).unwrap();
    assert!(added
        .pixels
        .iter()
        .all(|pixel| (pixel[3] - 1.).abs() < 0.01));

    d.composition_mut().layers[0].masks[1].mode = "intersect".into();
    let intersected = render::at_frame(&d, 0).unwrap();
    assert!(intersected.pixels.iter().all(|pixel| pixel[3] < 0.01));

    d.composition_mut().layers[0].masks[1].mode = "subtract".into();
    let subtracted = render::at_frame(&d, 0).unwrap();
    assert!((subtracted.pixels[0][3] - 1.).abs() < 0.01);
    assert!(subtracted.pixels[3][3] < 0.01);

    d.composition_mut().layers[0].masks = vec![
        rect_mask(0., 4., "add", 1.),
        rect_mask(0., 4., "intersect", 0.5),
    ];
    let softened = render::at_frame(&d, 0).unwrap();
    assert!((softened.pixels[5][3] - 0.5).abs() < 0.02);

    d.composition_mut().layers[0].masks = vec![rect_mask(1., 3., "add", 1.)];
    let crisp = render::at_frame(&d, 0).unwrap();
    d.composition_mut().layers[0].masks[0].expansion = 1.;
    let expanded = render::at_frame(&d, 0).unwrap();
    assert!(expanded.pixels[4][3] > crisp.pixels[4][3]);
    d.composition_mut().layers[0].masks[0].expansion = 0.;
    d.composition_mut().layers[0].masks[0].feather = 1.;
    let feathered = render::at_frame(&d, 0).unwrap();
    assert!(feathered.pixels[0][3] > crisp.pixels[0][3]);
    assert!(feathered.pixels[5][3] > 0. && feathered.pixels[5][3] < 1.);
}

#[test]
fn masks_without_new_fields_keep_legacy_intersection_defaults() {
    let serialized = serde_json::json!({
        "shape": {"kind":"rectangle", "points":[[0.0,0.0],[4.0,4.0]]},
        "inverted": false,
        "enabled": true
    });
    let mask: Mask = serde_json::from_value(serialized).unwrap();
    assert_eq!(mask.mode, "intersect");
    assert_eq!(mask.opacity, 1.0);
    assert_eq!(mask.feather, 0.0);
    assert_eq!(mask.expansion, 0.0);
}
#[test]
fn invalid_shape_and_missing_feature_are_refused_atomically() {
    let mut d = small();
    d.composition_mut().layers[0].shape = Some(Shape {
        kind: "ellipse".into(),
        points: vec![[0., 0.], [4., 4.]],
    });
    assert_eq!(d.validate().unwrap_err().code, "MISSING_FEATURE");
    editor::feature(&mut d, "shape-masks.v1");
    d.composition_mut().layers[0].shape.as_mut().unwrap().points[0][0] = f64::NAN;
    assert!(d.validate().is_err());
}
fn mesh_doc() -> Document {
    let mut d = storage::open(std::path::Path::new("examples/timeline-playground.json")).unwrap();
    let c = d.composition_mut();
    c.width = 256;
    c.height = 256;
    let mut l = c
        .layers
        .iter()
        .find(|l| l.source.as_deref() == Some("cube"))
        .unwrap()
        .clone();
    l.timing = None;
    l.tracks.clear();
    l.position = [0., 0.];
    l.transform.scale = [0.5, 0.5];
    l.transform.anchor = [0., 0.];
    l.transform.rotation = 0.;
    l.scene_3d = true;
    l.object_transform = Some(Default::default());
    c.layers = vec![l];
    c.layer_order = vec![c.layers[0].id.clone()];
    editor::feature(&mut d, "scene-3d.v1");
    d
}
#[test]
fn xyz_tracks_interpolate_and_survive_save_undo() {
    let d = mesh_doc();
    let id = d.composition().layers[0].id.clone();
    let mut s = Session::new(d.clone()).unwrap();
    let l = &d.composition().layers[0];
    s.apply(
        0,
        &[editor::property(
            l,
            "objectRotationY",
            serde_json::json!(0.),
            Time::new(0, 1).unwrap(),
            true,
        )],
    )
    .unwrap();
    let next = s.snapshot().document;
    s.apply(
        s.revision(),
        &[editor::property(
            &next.composition().layers[0],
            "objectRotationY",
            serde_json::json!(90.),
            Time::new(1, 1).unwrap(),
            true,
        )],
    )
    .unwrap();
    let next = s.snapshot().document;
    assert_eq!(
        evaluate::object_transform(&next.composition().layers[0], Time::new(1, 2).unwrap())
            .unwrap()
            .unwrap()
            .rotation[1],
        45.
    );
    assert!(next.required_features.iter().any(|f| f == "animated-3d.v1"));
    assert_eq!(
        Document::parse(&serde_json::to_vec(&next).unwrap()).unwrap(),
        next
    );
    assert_ne!(
        render::at_frame(&next, 0).unwrap().pixels,
        render::at_frame(&next, 12).unwrap().pixels
    );
    s.undo(s.revision()).unwrap();
    s.undo(s.revision()).unwrap();
    assert_eq!(s.snapshot().document, d);
    assert_eq!(s.snapshot().document.composition().layers[0].id, id);
}
#[test]
#[ignore = "requires native GPU; run explicitly with isolated WGSL package fixture"]
fn shared_depth_occludes_by_geometry_instead_of_layer_order() {
    let _gpu_registry = gpu_test_support::GpuRegistry::new(&["studio.aetherflow.invert"]);
    _gpu_registry.enable(&["studio.aetherflow.invert"]);
    let mut d = mesh_doc();
    let near = d.composition().layers[0].clone();
    let mut far = near.clone();
    far.id = "far-cube".into();
    far.object_transform.as_mut().unwrap().position[2] = -2.;
    far.effects = vec![Effect {
        id: None,
        animation: Default::default(),
        expressions: Default::default(),
        simulation_bake: None,
        sprite_source: None,
        curve_emitter: None,
        emitter_source: None,
        particle_appearance: None,
        particle_over_life: None,
        rain_inputs: Default::default(),
        params: Default::default(),
        kind: "invert".into(),
        enabled: true,
        amount: 1.,
    }];
    editor::feature(&mut d, "color-effects.v1");
    let one = render::at_frame(&d, 0).unwrap();
    d.composition_mut().layers.push(far);
    d.composition_mut().layer_order.push("far-cube".into());
    let a = render::at_frame(&d, 0).unwrap();
    d.composition_mut().layer_order.reverse();
    let b = render::at_frame(&d, 0).unwrap();
    assert_eq!(a.pixels, b.pixels);
    assert_eq!(a.pixels[128 * 256 + 128], one.pixels[128 * 256 + 128]);
    assert_eq!(a.pixels[128 * 256 + 128][3], 1.);
}
#[test]
fn three_d_track_requires_mesh_and_feature() {
    let mut d = small();
    let id = d.composition().layers[0].id.clone();
    let mut s = Session::new(d.clone()).unwrap();
    let cmd = Command::Property {
        layer: id,
        property: "objectRotationY".into(),
        value: serde_json::json!(45.),
    };
    assert!(s.apply(0, &[cmd]).is_err());
    assert_eq!(s.snapshot().document, d);
    d = mesh_doc();
    d.composition_mut().layers[0].tracks=vec![serde_json::from_value(serde_json::json!({"property":"objectRotationY","interpolation":"linear","keys":[{"time":{"num":0,"den":1},"value":0}]})).unwrap()];
    assert_eq!(d.validate().unwrap_err().code, "MISSING_FEATURE");
}

#[test]
fn cubic_shape_coverage_matches_independent_parabola_integral() {
    let mut d = small();
    editor::feature(&mut d, "shape-masks.v1");
    editor::feature(&mut d, "bezier-paths.v1");
    d.composition_mut().layers[0].shape = Some(Shape {
        kind: "bezier".into(),
        points: vec![
            [0., 0.],
            [0., 0.],
            [4. / 3., 0.],
            [4., 4.],
            [8. / 3., 4. / 3.],
            [4., 4.],
            [0., 4.],
            [0., 4.],
            [0., 4.],
        ],
    });
    let image = render::at_frame(&d, 0).unwrap();
    for y in 0..4 {
        for x in 0..4 {
            let mut covered = 0;
            for sy in 0..128 {
                for sx in 0..128 {
                    let px = x as f64 + (sx as f64 + 0.5) / 128.;
                    let py = y as f64 + (sy as f64 + 0.5) / 128.;
                    if py >= px * px / 4. {
                        covered += 1;
                    }
                }
            }
            let expected = covered as f32 / 16384.;
            assert!(
                (image.pixels[y * 4 + x][3] - expected).abs() < 0.035,
                "{x},{y}"
            );
        }
    }
    assert!(!aetherflow_headless::gpu::supports(&d));
}

#[test]
fn viewport_rerasterizes_zoomed_edges_without_changing_project_pixels() {
    let mut d = small();
    editor::feature(&mut d, "shape-masks.v1");
    d.composition_mut().layers[0].shape = Some(Shape {
        kind: "ellipse".into(),
        points: vec![[0., 0.], [4., 4.]],
    });
    let before = d.clone();
    let base = render::at_frame(&d, 0).unwrap();
    let zoom = render::viewport(&d, Time::new(0, 1).unwrap(), [0., 0.], 8., [16, 16]).unwrap();
    // The upper-left native pixel mixes coverage; zoom resolves distinct empty/full screen pixels.
    assert!(base.pixels[0][3] > 0. && base.pixels[0][3] < 1.);
    assert_eq!(zoom.pixels[0][3], 0.);
    assert_eq!(zoom.pixels[15 * 16 + 15][3], 1.);
    for y in 0..16 {
        for x in 0..16 {
            let mut area = 0;
            for sy in 0..32 {
                for sx in 0..32 {
                    let px = (x as f64 + (sx as f64 + 0.5) / 32.) / 8.;
                    let py = (y as f64 + (sy as f64 + 0.5) / 32.) / 8.;
                    if (px - 2.).powi(2) + (py - 2.).powi(2) <= 4. {
                        area += 1;
                    }
                }
            }
            assert!((zoom.pixels[y * 16 + x][3] - area as f32 / 1024.).abs() < 0.04);
        }
    }
    assert_eq!(d, before);
    let cropped = render::viewport(&d, Time::new(0, 1).unwrap(), [1., 1.], 8., [8, 8]).unwrap();
    for y in 0..8 {
        for x in 0..8 {
            assert_eq!(cropped.pixels[y * 8 + x], zoom.pixels[(y + 8) * 16 + x + 8]);
        }
    }
}
