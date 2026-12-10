use aetherflow_headless::{
    document::{Document, ProjectItem, Time},
    editor, render, scene3d,
    session::{Command, Session},
    text3d::{self, Extrusion},
};
fn fixture() -> (Document, String) {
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
    let (id, Command::ReplaceDocument { document }) = editor::instance(&doc, "test-text").unwrap()
    else {
        panic!()
    };
    (document, id)
}
#[test]
fn hole_area_depth_and_winding_are_independently_known() {
    for (rule, inner) in [
        ("evenodd", "M25 25H75V75H25Z"),
        ("nonzero", "M25 25V75H75V25Z"),
    ] {
        let svg=format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"100\" height=\"100\"><path fill-rule=\"{rule}\" d=\"M0 0H100V100H0Z {inner}\"/></svg>");
        let geometry = text3d::from_svg(svg.as_bytes(), 20.).unwrap();
        let mut area = 0.;
        for f in &geometry.mesh.1[..geometry.side_start] {
            let p = f.map(|i| geometry.mesh.0[i]);
            if p.iter().all(|p| p[2] == 0.) {
                area += ((p[1][0] - p[0][0]) * (p[2][1] - p[0][1])
                    - (p[1][1] - p[0][1]) * (p[2][0] - p[0][0]))
                    .abs()
                    * 0.5;
            }
        }
        assert!((area - 7500.).abs() < 0.001, "{rule}: {area}");
        assert!(geometry.side_start < geometry.mesh.1.len());
        let volume: f64 = geometry
            .mesh
            .1
            .iter()
            .map(|f| {
                let p = f.map(|i| geometry.mesh.0[i].map(|v| v as f64));
                (p[0][0] * (p[1][1] * p[2][2] - p[1][2] * p[2][1])
                    + p[0][1] * (p[1][2] * p[2][0] - p[1][0] * p[2][2])
                    + p[0][2] * (p[1][0] * p[2][1] - p[1][1] * p[2][0]))
                    / 6.
            })
            .sum();
        assert!(
            (volume - 150000.).abs() < 0.01,
            "{rule}: outward volume {volume}"
        );
        assert!(geometry
            .mesh
            .0
            .iter()
            .all(|v| v.iter().all(|v| v.is_finite()) && (v[2] == 0. || v[2] == -20.)));
    }
    assert!(text3d::from_svg(b"<svg/>", -1.).is_err());
}
#[test]
fn text_extrusion_is_live_undoable_and_portable() {
    let (doc, id) = fixture();
    let mut session = Session::new(doc.clone()).unwrap();
    session
        .apply(
            session.revision(),
            &[Command::TextExtrusion {
                layer: id.clone(),
                value: Some(Extrusion::default()),
            }],
        )
        .unwrap();
    let mut next = session.snapshot().document;
    let layer = next
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap();
    layer.object_transform.as_mut().unwrap().position = [100., 100., 0.];
    let layer = next
        .composition()
        .layers
        .iter()
        .find(|l| l.id == id)
        .unwrap();
    assert_eq!(
        next.assets
            .iter()
            .find(|a| a.id == "test-text")
            .unwrap()
            .kind,
        "text"
    );
    let geometry = text3d::geometry(&next, layer).unwrap();
    assert!(std::sync::Arc::ptr_eq(
        &geometry,
        &text3d::geometry(&next, layer).unwrap()
    ));
    let image = render::at_frame(&next, 0).unwrap();
    assert_eq!(
        image.pixels[150 * 640 + 150],
        image.pixels[0],
        "glyph hole was filled"
    );
    assert!(image.pixels[150 * 640 + 110][0] > 0.2);
    let (cage, _, _) = scene3d::selection_geometry(&next, layer, Time::new(0, 1).unwrap()).unwrap();
    assert_eq!(cage.len(), 8);
    assert!(cage.iter().any(|p| p[2] == -24.));
    let reopened = Document::parse(&next.serialize().unwrap()).unwrap();
    aetherflow_headless::media::purge_caches();
    assert!(render::at_frame(&reopened, 0).unwrap().pixels == image.pixels);
    let mut missing_feature = next.clone();
    missing_feature
        .required_features
        .retain(|f| f != "text-extrusion.v1");
    assert!(missing_feature.validate().is_err());
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, doc);
    session.redo(session.revision()).unwrap();
    assert!(session
        .snapshot()
        .document
        .composition()
        .layers
        .iter()
        .find(|l| l.id == id)
        .unwrap()
        .extrusion
        .is_some());
    // Font fill changes do not replace the text item and update front shading.
    let mut source = aetherflow_headless::text::source(&next, "test-text").unwrap();
    source.color = [255, 0, 0, 255];
    next.extensions
        .get_mut(aetherflow_headless::text::EXT)
        .unwrap()["test-text"] = serde_json::to_value(source).unwrap();
    let red = render::at_frame(&next, 0).unwrap().pixels[150 * 640 + 110];
    assert!(red[0] > 0.2 && red[0] > red[1] * 2.);
}
#[test]
fn extrusion_rejects_unsupported_edits_without_half_applying() {
    let mut session = Session::new(editor::blank()).unwrap();
    let before = session.snapshot();
    assert!(session
        .apply(
            session.revision(),
            &[Command::TextExtrusion {
                layer: before.document.composition().layers[0].id.clone(),
                value: Some(Default::default())
            }]
        )
        .is_err());
    assert_eq!(session.snapshot().document, before.document);
    let (doc, id) = fixture();
    let mut session = Session::new(doc.clone()).unwrap();
    assert!(session
        .apply(
            session.revision(),
            &[Command::TextExtrusion {
                layer: id,
                value: Some(Extrusion {
                    depth: f64::NAN,
                    ..Default::default()
                })
            }]
        )
        .is_err());
    assert_eq!(session.snapshot().document, doc);
}

