use aetherflow_headless as af;
use af::{
    document::{Document, Layer, Time},
    ik, parenting3d as p,
    session::{Command, Session},
};
fn time() -> Time {
    Time::new(0, 1).unwrap()
}
fn layer<'a>(d: &'a Document, id: &str) -> &'a Layer {
    d.composition().layers.iter().find(|l| l.id == id).unwrap()
}
fn near(a: [f64; 3], b: [f64; 3]) {
    for i in 0..3 {
        assert!((a[i] - b[i]).abs() < 1e-7, "{a:?} vs {b:?}")
    }
}
fn fixture() -> (Session, String, ik::Constraint) {
    let mut d = af::editor::blank();
    d.composition_mut().width = 160;
    d.composition_mut().height = 128;
    let (mut d, mesh) = af::primitives::add(&d, "cube").unwrap();
    let tr = d
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == mesh)
        .unwrap()
        .object_transform
        .as_mut()
        .unwrap();
    tr.position = [90., 64., 0.];
    tr.scale = [0.2, 0.13, 0.15];
    let c = d.composition().id.clone();
    let mut s = Session::new(d).unwrap();
    for (id, pos) in [
        ("upper", [60., 64., 0.]),
        ("middle", [90., 64., 0.]),
        ("target", [100., 80., 0.]),
        ("pole", [60., 110., 0.]),
    ] {
        s.apply(
            s.revision(),
            &[
                Command::CreateNativeNull {
                    composition: c.clone(),
                    layer_id: id.into(),
                    asset_id: format!("{id}-asset"),
                    name: id.into(),
                    spatial: true,
                },
                Command::Transform3d {
                    layer: id.into(),
                    position: pos,
                    rotation: [0.; 3],
                    scale: [1.; 3],
                },
            ],
        )
        .unwrap();
    }
    for (child, parent) in [("middle", "upper"), (mesh.as_str(), "middle")] {
        s.apply(
            s.revision(),
            &[Command::ParentLayer {
                composition: c.clone(),
                layer: child.into(),
                parent: Some(parent.into()),
                time: time(),
            }],
        )
        .unwrap();
    }
    (
        s,
        mesh,
        ik::Constraint {
            middle: "middle".into(),
            target: "target".into(),
            pole: "pole".into(),
            upper_length: 30.,
            lower_length: 25.,
            min_bend: 0.,
            max_bend: 175.,
            enabled: true,
        },
    )
}
fn origin(d: &Document, id: &str) -> [f64; 3] {
    let l = layer(d, id);
    let tr = af::evaluate::object_transform(l, time()).unwrap().unwrap();
    p::point(p::correction(d, l, time()).unwrap(), tr.position)
}
fn bind(s: &mut Session, c: ik::Constraint) {
    let composition = s.document().composition().id.clone();
    s.apply(
        s.revision(),
        &[Command::SetTwoBoneIk {
            composition,
            layer: "upper".into(),
            constraint: Some(c),
        }],
    )
    .unwrap();
}
#[test]
fn native_two_bone_constraint_reaches_moves_child_fk_undo_reopen() {
    let (mut s, mesh, c) = fixture();
    let before = s.document().clone();
    let geom = |d: &Document| {
        af::scene3d::selection_geometry(d, layer(d, &mesh), time())
            .unwrap()
            .0
    };
    bind(&mut s, c.clone());
    let active = s.document().clone();
    assert_ne!(geom(&active), geom(&before));
    near(origin(&active, "upper"), [60., 64., 0.]);
    let middle = origin(&active, "middle");
    assert!(((middle[0] - 60.).hypot(middle[1] - 64.) - 30.).abs() < 1e-7);
    let old = geom(&active);
    s.apply(
        s.revision(),
        &[Command::Transform3d {
            layer: "target".into(),
            position: [68., 36., 10.],
            rotation: [0.; 3],
            scale: [1.; 3],
        }],
    )
    .unwrap();
    assert_ne!(geom(s.document()), old);
    let moved = s.document().clone();
    assert_eq!(Document::parse(&moved.serialize().unwrap()).unwrap(), moved);
    let mut disabled = c.clone();
    disabled.enabled = false;
    bind(&mut s, disabled);
    assert_eq!(geom(s.document()), geom(&before));
    s.undo(s.revision()).unwrap();
    assert_eq!(s.document(), &moved);
    s.undo(s.revision()).unwrap();
    assert_eq!(s.document(), &active);
    s.undo(s.revision()).unwrap();
    assert_eq!(s.document(), &before);
    let mut invalid = c;
    invalid.target = invalid.middle.clone();
    assert!(ik::set(&before, "upper", Some(invalid)).is_err());
}
#[test]
#[ignore = "exclusive native Metal"]
fn actual_native_two_bone_ik_child_render_and_fk_restore() {
    let (mut s, _mesh, c) = fixture();
    let draw = |d: &Document| {
        af::gpu_scene::take_used();
        let im = af::render::at_time_gpu_cancelable(d, time(), &|| false)
            .unwrap()
            .readback_image()
            .unwrap();
        assert!(af::gpu_scene::take_used());
        im.pixels
    };
    let before = draw(s.document());
    bind(&mut s, c.clone());
    assert_ne!(draw(s.document()), before);
    let mut c = c;
    c.enabled = false;
    bind(&mut s, c);
    assert_eq!(draw(s.document()), before);
}

