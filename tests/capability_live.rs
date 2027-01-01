use aetherflow_headless::{
    capabilities::{
        dispatch::{self, Grant, Invocation, Outcome},
        live::{Host, Response},
    },
    document::{Shape, Time},
    editor,
    session::{Command, Session},
};
use serde_json::{json, Value};
use std::{path::PathBuf, sync::atomic::AtomicBool};
fn call(session: &Session, cap: &str, args: Value) -> Invocation {
    serde_json::from_value(json!({"version":1,"sessionId":session.session_id(),"expectedRevision":session.revision(),"capability":cap,"arguments":args})).unwrap()
}
fn fixture() -> Session {
    let mut d = editor::blank();
    let c = d.composition_mut();
    c.width = 32;
    c.height = 16;
    let l = &mut c.layers[0];
    l.size = [32., 16.];
    l.position = [0., 0.];
    l.color_linear = [0., 0., 1., 1.];
    l.tracks.clear();
    Session::new(d).unwrap()
}
fn scope(s: &Session) -> (String, String) {
    (
        s.document().composition().id.clone(),
        s.document().composition().layers[0].id.clone(),
    )
}
fn prepare(s: &Session, g: &Grant, cap: &str, args: Value) -> dispatch::PreparedInvocation {
    match dispatch::invoke(s, g, &call(s, cap, args), &AtomicBool::new(false)).unwrap() {
        Outcome::Prepared(p) => p,
        _ => panic!("prepared edit expected"),
    }
}
fn response(rx: aetherflow_headless::capabilities::live::Reply) -> Response {
    rx.recv().unwrap().unwrap()
}
fn ticket(v: Response) -> u64 {
    match v {
        Response::Prepared(v) => v["previewId"].as_u64().unwrap(),
        _ => panic!("prepared response expected"),
    }
}
fn rectangle(w: f64) -> Shape {
    Shape {
        kind: "rectangle".into(),
        points: vec![[0., 0.], [w, 16.]],
    }
}

#[test]
fn worker_queue_targets_actual_owner_scratch_is_retained_and_commit_is_exactly_once() {
    let mut session = fixture();
    let before = session.snapshot();
    let (comp, layer) = scope(&session);
    let mut grant = Grant::read_only(&session, std::slice::from_ref(&comp)).unwrap();
    grant.allow_layer_rename(&session, &comp, &layer).unwrap();
    let mut host = Host::default();
    let client = host.connect(&session, grant).unwrap();
    let request = call(
        &session,
        "layer.rename",
        json!({"compositionId":comp,"layerId":layer,"name":"Scratch name"}),
    );
    let worker = client.clone();
    let rx = std::thread::spawn(move || worker.invoke(request).unwrap())
        .join()
        .unwrap();
    assert!(matches!(
        rx.try_recv(),
        Err(std::sync::mpsc::TryRecvError::Empty)
    ));
    assert_eq!(session.snapshot().document, before.document);
    assert_eq!(host.poll(&session), 1);
    let preview = ticket(response(rx));
    let read = client
        .inspect(preview, comp.clone(), Some(layer.clone()))
        .unwrap();
    host.poll(&session);
    match response(read) {
        Response::Inspected(v) => assert_eq!(v["name"], "Scratch name"),
        _ => panic!("inspection expected"),
    }
    let live = client
        .invoke(call(
            &session,
            "composition.inspect",
            json!({"compositionId":comp}),
        ))
        .unwrap();
    host.poll(&session);
    response(live);
    assert!(host.pending_is_current(&session, client.id(), preview));
    assert_eq!(session.snapshot().document, before.document);
    assert_eq!(
        host.approve(&mut session, client.id(), preview + 100, "Wrong")
            .unwrap_err()
            .code,
        "NO_TRANSACTION"
    );
    host.approve(&mut session, client.id(), preview, "Native task")
        .unwrap();
    assert_eq!(
        session.document().composition().layers[0].name,
        "Scratch name"
    );
    assert_eq!(session.history().actions, ["Native task"]);
    assert_eq!(
        host.approve(&mut session, client.id(), preview, "Again")
            .unwrap_err()
            .code,
        "NO_TRANSACTION"
    );
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, before.document);
    session.redo(session.revision()).unwrap();
    assert_eq!(
        session.document().composition().layers[0].name,
        "Scratch name"
    );
}