#[test]
fn cubic_circle_and_empty_text_are_bounded() {
    let svg=br#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><path d="M100 50C100 77.614 77.614 100 50 100C22.386 100 0 77.614 0 50C0 22.386 22.386 0 50 0C77.614 0 100 22.386 100 50Z"/></svg>"#;
    let geometry = text3d::from_svg(svg, 30.).unwrap();
    let area: f64 = geometry.mesh.1[..geometry.side_start]
        .iter()
        .filter_map(|f| {
            let p = f.map(|i| geometry.mesh.0[i]);
            p.iter().all(|p| p[2] == 0.).then(|| {
                ((p[1][0] - p[0][0]) * (p[2][1] - p[0][1])
                    - (p[1][1] - p[0][1]) * (p[2][0] - p[0][0]))
                    .abs() as f64
                    * 0.5
            })
        })
        .sum();
    assert!(
        (area - std::f64::consts::PI * 2500.).abs() / area < 0.005,
        "circle area {area}"
    );
    let empty = text3d::from_svg(
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="20"/>"#,
        10.,
    )
    .unwrap();
    assert!(empty.mesh.1.is_empty());
}

#[test]
fn four_samples_resolve_known_half_covered_edge_and_persist() {
    let (doc, id) = fixture();
    let mut doc = text3d::set(&doc, &id, Some(Default::default())).unwrap();
    doc.composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap()
        .object_transform
        .as_mut()
        .unwrap()
        .position = [100.5, 100., 0.];
    let before = doc.clone();
    let mut session = Session::new(doc).unwrap();
    session
        .apply(session.revision(), &[Command::SceneSamples { samples: 4 }])
        .unwrap();
    let doc = session.snapshot().document;
    let c = doc.composition();
    let layer = c.layers.iter().find(|l| l.id == id).unwrap();
    let mut pixels = vec![[0.; 4]; c.width as usize * c.height as usize];
    scene3d::composite_cpu(&doc, &[layer], Time::new(0, 1).unwrap(), &mut pixels, 0).unwrap();
    assert_eq!(
        pixels[150 * 640 + 100][3],
        0.5,
        "two quarter-pixel samples should be covered"
    );
    assert_eq!(pixels[150 * 640 + 101][3], 1.);
    assert_eq!(pixels[150 * 640 + 99][3], 0.);
    let old = before
        .composition()
        .layers
        .iter()
        .find(|l| l.id == id)
        .unwrap();
    let mut hard = vec![[0.; 4]; pixels.len()];
    scene3d::composite_cpu(&before, &[old], Time::new(0, 1).unwrap(), &mut hard, 0).unwrap();
    assert_eq!(hard[150 * 640 + 100][3], 1.);
    let restored = Document::parse(&doc.serialize().unwrap()).unwrap();
    assert_eq!(restored.composition().scene_samples, 4);
    let mut invalid = doc.clone();
    invalid
        .required_features
        .retain(|f| f != "scene-antialias.v1");
    assert!(invalid.validate().is_err());
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, before);
    assert!(session
        .apply(session.revision(), &[Command::SceneSamples { samples: 32 }])
        .is_err());
    assert_eq!(session.snapshot().document, before);
}

