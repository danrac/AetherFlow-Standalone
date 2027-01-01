use aetherflow_headless::{
    document::Time,
    editor, evaluate,
    primitives::{self, Primitive},
    render,
    session::{Command, Session},
    storage,
};
#[test]
fn closed_primitives_have_finite_outward_nondegenerate_faces() {
    for kind in ["cube", "sphere", "cylinder"] {
        let p = Primitive {
            geometry: None,
            source: None,
            version: 1,
            kind: kind.into(),
            segments: 16,
        };
        let mesh = primitives::geometry(&p).unwrap();
        let mut edges = std::collections::BTreeMap::new();
        for f in &mesh.1 {
            let a = mesh.0[f[0]];
            let b = mesh.0[f[1]];
            let c = mesh.0[f[2]];
            let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let n = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            let dot = (0..3)
                .map(|i| n[i] * (a[i] + b[i] + c[i]) / 3.)
                .sum::<f32>();
            assert!(dot > 0.00001, "{kind}: inward/degenerate face {f:?}");
            for [i, j] in [[f[0], f[1]], [f[1], f[2]], [f[2], f[0]]] {
                *edges.entry((i.min(j), i.max(j))).or_insert(0) += 1;
            }
        }
        assert!(
            edges.values().all(|n| *n == 2),
            "{kind}: open/nonmanifold edge"
        );
        assert!(mesh
            .0
            .iter()
            .flatten()
            .all(|v| v.is_finite() && v.abs() <= 1.00001));
    }
    assert!(primitives::geometry(&Primitive {
            geometry: None,
        source: None,
        version: 1,
        kind: "sphere".into(),
        segments: 10000
    })
    .is_err());
}
#[test]
fn native_sources_are_undoable_portable_and_have_item_viewer_rasters() {
    let mut s = Session::new(editor::blank()).unwrap();
    let before = s.snapshot();
    for kind in ["cube", "sphere", "cylinder"] {
        s.apply(s.revision(), &[Command::AddPrimitive { kind: kind.into() }])
            .unwrap();
    }
    let doc = s.snapshot().document;
    assert_eq!(
        doc.assets.iter().filter(|a| a.primitive.is_some()).count(),
        3
    );
    for item in doc.assets.iter().filter(|a| a.primitive.is_some()) {
        assert!(item.path.is_none());
        let raster = aetherflow_headless::media::raster(item, Time::new(0, 1).unwrap()).unwrap();
        assert!(raster.rgba.chunks_exact(4).any(|p| p[3] > 0));
    }
    let reopened =
        aetherflow_headless::document::Document::parse(&doc.serialize().unwrap()).unwrap();
    aetherflow_headless::media::purge_caches();
    assert_eq!(
        render::at_frame(&doc, 0).unwrap().pixels,
        render::at_frame(&reopened, 0).unwrap().pixels
    );
    for _ in 0..3 {
        s.undo(s.revision()).unwrap();
    }
    assert_eq!(s.snapshot().document, before.document);
    for _ in 0..3 {
        s.redo(s.revision()).unwrap();
    }
    assert_eq!(s.snapshot().document, doc);
}
#[test]
fn native_meshes_share_depth_independent_of_layer_order() {
    let (mut doc, front) = primitives::add(&editor::blank(), "cube").unwrap();
    let (next, back) = primitives::add(&doc, "cube").unwrap();
    doc = next;
    for (id, z, color) in [(&front, 100., [1., 0., 0.]), (&back, 0., [0., 0., 1.])] {
        let l = doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|l| &l.id == id)
            .unwrap();
        let tr = l.object_transform.as_mut().unwrap();
        tr.position[2] = z;
        tr.rotation = [0.; 3];
        let surface = aetherflow_headless::lighting::Surface {
            enabled: true,
            smooth: false,
            imported_normals: false,
            texture: None,
            mapping: Default::default(),
            filter: Default::default(),
            color,
            roughness: 1.,
            specular: 0.,
            emission: 0.,
            ..Default::default()
        };
        let light = aetherflow_headless::lighting::Light {
            ambient: 1.,
            intensity: 0.,
            ..Default::default()
        };
        aetherflow_headless::lighting::set(&mut doc, id, surface, light).unwrap();
    }
    let image = render::at_frame(&doc, 0).unwrap();
    let p = image.pixels[(image.height / 2 * image.width + image.width / 2) as usize];
    assert!(
        p[0] > 0.99 && p[2] < 0.001,
        "Expected red foreground, got {p:?}"
    );
    let order = &mut doc.composition_mut().layer_order;
    let len = order.len();
    order.swap(len - 1, len - 2);
    assert_eq!(render::at_frame(&doc, 0).unwrap().pixels, image.pixels);
    assert!(evaluate::object_transform(
        doc.composition().layers.last().unwrap(),
        Time::new(0, 1).unwrap()
    )
    .unwrap()
    .is_some());
}