#[test]
fn granular_composition_and_geometry_commands_are_atomic_scoped_and_keep_selection() {
    let mut session = fixture();
    let before = session.snapshot().document;
    let (comp, layer) = scope(&session);
    let create = Command::CreateComposition {
        id: "new-comp".into(),
        name: "New".into(),
        width: 64,
        height: 32,
        fps: Time::new(24, 1).unwrap(),
        duration: Time::new(2, 1).unwrap(),
    };
    let bad = Command::SetLayerShape {
        composition: comp.clone(),
        layer: layer.clone(),
        shape: Some(Shape {
            kind: "polygon".into(),
            points: vec![[0., 0.]],
        }),
    };
    assert!(session.apply(0, &[create.clone(), bad]).is_err());
    assert_eq!(session.snapshot().document, before);
    assert_eq!(session.revision(), 0);
    session
        .apply_named(
            0,
            &[
                create,
                Command::SetLayerShape {
                    composition: comp.clone(),
                    layer: layer.clone(),
                    shape: Some(rectangle(8.)),
                },
            ],
            "Atomic geometry task",
        )
        .unwrap();
    assert_eq!(session.document().composition().id, comp);
    assert_eq!(session.document().compositions.len(), 2);
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, before);
    session.redo(session.revision()).unwrap();
    let mut grant = Grant::read_only(&session, std::slice::from_ref(&comp)).unwrap();
    grant.allow_composition_update(&session, &comp).unwrap();
    let update = prepare(
        &session,
        &grant,
        "composition.update",
        json!({"compositionId":comp,"patch":{"name":"Changed only"}}),
    );
    let c = &update
        .inspect(&session, &grant, &comp, &AtomicBool::new(false))
        .unwrap();
    assert_eq!(c["name"], "Changed only");
    assert_eq!(c["width"], 32);
    assert_eq!(
        session.document().composition().name,
        before.composition().name
    );
    assert!(dispatch::invoke(
        &session,
        &grant,
        &call(
            &session,
            "composition.update",
            json!({"compositionId":"new-comp","patch":{"name":"Escape"}})
        ),
        &AtomicBool::new(false)
    )
    .is_err());
    assert!(dispatch::invoke(
        &session,
        &grant,
        &call(
            &session,
            "composition.update",
            json!({"compositionId":comp,"patch":{"width":0}})
        ),
        &AtomicBool::new(false)
    )
    .is_err());
    let mut create_grant = Grant::read_only(&session, &[]).unwrap();
    create_grant.allow_composition_create(&session).unwrap();
    let created = prepare(
        &session,
        &create_grant,
        "composition.create",
        json!({"id":"created-scoped","name":"Created","width":48,"height":24,"fps":{"num":24,"den":1},"duration":{"num":2,"den":1}}),
    );
    assert_eq!(
        created
            .inspect(
                &session,
                &create_grant,
                "created-scoped",
                &AtomicBool::new(false)
            )
            .unwrap()["width"],
        48
    );
    assert!(created
        .inspect(&session, &create_grant, &comp, &AtomicBool::new(false))
        .is_err());
}