#[test]
fn sixteen_samples_resolve_known_quarter_edge_and_persist() {
    let (doc, id) = fixture();
    let mut doc = text3d::set(&doc, &id, Some(Default::default())).unwrap();
    doc.composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap()
        .object_transform
        .as_mut()
        .unwrap()
        .position = [100.3, 100., 0.];
    let before = doc.clone();
    let mut session = Session::new(doc).unwrap();
    session
        .apply(session.revision(), &[Command::SceneSamples { samples: 16 }])
        .unwrap();
    let doc = session.snapshot().document;
    let c = doc.composition();
    let layer = c.layers.iter().find(|l| l.id == id).unwrap();
    let mut pixels = vec![[0.; 4]; c.width as usize * c.height as usize];
    scene3d::composite_cpu(&doc, &[layer], Time::new(0, 1).unwrap(), &mut pixels, 0).unwrap();
    assert_eq!(
        pixels[150 * 640 + 100][3],
        0.75,
        "twelve of sixteen independently placed samples should be covered"
    );
    assert_eq!(pixels[150 * 640 + 101][3], 1.);
    assert_eq!(pixels[150 * 640 + 99][3], 0.);
    let old = before
        .composition()
        .layers
        .iter()
        .find(|l| l.id == id)
        .unwrap();
    let mut hard = vec![[0.; 4]; pixels.len()];
    scene3d::composite_cpu(&before, &[old], Time::new(0, 1).unwrap(), &mut hard, 0).unwrap();
    assert_eq!(hard[150 * 640 + 100][3], 1.);
    let restored = Document::parse(&doc.serialize().unwrap()).unwrap();
    assert_eq!(restored.composition().scene_samples, 16);
    let mut invalid = doc.clone();
    invalid
        .required_features
        .retain(|f| f != "scene-quality.v1");
    assert!(invalid.validate().is_err());
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, before);
    assert!(session
        .apply(session.revision(), &[Command::SceneSamples { samples: 32 }])
        .is_err());
    assert_eq!(session.snapshot().document, before);
}

#[test]
fn sixty_four_samples_persist_and_require_quality_feature() {
    let (doc, id) = fixture();
    let mut doc = text3d::set(&doc, &id, Some(Default::default())).unwrap();
    doc.composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap()
        .object_transform
        .as_mut()
        .unwrap()
        .position = [100.3, 100., 0.];
    let mut session = Session::new(doc).unwrap();
    session
        .apply(session.revision(), &[Command::SceneSamples { samples: 64 }])
        .unwrap();
    let changed = session.snapshot().document;
    assert_eq!(changed.composition().scene_samples, 64);
    assert_eq!(
        Document::parse(&changed.serialize().unwrap())
            .unwrap()
            .composition()
            .scene_samples,
        64
    );
    let c = changed.composition();
    let layer = c.layers.iter().find(|l| l.id == id).unwrap();
    let mut pixels = vec![[0.; 4]; c.width as usize * c.height as usize];
    scene3d::composite_cpu(&changed, &[layer], Time::new(0, 1).unwrap(), &mut pixels, 0).unwrap();
    assert_eq!(
        pixels[150 * 640 + 100][3],
        0.75,
        "the 8×8 grid should preserve the known fractional edge coverage"
    );
    assert_eq!(pixels[150 * 640 + 101][3], 1.);
    assert_eq!(pixels[150 * 640 + 99][3], 0.);
    let mut missing = changed.clone();
    missing
        .required_features
        .retain(|feature| feature != "scene-quality.v1");
    assert!(missing.validate().is_err());
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document.composition().scene_samples, 1);
}

