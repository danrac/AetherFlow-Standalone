use aetherflow_headless::{
    lighting, media, primitives, render,
    session::{Command, Session},
    storage,
};
#[test]
fn corner_indices_negative_references_and_missing_normals() {
    let dir = std::env::temp_dir().join(format!("afs-normals-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("corners.obj");
    std::fs::write(&path,"v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nvn 0 0 2\nvn 0 3 0\nf -4//-2 -3//-1 -2//-2 -1//-1 # quad\nf 1 2 3\n").unwrap();
    let mesh = media::mesh_geometry(&path).unwrap();
    let n = media::mesh_normals(&path).unwrap();
    assert_eq!(mesh.1, vec![[0, 1, 2], [0, 2, 3], [0, 1, 2]]);
    assert_eq!(n[0], Some([[0., 0., 1.], [0., 1., 0.], [0., 0., 1.]]));
    assert_eq!(n[1], Some([[0., 0., 1.], [0., 0., 1.], [0., 1., 0.]]));
    assert!(n[2].is_none());
    assert!(std::sync::Arc::ptr_eq(
        &n,
        &media::mesh_normals(&path).unwrap()
    ));
    for (i, bad) in [
        "vn 0 0 0\nf 1//1 2//1 3//1",
        "vn NaN 0 1\nf 1 2 3",
        "vn 0 0 1\nf 1//0 2//1 3//1",
        "vn 0 0 1\nf 1//2 2//1 3//1",
    ]
    .iter()
    .enumerate()
    {
        let p = dir.join(format!("bad-{i}.obj"));
        std::fs::write(&p, format!("v 0 0 0\nv 1 0 0\nv 0 1 0\n{bad}")).unwrap();
        assert!(media::mesh_geometry(&p).is_err());
    }
    std::fs::remove_dir_all(dir).unwrap();
}
#[test]
fn imported_normals_render_persist_and_undo() {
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
        std::fs::canonicalize("examples/mesh-normals/octahedron.obj")
            .unwrap()
            .to_string_lossy()
            .into_owned(),
    );
    let mut s = Session::new(d.clone()).unwrap();
    let light = lighting::light(&d);
    s.apply(
        s.revision(),
        &[Command::Material {
            layer: id,
            surface: lighting::Surface {
                imported_normals: true,
                ..Default::default()
            },
            light,
        }],
    )
    .unwrap();
    let next = s.snapshot().document;
    let a = render::at_frame(&d, 0).unwrap();
    let b = render::at_frame(&next, 0).unwrap();
    assert_ne!(a.pixels, b.pixels);
    let restored: aetherflow_headless::document::Document =
        serde_json::from_slice(&next.serialize().unwrap()).unwrap();
    restored.validate().unwrap();
    media::purge_caches();
    assert_eq!(render::at_frame(&restored, 0).unwrap().pixels, b.pixels);
    let mut bad = next.clone();
    bad.required_features.retain(|v| v != "mesh-normals.v1");
    assert!(bad.validate().is_err());
    s.undo(s.revision()).unwrap();
    assert_eq!(s.snapshot().document, d);
    s.redo(s.revision()).unwrap();
    assert_eq!(s.snapshot().document, next);
}
#[test]
fn normal_transform_is_perpendicular_to_transformed_tangent() {
    let basis = [[2., 1., 0.], [0., 3., 0.], [0., 0., -4.]];
    let n = lighting::transform_normal([1., 1., 0.], basis);
    // Original tangent (1,-1,0) is perpendicular to original normal.
    let tangent = [2., -2., 0.];
    assert!((0..3).map(|i| n[i] * tangent[i]).sum::<f64>().abs() < 1e-12);
    assert!(lighting::transform_normal([1.; 3], [[0.; 3]; 3])
        .iter()
        .all(|v| v.is_finite()));
}