#[test]
fn queue_backpressure_cancellation_revision_changes_and_failed_replacement_refuse_approval() {
    let mut session = fixture();
    let (comp, layer) = scope(&session);
    let mut grant = Grant::read_only(&session, std::slice::from_ref(&comp)).unwrap();
    grant.allow_layer_rename(&session, &comp, &layer).unwrap();
    let mut host = Host::default();
    let client = host.connect(&session, grant).unwrap();
    let mut replies = vec![];
    for _ in 0..16 {
        replies.push(client.discover().unwrap());
    }
    assert_eq!(client.discover().err().unwrap().code, "QUEUE_FULL");
    assert_eq!(host.poll(&session), 8);
    assert_eq!(host.poll(&session), 8);
    for rx in replies {
        response(rx);
    }
    let rx = client
        .invoke(call(
            &session,
            "layer.rename",
            json!({"compositionId":comp,"layerId":layer,"name":"Pending"}),
        ))
        .unwrap();
    host.poll(&session);
    let preview = ticket(response(rx));
    let bad = client
        .invoke(call(&session, "replaceDocument", json!({})))
        .unwrap();
    host.poll(&session);
    assert_eq!(
        bad.recv().unwrap().err().unwrap().code,
        "UNKNOWN_CAPABILITY"
    );
    assert_eq!(
        host.approve(&mut session, client.id(), preview, "Old")
            .unwrap_err()
            .code,
        "NO_TRANSACTION"
    );
    let stale = call(
        &session,
        "composition.inspect",
        json!({"compositionId":comp}),
    );
    session
        .apply(
            0,
            &[Command::Name {
                layer: layer.clone(),
                value: "User name".into(),
            }],
        )
        .unwrap();
    let rx = client.invoke(stale).unwrap();
    host.poll(&session);
    assert_eq!(rx.recv().unwrap().err().unwrap().code, "REVISION_CONFLICT");
    let rx = client.discover().unwrap();
    client.cancel();
    host.poll(&session);
    assert_eq!(rx.recv().unwrap().err().unwrap().code, "CANCELLED");
    assert_eq!(session.document().composition().layers[0].name, "User name");
    let other = fixture();
    let g = Grant::read_only(&session, std::slice::from_ref(&comp)).unwrap();
    let next = host.connect(&session, g).unwrap();
    let rx = next.discover().unwrap();
    host.poll(&other);
    assert_eq!(rx.recv().unwrap().err().unwrap().code, "SESSION_CONFLICT");
}

#[test]
fn mask_shape_is_addressed_by_stable_id_and_invalid_shape_is_refused() {
    let mut d = fixture().snapshot().document;
    let (comp, layer) = (
        d.composition().id.clone(),
        d.composition().layers[0].id.clone(),
    );
    d.composition_mut().layers[0]
        .masks
        .push(aetherflow_headless::document::Mask {
            id: Some("plate-mask".into()),
            name: Some("Plate".into()),
            shape: rectangle(16.),
            inverted: false,
            enabled: true,
            mode: "intersect".into(),
            opacity: 1.,
            feather: 0.,
            feather_y: None,
            expansion: 0.,
        });
    editor::feature(&mut d, "shape-masks.v1");
    editor::feature(&mut d, "mask-identities.v1");
    let session = Session::new(d).unwrap();
    let mut grant = Grant::read_only(&session, std::slice::from_ref(&comp)).unwrap();
    grant.allow_geometry(&session, &comp, &layer).unwrap();
    let edit = prepare(
        &session,
        &grant,
        "geometry.maskShape",
        json!({"compositionId":comp,"layerId":layer,"maskId":"plate-mask","shape":rectangle(4.)}),
    );
    let result = edit
        .inspect_layer(&session, &grant, &comp, &layer, &AtomicBool::new(false))
        .unwrap();
    assert_eq!(result["masks"][0]["shape"]["points"][1][0], 4.);
    assert_eq!(
        session.document().composition().layers[0].masks[0]
            .shape
            .points[1][0],
        16.
    );
    assert!(dispatch::invoke(
        &session,
        &grant,
        &call(
            &session,
            "geometry.maskShape",
            json!({"compositionId":comp,"layerId":layer,"maskId":"missing","shape":rectangle(4.)})
        ),
        &AtomicBool::new(false)
    )
    .is_err());
}

struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!("afs-capability-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&p).unwrap();
        Self(p.canonicalize().unwrap())
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
#[ignore = "requires an installed font; explicit phase-2 local qualification"]
fn actual_text_outlines_preserve_typography_fork_shared_sources_persist_and_reject_tampering() {
    use aetherflow_headless::{document::ProjectItem, text};
    let dir = Directory::new();
    let mut d = fixture().snapshot().document;
    d.composition_mut().width = 640;
    d.composition_mut().height = 100;
    let draft = text::TextSource {
        source: Some("shared-text".into()),
        content: "Original".into(),
        font: std::env::var("AFS_TEST_FONT").unwrap_or_else(|_| text::TextSource::default().font),
        size: 18.,
        spacing: 1.5,
        stroke_width: 0.5,
        ..Default::default()
    };
    let svg = text::outlined_text(&draft, 640, 100)
        .expect("An actual font is required for this qualification");
    let original = dir.0.join("original.svg");
    std::fs::write(&original, &svg).unwrap();
    let tree =
        resvg::usvg::Tree::from_data_nested(svg.as_bytes(), &resvg::usvg::Options::default())
            .unwrap();
    d.assets.push(ProjectItem {
        id: "shared-text".into(),
        name: "Text".into(),
        kind: "text".into(),
        size: [tree.size().width() as f64, tree.size().height() as f64],
        path: Some(original.display().to_string()),
        color_linear: [1.; 4],
        duration: None,
        shape: None,
        primitive: None,
        path_geometry: None,
    });
    let mut second = d.composition().layers[0].clone();
    second.id = "shared-instance".into();
    second.source = Some("shared-text".into());
    d.composition_mut().layers[0].source = Some("shared-text".into());
    d.composition_mut().layer_order.push(second.id.clone());
    d.composition_mut().layers.push(second);
    d.extensions
        .insert(text::EXT.into(), json!({"shared-text":draft}));
    for feature in ["live-text.v1", "project-items.v1", "media-sources.v1"] {
        editor::feature(&mut d, feature);
    }
    let mut session = Session::new(d).unwrap();
    let before = session.snapshot().document;
    let (comp, layer) = scope(&session);
    let mut grant = Grant::read_only(&session, std::slice::from_ref(&comp)).unwrap();
    grant
        .allow_text_content(&session, &comp, &layer, &dir.0)
        .unwrap();
    let files = std::fs::read_dir(&dir.0).unwrap().count();
    let no_op = prepare(
        &session,
        &grant,
        "text.content",
        json!({"compositionId":comp,"layerId":layer,"content":"Original"}),
    );
    assert_eq!(no_op.summary()["noChange"], true);
    assert_eq!(
        dispatch::commit(
            &mut session,
            &grant,
            no_op,
            "No-op",
            &AtomicBool::new(false)
        )
        .unwrap(),
        0
    );
    assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), files);
    assert!(!session.can_undo());
    let edit = prepare(
        &session,
        &grant,
        "text.content",
        json!({"compositionId":comp,"layerId":layer,"content":"A substantially longer name"}),
    );
    let observed = edit
        .inspect_layer(&session, &grant, &comp, &layer, &AtomicBool::new(false))
        .unwrap();
    assert_eq!(observed["text"]["content"], "A substantially longer name");
    assert_eq!(observed["text"]["size"], 18.);
    assert_eq!(observed["text"]["spacing"], 1.5);
    assert_eq!(session.snapshot().document, before);
    dispatch::commit(
        &mut session,
        &grant,
        edit,
        "Text task",
        &AtomicBool::new(false),
    )
    .unwrap();
    let target = session.document().composition().layers[0]
        .source
        .as_ref()
        .unwrap();
    assert_ne!(target, "shared-text");
    assert_eq!(
        session.document().composition().layers[1].source.as_deref(),
        Some("shared-text")
    );
    let mut actual = text::source(session.document(), target).unwrap();
    actual.source = draft.source.clone();
    actual.content = draft.content.clone();
    assert_eq!(actual, draft);
    let path = dir.0.join("saved.afp");
    let bytes = aetherflow_headless::storage::project_bytes(session.document(), &path).unwrap();
    std::fs::write(&path, bytes).unwrap();
    assert_eq!(
        aetherflow_headless::storage::open(&path).unwrap(),
        *session.document()
    );
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, before);
    session.redo(session.revision()).unwrap();
    let before = session.snapshot().document;
    let edit = prepare(
        &session,
        &grant,
        "text.content",
        json!({"compositionId":comp,"layerId":layer,"content":"Tamper test"}),
    );
    let id = edit
        .inspect_layer(&session, &grant, &comp, &layer, &AtomicBool::new(false))
        .unwrap()["sourceId"]
        .as_str()
        .unwrap()
        .to_string();
    std::fs::write(dir.0.join(format!("{id}.svg")), b"tampered").unwrap();
    assert_eq!(
        dispatch::commit(&mut session, &grant, edit, "Bad", &AtomicBool::new(false))
            .unwrap_err()
            .code,
        "TEXT_ASSET_CONFLICT"
    );
    assert_eq!(session.snapshot().document, before);
}

