use aetherflow_headless::{
    editor,
    environment::{self, Environment},
    lighting,
    session::{Command, Session},
    storage,
};
#[test]
fn uniform_hdr_and_linear_direction_have_known_diffuse_integrals() {
    let uniform = environment::project(|_, _| [4., 2., 1.], 0.);
    for n in [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]] {
        let rgb = environment::evaluate(&uniform, n, n);
        for (v, expected) in rgb.into_iter().zip([4., 2., 1.]) {
            assert!((v - expected).abs() < 0.004, "{v} versus {expected}");
        }
    }
    let source = |u: f64, v: f64| {
        let z = (v * std::f64::consts::PI).sin() * ((u - 0.5) * std::f64::consts::TAU).cos();
        [1. + 0.5 * z; 3]
    };
    let forward = environment::project(source, 0.);
    let rotated = environment::project(source, 90.);
    for (n, expected) in [
        ([0., 0., 1.], 4. / 3.),
        ([0., 0., -1.], 2. / 3.),
        ([1., 0., 0.], 1.),
    ] {
        assert!((environment::evaluate(&forward, n, n)[0] - expected).abs() < 0.002);
    }
    assert!(
        (environment::evaluate(&rotated, [1., 0., 0.], [1., 0., 0.])[0] - 4. / 3.).abs() < 0.002
    );
    assert!(environment::evaluate(&uniform, [0.; 3], [0.; 3])
        .iter()
        .all(|v| v.is_finite()));
}
#[test]
fn environment_binding_roundtrips_and_rejects_missing_sources_atomically() {
    let (mut doc, id) = aetherflow_headless::primitives::add(&editor::blank(), "sphere").unwrap();
    let mut image = doc.assets[0].clone();
    image.id = "environment".into();
    image.kind = "image".into();
    image.primitive = None;
    image.path = Some(
        std::fs::canonicalize("examples/mesh-texture/chart.png")
            .unwrap()
            .display()
            .to_string(),
    );
    image.size = [2., 2.];
    doc.assets.push(image);
    editor::feature(&mut doc, "media-sources.v1");
    let mut session = Session::new(doc.clone()).unwrap();
    let mut light = lighting::light(&doc);
    light.environment = Some(Environment {
        source: "environment".into(),
        reflections: 0.75,
        intensity: 2.,
        rotation: 30.,
    });
    session
        .apply(
            session.revision(),
            &[Command::Material {
                layer: id.clone(),
                surface: lighting::Surface::default(),
                light: light.clone(),
            }],
        )
        .unwrap();
    let saved = session.snapshot().document;
    assert_eq!(
        storage::parse_project(&saved.serialize().unwrap()).unwrap(),
        saved
    );
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, doc);
    session.redo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, saved);
    light.environment.as_mut().unwrap().source = "missing".into();
    assert!(session
        .apply(
            session.revision(),
            &[Command::Material {
                layer: id,
                surface: lighting::Surface::default(),
                light
            }]
        )
        .is_err());
    assert_eq!(session.snapshot().document, saved);
    let a = environment::load(&saved).unwrap();
    aetherflow_headless::media::purge_caches();
    assert_eq!(a, environment::load(&saved).unwrap());
}

#[test]
fn reflection_radiance_orientation_seams_and_roughness() {
    use environment::ReflectionMap;
    let uniform = ReflectionMap::new(|_, _| [4., 2., 1.], 0., 2.).unwrap();
    assert_eq!(uniform.pixels.len(), 43691);
    for roughness in [0., 0.1, 0.5, 1.] {
        for n in [[0., 0., 1.], [0., 0., -1.], [0., 1., 0.], [1., 0., 0.]] {
            let rgb = uniform.evaluate(n, n, roughness);
            for (a, b) in rgb.into_iter().zip([8., 4., 2.]) {
                assert!((a - b).abs() < 1e-5);
            }
        }
    }
    // Analytic longitude fixture independent of the lookup implementation.
    let pattern = |u: f64, _: f64| [1. + 0.5 * ((u - 0.5) * std::f64::consts::TAU).cos(); 3];
    let map = ReflectionMap::new(pattern, 0., 1.).unwrap();
    assert!((map.evaluate([0., 0., 1.], [0., 0., 1.], 0.)[0] - 1.5).abs() < 0.001);
    assert!((map.evaluate([0., 0., -1.], [0., 0., -1.], 0.)[0] - 0.5).abs() < 0.001);
    assert!((map.evaluate([0., 0., 1.], [0., 0., 1.], 1.)[0] - 1.).abs() < 0.001);
    let rotated = ReflectionMap::new(pattern, 90., 1.).unwrap();
    assert!((rotated.evaluate([1., 0., 0.], [1., 0., 0.], 0.)[0] - 1.5).abs() < 0.001);
    let a = map.evaluate([0., 0., -1.], [0.000001, 0., -1.], 0.);
    let b = map.evaluate([0., 0., -1.], [-0.000001, 0., -1.], 0.);
    assert!((a[0] - b[0]).abs() < 1e-5);
}

#[test]
fn reflection_legacy_and_invalid_data() {
    let legacy: Environment =
        serde_json::from_str(r#"{"source":"image","intensity":1,"rotation":0}"#).unwrap();
    assert_eq!(legacy.reflections, 0.);
    assert!(serde_json::to_value(legacy)
        .unwrap()
        .get("reflections")
        .is_none());
    assert!(environment::ReflectionMap::new(|_, _| [f64::NAN; 3], 0., 1.).is_err());
    assert!(environment::ReflectionMap::new(|_, _| [1.; 3], f64::INFINITY, 1.).is_err());
}
