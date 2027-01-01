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
        graph: None,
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

#[test]
fn named_mapped_diffuse_stays_mesh_only_and_requires_its_feature(){
    use aetherflow_headless::{lighting,media,primitives};
    use text3d::materials::{self,Material,MAPPED_DIFFUSE_FEATURE};
    let (mut doc,text)=fixture();
    let dir=std::env::temp_dir().join(format!("afs-mapped-diffuse-{}",uuid::Uuid::new_v4().simple()));
    std::fs::create_dir(&dir).unwrap();
    let png=dir.join("base.png");
    image::RgbImage::from_pixel(2,2,image::Rgb([120,35,230])).save(&png).unwrap();
    let asset=media::import(&png,&dir,"diffuse-test-image".into()).unwrap();
    let image_id=asset.id.clone();doc.assets.push(asset);
    let mut surface=lighting::Surface{
        color:[0.8,0.5,0.9],specular:0.,roughness:1.,
        texture:Some(image_id.clone()),..Default::default()
    };
    surface.mapping.address=aetherflow_headless::mesh_texture::Address::Repeat;
    let material=Material{name:"Diffuse Test".into(),surface:surface.clone(),graph:None};
    let doc=materials::set(&doc,"diffuse-test",Some(material.clone())).unwrap();
    assert!(doc.required_features.iter().any(|f|f==MAPPED_DIFFUSE_FEATURE));
    let mut missing=doc.clone();missing.required_features.retain(|f|f!=MAPPED_DIFFUSE_FEATURE);
    assert!(missing.validate().is_err());
    let mut missing=doc.clone();missing.required_features.retain(|f|f!="mesh-textures.v1");
    assert!(missing.validate().is_err());
    let (doc,mesh)=primitives::add(&doc,"cube").unwrap();
    let assigned=materials::assign(&doc,&[mesh.clone()],None,"diffuse-test").unwrap();
    let effective=lighting::surface(&assigned,&mesh).unwrap();
    assert_eq!(effective.model,lighting::Model::Conventional);
    assert_eq!(effective.texture.as_deref(),Some(image_id.as_str()));
    assert_eq!(effective.color,surface.color);assert_eq!(effective.specular,0.);
    assert_eq!(Document::parse(&assigned.serialize().unwrap()).unwrap(),assigned);
    // Reject both UI material assignment and direct authored text face slots.
    let text_doc=text3d::set(&assigned,&text,Some(Extrusion::default())).unwrap();
    assert!(materials::assign(&text_doc,&[text.clone()],None,"diffuse-test").is_err());
    assert!(text3d::set(&text_doc,&text,Some(Extrusion{
        materials:[Some("diffuse-test".into()),None,None,None],..Default::default()
    })).is_err());
    let mut specular=material.clone();specular.surface.specular=0.2;
    assert!(materials::set(&assigned,"diffuse-specular",Some(specular)).is_err());
    let mut data=material;data.surface.maps.roughness=Some(image_id);
    assert!(materials::set(&assigned,"diffuse-data",Some(data)).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn mapped_text_regions_render_gpu_and_reopen() {
    use aetherflow_headless::{export, lighting, media, storage, workflows as wf};
    use text3d::{
        materials::{self, Material},
        Bevel,
    };
    let (mut doc, id) = fixture();
    let dir = std::path::PathBuf::from(std::env::var("AFS_TEXT_MAP_FIXTURE_DIR").unwrap_or_else(
        |_| {
            std::env::temp_dir()
                .join(format!("afs-text-regions-{}", std::process::id()))
                .to_string_lossy()
                .into_owned()
        },
    ));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, col) in [
        ("front", [255u8, 45, 20]),
        ("side", [20, 255, 55]),
        ("bevel", [45, 70, 255]),
        ("detail", [180, 180, 180]),
    ] {
        let path = dir.join(format!("{name}.png"));
        image::ImageBuffer::from_fn(32, 32, |x, y| {
            let k = if ((x / 4 + y / 4) % 2) == 0 { 1. } else { 0.3 };
            image::Rgba([
                (col[0] as f64 * k) as u8,
                (col[1] as f64 * k) as u8,
                (col[2] as f64 * k) as u8,
                255,
            ])
        })
        .save(&path)
        .unwrap();
        doc.assets
            .push(media::import(&path, &dir, name.into()).unwrap());
    }
    let mut graph = wf::new_workflow("text-map-fixture", "Text PBR map generation");
    graph.width = 32;
    graph.height = 32;
    let mut source = wf::new_node(&graph, "object");
    source.id = "text-map-detail-source".into();
    wf::bind(&doc, &mut source, "detail").unwrap();
    let sid = source.id.clone();
    graph.nodes.push(source);
    let mut maps = wf::new_node(&graph, "texture_maps");
    maps.id = "text-map-derived".into();
    let mid = maps.id.clone();
    graph.nodes.push(maps);
    wf::connect(
        &mut graph,
        &mid,
        0,
        Some(wf::Link {
            node: sid,
            port: "Image".into(),
        }),
    )
    .unwrap();
    wf::store(
        &mut doc,
        &wf::Book {
            version: 1,
            workflows: vec![graph],
        },
    )
    .unwrap();
    for name in ["front", "side", "bevel"] {
        let mut surface = lighting::Surface {
            model: lighting::Model::MetallicRoughness,
            color: [1.; 3],
            roughness: 0.5,
            texture: Some(name.into()),
            ..Default::default()
        };
        if name == "front" {
            for role in ["Normal", "Roughness"] {
                surface
                    .maps
                    .workflow
                    .insert(role.into(), format!("workflow:{mid}:{role}"));
            }
        }
        doc = materials::set(
            &doc,
            name,
            Some(Material {
                name: name.into(),
                surface,
                graph: None,
            }),
        )
        .unwrap();
    }
    doc = text3d::set(
        &doc,
        &id,
        Some(Extrusion {
            depth: 48.,
            bevel: Some(Bevel {
                width: 5.,
                depth: 4.,
                segments: 4,
                ..Default::default()
            }),
            materials: [
                Some("front".into()),
                None,
                Some("side".into()),
                Some("bevel".into()),
            ],
            ..Default::default()
        }),
    )
    .unwrap();
    let tr = doc
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap()
        .object_transform
        .as_mut()
        .unwrap();
    tr.position = [270., 115., 0.];
    tr.rotation = [-20., 28., 0.];
    tr.scale = [1.8, 1.8, 1.8];
    doc.validate().unwrap();
    let gpu = |d: &Document| {
        let frame = render::at_time_gpu_cancelable(d, Time::new(0, 1).unwrap(), &|| false).unwrap();
        export::gpu_image_bytes(
            &frame,
            export::ImageFormat::Png8,
            None,
            &std::sync::atomic::AtomicBool::new(false),
        )
        .unwrap()
    };
    let a = gpu(&doc);
    let decoded = image::load_from_memory(&a).unwrap().to_rgba8();
    for (index, name) in ["front", "side", "bevel"].iter().enumerate() {
        let count = decoded
            .pixels()
            .filter(|p| {
                p.0 != decoded.get_pixel(0, 0).0
                    && p[index] > p[(index + 1) % 3].saturating_add(15)
                    && p[index] > p[(index + 2) % 3].saturating_add(15)
            })
            .count();
        println!("{name} distinctly colored pixel count: {count}");
        assert!(count > 30, "{name} map not visibly rendered");
        let mut m = materials::list(&doc)[*name].clone();
        m.surface.texture = None;
        let altered = materials::set(&doc, name, Some(m)).unwrap();
        assert_ne!(gpu(&altered), a, "{name} must affect GPU");
    }
    let mut m = materials::list(&doc)["front"].clone();
    m.surface.maps.workflow.remove("Normal");
    let no_normal = materials::set(&doc, "front", Some(m.clone())).unwrap();
    assert_ne!(gpu(&no_normal), a, "derived normal map must affect GPU");
    m.surface.maps.workflow.remove("Roughness");
    let no_maps = materials::set(&doc, "front", Some(m)).unwrap();
    assert_ne!(
        gpu(&no_maps),
        gpu(&no_normal),
        "derived roughness must affect GPU"
    );
    let cpu = render::at_frame(&doc, 0).unwrap();
    let cpu_plain = render::at_frame(&no_maps, 0).unwrap();
    assert_ne!(cpu.pixels, cpu_plain.pixels);
    let path = dir.join("Mapped Text Regions.afp");
    storage::atomic_write_new(&path, &doc.serialize().unwrap()).unwrap();
    let reopened = storage::open(&path).unwrap();
    assert_eq!(gpu(&reopened), a);

    // Build a persistent actual PBR mesh-material node with no object connection:
    // the editable text region is the geometry consumer.
    let mut linked = doc.clone();
    let mut book = wf::read(&linked).unwrap();
    let graph = &mut book.workflows[0];
    let mut albedo = wf::new_node(graph, "object");
    albedo.id = "text-map-front-source".into();
    wf::bind(&linked, &mut albedo, "front").unwrap();
    let aid = albedo.id.clone();
    graph.nodes.push(albedo);
    let mut pbr = wf::new_node(graph, "mesh_material");
    pbr.id = "text-map-front-pbr".into();
    pbr.material = Some(lighting::Surface {
        model: lighting::Model::MetallicRoughness,
        color: [1.; 3],
        roughness: 0.5,
        ..Default::default()
    });
    let pid = pbr.id.clone();
    graph.nodes.push(pbr);
    for (input, node, port) in [
        (1, &aid, "Image"),
        (2, &mid, "Normal"),
        (3, &mid, "Roughness"),
    ] {
        wf::connect(
            graph,
            &pid,
            input,
            Some(wf::Link {
                node: node.clone(),
                port: port.into(),
            }),
        )
        .unwrap();
    }
    let graph_id = graph.id.clone();
    wf::store(&mut linked, &book).unwrap();
    let mut front = materials::list(&linked)["front"].clone();
    front.graph = Some(materials::GraphSource {
        workflow: graph_id,
        node: pid.clone(),
    });
    linked = materials::set(&linked, "front", Some(front)).unwrap();
    let linked_image = gpu(&linked);
    let mut edited = linked.clone();
    let mut book = wf::read(&edited).unwrap();
    book.workflows[0]
        .nodes
        .iter_mut()
        .find(|n| n.id == pid)
        .unwrap()
        .material
        .as_mut()
        .unwrap()
        .color = [0.2, 1., 1.];
    wf::store(&mut edited, &book).unwrap();
    edited.validate().unwrap();
    assert_ne!(
        gpu(&edited),
        linked_image,
        "material node edits must update the linked text region"
    );
    // Cached UVs are geometry-owned and remain identical across camera/transform changes.
    let mut moved = linked.clone();
    moved
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap()
        .object_transform
        .as_mut()
        .unwrap()
        .rotation[1] += 2.;
    let a_layer = linked
        .composition()
        .layers
        .iter()
        .find(|l| l.id == id)
        .unwrap();
    let moved_layer = moved
        .composition()
        .layers
        .iter()
        .find(|l| l.id == id)
        .unwrap();
    assert!(std::sync::Arc::ptr_eq(
        &text3d::texture_coordinates(&linked, a_layer).unwrap(),
        &text3d::texture_coordinates(&moved, moved_layer).unwrap()
    ));
    // Use an image filling the recipe render extent so its map edits affect
    // visible UVs, rather than a tiny source surrounded by transparent pixels.
    let mut cache_fixture = linked.clone();
    let probe = dir.join("cache-source-probe.png");
    image::ImageBuffer::from_fn(640, 360, |x, y| {
        let v = if ((x / 8 + y / 8) % 2) == 0 {
            220u8
        } else {
            25u8
        };
        image::Rgba([v, v, v, 255u8])
    })
    .save(&probe)
    .unwrap();
    let asset = cache_fixture
        .assets
        .iter_mut()
        .find(|a| a.id == "detail")
        .unwrap();
    asset.path = Some(probe.to_string_lossy().into_owned());
    asset.size = [640., 360.];
    let original_recipe_image = gpu(&cache_fixture);
    let mut changed_recipe = cache_fixture.clone();
    let mut recipe_book = wf::read(&changed_recipe).unwrap();
    let settings = recipe_book.workflows[0]
        .nodes
        .iter_mut()
        .find(|n| n.id == mid)
        .unwrap()
        .maps
        .as_mut()
        .unwrap();
    settings.normal_strength = 0.;
    settings.roughness = 0.95;
    settings.variation = 0.;
    wf::store(&mut changed_recipe, &recipe_book).unwrap();
    let changed_image = gpu(&changed_recipe);
    assert!(
        changed_image != original_recipe_image,
        "changed recipe must affect actual text pixels"
    );
    aetherflow_headless::gpu_mesh_textures::purge();
    assert!(
        gpu(&changed_recipe) == changed_image,
        "purge must preserve pixels"
    );
    // A file replacement at the same path must invalidate cached derived maps.
    let old_file = gpu(&cache_fixture);
    image::ImageBuffer::from_fn(640, 360, |x, y| {
        image::Rgba([((x * 7 + y * 3) % 256) as u8, 120u8, 40u8, 255u8])
    })
    .save(&probe)
    .unwrap();
    let new_file = gpu(&cache_fixture);
    assert!(
        old_file != new_file,
        "same-path source replacement must invalidate the generated map cache"
    );
    aetherflow_headless::gpu_mesh_textures::purge();
    assert!(
        gpu(&cache_fixture) == new_file,
        "recomputed material must match after purge"
    );
    let linked_path = dir.join("Linked PBR Text Regions.afp");
    storage::atomic_write_new(&linked_path, &linked.serialize().unwrap()).unwrap();
    assert_eq!(gpu(&storage::open(&linked_path).unwrap()), linked_image);
    std::fs::write(dir.join("Linked PBR Text Regions.png"), linked_image).unwrap();

    std::fs::write(dir.join("Mapped Text Regions.png"), a).unwrap();
    std::fs::write(dir.join("Without Normal or Roughness.png"), gpu(&no_maps)).unwrap();
    println!("Actual native GPU test scene: {}", dir.display());
}

#[test]
fn centered_2d_text_anchor_is_preserved_in_extrusion_render_and_gizmo() {
    use aetherflow_headless::export;
    let (mut doc,id)=fixture();
    let layer=doc.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();
    layer.position=[320.,180.];
    layer.transform.anchor=[50.,50.];
    editor::feature(&mut doc,"transform-2d.v1");
    let doc=text3d::set(&doc,&id,Some(Extrusion::default())).unwrap();
    let layer=doc.composition().layers.iter().find(|l|l.id==id).unwrap();
    assert_eq!(layer.spatial_anchor,[50.,50.]);
    let (_,_,pivot)=scene3d::selection_geometry(&doc,layer,Time::new(0,1).unwrap()).unwrap();
    assert_eq!(pivot,[320.,180.,0.]);
    let cpu=render::at_frame(&doc,0).unwrap();
    assert!(cpu.pixels[180*640+280][0]>0.2,"centered text left stroke must match the selected cage");
    assert_eq!(cpu.pixels[180*640+320],cpu.pixels[0],"center counter remains transparent");
    assert_eq!(cpu.pixels[180*640+410],cpu.pixels[0],"old unintended offset must remain empty");
    let frame=render::at_time_gpu_cancelable(&doc,Time::new(0,1).unwrap(),&||false).unwrap();
    let png=export::gpu_image_bytes(&frame,export::ImageFormat::Png8,None,&std::sync::atomic::AtomicBool::new(false)).unwrap();
    let im=image::load_from_memory(&png).unwrap().to_rgba8();
    assert!(im.get_pixel(280,180)[0]>100);
    assert_eq!(im.get_pixel(320,180),im.get_pixel(0,0));
    assert_eq!(im.get_pixel(410,180),im.get_pixel(0,0));
}

#[test]
fn smooth_bevel_profile_normals_keep_geometry_and_hard_outline_corners() {
    use text3d::{Bevel,Region};
    let svg=br#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><path d="M0 0H100V100H0Z"/></svg>"#;
    let mut e=Extrusion{depth:20.,bevel:Some(Bevel{width:5.,depth:5.,segments:4,controls:[[0.,0.55228475],[0.44771525,1.]],..Default::default()}),..Default::default()};
    let flat=text3d::from_svg_settings(svg,&e).unwrap();e.bevel.as_mut().unwrap().smooth=true;
    let smooth=text3d::from_svg_settings(svg,&e).unwrap();
    assert_eq!(flat.mesh,smooth.mesh);assert_eq!(flat.regions,smooth.regions);assert!(flat.profile_normals.is_none());
    let normals=smooth.profile_normals.unwrap();
    assert_eq!(normals.len(),smooth.mesh.1.len());
    let mut cap_ends=0;let mut side_ends=0;let mut curved=0;
    for (i,f) in smooth.mesh.1.iter().enumerate() {
        if smooth.regions[i]!=Region::Bevel {continue;}
        for (j,index) in f.iter().enumerate(){
            let v=smooth.mesh.0[*index];let n=normals[i][j];
            assert!((n.iter().map(|x|x*x).sum::<f64>()-1.).abs()<1e-9);
            assert!(n[0].abs()<1e-9||n[1].abs()<1e-9); // square contour hard edge is not averaged across corners
            if v[2]==0.||v[2]==-20. {assert!((n[2].abs()-1.).abs()<1e-9);cap_ends+=1;}
            else if v[2]==-5.||v[2]==-15. {assert!(n[2].abs()<1e-9);side_ends+=1;}
            else {assert!(n[2].abs()>0.&&n[2].abs()<1.);curved+=1;}
        }
    }
    assert!(cap_ends>0&&side_ends>0&&curved>0);
    let (doc,id)=fixture();let next=text3d::set(&doc,&id,Some(e)).unwrap();
    let mut bad=next.clone();bad.required_features.retain(|f|f!="text-bevel-smooth.v1");assert!(bad.validate().is_err());
    assert_eq!(aetherflow_headless::storage::parse_project(&next.serialize().unwrap()).unwrap(),next);
}

#[test]
#[ignore="requires native GPU"]
fn native_smooth_bevel_interpolates_grazing_highlight_without_geometry_change() {
    use aetherflow_headless::{lighting,scene_lights,primitives,storage,gpu_scene};
    use text3d::Bevel;
    let (mut doc,id)=fixture();
    doc.composition_mut().layers.retain(|l|l.id==id);
    doc.composition_mut().layer_order.retain(|l|l==&id);
    doc.composition_mut().width=320;doc.composition_mut().height=240;
    let mut e=Extrusion{depth:30.,bevel:Some(Bevel{width:8.,depth:8.,segments:3,controls:[[0.,0.55228475],[0.44771525,1.]],..Default::default()}),..Default::default()};
    doc=text3d::set(&doc,&id,Some(e.clone())).unwrap();
    let l=doc.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();let tr=l.object_transform.as_mut().unwrap();tr.position=[80.,40.,0.];tr.rotation=[0.;3];tr.scale=[1.6;3];
    lighting::set(&mut doc,&id,lighting::Surface{color:[0.45,0.42,0.3],model:lighting::Model::MetallicRoughness,metallic:0.8,roughness:0.23,..Default::default()},lighting::Light{ambient:0.,intensity:0.,fill:None,..Default::default()}).unwrap();
    let (mut doc,lid)=scene_lights::create(&doc,scene_lights::Kind::Area).unwrap();
    let l=doc.composition_mut().layers.iter_mut().find(|l|l.id==lid).unwrap(); let tr=l.object_transform.as_mut().unwrap();tr.position=[260.,70.,120.];tr.rotation=[0.,45.,0.];
    let light=l.light.as_mut().unwrap();light.intensity=8.;light.area_width=40.;light.area_height=70.;light.shadows=true;
    let draw=|d:&Document|{gpu_scene::take_used();let i=render::at_time_gpu_cancelable(d,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap();assert!(gpu_scene::take_used());i};
    let before=draw(&doc);e.bevel.as_mut().unwrap().smooth=true;
    let after_doc=text3d::set(&doc,&id,Some(e)).unwrap();
    let after=draw(&after_doc);let changed=before.pixels.iter().zip(&after.pixels).filter(|(a,b)|a.iter().zip(**b).any(|(a,b)|(a-b).abs()>0.001)).count();
    println!("Actual native grazing bevel changed {changed} pixels");
    assert!(changed>50);assert!(before.pixels.iter().zip(&after.pixels).all(|(a,b)|a[3]==b[3]));
    for (name,d,img) in [("Faceted",&doc,&before),("Smooth",&after_doc,&after)]{
        if let Some(dir)=std::env::var_os("AF_GRAZING_PROOFS"){let root=std::path::PathBuf::from(dir);std::fs::create_dir_all(&root).unwrap();
            let p=root.join(format!("Bevel {name}.afp"));storage::SaveTarget::new(p.clone()).unwrap().save(d,storage::Fault::None).unwrap();assert_eq!(draw(&storage::open(&p).unwrap()).pixels,img.pixels);
            std::fs::write(root.join(format!("Bevel {name}.png")),render::png_bytes(img).unwrap()).unwrap();}
    }
}

fn projected_triangle_contains(p:[f64;2],v:[[f64;3];3])->bool{
    let c=|a:[f64;3],b:[f64;3]|(b[0]-a[0])*(p[1]-a[1])-(b[1]-a[1])*(p[0]-a[0]);
    let area=(v[1][0]-v[0][0])*(v[2][1]-v[0][1])-(v[1][1]-v[0][1])*(v[2][0]-v[0][0]);
    if area.abs()<1e-8{return false;}let k=area.signum();(0..3).all(|i|k*c(v[i],v[(i+1)%3])>=-1e-7)
}
fn front_projected_rim_area(g:&text3d::Geometry,axial:f64)->f64{
    g.mesh.1.iter().zip(&g.regions).filter_map(|(f,r)|{if *r!=text3d::Region::Bevel{return None;}let p=f.map(|i|g.mesh.0[i].map(f64::from));if p.iter().any(|p|p[2] < -axial-1e-5){return None;}Some(((p[1][0]-p[0][0])*(p[2][1]-p[0][1])-(p[1][1]-p[0][1])*(p[2][0]-p[0][0])).abs()*0.5)}).sum()
}
fn validate_adaptive_outline_projection(svg:&[u8],e:&Extrusion)->text3d::Geometry{
    let base=text3d::from_svg(svg,e.depth).unwrap();let g=text3d::from_svg_settings(svg,e).unwrap();let report=g.bevel_report.as_ref().unwrap();assert!(report.minimum_width_px>0.&&report.maximum_width_px>=report.minimum_width_px&&report.maximum_width_px<=report.requested_width_px+1e-6&&report.mean_width_px>=report.minimum_width_px&&report.contour_vertices>0);
    let bounds=|g:&text3d::Geometry,axis|g.mesh.0.iter().fold([f32::INFINITY,f32::NEG_INFINITY],|mut a,p|{a[0]=a[0].min(p[axis]);a[1]=a[1].max(p[axis]);a});
    let bx=bounds(&base,0);let by=bounds(&base,1);for axis in 0..3{let a=bounds(&base,axis);let b=bounds(&g,axis);assert!((a[0]-b[0]).abs()<1e-4&&(a[1]-b[1]).abs()<1e-4,"outer glyph bounds changed");}
    // Independent silhouette/counter witness: projected union of every bevel
    // triangle must match the original front fill, including exterior and O/B holes.
    let original=base.mesh.1.iter().zip(&base.regions).filter(|(_,r)|**r==text3d::Region::Front).map(|(f,_)|f.map(|i|base.mesh.0[i].map(f64::from))).collect::<Vec<_>>();
    let bevel=g.mesh.1.iter().map(|f|f.map(|i|g.mesh.0[i].map(f64::from))).collect::<Vec<_>>();
    let mut mismatch=0;let mut solid=0;let mut empty=0;for y in 0..18{for x in 0..70{let p=[bx[0] as f64+(bx[1]-bx[0])as f64*(x as f64+0.371)/70.,by[0] as f64+(by[1]-by[0])as f64*(y as f64+0.613)/18.];let a=original.iter().any(|v|projected_triangle_contains(p,*v));let b=bevel.iter().any(|v|projected_triangle_contains(p,*v));mismatch+=usize::from(a!=b);solid+=usize::from(a);empty+=usize::from(!a);}}
    assert!(solid>10&&empty>10);assert_eq!(mismatch,0,"adaptive silhouette/counter projection changed");
    let normals=g.profile_normals.as_ref().expect("adaptive smooth normals");assert_eq!(normals.len(),g.mesh.1.len());
    for (i,triangle) in g.mesh.1.iter().enumerate(){if g.regions[i]!=text3d::Region::Bevel{continue;}let p=triangle.map(|i|g.mesh.0[i].map(f64::from));let u:[f64;3]=std::array::from_fn(|k|p[1][k]-p[0][k]);let v:[f64;3]=std::array::from_fn(|k|p[2][k]-p[0][k]);let n=[u[1]*v[2]-u[2]*v[1],u[2]*v[0]-u[0]*v[2],u[0]*v[1]-u[1]*v[0]];let l=n.iter().map(|w|w*w).sum::<f64>().sqrt();assert!(l>1e-9);for a in &normals[i]{assert!((a.iter().map(|x|x*x).sum::<f64>()-1.).abs()<1e-7,"nonunit adaptive profile normal");let dot=a.iter().zip(n).map(|(a,b)|a*b).sum::<f64>()/l;assert!(dot>=-1e-5,"inward adaptive profile normal dot {dot} face magnitude {l} verts {p:?} normal {a:?} geometric {n:?}");}}
    println!("adaptive measured source width {:?}; projected rim area {:.2}",report,front_projected_rim_area(&g,e.bevel.as_ref().unwrap().depth));g
}
#[test]
fn adaptive_asymmetric_counter_retains_local_broad_rim(){
    let svg=br#"<svg xmlns="http://www.w3.org/2000/svg" width="180" height="100"><path fill-rule="evenodd" d="M0 0H180V100H0Z M16 20H100V80H16Z"/></svg>"#;
    let mut e=Extrusion{depth:30.,bevel:Some(text3d::Bevel{width:14.,depth:5.,segments:4,smooth:true,adaptive:false,adaptive_transition:None,controls:[[0.,0.55228475],[0.44771525,1.]]}),..Default::default()};assert!(text3d::from_svg_settings(svg,&e).is_err());
    e.bevel.as_mut().unwrap().adaptive=true;let g=validate_adaptive_outline_projection(svg,&e);let r=g.bevel_report.as_ref().unwrap();assert!(r.minimum_width_px<8.&&r.maximum_width_px>12.&&r.limited_vertices>0&&r.limited_vertices<r.contour_vertices);
    let mut old=e.clone();old.bevel.as_mut().unwrap().width=5.;old.bevel.as_mut().unwrap().adaptive=false;let strict=text3d::from_svg_settings(svg,&old).unwrap();assert!(strict.bevel_report.is_none());assert!(front_projected_rim_area(&g,5.)>front_projected_rim_area(&strict,5.)*1.3);
}
#[test]
fn actual_adaptive_serif_sans_glyphs_preserve_counters_and_width(){
    if !cfg!(target_os="macos"){return;}
    for (word,font,weight,size,width,strict_width) in [
        ("HOLLOW","/System/Library/Fonts/Times.ttc",700,244.,8.,3.),
        ("THE","/System/Library/Fonts/Times.ttc",700,72.,2.5,0.9),
        ("BOPR","/System/Library/Fonts/Supplemental/Georgia.ttf",400,108.,4.,1.),
        ("OQ8","/System/Library/Fonts/Supplemental/Arial Bold.ttf",700,110.,5.,1.5),
    ]{
        assert!(std::path::Path::new(font).is_file(),"missing native font fixture {font}");
        let source=aetherflow_headless::text::TextSource{content:word.into(),font:font.into(),weight,size,spacing:1.,alignment:"middle".into(),color:[224,223,216,255],..Default::default()};
        let svg=aetherflow_headless::text::outlined_text(&source,1280,720).unwrap();let mut e=Extrusion{depth:38.,bevel:Some(text3d::Bevel{width,depth:8.,segments:4,smooth:true,adaptive:true,adaptive_transition:None,controls:[[0.,0.55228475],[0.44771525,1.]]}),..Default::default()};let g=validate_adaptive_outline_projection(svg.as_bytes(),&e);let r=g.bevel_report.as_ref().unwrap();println!("{word} with authored font {font}: {r:?}");assert!(r.maximum_width_px>strict_width*1.25&&r.mean_width_px>strict_width*1.05,"adaptive width did not materially exceed original strict width");
        if word=="HOLLOW"||word=="THE"{e.bevel.as_mut().unwrap().adaptive=false;e.bevel.as_mut().unwrap().width=strict_width;let strict=text3d::from_svg_settings(svg.as_bytes(),&e).unwrap();let a=front_projected_rim_area(&strict,8.);let b=front_projected_rim_area(&g,8.);println!("{word} actual front projected bevel area: strict {a:.2}, adaptive {b:.2}, ratio {:.3}",b/a);assert!(b>a*1.25);}
    }
}

#[test]
fn regularized_bevel_preserves_legacy_save_and_native_authoring_undo(){
    use text3d::{AdaptiveTransition as T,Bevel,TransitionOutcome as O,TRANSITION_FEATURE};
    let (doc,id)=fixture();let mut session=Session::new(doc.clone()).unwrap();
    let authored=Bevel::authored_default(30.);assert!(authored.adaptive&&authored.smooth&&authored.regularized_transition());
    let value=Extrusion{depth:30.,bevel:Some(Bevel{width:5.,depth:4.,adaptive:true,smooth:true,..Default::default()}),..Default::default()};
    // Native commands newly enabling adaptive width default to persisted regularized behavior.
    session.apply(session.revision(),&[Command::TextExtrusion{layer:id.clone(),value:Some(value.clone())}]).unwrap();
    let new=session.snapshot().document;let layer=|d:&Document|d.composition().layers.iter().find(|l|l.id==id).unwrap().clone();
    assert_eq!(layer(&new).extrusion.unwrap().bevel.unwrap().adaptive_transition,Some(T::Regularized));assert!(new.required_features.iter().any(|f|f==TRANSITION_FEATURE));
    assert_eq!(text3d::geometry(&new,&layer(&new)).unwrap().bevel_report.as_ref().unwrap().transition_outcome,Some(O::Regularized));
    session.undo(session.revision()).unwrap();assert_eq!(session.snapshot().document,doc);session.redo(session.revision()).unwrap();assert_eq!(session.snapshot().document,new);
    // Explicit historical opt-out stays usable, and an old saved omission
    // remains exactly omitted (including when a subsequent edit is applied).
    let mut legacy_value=value.clone();legacy_value.bevel.as_mut().unwrap().adaptive_transition=Some(T::Legacy);
    let mut old=text3d::set(&doc,&id,Some(legacy_value)).unwrap();
    old.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().extrusion.as_mut().unwrap().bevel.as_mut().unwrap().adaptive_transition=None;
    old.required_features.retain(|f|f!=TRANSITION_FEATURE);old.validate().unwrap();
    let legacy=layer(&old).extrusion.unwrap();let json=serde_json::to_value(&legacy).unwrap();assert!(json["bevel"].get("adaptiveTransition").is_none());
    let decoded:Extrusion=serde_json::from_value(json.clone()).unwrap();assert_eq!(serde_json::to_value(&decoded).unwrap(),json);
    let old_geometry=text3d::geometry(&old,&layer(&old)).unwrap();assert_eq!(old_geometry.bevel_report.as_ref().unwrap().transition_outcome,None);
    let root=std::env::temp_dir().join(format!("adaptive-transition-{}",std::process::id()));std::fs::create_dir_all(&root).unwrap();
    for (name,d) in [("legacy.afp",&old),("regularized.afp",&new)]{
        let path=root.join(name);aetherflow_headless::storage::SaveTarget::new(path.clone()).unwrap().save(d,aetherflow_headless::storage::Fault::None).unwrap();
        let reopened=aetherflow_headless::storage::open(&path).unwrap();assert_eq!(layer(&reopened).extrusion,layer(d).extrusion);assert_eq!(reopened.required_features,d.required_features);
        let a=text3d::geometry(d,&layer(d)).unwrap();let b=text3d::geometry(&reopened,&layer(&reopened)).unwrap();assert_eq!(a.mesh,b.mesh);assert_eq!(a.profile_normals,b.profile_normals);assert_eq!(a.bevel_report,b.bevel_report);
    }
    let mut edit=legacy.clone();edit.bevel.as_mut().unwrap().depth=3.;let edited=text3d::set(&old,&id,Some(edit)).unwrap();assert_eq!(layer(&edited).extrusion.unwrap().bevel.unwrap().adaptive_transition,None);assert!(!edited.required_features.iter().any(|f|f==TRANSITION_FEATURE));
    let mut missing_feature=new.clone();missing_feature.required_features.retain(|f|f!=TRANSITION_FEATURE);assert!(missing_feature.validate().is_err());
    let mut invalid=value.clone();invalid.bevel.as_mut().unwrap().adaptive=false;invalid.bevel.as_mut().unwrap().adaptive_transition=Some(T::Regularized);assert!(text3d::set(&doc,&id,Some(invalid)).is_err());
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn regularized_serif_sans_and_counter_glyphs_certify_original_silhouette(){
    use text3d::{AdaptiveTransition as T,Bevel,TransitionOutcome as O};
    let mut changed=0;let mut certified=0;
    let mut run=|svg:&[u8],width:f64,axial:f64|{
        let mut e=Extrusion{depth:38.,bevel:Some(Bevel{width,depth:axial,segments:3,smooth:true,adaptive:true,adaptive_transition:None,controls:[[0.,0.55228475],[0.44771525,1.]]}),..Default::default()};
        let legacy=text3d::from_svg_settings(svg,&e).unwrap();e.bevel.as_mut().unwrap().adaptive_transition=Some(T::Regularized);
        let g=validate_adaptive_outline_projection(svg,&e);
        let sides=|g:&text3d::Geometry|g.mesh.1.iter().zip(&g.regions).filter(|(_,r)|**r==text3d::Region::Side).map(|(f,_)|f.map(|i|g.mesh.0[i])).collect::<Vec<_>>();assert_eq!(sides(&g),sides(&legacy),"actual outer side geometry remains exact");
        match g.bevel_report.as_ref().unwrap().transition_outcome.unwrap(){O::Regularized=>{certified+=1;changed+=usize::from(g.mesh!=legacy.mesh)},O::LegacyFallback=>{assert_eq!(g.mesh,legacy.mesh);assert_eq!(g.profile_normals,legacy.profile_normals);}}
        assert!(g.mesh.1.len()<=65536);println!("legacy {} → new {} faces, outcome {:?}",legacy.mesh.1.len(),g.mesh.1.len(),g.bevel_report.as_ref().unwrap().transition_outcome);
    };
    run(br#"<svg xmlns="http://www.w3.org/2000/svg" width="180" height="100"><path fill-rule="evenodd" d="M0 0H180V100H0Z M16 20H100V80H16Z"/></svg>"#,14.,5.);
    if cfg!(target_os="macos"){
        for (word,font,weight,size,width) in [("HOLLOW","/System/Library/Fonts/Times.ttc",700,244.,8.),("THE","/System/Library/Fonts/Times.ttc",700,72.,2.5),("BOPR","/System/Library/Fonts/Supplemental/Georgia.ttf",400,108.,4.),("OQ8","/System/Library/Fonts/Supplemental/Arial Bold.ttf",700,110.,5.)]{
            let source=aetherflow_headless::text::TextSource{content:word.into(),font:font.into(),weight,size,spacing:1.,alignment:"middle".into(),color:[224,223,216,255],..Default::default()};let svg=aetherflow_headless::text::outlined_text(&source,1280,720).unwrap();run(svg.as_bytes(),width,8.);
        }
    }
    assert!(certified>=1&&changed>=1,"regularized solver must produce real distinct geometry");
}

#[test]
fn regularized_complex_outline_falls_back_to_exact_existing_certificate(){
    use text3d::{AdaptiveTransition as T,Bevel,TransitionOutcome as O};
    // Many valid collinear authored points near the existing 2,048-sample
    // budget, not an arbitrary forced error. Legacy remains certified.
    let n=1800usize; let mut path=String::new();
    for i in 0..n{let t=i as f64*std::f64::consts::TAU/n as f64;path.push_str(&format!("{} {:.7} {:.7} ",if i==0{"M"}else{"L"},500.+400.*t.cos(),500.+400.*t.sin()));}
    let svg=format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"1000\" height=\"1000\"><path d=\"{path}Z\"/></svg>");
    let mut e=Extrusion{depth:20.,bevel:Some(Bevel{width:1.,depth:1.,segments:1,adaptive:true,smooth:true,..Default::default()}),..Default::default()};
    let legacy=text3d::from_svg_settings(svg.as_bytes(),&e).unwrap();e.bevel.as_mut().unwrap().adaptive_transition=Some(T::Regularized);let g=text3d::from_svg_settings(svg.as_bytes(),&e).unwrap();assert_eq!(g.bevel_report.as_ref().unwrap().transition_outcome,Some(O::LegacyFallback));assert_eq!(g.mesh,legacy.mesh);assert_eq!(g.profile_normals,legacy.profile_normals);
    let bad=br#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><path d="M0 0L100 100L0 100L100 0Z"/></svg>"#;assert!(text3d::from_svg_settings(bad,&e).is_err(),"legacy fallback may not bypass self-intersection guard");
}

#[test]
fn regularized_native_tool_schemas_and_explicit_legacy_command(){
    use aetherflow_headless::capabilities;
    let registry=capabilities::registry();let row=registry["capabilities"].as_array().unwrap().iter().find(|v|v["id"]=="layer.textExtrusion").unwrap();
    let p=&row["parameters"]["properties"]["value"]["oneOf"][1]["properties"]["bevel"]["properties"];
    assert_eq!(p["adaptiveTransition"]["enum"],serde_json::json!(["regularized","legacy"]));assert!(p.get("adaptive").is_some()&&p.get("smooth").is_some());
    let schema=capabilities::dispatch::creative_operations(&["textExtrusion".into()]).unwrap();assert!(schema["operationSchema"].to_string().contains("adaptiveTransition"));
    let (d,id)=fixture();let mut session=Session::new(d).unwrap();
    let command:Command=serde_json::from_value(serde_json::json!({"op":"textExtrusion","layer":id,"value":{"version":1,"depth":30.0,"side_color":[0.1,0.1,0.1],"bevel":{"width":4.0,"depth":3.0,"segments":3,"smooth":true,"adaptive":true,"adaptiveTransition":"legacy","controls":[[0.0,0.55],[0.45,1.0]]}}})).unwrap();
    let revision=session.revision();capabilities::apply(&mut session,revision,&[command],None).unwrap();
    let doc=session.snapshot().document;let layer=doc.composition().layers.iter().find(|l|l.id==id).unwrap();assert_eq!(layer.extrusion.as_ref().unwrap().bevel.as_ref().unwrap().adaptive_transition,Some(text3d::AdaptiveTransition::Legacy));
    assert_eq!(text3d::geometry(&doc,layer).unwrap().bevel_report.as_ref().unwrap().transition_outcome,None);
}

#[test]
fn duplicate_legacy_bevel_keeps_exact_mesh_pixels_new_instance_gets_regularized(){
    use text3d::{AdaptiveTransition as T,Bevel,TransitionOutcome as O,TRANSITION_FEATURE};
    let root=std::env::temp_dir().join(format!("bevel-duplicate-compatibility-{}",std::process::id()));std::fs::create_dir_all(&root).unwrap();
    let outline=root.join("asymmetric-counter.svg");std::fs::write(&outline,br#"<svg xmlns="http://www.w3.org/2000/svg" width="180" height="100"><path fill-rule="evenodd" d="M0 0H180V100H0Z M16 20H100V80H16Z"/></svg>"#).unwrap();
    let (mut doc,id)=fixture();let asset=doc.assets.iter_mut().find(|a|a.id=="test-text").unwrap();asset.path=Some(outline.to_string_lossy().into_owned());asset.size=[180.,100.];
    let l=doc.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();l.size=[180.,100.];
    let settings=Extrusion{depth:30.,bevel:Some(Bevel{width:14.,depth:5.,segments:3,smooth:true,adaptive:true,adaptive_transition:Some(T::Legacy),controls:[[0.,0.55228475],[0.44771525,1.]]}),..Default::default()};
    // Construct historical wire data (before adaptiveTransition existed),
    // then actually save/open through native project serialization.
    let mut old=text3d::set(&doc,&id,Some(settings)).unwrap();let l=old.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();l.extrusion.as_mut().unwrap().bevel.as_mut().unwrap().adaptive_transition=None;l.object_transform.as_mut().unwrap().position=[160.,100.,0.];old.required_features.retain(|f|f!=TRANSITION_FEATURE);old.validate().unwrap();
    let path=root.join("old.afp");aetherflow_headless::storage::SaveTarget::new(path.clone()).unwrap().save(&old,aetherflow_headless::storage::Fault::None).unwrap();let old_bytes=std::fs::read(&path).unwrap();let old=aetherflow_headless::storage::open(&path).unwrap();
    let layer=|d:&Document,id:&str|d.composition().layers.iter().find(|l|l.id==id).unwrap().clone();let original=layer(&old,&id);let legacy_settings=original.extrusion.clone().unwrap();assert!(legacy_settings.bevel.as_ref().unwrap().adaptive_transition.is_none());
    let isolate=|d:&Document,id:&str|{let mut a=d.clone();a.composition_mut().layers.retain(|l|l.id==id);a.composition_mut().layer_order.retain(|s|s==id);a.validate().unwrap();a};
    let pixels=|d:&Document,id:&str|render::at_frame(&isolate(d,id),0).unwrap().pixels;
    let before= pixels(&old,&id);assert!(before.iter().any(|p|*p!=before[0]),"not a blank pixel witness");let base_geometry=text3d::geometry(&old,&original).unwrap();
    let mut session=Session::new(old.clone()).unwrap();let (duplicate,ops)=editor::duplicate(&old,&id).unwrap();session.apply(session.revision(),&ops).unwrap();let copied=session.snapshot().document;
    assert!(!copied.required_features.iter().any(|f|f==TRANSITION_FEATURE));assert_eq!(layer(&copied,&duplicate).extrusion,original.extrusion);assert_eq!(layer(&copied,&duplicate).object_transform,original.object_transform);
    let copy_geometry=text3d::geometry(&copied,&layer(&copied,&duplicate)).unwrap();assert_eq!(copy_geometry.mesh,base_geometry.mesh);assert_eq!(copy_geometry.profile_normals,base_geometry.profile_normals);assert_eq!(copy_geometry.bevel_report,base_geometry.bevel_report);assert_eq!(pixels(&copied,&duplicate),before);assert_eq!(pixels(&copied,&id),before);
    session.undo(session.revision()).unwrap();assert_eq!(session.snapshot().document,old);session.redo(session.revision()).unwrap();assert_eq!(session.snapshot().document,copied);
    // A genuinely new layer instance of the very same editorial text source
    // receives the same input settings with the missing transition key.
    let (new,instance)=editor::instance(&copied,"test-text").unwrap();session.apply(session.revision(),&[instance,Command::TextExtrusion{layer:new.clone(),value:Some(legacy_settings.clone())}]).unwrap();let authored=session.snapshot().document;
    assert_eq!(layer(&authored,&new).extrusion.as_ref().unwrap().bevel.as_ref().unwrap().adaptive_transition,Some(T::Regularized));assert!(authored.required_features.iter().any(|f|f==TRANSITION_FEATURE));
    let new_geometry=text3d::geometry(&authored,&layer(&authored,&new)).unwrap();assert_eq!(new_geometry.bevel_report.as_ref().unwrap().transition_outcome,Some(O::Regularized));assert_ne!(new_geometry.mesh,base_geometry.mesh,"new profile genuinely regularizes the asymmetric counter");
    assert_eq!(layer(&authored,&duplicate).extrusion,original.extrusion);assert_eq!(pixels(&authored,&duplicate),before);assert_eq!(pixels(&authored,&id),before);
    let new_pixels=pixels(&authored,&new);let saved=root.join("copied-and-new.afp");aetherflow_headless::storage::SaveTarget::new(saved.clone()).unwrap().save(&authored,aetherflow_headless::storage::Fault::None).unwrap();let reopened=aetherflow_headless::storage::open(&saved).unwrap();
    assert_eq!(layer(&reopened,&id).extrusion,original.extrusion);assert_eq!(layer(&reopened,&duplicate).extrusion,original.extrusion);assert_eq!(layer(&reopened,&new).extrusion,layer(&authored,&new).extrusion);assert_eq!(reopened.required_features,authored.required_features);
    for (which,mesh,expected) in [(&id,&base_geometry,&before),(&duplicate,&base_geometry,&before),(&new,&new_geometry,&new_pixels)]{let g=text3d::geometry(&reopened,&layer(&reopened,which)).unwrap();assert_eq!(g.mesh,mesh.mesh);assert_eq!(g.profile_normals,mesh.profile_normals);assert_eq!(g.bevel_report,mesh.bevel_report);assert_eq!(&pixels(&reopened,which),expected);}
    assert_eq!(std::fs::read(&path).unwrap(),old_bytes);std::fs::remove_dir_all(&root).unwrap();
}