#[test]
#[ignore = "requires native Metal/DX12; explicit phase-2 GPU qualification"]
fn gpu_scratch_preview_has_independent_geometry_pixels_and_cancels_after_commit() {
    let mut session = fixture();
    let (comp, layer) = scope(&session);
    let mut grant = Grant::read_only(&session, std::slice::from_ref(&comp)).unwrap();
    grant.allow_geometry(&session, &comp, &layer).unwrap();
    let edit = prepare(
        &session,
        &grant,
        "geometry.layerShape",
        json!({"compositionId":comp,"layerId":layer,"shape":rectangle(8.)}),
    );
    let request = edit
        .preview(&session, &grant, &comp, 0, 1, &AtomicBool::new(false))
        .unwrap();
    assert_eq!(request.provenance(), (session.session_id(), 0, edit.id()));
    let frame = request.render(&AtomicBool::new(false)).unwrap();
    assert_eq!((frame.width(), frame.height()), (32, 16));
    let image = frame.readback_image().unwrap();
    assert_eq!(image.pixels[4 * 32 + 2], [0., 0., 1., 1.]);
    assert_eq!(image.pixels[4 * 32 + 20], [0.; 4]);
    assert!(session.document().composition().layers[0].shape.is_none());
    dispatch::commit(
        &mut session,
        &grant,
        edit,
        "Geometry",
        &AtomicBool::new(false),
    )
    .unwrap();
    let committed = aetherflow_headless::render::at_time_gpu_cancelable(
        session.document(),
        Time::new(0, 1).unwrap(),
        &|| false,
    )
    .unwrap()
    .readback_image()
    .unwrap();
    assert_eq!(committed.pixels, image.pixels);
    assert_eq!(
        request.render(&AtomicBool::new(false)).err().unwrap().code,
        "CANCELLED"
    );
}

#[test]
fn native_text_attempt_budget_and_paths_cannot_be_overridden_by_arguments() {
    let session = fixture();
    let (comp, layer) = scope(&session);
    let dir = Directory::new();
    let mut grant = Grant::read_only(&session, std::slice::from_ref(&comp)).unwrap();
    grant
        .allow_text_content(&session, &comp, &layer, &dir.0)
        .unwrap();
    let args = json!({"compositionId":comp,"layerId":layer,"content":"Test"});
    let mut extra = args.clone();
    extra["directory"] = json!("/tmp/outside");
    assert_eq!(
        dispatch::invoke(
            &session,
            &grant,
            &call(&session, "text.content", extra),
            &AtomicBool::new(false)
        )
        .err()
        .unwrap()
        .code,
        "INVALID_ARGUMENTS"
    );
    for _ in 0..8 {
        assert_eq!(
            dispatch::invoke(
                &session,
                &grant,
                &call(&session, "text.content", args.clone()),
                &AtomicBool::new(false)
            )
            .err()
            .unwrap()
            .code,
            "INVALID_TEXT"
        );
    }
    assert_eq!(
        dispatch::invoke(
            &session,
            &grant,
            &call(&session, "text.content", args),
            &AtomicBool::new(false)
        )
        .err()
        .unwrap()
        .code,
        "LIMIT_EXCEEDED"
    );
    assert!(
        !dispatch::discover(&session, &grant).unwrap()["capabilities"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["id"] == "text.content")
    );
    assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 0);
}

