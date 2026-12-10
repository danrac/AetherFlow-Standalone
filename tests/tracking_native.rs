use aetherflow_headless::{
    document::{Document, ProjectItem},
    editor, media, render,
    session::{Command, Session},
    tracking,
};
use std::{path::Path, sync::atomic::AtomicBool};
#[test]
#[ignore = "requires generated plate.mov and native media helper beside this test binary"]
fn decoded_plate_tracking_bake_corrections_and_keyed_export() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let path = root.join("out/tracking-keyer-demo/plate.mov");
    assert!(path.is_file());
    let mut d = editor::blank();
    d.composition_mut().width = 384;
    d.composition_mut().height = 256;
    let l = &mut d.composition_mut().layers[0];
    l.name = "Tracked plate".into();
    l.position = [0., 0.];
    l.size = [192., 128.];
    l.transform.scale = [2., 2.];
    l.tracks.clear();
    l.source = Some("plate-source".into());
    l.effects = vec![aetherflow_headless::effects::default_effect("chroma_key")];
    let id = l.id.clone();
    d.assets.push(ProjectItem {
        primitive: None,
        path_geometry: None,
        id: "plate-source".into(),
        name: "Synthetic plate".into(),
        kind: "video".into(),
        size: [192., 128.],
        path: Some(path.display().to_string()),
        duration: Some(1.),
        shape: None,
        color_linear: [1.; 4],
    });
    for f in [
        "project-items.v1",
        "media-sources.v1",
        "color-effects.v1",
        "image-effects.v1",
        "transform-2d.v1",
    ] {
        editor::feature(&mut d, f);
    }
    let mut target = editor::blank().composition().layers[0].clone();
    target.id = "attachment".into();
    target.name = "Tracked attachment".into();
    target.position = [160., 128.];
    target.size = [8., 8.];
    target.color_linear = [1., 1., 0., 1.];
    target.tracks.clear();
    d.composition_mut().layer_order.push(target.id.clone());
    d.composition_mut().layers.push(target);
    d.validate().unwrap();
    let mut t = tracking::new(&d, &id, 0, 0).unwrap();
    t.first = 0;
    t.last = 23;
    t.points[0].center = [64., 64.];
    t.points[0].feature_radius = 9.;
    t.points[0].search_radius = 30.;
    let mut second = t.points[0].clone();
    second.id = "point-2".into();
    second.name = "Point 2".into();
    second.center = [74., 64.];
    t.points.push(second);
    let cancel = AtomicBool::new(false);
    let t = tracking::analyze(&d, &t, 0, 23, &cancel, |_| {}).unwrap();
    let mut errors = vec![];
    for (point, p) in t.points.iter().enumerate() {
        assert_eq!(p.samples.len(), 24);
        for s in &p.samples {
            assert!(s.valid, "frame {}: {}", s.frame, s.reason);
            assert!((s.source.pts.seconds() - s.frame as f64 / 24.).abs() < 1e-8);
            let x = 64. + point as f64 * 10. + s.frame as f64 * 0.6;
            let y = 64. + s.frame as f64 * 0.35;
            errors.push((s.center[0] - x).hypot(s.center[1] - y));
        }
    }
    errors.sort_by(f64::total_cmp);
    assert!(errors[24] <= 0.5);
    assert!(errors[46] <= 1.);
    eprintln!(
        "decoded ProRes: coverage 48/48 median={} p95={} source px",
        errors[24], errors[46]
    );
    let backwards = tracking::analyze(&d, &t, 10, 0, &cancel, |_| {}).unwrap();
    assert!(backwards.points.iter().all(|p| p
        .samples
        .iter()
        .filter(|s| s.frame <= 10)
        .all(|s| s.valid)));
    assert!(
        !backwards.points[0]
            .samples
            .iter()
            .find(|s| s.frame == 10)
            .unwrap()
            .manual,
        "An automatic result used as a new seed stays automatic"
    );
    tracking::store(&mut d, std::slice::from_ref(&t)).unwrap();
    let keyed = tracking::bake(&d, &t.id, Some("attachment"), true, true, false).unwrap();
    assert!(tracking::bake(&keyed, &t.id, Some("attachment"), true, true, false).unwrap() == keyed);
    assert_eq!(
        tracking::read(&Document::parse(&keyed.serialize().unwrap()).unwrap()),
        tracking::read(&keyed)
    );
    let mut wrapped = t.clone();
    wrapped.last = 2;
    for point in &mut wrapped.points {
        for sample in &mut point.samples {
            sample.center = [64., 64.];
        }
    }
    for sample in &mut wrapped.points[1].samples {
        let angle: f64 = match sample.frame {
            0 => 0.,
            1 => 170.,
            _ => 190.,
        };
        sample.center = [
            64. + 20. * angle.to_radians().cos(),
            64. + 20. * angle.to_radians().sin(),
        ];
    }
    let mut wrapped_doc = d.clone();
    tracking::store(&mut wrapped_doc, &[wrapped]).unwrap();
    let wrapped_bake =
        tracking::bake(&wrapped_doc, &t.id, Some("attachment"), true, false, false).unwrap();
    let rotation = wrapped_bake
        .composition()
        .layers
        .iter()
        .find(|l| l.id == "attachment")
        .unwrap()
        .tracks
        .iter()
        .find(|tr| tr.property == "rotation")
        .unwrap();
    assert!((rotation.keys[2].value.as_f64().unwrap() - 190.).abs() < 1e-6);
    let parented = aetherflow_headless::parenting::assign(
        &d,
        "attachment",
        Some(&id),
        aetherflow_headless::document::Time::new(0, 1).unwrap(),
    )
    .unwrap();
    let parented_bake =
        tracking::bake(&parented, &t.id, Some("attachment"), true, true, false).unwrap();
    let target = parented_bake
        .composition()
        .layers
        .iter()
        .find(|l| l.id == "attachment")
        .unwrap();
    let world = aetherflow_headless::parenting::world(
        &parented_bake,
        target,
        aetherflow_headless::document::Time::new(12, 24).unwrap(),
    )
    .unwrap();
    assert!((world[4] - 174.4).hypot(world[5] - 136.4) < 1.);
    let mut stretched = d.clone();
    stretched
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap()
        .transform
        .scale = [2., 1.];
    assert!(tracking::bake(&stretched, &t.id, Some("attachment"), true, true, false).is_err());
    let mut one = t.clone();
    one.points.truncate(1);
    let mut one_doc = d.clone();
    tracking::store(&mut one_doc, std::slice::from_ref(&one)).unwrap();
    let helper = tracking::bake(&one_doc, &t.id, None, false, false, false).unwrap();
    let helper_id = tracking::read(&helper)[0]
        .binding
        .as_ref()
        .unwrap()
        .target
        .clone();
    assert!(
        !helper
            .composition()
            .layers
            .iter()
            .find(|l| l.id == helper_id)
            .unwrap()
            .visible
    );
    let mut manually_edited = keyed.clone();
    let l = manually_edited
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == "attachment")
        .unwrap();
    l.tracks
        .iter_mut()
        .find(|tr| tr.property == "positionX")
        .unwrap()
        .keys[5]
        .value = serde_json::json!(123.);
    assert!(tracking::bake(
        &manually_edited,
        &t.id,
        Some("attachment"),
        true,
        true,
        false
    )
    .is_err());
    let mut changed_clock = d.clone();
    changed_clock.composition_mut().fps = aetherflow_headless::document::Time::new(30, 1).unwrap();
    assert!(tracking::validate_source(&changed_clock, &t).is_err());
    media::purge_caches();
    assert_eq!(tracking::read(&keyed)[0].points[0].samples.len(), 24);
    let mut s = Session::new(d.clone()).unwrap();
    s.apply(
        0,
        &[Command::ReplaceDocument {
            document: keyed.clone(),
        }],
    )
    .unwrap();
    s.undo(1).unwrap();
    assert_eq!(s.snapshot().document, d);
    let mut correction = t.clone();
    correction.points[0].anchors.push(tracking::Anchor {
        frame: 20,
        center: [76., 71.],
        offset: [0., 0.],
    });
    let before = correction.points[0]
        .samples
        .iter()
        .find(|s| s.frame == 20)
        .unwrap()
        .clone();
    let corrected = tracking::analyze(&d, &correction, 6, 12, &cancel, |_| {}).unwrap();
    assert_eq!(corrected.points[0].anchors, correction.points[0].anchors);
    assert_eq!(
        *corrected.points[0]
            .samples
            .iter()
            .find(|s| s.frame == 20)
            .unwrap(),
        before
    );
    assert!(tracking::analyze(&d, &t, 0, 23, &AtomicBool::new(true), |_| {}).is_err());
    let frame = render::at_frame(&keyed, 12).unwrap();
    assert!(frame.pixels[0][3] < 1e-6);
    assert!(frame.pixels[(136 * 384 + 144) as usize][3] > 0.9);
    let mut demo = keyed.clone();
    let mut background = editor::blank().composition().layers[0].clone();
    background.id = "replacement-background".into();
    background.name = "Replacement background".into();
    background.position = [0., 0.];
    background.size = [384., 256.];
    background.tracks.clear();
    background.color_linear = [0.08, 0.025, 0.22, 1.];
    demo.composition_mut()
        .layer_order
        .insert(0, background.id.clone());
    demo.composition_mut().layers.push(background);
    demo.validate().unwrap();
    let composited = render::at_frame(&demo, 12).unwrap();
    assert!((composited.pixels[0][0] - 0.08).abs() < 1e-5);
    assert!((composited.pixels[0][3] - 1.).abs() < 1e-6);
    let output = root.join("out/tracking-keyer-demo/Tracking and Keying.aetherflow.json");
    std::fs::write(&output, demo.serialize().unwrap()).unwrap();
    std::fs::write(
        root.join("out/tracking-keyer-demo/demo-frame.png"),
        render::png_bytes(&composited).unwrap(),
    )
    .unwrap();
    std::fs::write(
        root.join("out/tracking-keyer-demo/keyed-frame.png"),
        render::png_bytes(&frame).unwrap(),
    )
    .unwrap();
}
