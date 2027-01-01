use aetherflow_headless::{
    document::Time,
    lighting, media, mesh_texture,
    session::{Command, Session},
    storage,
};
#[test]
fn local_cavity_visibility_preserves_legacy_and_does_not_double_count_broad_ao(){
    assert_eq!(lighting::ambient_map_visibility(0.5,0.5,None),0.25);
    assert_eq!(lighting::ambient_map_visibility(0.5,0.5,Some(1.)),0.5);
    assert_eq!(lighting::ambient_map_visibility(0.5,0.75,Some(0.)),0.75);
    assert_eq!(lighting::ambient_map_visibility(0.5,1.,Some(0.5)),0.75);
    assert_eq!(lighting::ambient_map_visibility(1.,0.25,Some(1.)),0.25);
}
#[test]
fn numeric_png16_maps_preserve_values_and_material_bindings_survive_undo() {
    let dir = std::env::temp_dir().join(format!("afs-material-map-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("data.png");
    image::ImageBuffer::from_pixel(2, 2, image::Rgba([23456u16, 65535, 0, 12345]))
        .save(&path)
        .unwrap();
    let mut doc = storage::open(std::path::Path::new("examples/native-primitives.afp")).unwrap();
    let asset = media::import(&path, &dir, "map-fixture".into()).unwrap();
    doc.assets.push(asset.clone());
    aetherflow_headless::editor::feature(&mut doc, "media-sources.v1");
    let layer = doc
        .composition()
        .layers
        .iter()
        .find(|l| {
            l.source.as_ref().is_some_and(|id| {
                doc.assets.iter().any(|a| {
                    &a.id == id && a.primitive.as_ref().is_some_and(|p| p.kind == "sphere")
                })
            })
        })
        .unwrap()
        .clone();
    let mut session = Session::new(doc.clone()).unwrap();
    session
        .apply(
            0,
            &[Command::Material {
                layer: layer.id.clone(),
                surface: lighting::Surface {
                    model: lighting::Model::MetallicRoughness,
                    maps: lighting::Maps {
                        recipes: Default::default(),
                        workflow: Default::default(),
                        normal: Some(asset.id.clone()),
                        roughness: Some(asset.id.clone()),
                        metallic: Some(asset.id.clone()),
                        cavity_strength: None,
                        occlusion: Some(asset.id.clone()),
                        height: None,
                        displacement: 0.,
                        displacement_direction: Default::default(),
                    },
                    ..Default::default()
                },
                light: lighting::Light::default(),
            }],
        )
        .unwrap();
    let next = session.snapshot().document;
    let t = mesh_texture::load_maps(&next, &layer, Time::new(0, 1).unwrap())
        .unwrap()
        .unwrap();
    for p in t.pixels {
        for v in &p[..3] {
            assert!((*v - 23456. / 65535.).abs() < 2e-7);
        }
        assert_eq!(p[3], 1.);
    }
    let n = mesh_texture::load_normal(&next, &layer, Time::new(0, 1).unwrap())
        .unwrap()
        .unwrap();
    assert!((n.pixels[0][0] - 23456. / 65535.).abs() < 2e-7);
    assert!((n.pixels[0][1] - 1.).abs() < 2e-7);
    assert!(n.pixels[0][2].abs() < 2e-7);
    let mut no_normal_feature = next.clone();
    no_normal_feature
        .required_features
        .retain(|s| s != "normal-maps.v1");
    assert!(no_normal_feature.validate().is_err());
    let reopened =
        aetherflow_headless::document::Document::parse(&next.serialize().unwrap()).unwrap();
    assert_eq!(reopened, next);
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, doc);
    session.redo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, next);
    let mut missing = next.clone();
    missing.assets.retain(|a| a.id != asset.id);
    assert!(missing.validate().is_err());
    let mut old = next;
    old.required_features
        .retain(|s| s != "material-data-maps.v1");
    assert!(old.validate().is_err());
}
