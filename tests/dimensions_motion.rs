use aetherflow_headless::{
    document::{Document, Time},
    editor, evaluate, render,
    session::Session,
};
fn doc() -> Document {
    let mut d = editor::blank();
    let c = d.composition_mut();
    c.width = 64;
    c.height = 16;
    c.fps = Time::new(24, 1).unwrap();
    c.layers.truncate(1);
    c.layer_order = vec![c.layers[0].id.clone()];
    let l = &mut c.layers[0];
    l.source = None;
    l.size = [4., 4.];
    l.position = [0., 4.];
    l.color_linear = [1., 0., 0., 1.];
    l.opacity = 1.;
    l.tracks.clear();
    d
}
#[test]
fn independent_axes_key_remove_save_undo() {
    let mut s = Session::new(doc()).unwrap();
    for (t, x) in [(0, 0.), (1, 48.)] {
        let l = s.snapshot().document.composition().layers[0].clone();
        s.apply(
            s.revision(),
            &[editor::property(
                &l,
                "positionX",
                x.into(),
                Time::new(t, 1).unwrap(),
                true,
            )],
        )
        .unwrap();
    }
    let d = s.snapshot().document;
    let l = &d.composition().layers[0];
    assert_eq!(
        evaluate::layer_values(l, Time::new(1, 2).unwrap())
            .unwrap()
            .0,
        [24., 4.]
    );
    assert_eq!(
        Document::parse(&serde_json::to_vec(&d).unwrap()).unwrap(),
        d
    );
    let cmds = editor::toggle_key(l, "positionX", Time::new(1, 1).unwrap()).unwrap();
    s.apply(s.revision(), &cmds).unwrap();
    let l = s.snapshot().document.composition().layers[0].clone();
    s.apply(
        s.revision(),
        &editor::toggle_key(&l, "positionX", Time::new(0, 1).unwrap()).unwrap(),
    )
    .unwrap();
    assert!(s.snapshot().document.composition().layers[0]
        .tracks
        .is_empty());
    s.undo(s.revision()).unwrap();
    assert_eq!(
        s.snapshot().document.composition().layers[0].tracks.len(),
        1
    );
}
#[test]
fn motion_blur_is_opt_in_and_rejects_outside_composition() {
    let mut d = doc();
    let mut s = Session::new(d.clone()).unwrap();
    for (t, x) in [(0, 0.), (1, 48.)] {
        let l = s.snapshot().document.composition().layers[0].clone();
        s.apply(
            s.revision(),
            &[editor::property(
                &l,
                "positionX",
                x.into(),
                Time::new(t, 1).unwrap(),
                true,
            )],
        )
        .unwrap();
    }
    d = s.snapshot().document;
    let sharp = render::at_frame(&d, 12).unwrap();
    editor::feature(&mut d, "motion-blur.v1");
    d.composition_mut().motion_blur.enabled = true;
    d.composition_mut().motion_blur.shutter_angle = 360.;
    d.composition_mut().motion_blur.samples = 8;
    assert_eq!(sharp.pixels, render::at_frame(&d, 12).unwrap().pixels);
    d.composition_mut().layers[0].motion_blur = true;
    let blurred = render::at_frame(&d, 12).unwrap();
    assert_ne!(sharp.pixels, blurred.pixels);
    let sum = |p: &Vec<[f32; 4]>| p.iter().map(|p| p[3]).sum::<f32>();
    assert!((sum(&sharp.pixels) - sum(&blurred.pixels)).abs() < 0.05);
    assert!(render::at_time(&d, d.composition().duration).is_err());
    assert!(render::at_frame(&d, -1).is_err());
    d.composition_mut().motion_blur.enabled = false;
    assert_eq!(sharp.pixels, render::at_frame(&d, 12).unwrap().pixels);
}
#[test]
fn tint_curve_order_and_alpha_are_deterministic() {
    use aetherflow_headless::effects;
    let mut tint = effects::default_effect("tint");
    tint.params.insert("whiteG".into(), 0.);
    tint.params.insert("whiteB".into(), 0.);
    let mut c = [1., 1., 1., 0.25];
    evaluate::effects(&mut c, &[tint.clone()]);
    assert_eq!(c, [1., 0., 0., 0.25]);
    let mut curve = effects::default_effect("curves");
    for x in [0., 0.125, 0.5, 0.9, 1.] {
        assert!((effects::curve(&curve, x) - x).abs() < 1e-12);
    }
    curve.params.insert("white".into(), 0.);
    let mut a = [1., 1., 1., 0.25];
    let mut b = a;
    evaluate::effects(&mut a, &[tint.clone(), curve.clone()]);
    evaluate::effects(&mut b, &[curve, tint]);
    assert_eq!(a[3], 0.25);
    assert_eq!(b[3], 0.25);
}
