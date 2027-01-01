use aetherflow_headless::{
    document::Time,
    lighting, media,
    mesh_texture::{self, Texture},
    primitives, render,
    session::{Command, Session},
    storage,
};
#[test]
fn filtering_is_linear_premultiplied_and_has_known_uv_orientation() {
    let r = media::Raster {
        width: 2,
        height: 2,
        rgba: vec![
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
        ],
        linear: None,
    };
    let t = Texture {
        levels: vec![],
        mapping: Default::default(),
        width: 2,
        height: 2,
        pixels: mesh_texture::linear_pixels(&r),
        uvs: Default::default(),
    };
    assert_eq!(t.sample([0., 1.]), [1., 0., 0., 1.]);
    assert_eq!(t.sample([1., 0.]), [1.; 4]);
    assert_eq!(t.sample([0.5, 0.5]), [0.5, 0.5, 0.5, 1.]);
    assert_eq!(t.sample([-2., 2.]), [1., 0., 0., 1.]);
    let t = Texture {
        levels: vec![],
        mapping: Default::default(),
        width: 2,
        height: 1,
        pixels: vec![[1., 0., 0., 1.], [0.; 4]],
        uvs: Default::default(),
    };
    assert_eq!(t.sample([0.5, 0.]), [1., 0., 0., 0.5]);
    let hdr = media::Raster {
        width: 1,
        height: 1,
        rgba: vec![0; 4],
        linear: Some(vec![[4., 2., 1., 0.5]]),
    };
    assert_eq!(mesh_texture::linear_pixels(&hdr), vec![[2., 1., 0.5, 0.5]]);
}
#[test]
fn image_material_is_undoable_portable_and_validates_uvs() {
    let base = storage::open(std::path::Path::new("examples/timeline-playground.json")).unwrap();
    let (mut d, id) = primitives::add(&base, "sphere").unwrap();
    let source = d
        .composition()
        .layers
        .iter()
        .find(|l| l.id == id)
        .unwrap()
        .source
        .clone()
        .unwrap();
    let item = d.assets.iter_mut().find(|a| a.id == source).unwrap();
    item.primitive = None;
    item.path = Some(
        std::fs::canonicalize("examples/mesh-texture/quad.obj")
            .unwrap()
            .to_string_lossy()
            .into_owned(),
    );
    let mut image = item.clone();
    image.id = "texture-chart".into();
    image.name = "Chart".into();
    image.kind = "image".into();
    image.size = [2., 2.];
    image.path = Some(
        std::fs::canonicalize("examples/mesh-texture/chart.png")
            .unwrap()
            .to_string_lossy()
            .into_owned(),
    );
    d.assets.push(image);
    let mut s = Session::new(d.clone()).unwrap();
    let surface = lighting::Surface {
        color: [1.; 3],
        texture: Some("texture-chart".into()),
        filter: mesh_texture::Filter::Trilinear,
        mapping: aetherflow_headless::mesh_texture::Mapping {
            projection: Default::default(),
            address: aetherflow_headless::mesh_texture::Address::Repeat,
            scale: [2., 3.],
            offset: [-0.25, 0.5],
            axis_address: None,
            rotation_degrees: 0.,
        },
        ..Default::default()
    };
    s.apply(
        s.revision(),
        &[Command::Material {
            layer: id.clone(),
            surface,
            light: lighting::Light {
                ambient: 1.,
                intensity: 0.,
                ..Default::default()
            },
        }],
    )
    .unwrap();
    let next = s.snapshot().document;
    assert_ne!(
        render::at_frame(&d, 0).unwrap().pixels,
        render::at_frame(&next, 0).unwrap().pixels
    );
    let layer = next
        .composition()
        .layers
        .iter()
        .find(|l| l.id == id)
        .unwrap();
    let tex = mesh_texture::load(&next, layer, Time::new(0, 1).unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(tex.uvs[0], Some([[0., 0.], [1., 0.], [1., 1.]]));
    assert!(aetherflow_headless::gpu_scene::eligible(&next, &[layer]));
    let restored: aetherflow_headless::document::Document =
        serde_json::from_slice(&next.serialize().unwrap()).unwrap();
    restored.validate().unwrap();
    media::purge_caches();
    assert_eq!(
        render::at_frame(&restored, 0).unwrap().pixels,
        render::at_frame(&next, 0).unwrap().pixels
    );
    let mut no_feature = next.clone();
    no_feature
        .required_features
        .retain(|v| v != "texture-mapping.v1");
    assert!(no_feature.validate().is_err());
    let mut bad = next.clone();
    bad.assets.retain(|a| a.id != "texture-chart");
    assert!(bad.validate().is_err());
    s.undo(s.revision()).unwrap();
    assert_eq!(s.snapshot().document, d);
    s.redo(s.revision()).unwrap();
    assert_eq!(s.snapshot().document, next);
    let mut missing = d.clone();
    missing
        .assets
        .iter_mut()
        .find(|a| a.id == source)
        .unwrap()
        .path = Some(
        std::fs::canonicalize("examples/mesh-normals/octahedron.obj")
            .unwrap()
            .to_string_lossy()
            .into_owned(),
    );
    let before = missing.clone();
    assert!(lighting::set(
        &mut missing,
        &id,
        lighting::surface(&next, &id).unwrap(),
        lighting::light(&next)
    )
    .is_err());
    assert_eq!(missing, before);
}

#[test]
fn tiling_crosses_seams_and_mirroring_reflects_edges() {
    use aetherflow_headless::mesh_texture::{Address, Mapping};
    let mut t = Texture {
        levels: vec![],
        mapping: Mapping {
            address: Address::Repeat,
            ..Default::default()
        },
        width: 2,
        height: 1,
        pixels: vec![[1., 0., 0., 1.], [0., 0., 1., 1.]],
        uvs: Default::default(),
    };
    assert_eq!(t.sample([0., 0.]), [0.5, 0., 0.5, 1.]);
    assert_eq!(t.sample([1., 0.]), t.sample([0., 0.]));
    assert_eq!(t.sample([-0.25, 0.]), [0., 0., 1., 1.]);
    t.mapping.address = Address::Mirror;
    assert_eq!(t.sample([0., 0.]), [1., 0., 0., 1.]);
    assert_eq!(t.sample([1., 0.]), [0., 0., 1., 1.]);
    assert_eq!(t.sample([1.25, 0.]), t.sample([0.75, 0.]));
    assert_eq!(t.sample([-0.25, 0.]), t.sample([0.25, 0.]));
    t.mapping.scale = [-1., 1.];
    t.mapping.offset = [1., 0.];
    assert_eq!(t.sample([0.25, 0.]), [0., 0., 1., 1.]);
    t.mapping.scale = [0., 1.];
    t.mapping.offset = [0.5, 0.];
    assert_eq!(t.sample([43., 0.]), [0.5, 0., 0.5, 1.]);
    t.mapping.offset[0] = f64::INFINITY;
    assert!(t.mapping.validate().is_err());
}

#[test]
fn primitive_uvs_cover_faces_without_crossing_longitude_seams() {
    for segments in [8, 31, 64] {
        for kind in ["cube", "sphere", "cylinder"] {
            let p = primitives::Primitive {
            geometry: None,
                source: None,
                version: 1,
                kind: kind.into(),
                segments,
            };
            let geometry = primitives::geometry(&p).unwrap();
            let coords = primitives::texture_coordinates(&p).unwrap();
            assert_eq!(coords.len(), geometry.1.len());
            if segments == 8 && kind == "sphere" {
                assert_eq!(
                    coords[0].unwrap(),
                    [[0.0625, 1.], [0.125, 0.75], [0., 0.75]]
                );
            }
            if segments == 8 && kind == "cylinder" {
                assert_eq!(coords[0].unwrap(), [[0., 0.], [0., 1.], [0.125, 0.]]);
                assert_eq!(coords[2].unwrap()[0], [0.5, 0.5]);
            }
            for (i, corners) in coords.iter().enumerate() {
                let corners = corners.unwrap();
                assert!(corners
                    .iter()
                    .flatten()
                    .all(|v| v.is_finite() && *v >= 0. && *v <= 1.));
                let area = ((corners[1][0] - corners[0][0]) * (corners[2][1] - corners[0][1])
                    - (corners[2][0] - corners[0][0]) * (corners[1][1] - corners[0][1]))
                    .abs();
                assert!(area > 1e-8, "{kind} {i}: collapsed UV triangle");
                if kind == "sphere" || (kind == "cylinder" && i % 4 < 2) {
                    let us = corners.map(|c| c[0]);
                    let min = us.into_iter().fold(f64::INFINITY, f64::min);
                    let max = us.into_iter().fold(f64::NEG_INFINITY, f64::max);
                    assert!(max - min <= 1. / segments as f64 + 1e-12);
                }
            }
            if kind == "cube" {
                // Each of the six independent faces covers the whole square.
                for pair in coords.chunks_exact(2) {
                    let mut corners: Vec<_> = pair.iter().flat_map(|p| p.unwrap()).collect();
                    corners.sort_by(|a, b| a.partial_cmp(b).unwrap());
                    corners.dedup();
                    assert_eq!(corners, vec![[0., 0.], [0., 1.], [1., 0.], [1., 1.]]);
                }
            }
        }
    }
}

#[test]
fn primitive_texture_assignment_uses_commands_and_survives_restore() {
    let (mut doc, layer) =
        primitives::add(&aetherflow_headless::editor::blank(), "sphere").unwrap();
    let mut image = doc.assets[0].clone();
    image.id = "native-chart".into();
    image.kind = "image".into();
    image.primitive = None;
    image.path = Some(
        std::fs::canonicalize("examples/mesh-texture/chart.png")
            .unwrap()
            .to_string_lossy()
            .into_owned(),
    );
    image.size = [2., 2.];
    doc.assets.push(image);
    aetherflow_headless::editor::feature(&mut doc, "media-sources.v1");
    let mut session = Session::new(doc).unwrap();
    session
        .apply(
            session.revision(),
            &[Command::Material {
                layer: layer.clone(),
                surface: lighting::Surface {
                    texture: Some("native-chart".into()),
                    ..Default::default()
                },
                light: Default::default(),
            }],
        )
        .unwrap();
    let snapshot = session.snapshot();
    assert!(snapshot
        .document
        .required_features
        .iter()
        .any(|f| f == "primitive-textures.v1"));
    let loaded: aetherflow_headless::document::Document =
        serde_json::from_slice(&serde_json::to_vec(&snapshot.document).unwrap()).unwrap();
    loaded.validate().unwrap();
    media::purge_caches();
    let target = loaded
        .composition()
        .layers
        .iter()
        .find(|l| l.id == layer)
        .unwrap();
    assert_eq!(
        mesh_texture::load(&loaded, target, Time::new(0, 1).unwrap())
            .unwrap()
            .unwrap()
            .uvs
            .len(),
        primitives::geometry(loaded.assets[0].primitive.as_ref().unwrap())
            .unwrap()
            .1
            .len()
    );
    let mut missing = loaded.clone();
    missing
        .required_features
        .retain(|f| f != "primitive-textures.v1");
    assert!(missing.validate().is_err());
    session.undo(session.revision()).unwrap();
    assert!(lighting::surface(&session.snapshot().document, &layer)
        .unwrap()
        .texture
        .is_none());
    session.redo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, loaded);
}