#[test]
fn analytic_normals_preserve_caps_and_nonuniform_scale() {
    let basis = [[2., 0., 0.], [0., 3., 0.], [0., 0., 4.]];
    for kind in ["sphere", "cylinder", "cube"] {
        let p = Primitive {
            geometry: None,
            source: None,
            version: 1,
            kind: kind.into(),
            segments: 8,
        };
        let mesh = primitives::geometry(&p).unwrap();
        let normals = primitives::shading_normals(&p, &mesh, basis);
        for (face, normals) in mesh.1.iter().zip(normals) {
            let cap = face
                .iter()
                .all(|i| (mesh.0[*i][1] - mesh.0[face[0]][1]).abs() < 1e-6);
            for (i, n) in face.iter().zip(normals) {
                assert!((n.iter().map(|v| v * v).sum::<f64>() - 1.).abs() < 1e-10);
                if kind == "sphere" || (kind == "cylinder" && !cap) {
                    let v = mesh.0[*i];
                    // Independent ellipsoid/cylinder gradient, not renderer-derived.
                    let expected = [
                        v[0] as f64 / 2.,
                        if kind == "sphere" {
                            v[1] as f64 / 3.
                        } else {
                            0.
                        },
                        v[2] as f64 / 4.,
                    ];
                    let len = expected.iter().map(|v| v * v).sum::<f64>().sqrt();
                    for axis in 0..3 {
                        assert!((n[axis] - expected[axis] / len).abs() < 1e-10);
                    }
                } else if kind == "cylinder" {
                    assert!(n[0].abs() < 1e-10 && n[2].abs() < 1e-10 && n[1].abs() > 0.9999);
                }
            }
        }
        assert!(primitives::shading_normals(&p, &mesh, [[0.; 3]; 3])
            .iter()
            .flatten()
            .flatten()
            .all(|v| v.is_finite()));
    }
}

#[test]
fn smooth_material_command_persists_and_undoes_without_changing_geometry() {
    let base = storage::open(std::path::Path::new("examples/timeline-playground.json")).unwrap();
    let (d, id) = primitives::add(&base, "sphere").unwrap();
    let mut session = Session::new(d.clone()).unwrap();
    let light = aetherflow_headless::lighting::light(&d);
    let surface = aetherflow_headless::lighting::Surface {
        smooth: true,
        ..Default::default()
    };
    let command = Command::Material {
        layer: id.clone(),
        surface: surface.clone(),
        light: light.clone(),
    };
    session.apply(session.revision(), &[command]).unwrap();
    let next = session.snapshot().document;
    assert_eq!(next.assets, d.assets);
    let old = render::at_frame(&d, 0).unwrap();
    let new = render::at_frame(&next, 0).unwrap();
    assert_ne!(old.pixels, new.pixels);
    let reopened: aetherflow_headless::document::Document =
        serde_json::from_slice(&serde_json::to_vec(&next).unwrap()).unwrap();
    reopened.validate().unwrap();
    aetherflow_headless::media::purge_caches();
    assert_eq!(render::at_frame(&reopened, 0).unwrap().pixels, new.pixels);
    let mut invalid = next.clone();
    invalid
        .required_features
        .retain(|v| v != "smooth-primitives.v1");
    assert!(invalid.validate().is_err());
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, d);
    session.redo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, next);
    let revision = session.revision();
    assert!(session
        .apply(
            revision,
            &[Command::Material {
                layer: "missing".into(),
                surface,
                light
            }]
        )
        .is_err());
    assert_eq!(session.snapshot().document, next);
    assert_eq!(session.revision(), revision);
}

#[test]
fn native_planar_decal_is_exactly_two_uv_triangles_and_feature_gated() {
    let p=Primitive{version:1,kind:"plane".into(),segments:32,geometry:None,source:None};
    let mesh=primitives::geometry(&p).unwrap();
    assert_eq!(mesh.0,vec![[-1.,-1.,0.],[1.,-1.,0.],[1.,1.,0.],[-1.,1.,0.]]);
    assert_eq!(mesh.1,vec![[0,1,2],[0,2,3]]);
    let uvs=primitives::texture_coordinates(&p).unwrap();
    assert_eq!(*uvs,vec![Some([[0.,0.],[1.,0.],[1.,1.]]),Some([[0.,0.],[1.,1.],[0.,1.]])]);
    let normals=primitives::shading_normals(&p,&mesh,[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]]);
    assert!(normals.iter().flatten().all(|n|*n==[0.,0.,1.]));
    let mut old=p.clone();old.segments=16;assert!(old.validate().is_err());
    let mut s=Session::new(editor::blank()).unwrap();let before=s.snapshot().document;
    s.apply(s.revision(),&[Command::AddPrimitive{kind:"plane".into()}]).unwrap();
    let d=s.snapshot().document;assert!(d.required_features.iter().any(|f|f==primitives::PLANAR_DECAL_FEATURE));
    let item=d.assets.iter().find(|a|primitives::is_plane(a)).unwrap();assert!(item.path.is_none());
    let layer=d.composition().layers.iter().find(|l|l.source.as_deref()==Some(item.id.as_str())).unwrap();assert!(layer.scene_3d);
    let actual=aetherflow_headless::document::Document::parse(&d.serialize().unwrap()).unwrap();assert_eq!(actual,d);
    let mut bad=d.clone();bad.required_features.retain(|f|f!=primitives::PLANAR_DECAL_FEATURE);assert!(bad.validate().is_err());
    let mut surface=aetherflow_headless::lighting::surface(&d,&layer.id).unwrap();surface.maps.displacement=0.02;
    assert!(aetherflow_headless::lighting::set(&mut d.clone(),&layer.id,surface,Default::default()).is_err());
    let mut surface=aetherflow_headless::lighting::surface(&d,&layer.id).unwrap();surface.transmission=0.5;
    assert!(aetherflow_headless::lighting::set(&mut d.clone(),&layer.id,surface,Default::default()).is_err());
    s.undo(s.revision()).unwrap();assert_eq!(s.snapshot().document,before);
    s.redo(s.revision()).unwrap();assert_eq!(s.snapshot().document,d);
}