#[test]
fn actual_mcp_two_bone_create_edit_remove_inspection_and_scope() {
    use af::capabilities::{
        control::{Headless, Request},
        dispatch::{Grant, Invocation},
    };
    use serde_json::json;
    use std::sync::atomic::AtomicBool;
    let (mut s, _mesh, c) = fixture();
    let before = s.document().clone();
    let root = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("ik-native-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&root).unwrap();
    struct Clean(std::path::PathBuf);
    impl Drop for Clean {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _clean = Clean(root.clone());
    let comp = before.composition().id.clone();
    let resources = af::creative::Resources::new(&root, Default::default()).unwrap();
    let create = json!({"kind":"twoBoneIk","layer":"upper","constraint":c});
    let commands = af::creative::commands(
        &before,
        &comp,
        serde_json::from_value(create.clone()).unwrap(),
        &resources,
    )
    .unwrap();
    let rev = s.revision();
    s.apply(rev, &commands).unwrap();
    assert_eq!(s.revision(), rev + 1);
    let active = s.document().clone();
    assert_eq!(ik::get(&active, "upper"), Some(c.clone()));
    assert_eq!(
        Document::parse(&active.serialize().unwrap()).unwrap(),
        active
    );
    let mut changed = c.clone();
    changed.enabled = false;
    let edit = json!({"kind":"twoBoneIk","layer":"upper","constraint":changed});
    let commands = af::creative::commands(
        s.document(),
        &comp,
        serde_json::from_value(edit.clone()).unwrap(),
        &resources,
    )
    .unwrap();
    s.apply(s.revision(), &commands).unwrap();
    assert!(!ik::get(s.document(), "upper").unwrap().enabled);
    let remove = json!({"kind":"removeTwoBoneIk","layer":"upper"});
    let commands = af::creative::commands(
        s.document(),
        &comp,
        serde_json::from_value(remove.clone()).unwrap(),
        &resources,
    )
    .unwrap();
    s.apply(s.revision(), &commands).unwrap();
    assert!(ik::get(s.document(), "upper").is_none());
    s.undo(s.revision()).unwrap();
    assert!(!ik::get(s.document(), "upper").unwrap().enabled);
    s.undo(s.revision()).unwrap();
    assert_eq!(s.document(), &active);
    s.undo(s.revision()).unwrap();
    assert_eq!(s.document(), &before);
    // Exercise real native MCP dispatch and exact pending preview inspection for each operation.
    for (doc, operation, expected) in [
        (before.clone(), create.clone(), Some(true)),
        (active.clone(), edit, Some(false)),
        (active.clone(), remove, None),
    ] {
        let session = Session::new(doc).unwrap();
        let sid = session.session_id();
        let rev = session.revision();
        let mut g = Grant::read_only(&session, &[comp.clone()]).unwrap();
        g.allow_creative(
            &session,
            &[comp.clone()],
            af::creative::Resources::new(&root, Default::default()).unwrap(),
            false,
        )
        .unwrap();
        let mut h = Headless::new(session, g).unwrap();
        let call = |h: &mut Headless, cap: &str, args: serde_json::Value, p: Option<u64>| {
            h.call(
                &Request::Invoke {
                    invocation: Invocation {
                        version: 1,
                        session_id: sid,
                        expected_revision: rev,
                        capability: cap.into(),
                        arguments: args,
                    },
                    preview: p,
                },
                &AtomicBool::new(false),
            )
        };
        let schema = call(
            &mut h,
            "creative.operations",
            json!({"kinds":["twoBoneIk","removeTwoBoneIk"]}),
            None,
        )
        .unwrap()
        .value;
        assert!(schema["operationSchema"].to_string().contains("twoBoneIk"));
        let denied = call(
            &mut h,
            "creative.edit",
            json!({"compositionId":"not-granted","operation":operation.clone()}),
            None,
        );
        assert!(denied.is_err());
        let prepared = call(
            &mut h,
            "creative.edit",
            json!({"compositionId":comp,"operation":operation}),
            None,
        )
        .unwrap()
        .value;
        let p = prepared["previewId"].as_u64().unwrap();
        let view = call(
            &mut h,
            "layer.inspect",
            json!({"compositionId":comp,"layerId":"target"}),
            Some(p),
        )
        .unwrap()
        .value;
        if let Some(enabled) = expected {
            assert_eq!(view["twoBoneIK"]["role"], "target");
            assert_eq!(view["twoBoneIK"]["constraint"]["enabled"], enabled);
        } else {
            assert!(view.get("twoBoneIK").is_none());
        }
    }
    // Direct owner command cannot remove or overwrite a different composition's rig.
    assert!(ik::assign(&active, "wrong-composition", "upper", None).is_err());
    let mut invalid = c;
    invalid.target = "not-in-comp".into();
    assert!(ik::assign(&before, &comp, "upper", Some(invalid)).is_err());
}
