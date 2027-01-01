use aetherflow_headless::{
    capabilities::{
        dispatch::{self, Grant, Invocation, Outcome},
        live::{Client, Host, Reply, Response},
    },
    document::Shape,
    editor,
    session::{Command, Session},
};
use serde_json::{json, Value};
use std::sync::atomic::AtomicBool;
fn call(s: &Session, cap: &str, args: Value) -> Invocation {
    serde_json::from_value(json!({"version":1,"sessionId":s.session_id(),"expectedRevision":s.revision(),"capability":cap,"arguments":args})).unwrap()
}
fn result(host: &mut Host, s: &Session, reply: Reply) -> aetherflow_headless::Result<Response> {
    host.poll(s);
    reply.recv().unwrap()
}
fn id(value: Response) -> u64 {
    match value {
        Response::Prepared(v) => v["previewId"].as_u64().unwrap(),
        _ => panic!("Expected prepared journal"),
    }
}
fn fixture() -> (Session, Host, Client, String, String) {
    let mut d = editor::blank();
    d.composition_mut().width = 32;
    d.composition_mut().height = 16;
    let l = &mut d.composition_mut().layers[0];
    l.size = [32., 16.];
    l.position = [0., 0.];
    l.tracks.clear();
    l.color_linear = [0., 0., 1., 1.];
    let s = Session::new(d).unwrap();
    let c = s.document().composition().id.clone();
    let l = s.document().composition().layers[0].id.clone();
    let mut g = Grant::read_only(&s, std::slice::from_ref(&c)).unwrap();
    g.allow_layer_rename(&s, &c, &l).unwrap();
    g.allow_geometry(&s, &c, &l).unwrap();
    let mut h = Host::default();
    let client = h.connect(&s, g).unwrap();
    (s, h, client, c, l)
}
fn shape(w: f64) -> Shape {
    Shape {
        kind: "rectangle".into(),
        points: vec![[0., 0.], [w, 16.]],
    }
}
#[test]
fn combined_journal_reads_scratch_rotates_preview_and_commits_one_undo_action() {
    let (mut s, mut h, client, c, l) = fixture();
    let before = s.snapshot().document;
    let rx = client
        .invoke(call(
            &s,
            "layer.rename",
            json!({"compositionId":c,"layerId":l,"name":"Task name"}),
        ))
        .unwrap();
    let first = id(result(&mut h, &s, rx).unwrap());
    let rx = client.preview(first, c.clone(), 0, 1).unwrap();
    let old_handle = match result(&mut h, &s, rx).unwrap() {
        Response::Preview(p) => p,
        _ => panic!("Preview expected"),
    };
    let rx = client
        .extend(
            first,
            call(
                &s,
                "geometry.layerShape",
                json!({"compositionId":c,"layerId":l,"shape":shape(8.)}),
            ),
        )
        .unwrap();
    let next = id(result(&mut h, &s, rx).unwrap());
    assert_ne!(first, next);
    assert_eq!(
        old_handle
            .render(&AtomicBool::new(false))
            .err()
            .unwrap()
            .code,
        "CANCELLED"
    );
    let rx = client
        .extend(
            next,
            call(&s, "layer.inspect", json!({"compositionId":c,"layerId":l})),
        )
        .unwrap();
    match result(&mut h, &s, rx).unwrap() {
        Response::Inspected(v) => {
            assert_eq!(v["name"], "Task name");
            assert_eq!(v["shape"]["points"][1][0], 8.);
            assert_eq!(v["previewId"], next);
        }
        _ => panic!("Inspection expected"),
    }
    assert_eq!(s.snapshot().document, before);
    assert!(h.pending_is_current(&s, client.id(), next));
    assert_eq!(
        h.approve(&mut s, client.id(), first, "Old")
            .unwrap_err()
            .code,
        "NO_TRANSACTION"
    );
    h.approve(&mut s, client.id(), next, "Complete task")
        .unwrap();
    assert_eq!(s.history().actions, ["Complete task"]);
    assert_eq!(s.document().composition().layers[0].name, "Task name");
    assert_eq!(s.document().composition().layers[0].shape, Some(shape(8.)));
    s.undo(s.revision()).unwrap();
    assert_eq!(s.snapshot().document, before);
    s.redo(s.revision()).unwrap();
    assert_eq!(s.document().composition().layers[0].name, "Task name");
}
#[test]
fn failed_extensions_keep_last_valid_state_for_recovery_without_widening_scope() {
    let (s, mut h, client, c, l) = fixture();
    let rx = client
        .invoke(call(
            &s,
            "layer.rename",
            json!({"compositionId":c,"layerId":l,"name":"Valid"}),
        ))
        .unwrap();
    let first = id(result(&mut h, &s, rx).unwrap());
    for (cap, args, code) in [
        ("replaceDocument", json!({}), "UNKNOWN_CAPABILITY"),
        (
            "geometry.layerShape",
            json!({"compositionId":c,"layerId":l,"shape":{"kind":"polygon","points":[[0,0]]}}),
            "INVALID_VALUE",
        ),
        (
            "geometry.layerShape",
            json!({"compositionId":"outside","layerId":l,"shape":shape(3.)}),
            "PERMISSION_DENIED",
        ),
    ] {
        let rx = client.extend(first, call(&s, cap, args)).unwrap();
        assert_eq!(result(&mut h, &s, rx).err().unwrap().code, code);
        assert!(h.pending_is_current(&s, client.id(), first));
    }
    let rx = client
        .extend(
            first,
            call(
                &s,
                "geometry.layerShape",
                json!({"compositionId":c,"layerId":l,"shape":shape(4.)}),
            ),
        )
        .unwrap();
    let next = id(result(&mut h, &s, rx).unwrap());
    assert_ne!(first, next);
    assert_eq!(s.revision(), 0);
}
#[test]
fn newly_created_composition_can_be_edited_and_inspected_but_does_not_grant_existing_resources() {
    let mut s = Session::new(editor::blank()).unwrap();
    let existing = s.document().composition().id.clone();
    let before = s.snapshot().document;
    let mut grant = Grant::read_only(&s, &[]).unwrap();
    grant.allow_composition_create(&s).unwrap();
    let mut h = Host::default();
    let client = h.connect(&s, grant).unwrap();
    let rx=client.invoke(call(&s,"composition.create",json!({"id":"task-output","name":"Draft","width":80,"height":40,"fps":{"num":24,"den":1},"duration":{"num":2,"den":1}}))).unwrap();
    let first = id(result(&mut h, &s, rx).unwrap());
    let rx = client
        .extend(
            first,
            call(
                &s,
                "composition.update",
                json!({"compositionId":existing,"patch":{"name":"Escape"}}),
            ),
        )
        .unwrap();
    assert_eq!(
        result(&mut h, &s, rx).err().unwrap().code,
        "PERMISSION_DENIED"
    );
    let rx = client
        .extend(
            first,
            call(
                &s,
                "composition.update",
                json!({"compositionId":"task-output","patch":{"name":"Final","width":96}}),
            ),
        )
        .unwrap();
    let next = id(result(&mut h, &s, rx).unwrap());
    let rx = client.inspect(next, "task-output".into(), None).unwrap();
    match result(&mut h, &s, rx).unwrap() {
        Response::Inspected(v) => {
            assert_eq!(v["name"], "Final");
            assert_eq!(v["width"], 96);
        }
        _ => panic!("Inspection expected"),
    }
    h.approve(&mut s, client.id(), next, "Create output")
        .unwrap();
    assert_eq!(s.document().composition().id, existing);
    assert_eq!(s.document().compositions.last().unwrap().id, "task-output");
    assert_eq!(s.history().actions.len(), 1);
    s.undo(s.revision()).unwrap();
    assert_eq!(s.snapshot().document, before);
    s.redo(s.revision()).unwrap();
    assert_eq!(s.document().compositions.last().unwrap().name, "Final");
}
#[test]
fn journal_budget_stale_revision_and_cancellation_are_enforced() {
    let (mut s, mut h, client, c, l) = fixture();
    let rx = client
        .invoke(call(
            &s,
            "layer.rename",
            json!({"compositionId":c,"layerId":l,"name":"Step"}),
        ))
        .unwrap();
    let mut last = id(result(&mut h, &s, rx).unwrap());
    for _ in 1..64 {
        let rx = client
            .extend(
                last,
                call(
                    &s,
                    "layer.rename",
                    json!({"compositionId":c,"layerId":l,"name":"Step"}),
                ),
            )
            .unwrap();
        last = id(result(&mut h, &s, rx).unwrap());
    }
    let rx = client
        .extend(
            last,
            call(
                &s,
                "layer.rename",
                json!({"compositionId":c,"layerId":l,"name":"Too many"}),
            ),
        )
        .unwrap();
    assert_eq!(result(&mut h, &s, rx).err().unwrap().code, "LIMIT_EXCEEDED");
    assert!(h.pending_is_current(&s, client.id(), last));
    let rx = client
        .extend(
            last,
            call(&s, "composition.inspect", json!({"compositionId":c})),
        )
        .unwrap();
    assert!(matches!(
        result(&mut h, &s, rx).unwrap(),
        Response::Inspected(_)
    ));
    let stale = call(
        &s,
        "layer.rename",
        json!({"compositionId":c,"layerId":l,"name":"Stale"}),
    );
    s.apply(
        0,
        &[Command::Name {
            layer: l,
            value: "User edit".into(),
        }],
    )
    .unwrap();
    let rx = client.extend(last, stale).unwrap();
    assert!(result(&mut h, &s, rx).is_err());
    assert_eq!(
        h.approve(&mut s, client.id(), last, "Stale")
            .unwrap_err()
            .code,
        "NO_TRANSACTION"
    );
    let rx = client.discover().unwrap();
    client.cancel();
    assert_eq!(result(&mut h, &s, rx).err().unwrap().code, "CANCELLED");
    assert_eq!(s.document().composition().layers[0].name, "User edit");
}
#[test]
fn wrong_grant_cannot_extend_an_existing_journal() {
    let s = Session::new(editor::blank()).unwrap();
    let c = s.document().composition().id.clone();
    let l = s.document().composition().layers[0].id.clone();
    let mut a = Grant::read_only(&s, std::slice::from_ref(&c)).unwrap();
    a.allow_layer_rename(&s, &c, &l).unwrap();
    let mut b = Grant::read_only(&s, std::slice::from_ref(&c)).unwrap();
    b.allow_layer_rename(&s, &c, &l).unwrap();
    let call = call(
        &s,
        "layer.rename",
        json!({"compositionId":c,"layerId":l,"name":"Guarded"}),
    );
    let p = match dispatch::invoke(&s, &a, &call, &AtomicBool::new(false)).unwrap() {
        Outcome::Prepared(p) => p,
        _ => panic!("Expected edit"),
    };
    assert_eq!(
        dispatch::extend(&s, &b, &p, &call, &AtomicBool::new(false))
            .err()
            .unwrap()
            .code,
        "PERMISSION_DENIED"
    );
    assert_eq!(s.revision(), 0);
}
#[test]
#[ignore = "requires native GPU; explicit journal preview qualification"]
fn gpu_preview_renders_accumulated_geometry_and_matches_committed_task() {
    let (mut s, mut h, client, c, l) = fixture();
    let rx = client
        .invoke(call(
            &s,
            "geometry.layerShape",
            json!({"compositionId":c,"layerId":l,"shape":shape(4.)}),
        ))
        .unwrap();
    let first = id(result(&mut h, &s, rx).unwrap());
    let rx = client
        .extend(
            first,
            call(
                &s,
                "geometry.layerShape",
                json!({"compositionId":c,"layerId":l,"shape":shape(12.)}),
            ),
        )
        .unwrap();
    let next = id(result(&mut h, &s, rx).unwrap());
    let rx = client.preview(next, c, 0, 1).unwrap();
    let request = match result(&mut h, &s, rx).unwrap() {
        Response::Preview(p) => p,
        _ => panic!("Preview expected"),
    };
    let image = request
        .render(&AtomicBool::new(false))
        .unwrap()
        .readback_image()
        .unwrap();
    assert_eq!(image.pixels[4 * 32 + 8], [0., 0., 1., 1.]);
    assert_eq!(image.pixels[4 * 32 + 20], [0.; 4]);
    assert!(s.document().composition().layers[0].shape.is_none());
    h.approve(&mut s, client.id(), next, "Geometry task")
        .unwrap();
    let committed = aetherflow_headless::render::at_time_gpu_cancelable(
        s.document(),
        aetherflow_headless::document::Time::new(0, 1).unwrap(),
        &|| false,
    )
    .unwrap()
    .readback_image()
    .unwrap();
    assert_eq!(image.pixels, committed.pixels);
    assert_eq!(s.history().actions.len(), 1);
}