#[test]
fn bevel_preserves_counter_area_volume_and_face_regions() {
    use text3d::{Bevel, Region};
    let svg = std::fs::read("examples/text3d/counter.svg").unwrap();
    let settings = Extrusion {
        depth: 20.,
        bevel: Some(Bevel {
            width: 5.,
            depth: 2.,
            segments: 1,
            ..Default::default()
        }),
        ..Default::default()
    };
    let g = text3d::from_svg_settings(&svg, &settings).unwrap();
    assert_eq!(g.regions.len(), g.mesh.1.len());
    for region in [Region::Front, Region::Back, Region::Side, Region::Bevel] {
        assert!(g.regions.contains(&region));
    }
    let mut area = 0.;
    let mut volume = 0.;
    for (f, region) in g.mesh.1.iter().zip(&g.regions) {
        let p = f.map(|i| g.mesh.0[i].map(f64::from));
        if *region == Region::Front {
            area += ((p[1][0] - p[0][0]) * (p[2][1] - p[0][1])
                - (p[1][1] - p[0][1]) * (p[2][0] - p[0][0]))
                .abs()
                * 0.5;
        }
        volume += (p[0][0] * (p[1][1] * p[2][2] - p[1][2] * p[2][1])
            + p[0][1] * (p[1][2] * p[2][0] - p[1][0] * p[2][2])
            + p[0][2] * (p[1][0] * p[2][1] - p[1][1] * p[2][0]))
            / 6.;
    }
    // 90² outer cap minus 60² hole. Middle 7500*16 plus two 6000*2 bevels.
    assert!((area - 4500.).abs() < 0.001, "{area}");
    assert!((volume - 144000.).abs() < 0.01, "{volume}");
    let mut bad = settings.clone();
    bad.bevel.as_mut().unwrap().width = 14.;
    assert!(text3d::from_svg_settings(&svg, &bad).is_err());
    bad = settings.clone();
    bad.bevel.as_mut().unwrap().controls = [[0.8, 0.], [0.2, 1.]];
    assert!(text3d::from_svg_settings(&svg, &bad).is_err());
    let mut curved = settings;
    let b = curved.bevel.as_mut().unwrap();
    b.segments = 8;
    b.controls = [[0., 0.55], [0.45, 1.]];
    let curved = text3d::from_svg_settings(&svg, &curved).unwrap();
    assert!(curved.mesh.1.len() > g.mesh.1.len());
    assert!(curved.mesh.0.iter().flatten().all(|v| v.is_finite()));
}

#[test]
fn bevel_and_shared_material_edits_persist_and_undo() {
    use text3d::{
        materials::{Material, EXT},
        Bevel,
    };
    let (doc, id) = fixture();
    let mut session = Session::new(doc.clone()).unwrap();
    let red = Material {
        name: "Shared red".into(),
        surface: aetherflow_headless::lighting::Surface {
            color: [1., 0., 0.],
            ..Default::default()
        },
    };
    let settings = Extrusion {
        bevel: Some(Bevel {
            width: 2.,
            depth: 2.,
            ..Default::default()
        }),
        materials: [Some("red".into()), None, None, Some("red".into())],
        ..Default::default()
    };
    session
        .apply(
            session.revision(),
            &[
                Command::TextMaterial {
                    id: "red".into(),
                    value: Some(red.clone()),
                },
                Command::TextExtrusion {
                    layer: id.clone(),
                    value: Some(settings.clone()),
                },
            ],
        )
        .unwrap();
    let saved = session.snapshot().document;
    let layer = saved
        .composition()
        .layers
        .iter()
        .find(|l| l.id == id)
        .unwrap();
    let geometry = text3d::geometry(&saved, layer).unwrap();
    let a = render::at_frame(&saved, 0).unwrap();
    let reopened = Document::parse(&saved.serialize().unwrap()).unwrap();
    text3d::purge();
    assert_eq!(a.pixels, render::at_frame(&reopened, 0).unwrap().pixels);
    assert_eq!(
        text3d::surfaces(&saved, layer).0[0],
        text3d::surfaces(&saved, layer).0[3]
    );
    let mut blue = red;
    blue.surface.color = [0., 0., 1.];
    session
        .apply(
            session.revision(),
            &[Command::TextMaterial {
                id: "red".into(),
                value: Some(blue),
            }],
        )
        .unwrap();
    assert_ne!(
        render::at_frame(&session.snapshot().document, 0)
            .unwrap()
            .pixels,
        a.pixels
    );
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, saved);
    assert!(session
        .apply(
            session.revision(),
            &[Command::TextMaterial {
                id: "red".into(),
                value: None
            }]
        )
        .is_err());
    assert_eq!(session.snapshot().document, saved);
    let mut changed = settings;
    changed.bevel.as_mut().unwrap().controls = [[0., 0.55], [0.45, 1.]];
    session
        .apply(
            session.revision(),
            &[Command::TextExtrusion {
                layer: id.clone(),
                value: Some(changed),
            }],
        )
        .unwrap();
    let new = session.snapshot().document;
    let l = new
        .composition()
        .layers
        .iter()
        .find(|l| l.id == id)
        .unwrap();
    assert_ne!(text3d::geometry(&new, l).unwrap().mesh.0, geometry.mesh.0);
    assert!(new.extensions.contains_key(EXT));
    session.undo(session.revision()).unwrap();
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, doc);
}
