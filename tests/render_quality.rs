use aetherflow_headless::{
    lighting::Surface,
    pbr,
    scene_lights::{self, Kind, Resolved, Source},
};
#[test]
fn ggx_normal_incidence_matches_closed_form() {
    let axis = [0., 0., 1.];
    let mut surface = Surface {
        roughness: 1.,
        ..Default::default()
    };
    let dielectric = pbr::direct(&surface, [1.; 3], axis, axis, axis);
    for value in dielectric {
        assert!((value - 0.97 / std::f64::consts::PI).abs() < 1e-12);
    }
    surface.metallic = 1.;
    let color = [0.8, 0.3, 0.1];
    let metal = pbr::direct(&surface, color, axis, axis, axis);
    for i in 0..3 {
        assert!((metal[i] - color[i] / (4. * std::f64::consts::PI)).abs() < 1e-12);
    }
}
#[test]
fn ggx_extremes_are_finite_and_backfaces_dark() {
    for roughness in [0., 0.08, 0.5, 1.] {
        for metallic in [0., 1.] {
            for ior in [1., 1.5, 3.] {
                let s = Surface {
                    roughness,
                    metallic,
                    ior,
                    ..Default::default()
                };
                for v in [[0., 0., 1.], [1., 0., 1e-10], [0.; 3]] {
                    assert!(pbr::direct(&s, [1.; 3], [0., 0., 1.], v, [0., 0., 1.])
                        .iter()
                        .all(|v| v.is_finite() && *v >= 0.));
                }
                assert_eq!(
                    pbr::direct(&s, [1.; 3], [0., 0., 1.], [0., 0., 1.], [0., 0., -1.]),
                    [0.; 3]
                );
            }
        }
    }
}
#[test]
fn shadow_disc_is_deterministic_fractional_and_bounded() {
    // Independent geometric half-plane: x <= 0 at z=5 blocks half the light disc.
    let blocker = [
        [[-100., -100., 5.], [0., -100., 5.], [0., 100., 5.]],
        [[-100., -100., 5.], [0., 100., 5.], [-100., 100., 5.]],
    ];
    for kind in [Kind::Point, Kind::Directional] {
        let light = Resolved {
        area: None,
        barn_doors:None,
            emission: [0., 0., -1.],
            vector: [0., 0., 10.],
            source: Source {
                kind,
                shadows: true,
                softness: 5.,
                shadow_samples: 16,
                ..Default::default()
            },
        };
        let visibility = scene_lights::visibility(&light, [0.; 3], &blocker);
        assert!(visibility > 0. && visibility < 1., "{visibility}");
        assert_eq!(
            visibility,
            scene_lights::visibility(&light, [0.; 3], &blocker)
        );
        assert_eq!(scene_lights::visibility(&light, [0.; 3], &[]), 1.);
        let mut hard = light.clone();
        hard.source.softness = 0.;
        assert_eq!(scene_lights::visibility(&hard, [0.; 3], &blocker), 0.);
    }
}

#[test]
fn rendering_settings_commit_atomically_persist_and_undo() {
    use aetherflow_headless::{
        document::Document,
        editor, lighting,
        session::{Command, Session},
    };
    let (doc, id) = scene_lights::create(&editor::blank(), Kind::Point).unwrap();
    let mut session = Session::new(doc.clone()).unwrap();
    session
        .apply(
            session.revision(),
            &[
                Command::LightSettings {
                    layer: id.clone(),
                    value: Source {
                        kind: Kind::Point,
                        shadows: true,
                        softness: 20.,
                        shadow_samples: 16,
                        ..Default::default()
                    },
                },
                Command::Material {
                    layer: id,
                    surface: Surface {
                        model: lighting::Model::MetallicRoughness,
                        metallic: 0.7,
                        ..Default::default()
                    },
                    light: lighting::Light::default(),
                },
                Command::SceneSamples { samples: 16 },
            ],
        )
        .unwrap();
    let changed = session.snapshot().document;
    assert_eq!(
        Document::parse(&changed.serialize().unwrap()).unwrap(),
        changed
    );
    for feature in ["pbr-materials.v1", "soft-shadows.v1", "scene-quality.v1"] {
        let mut missing = changed.clone();
        missing.required_features.retain(|f| f != feature);
        assert!(missing.validate().is_err(), "{feature}");
    }
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, doc);
    session.redo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, changed);
}

#[test]
fn soft_shadow_origin_bias_rejects_surface_acne() {
    let surface = [[[-100., -100., 0.], [100., -100., 0.], [0., 100., 0.]]];
    let light = Resolved {
        area: None,
        barn_doors:None,
        emission: [0., 0., -1.],
        vector: [20., 0., 1.],
        source: Source {
            kind: Kind::Point,
            shadows: true,
            softness: 5.,
            shadow_samples: 16,
            ..Default::default()
        },
    };
    for z in [-0.0001, 0., 0.0001] {
        assert_eq!(scene_lights::visibility(&light, [0., 0., z], &surface), 1.);
    }
}