// Bounded prerequisite for chat-driven rough cuts: exercise the existing native
// edit boundary with authored sources before introducing model/transcription work.
#[test]
#[ignore = "Explicit native GPU three-source cut qualification; no model or media downloads"]
fn native_three_source_cut_keeps_source_time_preview_apply_and_undo() {
    let mut doc = editor::blank();
    let mut source = doc.composition().clone();
    source.width = 8;
    source.height = 8;
    source.duration = Time::new(12, 1).unwrap();
    source.fps = Time::new(24, 1).unwrap();
    source.layers.truncate(1);
    let layer = &mut source.layers[0];
    layer.source = None;
    layer.position = [0., 0.];
    layer.size = [8., 8.];
    layer.shape = None;
    layer.opacity = 1.;
    layer.visible = true;
    layer.tracks = vec![serde_json::from_value(json!({"property":"opacity","interpolation":"linear","keys":[{"time":{"num":0,"den":1},"value":0.},{"time":{"num":12,"den":1},"value":1.}]})).unwrap()];
    let mut sources = vec![];
    for (index, color) in [[1., 0., 0., 1.], [0., 1., 0., 1.], [0., 0., 1., 1.]]
        .into_iter()
        .enumerate()
    {
        let mut clip = source.clone();
        clip.id = format!("synthetic-source-{index}");
        clip.layers[0].id = format!("synthetic-content-{index}");
        clip.layers[0].color_linear = color;
        clip.layer_order = vec![clip.layers[0].id.clone()];
        sources.push(clip);
    }
    let target = doc.composition().id.clone();
    doc.composition_mut().layers.clear();
    doc.composition_mut().layer_order.clear();
    doc.composition_mut().width = 8;
    doc.composition_mut().height = 8;
    doc.composition_mut().duration = Time::new(24, 1).unwrap();
    doc.compositions.extend(sources.clone());
    editor::feature(&mut doc, "composition-instances.v1");
    let mut session = Session::new(doc).unwrap();
    let before = session.snapshot().document;
    let mut ids = vec![target.clone()];
    ids.extend(sources.iter().map(|c| c.id.clone()));
    let mut grant = Grant::read_only(&session, &ids).unwrap();
    let root = std::env::temp_dir().canonicalize().unwrap();
    grant
        .allow_creative(
            &session,
            std::slice::from_ref(&target),
            aetherflow_headless::creative::Resources::new(&root, Default::default()).unwrap(),
            false,
        )
        .unwrap();
    let mut host = Host::default();
    let client = host.connect(&session, grant).unwrap();
    let mut ops = vec![];
    for (slot, source) in [2, 0, 1].into_iter().enumerate() {
        let destination = slot as i64 * 8;
        let id = format!("selected-{slot}");
        ops.push(json!({"kind":"instance","source":sources[source].id,"id":id,"name":"Selected synthetic clip","position":[0,0]}));
        ops.push(json!({"kind":"timing","layer":id,"value":{"start":{"num":destination-2,"den":1},"inPoint":{"num":destination,"den":1},"outPoint":{"num":destination+8,"den":1}}}));
    }
    let reply = client
        .invoke(call(
            &session,
            "creative.edit",
            json!({"compositionId":target,"operation":{"kind":"batch","operations":ops}}),
        ))
        .unwrap();
    host.poll(&session);
    let Response::Prepared(summary) = response(reply) else {
        panic!("Expected scratch cut");
    };
    let preview = summary["previewId"].as_u64().unwrap();
    // Check one frame into each selected interval: source second 3, not second
    // 1 or composition second 9/17. Half-open boundaries must not overlap.
    for (slot, channel) in [2, 0, 1].into_iter().enumerate() {
        let reply = client
            .preview(preview, target.clone(), (slot as i64 * 8 + 1) * 24, 1)
            .unwrap();
        host.poll(&session);
        let Response::Preview(request) = response(reply) else {
            panic!();
        };
        let image = request
            .render(&AtomicBool::new(false))
            .unwrap()
            .readback_image()
            .unwrap();
        let pixel = image.pixels[0];
        assert!(
            (pixel[3] - 0.25).abs() < 0.002,
            "Source trim must survive placement: {pixel:?}"
        );
        for (index, value) in pixel[..3].iter().enumerate() {
            if index == channel {
                assert!(*value > 0.2);
            } else {
                assert!(value.abs() < 0.002);
            }
        }
        assert_eq!(session.snapshot().document, before);
    }
    host.approve(
        &mut session,
        client.id(),
        preview,
        "Three synthetic selects",
    )
    .unwrap();
    assert_eq!(session.history().actions.len(), 1);
    for source in &sources {
        assert_eq!(
            session
                .document()
                .compositions
                .iter()
                .find(|c| c.id == source.id),
            Some(source)
        );
    }
    let cut = session
        .document()
        .compositions
        .iter()
        .find(|c| c.id == target)
        .unwrap();
    for second in [0, 8, 16, 24] {
        let visible = cut
            .layers
            .iter()
            .filter(|l| {
                aetherflow_headless::evaluate::layer_enabled(l, Time::new(second, 1).unwrap())
            })
            .count();
        assert_eq!(visible, if second == 24 { 0 } else { 1 });
    }
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, before);
}