#[test]
fn mip_filter_preserves_premultiplied_hdr_and_odd_size_mean() {
    let mut t = Texture {
        levels: vec![],
        mapping: Default::default(),
        width: 3,
        height: 1,
        pixels: vec![[4., 0., 0., 1.], [0.; 4], [2., 0., 0., 0.5]],
        uvs: Default::default(),
    };
    t.build_mips();
    assert_eq!(t.levels, vec![[3, 1, 1]]);
    assert_eq!(t.pixels[3], [2., 0., 0., 0.5]);
    assert_eq!(t.sample_lod([0.5, 0.5], 1.), [4., 0., 0., 0.5]);
    assert_eq!(t.sample_lod([0., 0.5], 0.5), [4., 0., 0., 0.75]);
    let mut checker = Texture {
        levels: vec![],
        mapping: Default::default(),
        width: 8,
        height: 8,
        pixels: (0..64)
            .map(|i| {
                let v = if (i / 8 + i % 8) % 2 == 0 { 1. } else { 0. };
                [v, v, v, 1.]
            })
            .collect(),
        uvs: Default::default(),
    };
    checker.build_mips();
    assert_eq!(checker.sample_lod([0.13, 0.62], 2.5), [0.5, 0.5, 0.5, 1.]);
    let screen = [[0., 0., 1.], [2., 0., 1.], [0., 2., 1.]];
    assert_eq!(
        checker.lod(screen, [[0., 0.], [1., 0.], [0., 1.]], [0.3, 0.3, 0.4]),
        2.
    );
    checker.mapping.scale = [0., 0.];
    assert_eq!(
        checker.lod(screen, [[0., 0.], [1., 0.], [0., 1.]], [0.3, 0.3, 0.4]),
        0.
    );
}
