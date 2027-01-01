#[path = "gpu_test_support.rs"]
mod gpu_test_support;
use aetherflow_headless::{
    capabilities::{
        control::{Endpoint, Headless, Output, Request},
        dispatch::{Grant, Invocation},
        ipc,
        live::Host,
    },
    creative, editor,
    session::{Command, Session},
    storage,
};
use serde_json::{json, Value};
use aetherflow_headless::{document::Time, lighting};
use grazing_renderer_native::{grazing_save_draw,grazing_edit_native};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
struct Scratch {
    root: PathBuf,
}
impl Scratch {
    fn new() -> Self {
        let root = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("afs-creative-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        Self { root }
    }
    fn resources(&self) -> creative::Resources {
        creative::Resources::new(&self.root, creative::system_fonts()).unwrap()
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}
fn setup(scratch: &Scratch, commit: bool) -> Headless {
    let session = Session::new(editor::blank()).unwrap();
    let ids = session
        .document()
        .compositions
        .iter()
        .map(|c| c.id.clone())
        .collect::<Vec<_>>();
    let mut grant = Grant::read_only(&session, &ids).unwrap();
    grant
        .allow_creative(&session, &[], scratch.resources(), true)
        .unwrap();
    if commit {
        grant.allow_task_commit(&session).unwrap();
    }
    grant
        .allow_save_new(&session, scratch.root.join("project.afp"))
        .unwrap();
    Headless::new(session, grant).unwrap()
}
fn call(host: &mut Headless, request: Request) -> aetherflow_headless::Result<Output> {
    host.call(&request, &AtomicBool::new(false))
}
fn context(host: &mut Headless) -> Value {
    call(host, Request::Context).unwrap().value
}
fn invoke(
    host: &mut Headless,
    ctx: &Value,
    preview: Option<u64>,
    cap: &str,
    args: Value,
) -> aetherflow_headless::Result<Output> {
    call(
        host,
        Request::Invoke {
            invocation: Invocation {
                version: 1,
                session_id: ctx["sessionId"].as_u64().unwrap(),
                expected_revision: ctx["revision"].as_u64().unwrap(),
                capability: cap.into(),
                arguments: args,
            },
            preview,
        },
    )
}
fn create(host: &mut Headless, ctx: &Value) -> u64 {
    invoke(host,ctx,None,"composition.create",json!({"id":"creative-comp","name":"Independent native construction","width":1920,"height":1080,"fps":{"num":30,"den":1},"duration":{"num":10,"den":1}})).unwrap().value["previewId"].as_u64().unwrap()
}
#[test]
#[ignore = "requires native GPU; run in creative GPU qualification"]
fn general_authoring_native_editability_atomic_history_and_save_reopen() {
    let scratch = Scratch::new();
    let mut host = setup(&scratch, true);
    let ctx = context(&mut host);
    let original = ctx["activeCompositionId"].clone();
    let mut preview = create(&mut host, &ctx);
    for op in [
        json!({"kind":"shape","id":"bar","name":"Editable geometric layer","size":[80,400],"position":[120,200],"color":[0.1,0.6,0.3,1]}),
        json!({"kind":"track","layer":"bar","track":{"property":"scale","interpolation":"smooth","keys":[{"time":{"num":0,"den":1},"value":[1,0.02]},{"time":{"num":1,"den":1},"value":[1,1]}]}}),
    ] {
        preview = invoke(
            &mut host,
            &ctx,
            Some(preview),
            "creative.edit",
            json!({"compositionId":"creative-comp","operation":op}),
        )
        .unwrap()
        .value["previewId"]
            .as_u64()
            .unwrap();
    }
    let fonts = call(&mut host, Request::Discover).unwrap();
    assert!(fonts.value["capabilities"]
        .as_array()
        .unwrap()
        .iter()
        .any(|t| t["id"] == "creative.edit"));
    let font = creative::system_fonts()
        .keys()
        .find(|k| k.as_str() == "arial")
        .cloned()
        .unwrap_or_else(|| {
            creative::system_fonts()
                .keys()
                .next()
                .expect("Native editable text test requires an installed host font")
                .clone()
        });
    preview=invoke(&mut host,&ctx,Some(preview),"creative.edit",json!({"compositionId":"creative-comp","operation":{"kind":"text","id":"label","name":"Editable source text","position":[120,120],"style":{"content":"Native editable text","fontId":font,"size":40}}})).unwrap().value["previewId"].as_u64().unwrap();
    let layer = invoke(
        &mut host,
        &ctx,
        Some(preview),
        "layer.inspect",
        json!({"compositionId":"creative-comp","layerId":"label"}),
    )
    .unwrap()
    .value;
    assert_eq!(layer["text"]["content"], "Native editable text");
    assert_eq!(context(&mut host)["revision"], 0);
    let findings = invoke(
        &mut host,
        &ctx,
        Some(preview),
        "design.diagnostics",
        json!({"compositionId":"creative-comp","frames":[0,30,299]}),
    )
    .unwrap()
    .value;
    assert_eq!(findings["validDocument"], true);
    let id = ctx["sessionId"].as_u64().unwrap();
    let premature = call(
        &mut host,
        Request::Commit {
            session: id,
            revision: 0,
            preview,
            label: "Must require observation".into(),
        },
    )
    .unwrap_err();
    assert_eq!(premature.code, "CREATIVE_VALIDATION_REQUIRED");
    let observed = call(
        &mut host,
        Request::Render {
            session: id,
            revision: 0,
            preview,
            composition: "creative-comp".into(),
            frame: 30,
            divisor: 2,
        },
    )
    .unwrap();
    assert_eq!(observed.images.len(), 1);

    call(
        &mut host,
        Request::Commit {
            session: id,
            revision: 0,
            preview,
            label: "General authoring fixture".into(),
        },
    )
    .unwrap();
    let revision = context(&mut host)["revision"].as_u64().unwrap();
    assert_eq!(revision, 1);
    call(
        &mut host,
        Request::Undo {
            session: id,
            revision,
            redo: false,
        },
    )
    .unwrap();
    let revision = context(&mut host)["revision"].as_u64().unwrap();
    assert!(call(
        &mut host,
        Request::Undo {
            session: id,
            revision,
            redo: false
        }
    )
    .is_err());
    call(
        &mut host,
        Request::Undo {
            session: id,
            revision,
            redo: true,
        },
    )
    .unwrap();
    let revision = context(&mut host)["revision"].as_u64().unwrap();
    call(
        &mut host,
        Request::Activate {
            session: id,
            revision,
            composition: "creative-comp".into(),
        },
    )
    .unwrap();
    let revision = context(&mut host)["revision"].as_u64().unwrap();
    call(
        &mut host,
        Request::Save {
            session: id,
            revision,
        },
    )
    .unwrap();
    let reopened = storage::open(&scratch.root.join("project.afp")).unwrap();
    assert_eq!(reopened.composition().id, "creative-comp");
    assert!(reopened
        .composition()
        .layers
        .iter()
        .any(|l| l.id == "bar" && l.tracks.len() == 1));
    let l = reopened
        .composition()
        .layers
        .iter()
        .find(|l| l.id == "label")
        .unwrap();
    assert_eq!(
        aetherflow_headless::text::source(&reopened, l.source.as_deref().unwrap())
            .unwrap()
            .content,
        "Native editable text"
    );
    assert!(reopened
        .compositions
        .iter()
        .any(|c| json!(c.id) == original));
    std::fs::write(scratch.root.join("project.afp"), b"external change").unwrap();
    assert!(call(
        &mut host,
        Request::Save {
            session: id,
            revision
        }
    )
    .is_err());
    assert_eq!(
        std::fs::read(scratch.root.join("project.afp")).unwrap(),
        b"external change"
    );
}
#[test]
fn no_scope_escalation_stale_proposals_and_immutable_outline_refusal() {
    let scratch = Scratch::new();
    let mut host = setup(&scratch, false);
    let ctx = context(&mut host);
    let preview = create(&mut host, &ctx);
    let denied=invoke(&mut host,&ctx,Some(preview),"creative.edit",json!({"compositionId":ctx["activeCompositionId"],"operation":{"kind":"shape","id":"bad","name":"Unauthorized existing edit","size":[10,10],"position":[0,0],"color":[1,1,1,1]}})).unwrap_err();
    assert_eq!(denied.code, "PERMISSION_DENIED");
    assert!(call(
        &mut host,
        Request::Commit {
            session: ctx["sessionId"].as_u64().unwrap(),
            revision: 0,
            preview,
            label: "Not authorized".into()
        }
    )
    .is_err());
    assert!(invoke(&mut host,&ctx,Some(preview),"creative.edit",json!({"compositionId":"creative-comp","operation":{"kind":"text","id":"bad","name":"No arbitrary font path","position":[0,0],"style":{"content":"x","fontId":"/etc/passwd","size":20}}})).is_err());
    let mut session = Session::new(editor::blank()).unwrap();
    session
        .apply(
            0,
            &[Command::CreateComposition {
                id: "creative-comp".into(),
                name: "Tamper capture".into(),
                width: 640,
                height: 360,
                fps: aetherflow_headless::document::Time { num: 30, den: 1 },
                duration: aetherflow_headless::document::Time { num: 3, den: 1 },
            }],
        )
        .unwrap();
    let font = creative::system_fonts()
        .keys()
        .find(|id| id.as_str() == "arial")
        .unwrap()
        .clone();
    let op:creative::Operation=serde_json::from_value(json!({"kind":"text","id":"text","name":"Tamper test","position":[0,0],"style":{"content":"unchanged","fontId":font,"size":20}})).unwrap();
    let commands = creative::commands(
        session.document(),
        "creative-comp",
        op,
        &scratch.resources(),
    )
    .unwrap();
    let before = session.snapshot().document;
    for entry in std::fs::read_dir(&scratch.root).unwrap().flatten() {
        if entry.path().extension().is_some_and(|e| e == "svg") {
            std::fs::write(entry.path(), b"tampered").unwrap();
        }
    }
    assert_eq!(
        session.apply(1, &commands).unwrap_err().code,
        "TEXT_ASSET_CONFLICT"
    );
    assert_eq!(session.snapshot().document, before);
}
#[test]
fn live_ipc_uses_actual_owner_and_rejects_concurrent_user_revision() {
    let scratch = Scratch::new();
    let mut session = Session::new(editor::blank()).unwrap();
    let c = session.document().composition().id.clone();
    let l = session.document().composition().layers[0].id.clone();
    let mut grant = Grant::read_only(&session, std::slice::from_ref(&c)).unwrap();
    grant
        .allow_creative(&session, &[], scratch.resources(), true)
        .unwrap();
    grant.allow_task_commit(&session).unwrap();
    let mut host = Host::default();
    let client = host.connect(&session, grant).unwrap();
    let endpoint = scratch.root.join("endpoint.json");
    let server = ipc::Server::start(client, &endpoint, session.session_id());
    if cfg!(windows) {
        assert!(matches!(server,Err(e) if e.code=="UNSUPPORTED_PLATFORM"));
        assert!(!endpoint.exists());
        return;
    }
    let server = server.unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let path = endpoint.clone();
    let id = session.session_id();
    let done = Arc::new(AtomicBool::new(false));
    let worker_done = done.clone();
    std::thread::spawn(move || {
        let result: aetherflow_headless::Result<(Output, Output)> = (|| {
            let mut remote = ipc::Remote::load(&path)?;
            let ctx = remote.execute(&Request::Context, &AtomicBool::new(false))?;
            let created=remote.execute(&Request::Invoke{invocation:Invocation{version:1,session_id:id,expected_revision:0,capability:"composition.create".into(),arguments:json!({"id":"remote-comp","name":"Live IPC native composition","width":1280,"height":720,"fps":{"num":30,"den":1},"duration":{"num":3,"den":1}})},preview:None},&AtomicBool::new(false))?;
            Ok((ctx, created))
        })();
        let _ = tx.send(result);
        worker_done.store(true, Ordering::Release);
    });
    let start = Instant::now();
    while !done.load(Ordering::Acquire) {
        host.poll_mut(&mut session);
        assert!(start.elapsed() < Duration::from_secs(15));
        std::thread::sleep(Duration::from_millis(5));
    }
    let (ctx, created): (Output, Output) = rx.recv().unwrap().unwrap();
    assert_eq!(ctx.value["sessionId"], id);
    assert_eq!(session.revision(), 0);
    let preview = created.value["previewId"].as_u64().unwrap();
    session
        .apply(
            0,
            &[Command::Name {
                layer: l,
                value: "Concurrent user edit".into(),
            }],
        )
        .unwrap();
    let path = endpoint.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut remote = ipc::Remote::load(&path).unwrap();
        tx.send(remote.execute(
            &Request::Commit {
                session: id,
                revision: 0,
                preview,
                label: "Stale must fail".into(),
            },
            &AtomicBool::new(false),
        ))
        .unwrap();
    });
    let start = Instant::now();
    loop {
        host.poll_mut(&mut session);
        match rx.try_recv() {
            Ok(result) => {
                assert_eq!(result.unwrap_err().code, "REVISION_CONFLICT");
                break;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                assert!(start.elapsed() < Duration::from_secs(15));
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(e) => panic!("{e}"),
        }
    }
    assert!(!session
        .document()
        .compositions
        .iter()
        .any(|c| c.id == "remote-comp"));
    assert_eq!(
        session.document().composition().layers[0].name,
        "Concurrent user edit"
    );
    drop(server);
    assert!(!endpoint.exists());
}
#[test]
fn nested_raw_document_replacement_is_not_a_scoped_creative_command() {
    let mut session = Session::new(editor::blank()).unwrap();
    let before = session.snapshot().document;
    let comp = before.composition().id.clone();
    assert!(session
        .apply(
            0,
            &[Command::InComposition {
                composition: comp,
                command: Box::new(Command::ReplaceDocument {
                    document: editor::demo()
                })
            }]
        )
        .is_err());
    assert_eq!(session.snapshot().document, before);
}

#[test]
fn host_captured_protected_properties_cannot_be_replaced_by_model_arguments() {
    use aetherflow_headless::capabilities::dispatch::{
        self,
        preservation::{Property, Target},
    };
    let scratch = Scratch::new();
    let session = Session::new(editor::blank()).unwrap();
    let comp = session.document().composition().id.clone();
    let layer = session.document().composition().layers[0].id.clone();
    let mut grant = Grant::read_only(&session, std::slice::from_ref(&comp)).unwrap();
    grant
        .allow_creative(
            &session,
            std::slice::from_ref(&comp),
            scratch.resources(),
            false,
        )
        .unwrap();
    grant
        .protect(
            &session,
            Target {
                composition_id: comp.clone(),
                layer_id: layer.clone(),
                property: Property::Position,
            },
        )
        .unwrap();
    let request = Invocation {
        version: 1,
        session_id: session.session_id(),
        expected_revision: 0,
        capability: "creative.edit".into(),
        arguments: json!({"compositionId":comp,"operation":{"kind":"property","layer":layer,"property":"position","value":[4,5]}}),
    };
    let result = dispatch::invoke(&session, &grant, &request, &AtomicBool::new(false));
    assert!(matches!(result,Err(e) if e.code=="PROTECTED_PROPERTY"));
    assert_eq!(session.revision(), 0);
}

#[test]
fn layout_checks_are_opt_in_measured_and_bounded() {
    use creative::{layout_diagnostics, LayoutCheck};
    let mut result = json!({"frames":[0],"issues":[],"measurements":[{"layerId":"a","frame":0,"bounds":[0,0,20,20]},{"layerId":"b","frame":0,"bounds":[10,1,30,21]},{"layerId":"c","frame":0,"bounds":[60,4,80,24]}]});
    layout_diagnostics(&mut result, &[]).unwrap();
    assert_eq!(result["issues"], json!([]));
    layout_diagnostics(
        &mut result,
        &[
            LayoutCheck::Alignment {
                layers: vec!["a".into(), "b".into()],
                axis: "y".into(),
                tolerance: 0.5,
            },
            LayoutCheck::Spacing {
                layers: vec!["a".into(), "b".into(), "c".into()],
                axis: "x".into(),
                tolerance: 1.,
            },
            LayoutCheck::Overlap {
                layers: vec!["a".into(), "b".into()],
            },
        ],
    )
    .unwrap();
    assert_eq!(result["issues"][0]["centerSpreadPixels"], 1.);
    assert_eq!(result["issues"][1]["gapsPixels"], json!([-10., 30.]));
    assert_eq!(
        result["issues"][2]["sourceAabbIntersectionPixelsSquared"],
        190.
    );
    assert!(result["issues"]
        .as_array()
        .unwrap()
        .iter()
        .all(|i| i["severity"] == "warning"));
    assert!(layout_diagnostics(
        &mut result,
        &[LayoutCheck::Overlap {
            layers: vec!["a".into(), "missing".into()]
        }]
    )
    .is_err());
}

#[test]
fn reference_retrieval_checks_artist_approval_paths_and_changed_content() {
    use aetherflow_headless::creative_knowledge::{load_references, reference_image, search};
    let scratch = Scratch::new();
    let image = scratch.root.join("reference.png");
    image::RgbaImage::from_pixel(2, 2, image::Rgba([20, 40, 60, 255]))
        .save(&image)
        .unwrap();
    let bytes = std::fs::read(&image).unwrap();
    let mut manifest = json!([{"id":"original-editorial-study","kind":"image","description":"Editorial chart study","designIntent":"Clear hierarchy","structure":"Large title and data","animation":"Staggered reveal","techniques":["contrast"],"applicability":["information design"],"rights":"Original local test output","provenance":"Native test fixture","approvedBy":"test operator","approvedAt":"2026-12-14","relativePath":"reference.png","sha256":aetherflow_headless::creative_knowledge::content_sha256(&bytes)}]);
    let path = scratch.root.join("references.json");
    std::fs::write(&path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    let references = load_references(&scratch.root).unwrap();
    assert_eq!(
        search("editorial chart", 4, &references, "references").unwrap()["results"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        reference_image(&references, "original-editorial-study").unwrap()["image"]["mimeType"],
        "image/png"
    );
    std::fs::write(&image, b"changed").unwrap();
    assert_eq!(
        reference_image(&references, "original-editorial-study")
            .unwrap_err()
            .code,
        "REFERENCE_CHANGED"
    );
    manifest[0]["relativePath"] = json!("../escape.png");
    std::fs::write(&path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    assert!(matches!(load_references(&scratch.root),Err(e) if e.code=="PERMISSION_DENIED"));
    manifest[0]["approvedBy"] = json!("");
    std::fs::write(&path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    assert!(matches!(load_references(&scratch.root),Err(e) if e.code=="INVALID_REFERENCE"));
}

#[test]
fn native_asset_instances_require_read_scope_and_nesting_refuses_cycles_atomically() {
    use aetherflow_headless::capabilities::dispatch;
    let scratch = Scratch::new();
    let mut doc = editor::blank();
    let comp = doc.composition().id.clone();
    doc.assets.push(aetherflow_headless::document::ProjectItem {
        primitive: None,
        path_geometry: None,
        shape: None,
        path: None,
        duration: None,
        id: "private-source".into(),
        name: "Unassigned asset".into(),
        kind: "solid".into(),
        size: [40., 40.],
        color_linear: [1.; 4],
    });
    aetherflow_headless::editor::feature(&mut doc, "project-items.v1");
    let s = Session::new(doc).unwrap();
    let mut grant = Grant::read_only(&s, std::slice::from_ref(&comp)).unwrap();
    grant
        .allow_creative(&s, std::slice::from_ref(&comp), scratch.resources(), false)
        .unwrap();
    let request = Invocation {
        version: 1,
        session_id: s.session_id(),
        expected_revision: 0,
        capability: "creative.edit".into(),
        arguments: json!({"compositionId":comp,"operation":{"kind":"instance","source":"private-source","id":"asset-instance","name":"Native source instance","position":[30,40]}}),
    };
    assert!(
        matches!(dispatch::invoke(&s,&grant,&request,&AtomicBool::new(false)),Err(e) if e.code=="PERMISSION_DENIED")
    );
    let surface = aetherflow_headless::lighting::Surface {
        texture: Some("private-source".into()),
        ..Default::default()
    };
    let material = Invocation {
        arguments: json!({"compositionId":comp,"operation":{"kind":"material","layer":s.document().composition().layers[0].id,"surface":surface,"light":aetherflow_headless::lighting::Light::default()}}),
        ..request.clone()
    };
    assert!(
        matches!(dispatch::invoke(&s,&grant,&material,&AtomicBool::new(false)),Err(e) if e.code=="PERMISSION_DENIED")
    );
    grant
        .allow_asset_sources(&s, &["private-source".into()])
        .unwrap();
    assert!(dispatch::invoke(&s, &grant, &request, &AtomicBool::new(false)).is_ok());
    let recursive = Invocation {
        arguments: json!({"compositionId":comp,"operation":{"kind":"instance","source":comp,"id":"recursive","name":"Invalid self reference","position":[0,0]}}),
        ..request
    };
    assert!(dispatch::invoke(&s, &grant, &recursive, &AtomicBool::new(false)).is_err());
    assert_eq!(s.revision(), 0);
    assert_eq!(s.document().composition().layers.len(), 1);
}

#[test]
#[ignore = "requires native GPU; exact cell/alpha contact-sheet oracle"]
fn contact_sheet_native_gpu_preserves_prescribed_cells_and_transparent_unused_region() {
    use aetherflow_headless::{
        capabilities::dispatch,
        document::{Key, Time, Track},
    };
    let mut doc = editor::blank();
    let c = doc.composition_mut();
    c.width = 160;
    c.height = 90;
    c.duration = Time { num: 2, den: 1 };
    c.fps = Time { num: 30, den: 1 };
    c.layers = vec![
        creative::solid(
            "red".into(),
            "Red".into(),
            [160., 90.],
            [0., 0.],
            [1., 0., 0., 1.],
            None,
        ),
        creative::solid(
            "blue".into(),
            "Blue".into(),
            [160., 90.],
            [0., 0.],
            [0., 0., 1., 1.],
            None,
        ),
    ];
    c.layer_order = vec!["red".into(), "blue".into()];
    c.layers[1].tracks = vec![Track {
        property: "opacity".into(),
        interpolation: "linear".into(),
        keys: vec![
            Key {
                time: Time { num: 0, den: 1 },
                value: json!(0),
                tangents: None,
            },
            Key {
                time: Time { num: 1, den: 1 },
                value: json!(1),
                tangents: None,
            },
        ],
    }];
    let s = Session::new(doc).unwrap();
    let comp = s.document().composition().id.clone();
    let grant = Grant::read_only(&s, std::slice::from_ref(&comp)).unwrap();
    let request =
        dispatch::preview_current(&s, &grant, &comp, 0, 1, &AtomicBool::new(false)).unwrap();
    let started = Instant::now();
    let (gpu, receipt) = request
        .contact_sheet(&[0, 30, 59], 2, &AtomicBool::new(false))
        .unwrap();
    let cold_wall = started.elapsed();
    let image = gpu.readback_image().unwrap();
    assert_eq!((image.width, image.height), (320, 180));
    assert_eq!(
        receipt["cells"][1]["boundsXYWH"],
        json!([160., 0., 160., 90.])
    );
    // Independent scalar oracle: exact opaque endpoint colours, and a transparent
    // empty fourth tile. No CPU compositor supplies the expected production pixels.
    for y in 0..180 {
        for x in 0..320 {
            let expected = if y < 90 && x < 160 {
                [1., 0., 0., 1.]
            } else if y < 90 || x < 160 {
                [0., 0., 1., 1.]
            } else {
                [0.; 4]
            };
            let actual = image.pixels[(y * 320 + x) as usize];
            for channel in 0..4 {
                assert!(
                    (actual[channel] - expected[channel]).abs() <= 1e-6,
                    "cell pixel {x},{y}, channel {channel}: {:?}",
                    actual
                );
            }
        }
    }
    let started = Instant::now();
    let (warm, _) = request
        .contact_sheet(&[0, 30, 59], 2, &AtomicBool::new(false))
        .unwrap();
    let warm_wall = started.elapsed();
    assert_eq!(warm.readback_image().unwrap().pixels, image.pixels);
    eprintln!(
        "{}",
        json!({"contactSheetOracle":"all 57600 pixels exact within 1e-6 linear channels; empty cell alpha zero","coldWallMs":cold_wall.as_secs_f64()*1000.,"warmWallMs":warm_wall.as_secs_f64()*1000.,"boundary":"3 native source frames plus native GPU composite; CPU PNG codec/temp-file staging; includes first-run setup, explicit final oracle readback measured outside wall interval"})
    );
    assert!(request
        .contact_sheet(&[0], 2, &AtomicBool::new(false))
        .is_err());
    assert!(
        matches!(request.contact_sheet(&[0,30],2,&AtomicBool::new(true)),Err(e) if e.code=="CANCELLED")
    );
    assert_eq!(s.revision(), 0);
}

#[test]
fn native_effect_discovery_reports_bounds_without_opening_model_selected_paths() {
    let scratch = Scratch::new();
    let mut host = setup(&scratch, false);
    let ctx = context(&mut host);
    let value = invoke(
        &mut host,
        &ctx,
        None,
        "effects.inspect",
        json!({"kind":"exposure"}),
    )
    .unwrap()
    .value;
    assert_eq!(value["effects"][0]["id"], "exposure");
    assert_eq!(value["effects"][0]["amountRange"], json!([-8., 8.]));
    assert_eq!(value["effects"][0]["defaults"]["kind"], "exposure");
    assert!(
        matches!(invoke(&mut host,&ctx,None,"effects.inspect",json!({"kind":"../../private/file"})),Err(e) if e.code=="MISSING_OBJECT")
    );
    assert_eq!(context(&mut host)["revision"], 0);
}

#[test]
fn whole_project_save_and_sequence_staging_cannot_escape_partial_read_scope() {
    use aetherflow_headless::capabilities::live::Response;
    let scratch = Scratch::new();
    let mut doc = editor::blank();
    let visible = doc.composition().id.clone();
    let mut private = doc.composition().clone();
    private.id = "private-composition".into();
    private.layers.clear();
    private.layer_order.clear();
    doc.compositions.push(private);
    editor::feature(&mut doc, "composition-instances.v1");
    let mut session = Session::new(doc).unwrap();
    let mut partial = Grant::read_only(&session, std::slice::from_ref(&visible)).unwrap();
    assert!(
        matches!(partial.allow_save_new(&session,scratch.root.join("denied.afp")),Err(e) if e.code=="PERMISSION_DENIED")
    );
    let ids = session
        .document()
        .compositions
        .iter()
        .map(|c| c.id.clone())
        .collect::<Vec<_>>();
    let mut full = Grant::read_only(&session, &ids).unwrap();
    full.allow_save_new(&session, scratch.root.join("output.afp"))
        .unwrap();
    let mut host = Host::default();
    let client = host.connect(&session, full).unwrap();
    let mut concurrent = session.snapshot().document;
    let mut added = concurrent.compositions[1].clone();
    added.id = "new-user-private-composition".into();
    concurrent.compositions.push(added);
    session
        .apply(
            0,
            &[Command::ReplaceDocument {
                document: concurrent,
            }],
        )
        .unwrap();
    let save = client
        .save(session.session_id(), session.revision())
        .unwrap();
    host.poll_mut(&mut session);
    assert!(matches!(save.try_recv().unwrap(),Err(e) if e.code=="PERMISSION_DENIED"));
    assert!(!scratch.root.join("output.afp").exists());
    let context = client.context().unwrap();
    host.poll_mut(&mut session);
    let Response::Inspected(context) = context.try_recv().unwrap().unwrap() else {
        panic!("Expected context")
    };
    assert_eq!(context["saveAuthorized"], false);
    let preview = client.preview(0, visible, 0, 1).unwrap();
    host.poll_mut(&mut session);
    let Response::Preview(preview) = preview.try_recv().unwrap().unwrap() else {
        panic!("Expected scoped preview")
    };
    assert!(
        matches!(preview.export_sequence(0,0,&AtomicBool::new(false)),Err(e) if e.code=="PERMISSION_DENIED")
    );
    assert!(!scratch.root.join("Previews").exists());
}

#[test]
fn batched_native_dependencies_are_atomic_and_keep_prior_preview_on_failure() {
    let scratch = Scratch::new();
    let mut host = setup(&scratch, false);
    let ctx = context(&mut host);
    let p = create(&mut host, &ctx);
    let operations = json!([
        {"kind":"shape","id":"batch-a","name":"A","size":[20,30],"position":[0,5],"color":[1,0,0,1]},
        {"kind":"shape","id":"batch-b","name":"B","size":[20,30],"position":[0,10],"color":[0,1,0,1]},
        {"kind":"distribute","layers":["batch-a","batch-b"],"axis":"x","start":100,"end":500},
        {"kind":"timing","layer":"batch-a","value":{"start":{"num":0,"den":1},"inPoint":{"num":1,"den":1},"outPoint":{"num":3,"den":1}}},
        {"kind":"blend","layer":"batch-b","value":"multiply"}
    ]);
    let edited=invoke(&mut host,&ctx,Some(p),"creative.edit",json!({"compositionId":"creative-comp","operation":{"kind":"batch","operations":operations}})).unwrap();
    let p = edited.value["previewId"].as_u64().unwrap();
    for (layer, x) in [("batch-a", 100), ("batch-b", 500)] {
        let inspected = invoke(
            &mut host,
            &ctx,
            Some(p),
            "layer.inspect",
            json!({"compositionId":"creative-comp","layerId":layer}),
        )
        .unwrap();
        assert_eq!(inspected.value["position"][0].as_f64(), Some(x as f64));
    }
    let failure = invoke(
        &mut host,
        &ctx,
        Some(p),
        "creative.edit",
        json!({"compositionId":"creative-comp","operation":{"kind":"batch","operations":[{"kind":"property","layer":"batch-a","property":"opacity","value":0.25},{"kind":"blend","layer":"batch-b","value":"not-a-blend"}]}}),
    );
    assert!(failure.is_err());
    let intact = invoke(
        &mut host,
        &ctx,
        Some(p),
        "layer.inspect",
        json!({"compositionId":"creative-comp","layerId":"batch-a"}),
    )
    .unwrap();
    assert_eq!(intact.value["opacity"], 1.0);
    assert_eq!(context(&mut host)["revision"], 0);
    // Batching cannot bypass source authorization or consume the retained proposal.
    let denied=invoke(&mut host,&ctx,Some(p),"creative.edit",json!({"compositionId":"creative-comp","operation":{"kind":"batch","operations":[{"kind":"instance","source":"private-asset","id":"intruder","name":"Denied","position":[0,0]}]}})).unwrap_err();
    assert_eq!(denied.code, "PERMISSION_DENIED");
    assert!(invoke(&mut host,&ctx,Some(p),"creative.edit",json!({"compositionId":"creative-comp","operation":{"kind":"batch","operations":[{"kind":"batch","operations":[]}]}})).is_err());
    let final_state = invoke(
        &mut host,
        &ctx,
        Some(p),
        "composition.inspect",
        json!({"compositionId":"creative-comp"}),
    )
    .unwrap();
    assert_eq!(final_state.value["layers"].as_array().unwrap().len(), 2);
}

#[test]
fn operation_discovery_uses_native_schema_and_filters_batch_children() {
    let catalog = aetherflow_headless::capabilities::dispatch::creative_operations(&[]).unwrap();
    assert!(catalog["available"]
        .as_array()
        .unwrap()
        .iter()
        .any(|op| op["kind"] == "text"));
    assert!(catalog.get("operationSchema").is_none());
    let selected = aetherflow_headless::capabilities::dispatch::creative_operations(&[
        "shape".into(),
        "batch".into(),
    ])
    .unwrap();
    let variants = selected["operationSchema"]["oneOf"].as_array().unwrap();
    assert_eq!(variants.len(), 2);
    let batch = variants
        .iter()
        .find(|v| v["properties"]["kind"]["const"] == "batch")
        .unwrap();
    assert_eq!(
        batch["properties"]["operations"]["items"]["oneOf"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        batch["properties"]["operations"]["items"]["oneOf"][0]["properties"]["kind"]["const"],
        "shape"
    );
    let catalog=aetherflow_headless::capabilities::dispatch::creative_operations(&["batch".into()]).unwrap();
    assert_eq!(catalog["selectedKinds"],json!([]));
    assert!(catalog["selectionGuidance"].as_str().unwrap().contains("batch"));
    assert!(catalog.get("operationSchema").is_none());
    let dedup=aetherflow_headless::capabilities::dispatch::creative_operations(&["primitive".into(),"primitive".into(),"batch".into(),"batch".into()]).unwrap();
    assert_eq!(dedup["selectedKinds"],json!(["primitive","batch"]));
    assert_eq!(dedup["operationSchema"]["oneOf"].as_array().unwrap().len(),2);
    assert!(
        aetherflow_headless::capabilities::dispatch::creative_operations(&["shell".into()])
            .is_err()
    );
}

fn rectangle_geometry(left: f64, right: f64) -> Value {
    json!({"version":1,"closed":true,"points":[[left,16.],[left,16.],[left,16.],[right,16.],[right,16.],[right,16.],[right,48.],[right,48.],[right,48.],[left,48.],[left,48.],[left,48.]]})
}
#[test]
fn editable_paths_fork_shared_sources_and_reassignment_preserves_animation() {
    let scratch = Scratch::new();
    let mut host = setup(&scratch, false);
    let ctx = context(&mut host);
    let p = create(&mut host, &ctx);
    let geometry = rectangle_geometry(16., 48.);
    let operations = json!([
        {"kind":"path","id":"path-a","assetId":"path-source","name":"Editable vector","geometry":geometry,"size":[64,64],"position":[20,30],"color":[1,0,0,1]},
        {"kind":"instance","source":"path-source","id":"path-b","name":"Shared instance","position":[100,30]},
        {"kind":"track","layer":"path-b","track":{"property":"opacity","interpolation":"linear","keys":[{"time":{"num":0,"den":1},"value":0},{"time":{"num":1,"den":1},"value":1}]}},
        {"kind":"editPath","layer":"path-a","assetId":"forked-source","geometry":rectangle_geometry(20.,44.)}
    ]);
    let p=invoke(&mut host,&ctx,Some(p),"creative.edit",json!({"compositionId":"creative-comp","operation":{"kind":"batch","operations":operations}})).unwrap().value["previewId"].as_u64().unwrap();
    let inspect = |host: &mut Headless, p, id| {
        invoke(
            host,
            &ctx,
            Some(p),
            "layer.inspect",
            json!({"compositionId":"creative-comp","layerId":id}),
        )
        .unwrap()
        .value
    };
    let a = inspect(&mut host, p, "path-a");
    let b = inspect(&mut host, p, "path-b");
    assert_eq!(a["sourceId"], "forked-source");
    assert_eq!(b["sourceId"], "path-source");
    assert_eq!(a["pathGeometry"], rectangle_geometry(20., 44.));
    assert_eq!(b["pathGeometry"], geometry);
    let failed = invoke(
        &mut host,
        &ctx,
        Some(p),
        "creative.edit",
        json!({"compositionId":"creative-comp","operation":{"kind":"editPath","layer":"path-a","assetId":"invalid-source","geometry":{"version":1,"closed":true,"points":[[0,0],[0,0],[0,0],[1,1],[1,1],[1,1],[2,2]]}}}),
    );
    assert!(failed.is_err());
    assert_eq!(inspect(&mut host, p, "path-a"), a);
    let denied=invoke(&mut host,&ctx,Some(p),"creative.edit",json!({"compositionId":"creative-comp","operation":{"kind":"reassign","layer":"path-b","source":"private-asset"}})).unwrap_err();
    assert_eq!(denied.code, "PERMISSION_DENIED");
    let p=invoke(&mut host,&ctx,Some(p),"creative.edit",json!({"compositionId":"creative-comp","operation":{"kind":"reassign","layer":"path-b","source":"forked-source"}})).unwrap().value["previewId"].as_u64().unwrap();
    let changed = inspect(&mut host, p, "path-b");
    assert_eq!(changed["pathGeometry"], a["pathGeometry"]);
    for key in ["position", "tracks", "timing", "name", "effects", "masks"] {
        assert_eq!(changed[key], b[key], "Preserve {key}");
    }
    assert!(invoke(&mut host,&ctx,Some(p),"creative.edit",json!({"compositionId":"creative-comp","operation":{"kind":"reassign","layer":"path-b","source":"creative-comp"}})).is_err(),"Native composition cycle must be refused");
    assert_eq!(context(&mut host)["revision"], 0);
}
#[test]
#[ignore = "requires native GPU; run in creative GPU qualification"]
fn editable_path_agent_command_has_independent_native_gpu_pixel_oracle() {
    use aetherflow_headless::capabilities::dispatch;
    let scratch = Scratch::new();
    let mut doc = editor::blank();
    doc.composition_mut().width = 64;
    doc.composition_mut().height = 64;
    doc.composition_mut().layers.clear();
    doc.composition_mut().layer_order.clear();
    let mut s = Session::new(doc).unwrap();
    let comp = s.document().composition().id.clone();
    let ops = [
        json!({"kind":"path","id":"oracle-path","assetId":"oracle-source","name":"Native vector oracle","geometry":rectangle_geometry(16.,48.),"size":[64,64],"position":[0,0],"color":[1,0,0,1]}),
    ];
    for op in ops {
        let operation: creative::Operation = serde_json::from_value(op).unwrap();
        let commands =
            creative::commands(s.document(), &comp, operation, &scratch.resources()).unwrap();
        s.apply(s.revision(), &commands).unwrap();
    }
    let grant = Grant::read_only(&s, std::slice::from_ref(&comp)).unwrap();
    let request =
        dispatch::preview_current(&s, &grant, &comp, 0, 1, &AtomicBool::new(false)).unwrap();
    let start = Instant::now();
    let image = request
        .render(&AtomicBool::new(false))
        .unwrap()
        .readback_image()
        .unwrap();
    let cold = start.elapsed();
    assert_eq!((image.width, image.height), (64, 64));
    for y in 0..64 {
        for x in 0..64 {
            let expected = if (16..48).contains(&x) && (16..48).contains(&y) {
                [1., 0., 0., 1.]
            } else {
                [0.; 4]
            };
            let actual = image.pixels[(y * 64 + x) as usize];
            for c in 0..4 {
                assert!(
                    (actual[c] - expected[c]).abs() < 1e-6,
                    "pixel {x},{y}: {actual:?}"
                );
            }
        }
    }
    let start = Instant::now();
    let warm = request
        .render(&AtomicBool::new(false))
        .unwrap()
        .readback_image()
        .unwrap();
    assert_eq!(warm.pixels, image.pixels);
    eprintln!(
        "{}",
        json!({"editablePathOracle":"4096 independently expected red/transparent pixel values; native GPU path","coldIncludingReadbackMs":cold.as_secs_f64()*1000.,"warmIncludingReadbackMs":start.elapsed().as_secs_f64()*1000.})
    );
}

#[test]
fn operation_discovery_input_enum_matches_authoritative_native_kinds() {
    let registry = aetherflow_headless::capabilities::registry();
    let entries = registry["nativeDispatch"]["capabilities"]
        .as_array()
        .unwrap();
    let tool = entries
        .iter()
        .find(|e| e["id"] == "creative.operations")
        .unwrap();
    let advertised = tool["parameters"]["properties"]["kinds"]["items"]["enum"]
        .as_array()
        .unwrap();
    let result = aetherflow_headless::capabilities::dispatch::creative_operations(&[]).unwrap();
    let actual = result["available"]
        .as_array()
        .unwrap()
        .iter()
        .map(|op| op["kind"].clone())
        .collect::<Vec<_>>();
    assert_eq!(advertised, &actual);
    assert!(advertised.contains(&json!("text")));
    assert!(advertised.contains(&json!("track")));
    assert!(!advertised.contains(&json!("text.bounds")));
}

#[test]
fn rejected_alignment_reports_native_options_without_mutating_scratch() {
    let scratch = Scratch::new();
    let mut host = setup(&scratch, true);
    let ctx = context(&mut host);
    let preview = create(&mut host, &ctx);
    let error = invoke(&mut host, &ctx, Some(preview), "creative.edit", json!({
        "compositionId":"creative-comp", "operation":{"kind":"text","id":"invalid-alignment", "name":"Rejected text", "position":[320,180],
        "style":{"content":"Unapplied","fontId":"not-read-before-style-validation","size":96,"alignment":"center"}}
    })).unwrap_err();
    assert_eq!(error.code, "INVALID_TEXT");
    assert_eq!(error.path, "style.alignment");
    assert_eq!(error.message, "Text alignment must be start, middle or end");
    let result = invoke(
        &mut host,
        &ctx,
        Some(preview),
        "composition.inspect",
        json!({"compositionId":"creative-comp"}),
    )
    .unwrap();
    assert_eq!(result.value["layers"], json!([]));
    assert_eq!(context(&mut host)["revision"], ctx["revision"]);
    assert_eq!(std::fs::read_dir(&scratch.root).unwrap().count(), 0);
}

#[test]
fn project_inspection_uses_exact_scratch_and_new_scoped_asset_ids() {
    let scratch = Scratch::new();
    let mut host = setup(&scratch, false);
    let ctx = context(&mut host);
    let live = invoke(&mut host, &ctx, None, "project.inspect", json!({}))
        .unwrap()
        .value;
    assert_eq!(live["assetCount"], 0);
    let p = create(&mut host, &ctx);
    let p=invoke(&mut host,&ctx,Some(p),"creative.edit",json!({"compositionId":"creative-comp","operation":{"kind":"path","id":"owned-path","assetId":"owned-source","name":"Owned vector","geometry":rectangle_geometry(16.,48.),"size":[64,64],"position":[0,0],"color":[1,0,0,1]}})).unwrap().value["previewId"].as_u64().unwrap();
    let pending = invoke(&mut host, &ctx, Some(p), "project.inspect", json!({}))
        .unwrap()
        .value;
    assert_eq!(pending["view"], "scratch");
    assert_eq!(pending["previewId"], p);
    assert_eq!(pending["assets"][0]["id"], "owned-source");
    assert!(pending["compositionIds"]
        .as_array()
        .unwrap()
        .iter()
        .any(|id| id == "creative-comp"));
    let detail = invoke(
        &mut host,
        &ctx,
        Some(p),
        "asset.inspect",
        json!({"assetId":"owned-source"}),
    )
    .unwrap()
    .value;
    assert_eq!(
        detail["asset"]["pathGeometry"],
        rectangle_geometry(16., 48.)
    );
    assert_eq!(detail["previewId"], p);
    assert_eq!(context(&mut host)["revision"], ctx["revision"]);
}

#[test]
fn scratch_receipts_distinguish_last_operation_from_aggregate_changes() {
    let scratch = Scratch::new();
    let mut host = setup(&scratch, false);
    let ctx = context(&mut host);
    let created = create(&mut host, &ctx);
    let args = json!({"compositionId":"creative-comp","operation":{"kind":"track","layer":"bar","track":{"property":"opacity","interpolation":"linear","keys":[{"time":{"num":0,"den":1},"value":0.5},{"time":{"num":1,"den":1},"value":0.5}]}}});
    let shape=invoke(&mut host,&ctx,Some(created),"creative.edit",json!({"compositionId":"creative-comp","operation":{"kind":"shape","id":"bar","name":"Graphic","size":[10,10],"position":[20,20],"color":[1,0,0,1]}})).unwrap();
    let first = invoke(
        &mut host,
        &ctx,
        shape.value["previewId"].as_u64(),
        "creative.edit",
        args.clone(),
    )
    .unwrap();
    assert_eq!(first.value["operationChanged"], true);
    let second = invoke(
        &mut host,
        &ctx,
        first.value["previewId"].as_u64(),
        "creative.edit",
        args,
    )
    .unwrap();
    assert_eq!(second.value["operationChanged"], false);
    assert_eq!(second.value["noChange"], false);
    let layers = second.value["compositionState"]["layers"]
        .as_array()
        .unwrap();
    let bar = layers.iter().find(|l| l["id"] == "bar").unwrap();
    assert_eq!(bar["tracks"][0]["changingValues"], false);
    assert_eq!(bar["tracks"][0]["keyCount"], 2);
    assert_eq!(context(&mut host)["revision"], ctx["revision"]);
}

#[test]
fn identical_text_revisions_preserve_assets_preview_and_journal() {
    let scratch = Scratch::new();
    let mut host = setup(&scratch, false);
    let ctx = context(&mut host);
    let preview = create(&mut host, &ctx);
    let font = creative::system_fonts().keys().next().unwrap().clone();
    let style = json!({"content":"Idempotent native text","fontId":font,"size":40});
    let created = invoke(&mut host,&ctx,Some(preview),"creative.edit",json!({"compositionId":"creative-comp","operation":{"kind":"text","id":"label","name":"Editable text","position":[20,20],"style":style}})).unwrap().value;
    let preview = created["previewId"].as_u64().unwrap();
    let files = std::fs::read_dir(&scratch.root).unwrap().count();
    for operation in [
        json!({"kind":"textStyle","layer":"label","style":style}),
        json!({"kind":"textContent","layer":"label","content":"Idempotent native text"}),
    ] {
        let same = invoke(
            &mut host,
            &ctx,
            Some(preview),
            "creative.edit",
            json!({"compositionId":"creative-comp","operation":operation}),
        )
        .unwrap()
        .value;
        assert_eq!(same["previewId"], preview);
        assert_eq!(same["operationChanged"], false);
        assert_eq!(same["operationNoOp"], true);
        assert_eq!(same["commandCount"], created["commandCount"]);
        assert_eq!(std::fs::read_dir(&scratch.root).unwrap().count(), files);
    }
    let mut changed = style.clone();
    changed["size"] = json!(42);
    let revised = invoke(&mut host,&ctx,Some(preview),"creative.edit",json!({"compositionId":"creative-comp","operation":{"kind":"textStyle","layer":"label","style":changed}})).unwrap().value;
    assert_eq!(revised["operationChanged"], true);
    assert_ne!(revised["previewId"], preview);
    assert_eq!(std::fs::read_dir(&scratch.root).unwrap().count(), files + 1);
    assert_eq!(context(&mut host)["revision"], ctx["revision"]);
}

#[test]
fn duplicate_text_creation_fails_before_writing_another_outline() {
    let scratch = Scratch::new();
    let mut host = setup(&scratch, false);
    let ctx = context(&mut host);
    let preview = create(&mut host, &ctx);
    let font = creative::system_fonts().keys().next().unwrap().clone();
    let operation = json!({"kind":"text","id":"label","name":"Original","position":[20,20],"style":{"content":"Original","fontId":font,"size":40}});
    let created = invoke(
        &mut host,
        &ctx,
        Some(preview),
        "creative.edit",
        json!({"compositionId":"creative-comp","operation":operation}),
    )
    .unwrap()
    .value;
    let preview = created["previewId"].as_u64().unwrap();
    let files = std::fs::read_dir(&scratch.root).unwrap().count();
    let mut replacement = operation;
    replacement["style"]["content"] = json!("Rejected replacement");
    let error = invoke(
        &mut host,
        &ctx,
        Some(preview),
        "creative.edit",
        json!({"compositionId":"creative-comp","operation":replacement}),
    )
    .err()
    .unwrap();
    assert_eq!(error.code, "INVALID_REFERENCE");
    assert_eq!(error.path, "operation.id");
    assert!(error.message.contains("already exists"));
    assert_eq!(std::fs::read_dir(&scratch.root).unwrap().count(), files);
    let current = invoke(
        &mut host,
        &ctx,
        Some(preview),
        "layer.inspect",
        json!({"compositionId":"creative-comp","layerId":"label"}),
    )
    .unwrap()
    .value;
    assert_eq!(current["text"]["content"], "Original");
    assert_eq!(context(&mut host)["revision"], ctx["revision"]);
}

#[test]
fn inspection_exposes_actual_stacking_after_reorder_without_rewriting_storage_order() {
    let scratch = Scratch::new();
    let mut host = setup(&scratch, false);
    let ctx = context(&mut host);
    let mut preview = create(&mut host, &ctx);
    for id in ["back", "front"] {
        preview = invoke(&mut host,&ctx,Some(preview),"creative.edit",json!({"compositionId":"creative-comp","operation":{"kind":"shape","id":id,"name":id,"size":[10,10],"position":[20,20],"color":[1,0,0,1]}})).unwrap().value["previewId"].as_u64().unwrap();
    }
    let changed = invoke(&mut host,&ctx,Some(preview),"creative.edit",json!({"compositionId":"creative-comp","operation":{"kind":"order","layers":["front","back"]}})).unwrap().value;
    preview = changed["previewId"].as_u64().unwrap();
    assert_eq!(
        changed["compositionState"]["layerOrder"],
        json!(["front", "back"])
    );
    assert_eq!(changed["compositionState"]["omittedOrderCount"], 0);
    let composition = invoke(
        &mut host,
        &ctx,
        Some(preview),
        "composition.inspect",
        json!({"compositionId":"creative-comp"}),
    )
    .unwrap()
    .value;
    assert_eq!(composition["layerOrder"], json!(["front", "back"]));
    assert_eq!(composition["layerOrderConvention"], "bottom-to-top");
    assert_eq!(composition["layers"][0]["id"], "back");
    let layer = invoke(
        &mut host,
        &ctx,
        Some(preview),
        "layer.inspect",
        json!({"compositionId":"creative-comp","layerId":"back"}),
    )
    .unwrap()
    .value;
    assert_eq!(layer["stackIndex"], 1);
    let contract = aetherflow_headless::capabilities::dispatch::contract();
    let edit = contract["capabilities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "creative.edit")
        .unwrap();
    let facts = &edit["result"]["oneOf"][0]["properties"]["compositionState"]["properties"];
    assert_eq!(facts["layerOrder"]["maxItems"], 32);
    assert_eq!(
        facts["layers"]["items"]["properties"]["editableText"]["type"],
        "boolean"
    );
}

#[test]
#[ignore = "native GPU preview, sandboxed Creative API grant"]
fn modeling_recipe_preview_commit_and_reopen() {
    use aetherflow_headless::{geometry,primitives,shape_contents};
    let scratch=Scratch::new();
    let (d,shape,_)=shape_contents::create_item_layer(&editor::blank(),false).unwrap();
    let (d,layer)=primitives::add(&d,"cube").unwrap();
    let cube=d.composition().layers.iter().find(|l|l.id==layer).unwrap().source.clone().unwrap();
    let comp=d.composition().id.clone();
    let session=Session::new(d).unwrap();
    let mut grant=Grant::read_only(&session,std::slice::from_ref(&comp)).unwrap();
    grant.allow_creative(&session,std::slice::from_ref(&comp),scratch.resources(),false).unwrap();
    grant.allow_task_commit(&session).unwrap();
    let dest=scratch.root.join("model.afp");
    grant.allow_save_new(&session,dest.clone()).unwrap();
    let mut host=Headless::new(session,grant).unwrap();
    let ctx=context(&mut host);
    let id=ctx["sessionId"].as_u64().unwrap();
    let native=invoke(&mut host,&ctx,None,"layer.inspect",json!({"compositionId":comp,"layerId":layer})).unwrap().value;
    assert_eq!(native["sourceId"],cube);
    assert_eq!(native["nativePrimitive"]["kind"],"cube");
    assert!(native["nativePrimitive"].get("geometry").is_none());
    let denied=invoke(&mut host,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":{"kind":"extrudeShape","shape":"outside-grant","depth":50}})).unwrap_err();
    assert_eq!(denied.code,"PERMISSION_DENIED");
    let preview=invoke(&mut host,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":{"kind":"batch","operations":[
        {"kind":"extrudeShape","shape":shape,"depth":42},
        {"kind":"modelCube","source":cube,"steps":[
            {"id":"rim","op":{"kind":"inset","amount":0.25,"faces":["top"]}},
            {"id":"rise","op":{"kind":"extrude","amount":60,"faces":["top"]}},
            {"id":"round","op":{"kind":"smooth","levels":2,"smoothing":1,"crease":0.25}}
        ]}
    ]}})).unwrap().value["previewId"].as_u64().unwrap();
    let roster=invoke(&mut host,&ctx,Some(preview),"composition.inspect",json!({"compositionId":comp})).unwrap().value;
    let inspected:Vec<_>=roster["layers"].as_array().unwrap().iter().map(|row|invoke(&mut host,&ctx,Some(preview),"layer.inspect",json!({"compositionId":comp,"layerId":row["id"]})).unwrap().value).collect();
    let derived:Vec<_>=inspected.iter().filter(|row|row["nativePrimitive"]["geometry"].is_object()).collect();
    assert_eq!(derived.len(),2,"only actual live modeled outputs advertise editable recipes");
    assert!(derived.iter().any(|row|row["nativePrimitive"]["geometry"]["cube"]["source"]==cube));
    let report=invoke(&mut host,&ctx,Some(preview),"design.diagnostics",json!({"compositionId":comp,"frames":[0]})).unwrap().value;
    assert_eq!(report["validDocument"],true);
    let rendered=call(&mut host,Request::Render{session:id,revision:0,preview,composition:comp.clone(),frame:0,divisor:2}).unwrap();
    assert_eq!(rendered.images.len(),1);
    call(&mut host,Request::Commit{session:id,revision:0,preview,label:"Procedural modeling".into()}).unwrap();
    for (revision,redo) in [(1,false),(2,true)] {
        call(&mut host,Request::Undo{session:id,revision,redo}).unwrap();
    }
    call(&mut host,Request::Save{session:id,revision:3}).unwrap();
    let reopened=storage::open(&dest).unwrap();
    let recipes:Vec<_>=reopened.assets.iter().filter_map(geometry::recipe).collect();
    assert_eq!(recipes.len(),2);
    assert!(recipes.iter().any(|g|matches!(g,geometry::Geometry::Shape(p) if p.shape==shape)));
    assert!(recipes.iter().any(|g|matches!(g,geometry::Geometry::Cube{source,steps} if *source==cube&&steps.len()==3)));
}

#[test]
fn profile_solid_both_sources_must_be_readable(){
    use aetherflow_headless::{curve3d,shape_contents};
    let scratch=Scratch::new();
    let (d,shape,_)=shape_contents::create_item_layer_at(&editor::blank(),false,[0.,0.],[40.,20.]).unwrap();
    let (d,layer)=curve3d::create(&d).unwrap();
    let guide=d.composition().layers.iter().find(|l|l.id==layer).unwrap().source.clone().unwrap();
    let comp=d.composition().id.clone();
    let session=Session::new(d).unwrap();
    let mut grant=Grant::read_only(&session,std::slice::from_ref(&comp)).unwrap();
    grant.allow_creative(&session,std::slice::from_ref(&comp),scratch.resources(),false).unwrap();
    let mut host=Headless::new(session,grant).unwrap();
    let ctx=context(&mut host);
    let args=|profile:&str,rail:&str|json!({"compositionId":comp,"operation":{"kind":"profileSolid","solid":{"shape":profile,"guide":rail,"form":{"kind":"sweep","segments":64,"scale":0.2}}}});
    for request in [args("outside",&guide),args(&shape,"outside")] {
        let denied=invoke(&mut host,&ctx,None,"creative.edit",request).unwrap_err();
        assert_eq!(denied.code,"PERMISSION_DENIED");
    }
    let approved=invoke(&mut host,&ctx,None,"creative.edit",args(&shape,&guide)).unwrap();
    assert!(approved.value["previewId"].is_u64());
    assert_eq!(context(&mut host)["revision"],0);
}

#[test]
#[ignore = "native GPU authoring, exact modeled mesh/material, sandboxed Creative API"]
fn atomic_native_object3d_stable_ids_batch_material_and_isolation() {
    use aetherflow_headless::{document::Time,geometry,lighting,primitives,render};
    let scratch=Scratch::new();
    let mut d=editor::new_project();
    let c=d.composition_mut(); c.width=640;c.height=360;c.layers.clear();c.layer_order.clear();
    d.assets.clear();
    let base=d.clone();
    // Real native source in the same project, deliberately ungranted/uninstanced.
    let (other,_)=primitives::add(&editor::blank(),"cube").unwrap();
    let mut foreign=other.assets.iter().find(|a|a.primitive.is_some()).unwrap().clone();
    foreign.id="ungranted-mesh".into();
    d.assets.push(foreign);
    editor::feature(&mut d,"project-items.v1");
    editor::feature(&mut d,"native-primitives.v1");
    let comp=d.composition().id.clone();
    let session=Session::new(d).unwrap();
    let mut grant=Grant::read_only(&session,std::slice::from_ref(&comp)).unwrap();
    grant.allow_creative(&session,std::slice::from_ref(&comp),scratch.resources(),false).unwrap();
    // A restricted grant cannot save the whole project containing an unreadable asset.
    assert!(grant.allow_save_new(&session,scratch.root.join("disallowed-full-save.afp")).is_err());
    let mut host=Headless::new(session,grant).unwrap();
    let ctx=context(&mut host);
    let mk=|id:&str,asset:&str,name:&str,geometry:Value,position:[f64;3],surface:[f64;3],visible:bool|{
        json!({"kind":"object3d","object":{"id":id,"assetId":asset,"name":name,"geometry":geometry,
            "position":position,"rotation":[0,0,0],"scale":[0.48,0.48,0.48],
            "surface":{"color":surface,"roughness":0.45,"metallic":0.15},"visible":visible}})
    };
    let cube=json!({"kind":"primitive","primitive":"cube"});
    let seed=mk("seed-layer","seed-source","Editable hidden seed",cube.clone(),[220.,180.,0.],[0.2,0.31,0.18],false);
    let steps=json!([{"id":"rim","op":{"kind":"inset","amount":0.25,"faces":["top"]}},{"id":"height","op":{"kind":"extrude","amount":70,"faces":["top"]}},{"id":"round","op":{"kind":"smooth","levels":2,"smoothing":1,"crease":0.25}}]);
    let denied=mk("bad-layer","bad-source","Foreign source denied",json!({"kind":"modelCube","source":"ungranted-mesh","steps":steps}),[320.,180.,0.],[1.,0.,0.],true);
    let error=invoke(&mut host,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":denied})).unwrap_err();
    assert_eq!(error.code,"PERMISSION_DENIED");
    let collision=mk("new-layer","ungranted-mesh","Collision denied",cube.clone(),[320.,180.,0.],[1.,0.,0.],true);
    assert!(invoke(&mut host,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":collision})).is_err());
    let invalid_combo=json!({"kind":"batch","operations":[seed,seed]});
    assert!(invoke(&mut host,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":invalid_combo})).is_err());
    assert_eq!(context(&mut host)["revision"],0);
    let untouched=invoke(&mut host,&ctx,None,"composition.inspect",json!({"compositionId":comp})).unwrap().value;
    assert_eq!(untouched["layers"].as_array().unwrap().len(),0);
    // Fresh test project with no unrelated/ungranted asset. It can be
    // committed and saved without broadening the denied project's scope.
    drop(host);
    let session=Session::new(base).unwrap();
    let mut grant=Grant::read_only(&session,std::slice::from_ref(&comp)).unwrap();
    grant.allow_creative(&session,std::slice::from_ref(&comp),scratch.resources(),false).unwrap();
    grant.allow_task_commit(&session).unwrap();
    let dest=scratch.root.join("atomic-object.afp");
    grant.allow_save_new(&session,dest.clone()).unwrap();
    let mut host=Headless::new(session,grant).unwrap();
    let ctx=context(&mut host);
    let session_id=ctx["sessionId"].as_u64().unwrap();
    // The derived recipe consumes a source generated earlier in this same
    // transaction; layer ID and source asset ID are explicit and distinct.
    let model=mk("model-layer","model-source","Rounded inset mesh",json!({"kind":"modelCube","source":"seed-source","steps":steps}),[290.,180.,0.],[0.65,0.16,0.05],true);
    let ball=mk("ball-layer","ball-source","Native matte sphere",json!({"kind":"primitive","primitive":"sphere"}),[435.,205.,0.],[0.13,0.57,0.68],true);
    let accepted=json!({"kind":"batch","operations":[seed,model,ball,{"kind":"camera","view":{"target":[320,180,0],"yaw":-22,"pitch":-15,"distance":850,"focal":800}},{"kind":"light","lightKind":"directional"}]});
    let out=invoke(&mut host,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":accepted})).unwrap().value;
    let preview=out["previewId"].as_u64().unwrap();
    for (layer,asset) in [("seed-layer","seed-source"),("model-layer","model-source"),("ball-layer","ball-source")]{
        let actual=invoke(&mut host,&ctx,Some(preview),"layer.inspect",json!({"compositionId":comp,"layerId":layer})).unwrap().value;
        assert_eq!(actual["sourceId"],asset);
        assert_eq!(actual["scene3d"],true);
        assert_eq!(actual["material"]["model"],"metallicRoughness");
        assert_eq!(actual["visible"],layer!="seed-layer");
        if layer=="model-layer" {assert_eq!(actual["nativePrimitive"]["geometry"]["cube"]["source"],"seed-source");}
    }
    let diagnostics=invoke(&mut host,&ctx,Some(preview),"design.diagnostics",json!({"compositionId":comp,"frames":[0]})).unwrap().value;
    assert_eq!(diagnostics["validDocument"],true);
    assert_eq!(call(&mut host,Request::Render{session:session_id,revision:0,preview,composition:comp.clone(),frame:0,divisor:1}).unwrap().images.len(),1);
    assert_eq!(context(&mut host)["revision"],0);
    call(&mut host,Request::Commit{session:session_id,revision:0,preview,label:"Atomic native objects".into()}).unwrap();
    call(&mut host,Request::Save{session:session_id,revision:1}).unwrap();
    let authored=storage::open(&dest).unwrap();
    assert_eq!(authored.composition().layers.len(),5);
    let modeled=authored.assets.iter().find(|a|a.id=="model-source").unwrap();
    assert!(matches!(geometry::recipe(modeled),Some(geometry::Geometry::Cube{source,steps}) if source=="seed-source" && steps.len()==3));
    assert_eq!(lighting::surface(&authored,"model-layer").unwrap().color,[0.65,0.16,0.05]);
    let draw=|d:&aetherflow_headless::document::Document|render::at_time_gpu_cancelable(d,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap();
    let image=draw(&authored);
    let visible=image.pixels.iter().filter(|p|p[3]>0.5).count();
    assert!(visible>100,"actual modeled objects must render visible pixels");
    let mut diagnostic=authored.clone();
    let mut m=lighting::surface(&diagnostic,"model-layer").unwrap();
    m.color=[0.01,0.9,0.01];
    let l=lighting::light(&diagnostic); lighting::set(&mut diagnostic,"model-layer",m,l).unwrap();
    let changed=draw(&diagnostic);
    assert!(image.pixels.iter().zip(&changed.pixels).filter(|(a,b)|(0..3).any(|c|(a[c]-b[c]).abs()>0.001)).count()>100,"actual PBR shading must affect rendered pixels");
    call(&mut host,Request::Undo{session:session_id,revision:1,redo:false}).unwrap();
    let undone_ctx=context(&mut host);
    let undone=invoke(&mut host,&undone_ctx,None,"composition.inspect",json!({"compositionId":comp})).unwrap().value;
    assert_eq!(undone["layers"].as_array().unwrap().len(),0);
    call(&mut host,Request::Undo{session:session_id,revision:2,redo:true}).unwrap();
    call(&mut host,Request::Save{session:session_id,revision:3}).unwrap();
    let reopened=storage::open(&dest).unwrap();
    assert_eq!(authored,reopened);
    assert_eq!(image.pixels,draw(&reopened).pixels);
    if let Some(root)=std::env::var_os("AF_NATIVE_OBJECT3D_EVIDENCE") {
        let root=PathBuf::from(root);std::fs::create_dir_all(&root).unwrap();
        let export=root.join("Native Atomic Objects.afp");
        storage::atomic_write_new(&export,&storage::project_bytes(&reopened,&export).unwrap()).unwrap();
        std::fs::write(root.join("Native Atomic Objects.png"),render::png_bytes(&image).unwrap()).unwrap();
        std::fs::write(root.join("Native Atomic Objects.json"),serde_json::to_vec_pretty(&json!({"nativeObjectCount":3,"visibleGeometryPixels":visible,"oneUndoRedo":true,"reopenExact":true,"foreignAssetDenied":true,"collisionDenied":true,"stableIds":true,"materialAblation":true})).unwrap()).unwrap();
    }
}

#[test]
#[ignore = "native GPU profile object3d branches"]
fn atomic_native_object3d_profile_and_extrusion_recipes() {
    use aetherflow_headless::{shape_contents,geometry};
    let scratch=Scratch::new();
    let (mut d,shape,layer)=shape_contents::create_item_layer(&editor::blank(),false).unwrap();
    d.composition_mut().layers.iter_mut().find(|l|l.id==layer).unwrap().visible=false;
    let comp=d.composition().id.clone();let session=Session::new(d).unwrap();
    let mut grant=Grant::read_only(&session,std::slice::from_ref(&comp)).unwrap();
    grant.allow_creative(&session,std::slice::from_ref(&comp),scratch.resources(),false).unwrap();
    let mut host=Headless::new(session,grant).unwrap();let ctx=context(&mut host);
    let op=|id:&str,asset:&str,g:Value,pos:[f64;3]|json!({"kind":"object3d","object":{"id":id,"assetId":asset,"name":id,"geometry":g,"position":pos,"rotation":[0,0,0],"scale":[1,1,1],"surface":{"color":[0.2,0.3,0.4],"roughness":0.5,"metallic":0.0}}});
    let extruded=op("object-extrusion","asset-extrusion",json!({"kind":"extrudeShape","shape":shape,"depth":30}),[450.,350.,0.]);
    let beveled=op("object-bevel","asset-bevel",json!({"kind":"profileSolid","solid":{"shape":shape,"form":{"kind":"bevel","width":3,"depth":36}}}),[650.,350.,0.]);
    let p=invoke(&mut host,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":{"kind":"batch","operations":[extruded,beveled]}})).unwrap().value["previewId"].as_u64().unwrap();
    for (id,asset,recipe) in [("object-extrusion","asset-extrusion","shape"),("object-bevel","asset-bevel","solid")] {
        let v=invoke(&mut host,&ctx,Some(p),"layer.inspect",json!({"compositionId":comp,"layerId":id})).unwrap().value;
        assert_eq!(v["sourceId"],asset);assert!(v["nativePrimitive"]["geometry"][recipe].is_object());
        let parsed:geometry::Geometry=serde_json::from_value(v["nativePrimitive"]["geometry"].clone()).unwrap();
        parsed.validate().unwrap();
    }
    let frame=call(&mut host,Request::Render{session:ctx["sessionId"].as_u64().unwrap(),revision:0,preview:p,composition:comp,frame:0,divisor:4}).unwrap();
    assert_eq!(frame.images.len(),1);
    assert_eq!(context(&mut host)["revision"],0);
}

#[test]
fn direct_creative_schema_retention_keeps_geometry_through_text_discovery() {
    use aetherflow_headless::capabilities::dispatch::{creative_operations,retain_creative_operation_kinds};
    let previous=["object3d","primitive","material"].map(str::to_owned);
    let selected=["text"].map(str::to_owned);
    let kept=retain_creative_operation_kinds(&previous,&selected).unwrap();
    assert_eq!(kept.first().unwrap(),"text");
    assert!(kept.iter().any(|k|k=="object3d"),"geometry must remain accessible after selecting text");
    assert_eq!(kept.iter().collect::<std::collections::BTreeSet<_>>().len(),kept.len());
    let projected=creative_operations(&kept).unwrap();
    assert!(projected["operationSchema"]["oneOf"].as_array().unwrap().iter().any(|v|v["properties"]["kind"]["const"]=="object3d"));
    assert!(serde_json::to_vec(&projected["operationSchema"]).unwrap().len()<=14*1024);
    let edge=creative_operations(&["editRoundedEdgeRelief".to_string()]).unwrap();let schema=&edge["operationSchema"]["oneOf"];
    let edge=schema.as_array().unwrap().iter().find(|v|v["properties"]["kind"]["const"]=="editRoundedEdgeRelief").unwrap();
    assert_eq!(edge["properties"]["linearLevels"]["minItems"],2);assert_eq!(edge["properties"]["linearLevels"]["items"]["maximum"],2);

    let object=projected["operationSchema"]["oneOf"].as_array().unwrap().iter().find(|v|v["properties"]["kind"]["const"]=="object3d").unwrap();
    let stone=object["properties"]["object"]["properties"]["geometry"]["oneOf"].as_array().unwrap().iter().find(|v|v["properties"]["kind"]["const"]=="stoneModifiers").unwrap();
    let facet=stone["properties"]["steps"]["items"]["oneOf"].as_array().unwrap().iter().find(|v|v["properties"]["kind"]["const"]=="directionalFacet").unwrap();
    assert_eq!(facet["properties"]["section"]["minItems"],3);
    assert_eq!(facet["properties"]["section"]["maxItems"],9);
    assert_eq!(facet["properties"]["section"]["items"]["minItems"],2);
    assert_eq!(facet["properties"]["section"]["items"]["items"]["minimum"],-1);
    assert_eq!(facet["properties"]["section"]["items"]["items"]["maximum"],1);
    assert_eq!(facet["properties"]["paths"]["maxItems"],4);
    assert_eq!(facet["properties"]["taper"]["minimum"],0.05);
    assert!(facet["required"].as_array().unwrap().iter().any(|x|x=="section"));

    let unknown=["shell".to_owned()];
    assert!(retain_creative_operation_kinds(&previous,&unknown).is_err());
}

#[test]
#[ignore = "native GPU actual scene-unit dimensions and rotated mesh extents"]
fn atomic_native_object3d_dimensions_are_real_mesh_units() {
    use aetherflow_headless::{document::Time,lighting,render};
    let scratch=Scratch::new();let mut d=editor::new_project();
    let c=d.composition_mut();c.width=640;c.height=360;c.layers.clear();c.layer_order.clear();d.assets.clear();
    let comp=d.composition().id.clone();let session=Session::new(d).unwrap();
    let mut grant=Grant::read_only(&session,std::slice::from_ref(&comp)).unwrap();
    grant.allow_creative(&session,std::slice::from_ref(&comp),scratch.resources(),false).unwrap();
    grant.allow_task_commit(&session).unwrap();
    let path=scratch.root.join("dimensions.afp");grant.allow_save_new(&session,path.clone()).unwrap();
    let mut host=Headless::new(session,grant).unwrap();let ctx=context(&mut host);let sid=ctx["sessionId"].as_u64().unwrap();
    let obj=|id:&str,asset:&str,g:Value,pos:[f64;3],dims:[f64;3]|json!({"kind":"object3d","object":{"id":id,"assetId":asset,"name":id,"geometry":g,"position":pos,"rotation":[15,25,0],"dimensions":dims,"surface":{"color":[0.08,0.22,0.8],"roughness":0.4,"metallic":0.15}}});
    let cube=obj("blue-block","blue-mesh",json!({"kind":"primitive","primitive":"cube"}),[280.,170.,0.],[160.,100.,80.]);
    for invalid in [[160.,0.,80.],[160.,-1.,80.],[1e6,100.,80.]] {
        let mut bad=cube.clone();bad["object"]["dimensions"]=json!(invalid);
        assert!(invoke(&mut host,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":bad})).is_err());
    }
    let mut conflict=cube.clone();conflict["object"]["scale"]=json!([1.,1.,1.]);
    assert!(invoke(&mut host,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":conflict})).is_err());
    assert_eq!(context(&mut host)["revision"],0);
    let modeled=obj("modeled-block","modeled-mesh",json!({"kind":"modelCube","source":"blue-mesh","steps":[{"id":"top","op":{"kind":"extrude","amount":65,"faces":["top"]}}]}),[440.,180.,0.],[80.,120.,65.]);
    let batch=json!({"kind":"batch","operations":[cube,modeled]});
    let preview=invoke(&mut host,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":batch})).unwrap().value["previewId"].as_u64().unwrap();
    let inspect=|host:&mut Headless,id:&str|invoke(host,&ctx,Some(preview),"layer.inspect",json!({"compositionId":comp,"layerId":id})).unwrap().value;
    let blue=inspect(&mut host,"blue-block");
    let bounds=&blue["nativeObjectDimensions"];
    let near=|value:&Value,expected:[f64;3]|{let a=value.as_array().unwrap();assert_eq!(a.len(),3);for (a,e) in a.iter().zip(expected){assert!((a.as_f64().unwrap()-e).abs()<1e-5,"{value} expected {expected:?}");}};
    near(&bounds["sourceLocalAxesDimensions"],[204.8;3]);
    near(&bounds["localAxesDimensionsBeforeRotation"],[160.,100.,80.]);
    let (sx,cx)=15f64.to_radians().sin_cos();let (sy,cy)=25f64.to_radians().sin_cos();
    near(&bounds["rotatedWorldAabbExtent"],[160.*cy+100.*sy*sx+80.*sy*cx,100.*cx+80.*sx,160.*sy+100.*cy*sx+80.*cy*cx]);
    near(&blue["objectTransform"]["scale"],[160./204.8,100./204.8,80./204.8]);
    let model=inspect(&mut host,"modeled-block");
    near(&model["nativeObjectDimensions"]["localAxesDimensionsBeforeRotation"],[80.,120.,65.]);
    assert_eq!(model["nativePrimitive"]["geometry"]["cube"]["source"],"blue-mesh");
    assert_eq!(invoke(&mut host,&ctx,Some(preview),"design.diagnostics",json!({"compositionId":comp,"frames":[0]})).unwrap().value["validDocument"],true);
    assert_eq!(call(&mut host,Request::Render{session:sid,revision:0,preview,composition:comp.clone(),frame:0,divisor:1}).unwrap().images.len(),1);
    call(&mut host,Request::Commit{session:sid,revision:0,preview,label:"Measured native dimensions".into()}).unwrap();
    call(&mut host,Request::Save{session:sid,revision:1}).unwrap();
    let saved=storage::open(&path).unwrap();let mat=lighting::surface(&saved,"blue-block").unwrap();
    assert_eq!(mat.color,[0.08,0.22,0.8]);
    let draw=|doc:&aetherflow_headless::document::Document|render::at_time_gpu_cancelable(doc,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap();
    let frame=draw(&saved);assert!(frame.pixels.iter().filter(|p|p[3]>0.5).count()>100);
    call(&mut host,Request::Undo{session:sid,revision:1,redo:false}).unwrap();
    call(&mut host,Request::Undo{session:sid,revision:2,redo:true}).unwrap();
    call(&mut host,Request::Save{session:sid,revision:3}).unwrap();
    assert_eq!(frame.pixels,draw(&storage::open(&path).unwrap()).pixels);
}

#[test]
#[ignore="native owner commit requires actual GPU validation"]
fn scoped_native_light_settings_discover_validate_and_undo(){
    use aetherflow_headless::scene_lights::{Kind,Source};
    let scratch=Scratch::new();
    let mut host=setup(&scratch,true);
    let ctx=context(&mut host);
    let sid=ctx["sessionId"].as_u64().unwrap();
    let comp="creative-comp";
    let mut preview=invoke(&mut host,&ctx,None,"composition.create",json!({"id":comp,"name":"Native lights","width":320,"height":180,"fps":{"num":30,"den":1},"duration":{"num":2,"den":1}})).unwrap().value["previewId"].as_u64().unwrap();
    let edit=|host:&mut Headless,p:u64,op:Value|invoke(host,&ctx,Some(p),"creative.edit",json!({"compositionId":comp,"operation":op}));
    let discover=invoke(&mut host,&ctx,Some(preview),"creative.operations",json!({"kinds":["light","lightSettings","batch"]})).unwrap().value;
    let schema=discover["operationSchema"].to_string();
    for word in ["lightSettings","shadowSamples","coneAngle","areaWidth","shadows","barnDoorEnabled","barnDoorLeft","barnDoorRight","barnDoorTop","barnDoorBottom","barnDoorFeather"]{assert!(schema.contains(word),"{word} not discovered");}
    let ops=["point","directional","spot","area","ambient"].into_iter().map(|k|json!({"kind":"light","lightKind":k})).collect::<Vec<_>>();
    preview=edit(&mut host,preview,json!({"kind":"batch","operations":ops})).unwrap().value["previewId"].as_u64().unwrap();
    let inspect=|host:&mut Headless,p:u64,id:&str|invoke(host,&ctx,Some(p),"layer.inspect",json!({"compositionId":comp,"layerId":id})).unwrap().value;
    let layers=invoke(&mut host,&ctx,Some(preview),"composition.inspect",json!({"compositionId":comp})).unwrap().value;
    let ids=layers["layers"].as_array().unwrap().iter().map(|l|(l["name"].as_str().unwrap().to_owned(),l["id"].as_str().unwrap().to_owned())).collect::<std::collections::BTreeMap<_,_>>();
    let point=&ids["Point Light"];let directional=&ids["Directional Light"];let spot=&ids["Spotlight"];let area=&ids["Area Light"];let ambient=&ids["Ambient Light"];
    let initial=inspect(&mut host,preview,point);
    assert_eq!(initial["lightSettings"]["shadowSamples"],1);
    assert_eq!(initial["lightSettings"]["softness"],0.);
    assert_eq!(initial["lightSettings"]["coneAngle"],60.);
    assert_eq!(initial["lightPasses"]["previewDirectShadows"],true);
    for (id,settings) in [(ambient,json!({"shadows":true})),(area,json!({"softness":3})),(directional,json!({"distance":50})),(directional,json!({"softness":16})),(spot,json!({"coneAngle":180})),(spot,json!({"barnDoorFeather":16})),(point,json!({"barnDoorEnabled":true})),(spot,json!({"barnDoorRight":101})),(point,json!({"shadowSamples":3})),(point,json!({"color":null})),(point,json!({})),(point,json!({"kind":"ambient"}))] {
        assert!(edit(&mut host,preview,json!({"kind":"lightSettings","layer":id,"settings":settings})).is_err(),"invalid {settings:?} accepted");
    }
    assert_eq!(inspect(&mut host,preview,point),initial);
    let old=ctx["activeCompositionId"].as_str().unwrap();
    assert!(invoke(&mut host,&ctx,Some(preview),"creative.edit",json!({"compositionId":old,"operation":{"kind":"lightSettings","layer":point,"settings":{"shadows":true}}})).is_err());
    let operations=vec![
        json!({"kind":"lightSettings","layer":point,"settings":{"intensity":2.5,"color":[1,0.8,0.5],"distance":800,"shadows":true,"bias":0.08,"softness":20,"shadowSamples":8}}),
        json!({"kind":"lightSettings","layer":directional,"settings":{"intensity":1.4,"shadows":true,"softness":2,"shadowSamples":4}}),
        json!({"kind":"lightSettings","layer":spot,"settings":{"distance":900,"coneAngle":42,"coneFeather":30,"shadows":true,"barnDoorEnabled":true,"barnDoorLeft":15,"barnDoorRight":65,"barnDoorTop":25,"barnDoorBottom":40,"barnDoorFeather":4}}),
        json!({"kind":"lightSettings","layer":area,"settings":{"areaWidth":80,"areaHeight":120,"intensity":3,"shadows":true}}),
        json!({"kind":"lightSettings","layer":ambient,"settings":{"intensity":0.1,"color":[0.3,0.4,0.5]}}),
    ];
    preview=edit(&mut host,preview,json!({"kind":"batch","operations":operations})).unwrap().value["previewId"].as_u64().unwrap();
    let authored=inspect(&mut host,preview,point);
    assert_eq!(authored["lightSettings"]["shadowSamples"],8);
    assert_eq!(authored["lightSettings"]["shadows"],true);
    assert_eq!(authored["objectTransform"],initial["objectTransform"]);
    assert_eq!(authored["tracks"],initial["tracks"]);
    assert_eq!(authored["lightPasses"],initial["lightPasses"]);
    let spot_settings=inspect(&mut host,preview,spot)["lightSettings"].clone();
    assert_eq!(spot_settings["coneAngle"],42.);assert_eq!(spot_settings["barnDoorEnabled"],true);assert_eq!(spot_settings["barnDoorRight"],65.);assert_eq!(spot_settings["barnDoorFeather"],4.);
    assert_eq!(inspect(&mut host,preview,area)["lightSettings"]["areaWidth"],80.);
    let prior=authored["lightSettings"].clone();
    preview=edit(&mut host,preview,json!({"kind":"lightSettings","layer":point,"settings":{"shadows":false}})).unwrap().value["previewId"].as_u64().unwrap();
    let mut expected=prior;expected["shadows"]=json!(false);
    assert_eq!(inspect(&mut host,preview,point)["lightSettings"],expected);
    assert_eq!(context(&mut host)["revision"],0);
    assert_eq!(call(&mut host,Request::Render{session:sid,revision:0,preview,composition:comp.into(),frame:0,divisor:1}).unwrap().images.len(),1);
    assert_eq!(invoke(&mut host,&ctx,Some(preview),"design.diagnostics",json!({"compositionId":comp,"frames":[0]})).unwrap().value["validDocument"],true);
    call(&mut host,Request::Commit{session:sid,revision:0,preview,label:"Native light rig".into()}).unwrap();
    call(&mut host,Request::Save{session:sid,revision:1}).unwrap();
    let reopened=storage::open(&scratch.root.join("project.afp")).unwrap();
    let c=reopened.compositions.iter().find(|c|c.id==comp).unwrap();
    let barn=c.layers.iter().find(|l|l.id==*spot).unwrap().light.as_ref().unwrap().barn_doors.clone();
    assert_eq!(barn, aetherflow_headless::scene_lights::BarnDoors{enabled:true,left:15.,right:65.,top:25.,bottom:40.,feather:4.});
    let native=c.layers.iter().find(|l|l.id==*point).unwrap().light.as_ref().unwrap();
    assert_eq!(native,&Source{kind:Kind::Point,intensity:2.5,color:[1.,0.8,0.5],distance:800.,shadows:false,bias:0.08,softness:20.,shadow_samples:8,..Default::default()});
    call(&mut host,Request::Undo{session:sid,revision:1,redo:false}).unwrap();
    let undone=context(&mut host);assert!(invoke(&mut host,&undone,None,"composition.inspect",json!({"compositionId":comp})).is_err());
    call(&mut host,Request::Undo{session:sid,revision:2,redo:true}).unwrap();
    call(&mut host,Request::Save{session:sid,revision:3}).unwrap();
    assert_eq!(storage::open(&scratch.root.join("project.afp")).unwrap(),reopened);
}

#[test]
#[ignore="native GPU shadow difference and off-camera blocker"]
fn scoped_native_light_settings_gpu_off_camera_shadow(){
    use aetherflow_headless::{document::Time,gpu_scene,render};
    let scratch=Scratch::new();
    let mut d=storage::open(std::path::Path::new("examples/native-primitives.afp")).unwrap();
    for l in &mut d.composition_mut().layers{
        let Some(t)=l.object_transform.as_mut() else{continue};
        t.rotation=[0.;3];
        match l.name.as_str(){
            "3D cube"=>{t.position=[320.,180.,-85.];t.scale=[5.,4.,0.01];},
            "3D sphere"=>{t.position=[710.,180.,120.];t.scale=[0.55;3];},
            _=>l.visible=false,
        }
    }
    let blocker=d.composition().layers.iter().find(|l|l.name=="3D sphere").unwrap().id.clone();
    let comp=d.composition().id.clone();
    let session=Session::new(d).unwrap();
    let mut grant=Grant::read_only(&session,&[comp.clone()]).unwrap();
    grant.allow_creative(&session,&[comp.clone()],scratch.resources(),false).unwrap();
    grant.allow_task_commit(&session).unwrap();
    let path=scratch.root.join("shadow.afp");
    grant.allow_save_new(&session,path.clone()).unwrap();
    let mut host=Headless::new(session,grant).unwrap();
    let ctx=context(&mut host);let sid=ctx["sessionId"].as_u64().unwrap();
    let edit=|host:&mut Headless,ctx:&Value,p:Option<u64>,op:Value|invoke(host,ctx,p,"creative.edit",json!({"compositionId":comp,"operation":op})).unwrap().value["previewId"].as_u64().unwrap();
    let p=edit(&mut host,&ctx,None,json!({"kind":"light","lightKind":"point"}));
    let layers=invoke(&mut host,&ctx,Some(p),"composition.inspect",json!({"compositionId":comp})).unwrap().value;
    let id=layers["layers"].as_array().unwrap().iter().find(|l|l["name"]=="Point Light").unwrap()["id"].as_str().unwrap().to_owned();
    let p=edit(&mut host,&ctx,Some(p),json!({"kind":"batch","operations":[
        {"kind":"transform3d","layer":id,"position":[1030,110,500],"rotation":[0,0,0],"scale":[1,1,1]},
        {"kind":"lightSettings","layer":id,"settings":{"intensity":4,"distance":1600,"shadows":false,"bias":0.05}}
    ]}));
    assert_eq!(call(&mut host,Request::Render{session:sid,revision:0,preview:p,composition:comp.clone(),frame:0,divisor:1}).unwrap().images.len(),1);
    assert_eq!(invoke(&mut host,&ctx,Some(p),"design.diagnostics",json!({"compositionId":comp,"frames":[0]})).unwrap().value["validDocument"],true);
    call(&mut host,Request::Commit{session:sid,revision:0,preview:p,label:"Native point light".into()}).unwrap();
    call(&mut host,Request::Save{session:sid,revision:1}).unwrap();
    let off=storage::open(&path).unwrap();
    let draw=|doc:&aetherflow_headless::document::Document|{
        gpu_scene::take_used();
        let im=render::at_time_gpu_cancelable(doc,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap();
        assert!(gpu_scene::take_used(),"uses native GPU scene");
        im
    };
    let unshadowed=draw(&off);
    let mut invisible=off.clone();invisible.composition_mut().layers.iter_mut().find(|l|l.id==blocker).unwrap().visible=false;
    assert_eq!(unshadowed.pixels,draw(&invisible).pixels,"the blocker is genuinely off-camera; no visible foreground contribution");
    let ctx=context(&mut host);
    let p=edit(&mut host,&ctx,None,json!({"kind":"lightSettings","layer":id,"settings":{"shadows":true}}));
    assert_eq!(call(&mut host,Request::Render{session:sid,revision:1,preview:p,composition:comp.clone(),frame:0,divisor:1}).unwrap().images.len(),1);
    assert_eq!(invoke(&mut host,&ctx,Some(p),"design.diagnostics",json!({"compositionId":comp,"frames":[0]})).unwrap().value["validDocument"],true);
    call(&mut host,Request::Commit{session:sid,revision:1,preview:p,label:"Cast shadows".into()}).unwrap();
    call(&mut host,Request::Save{session:sid,revision:2}).unwrap();
    let on=storage::open(&path).unwrap();
    let shadowed=draw(&on);
    // Independent legacy Session path used by the artist Inspector: exactly
    // the same native light update, document and pixels, not a new renderer.
    let mut legacy=Session::new(off.clone()).unwrap();
    let mut value=off.composition().layers.iter().find(|l|l.id==id).unwrap().light.clone().unwrap();value.shadows=true;
    legacy.apply(0,&[Command::LightSettings{layer:id.clone(),value}]).unwrap();
    assert_eq!(legacy.document(),&on);
    assert_eq!(draw(legacy.document()).pixels,shadowed.pixels);
    let darkened=unshadowed.pixels.iter().zip(&shadowed.pixels).filter(|(a,b)|a[0]-b[0]>0.02).count();
    assert!(darkened>50,"actual off-camera caster darkens the receiver: {darkened}");
    assert!(unshadowed.pixels.iter().zip(&shadowed.pixels).all(|(a,b)|a[3]==b[3]));
    invisible.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().light.as_mut().unwrap().shadows=true;
    assert_eq!(unshadowed.pixels,draw(&invisible).pixels,"removing the off-camera caster removes the shadow");
    assert_eq!(off.composition().render_engine,on.composition().render_engine);
    call(&mut host,Request::Undo{session:sid,revision:2,redo:false}).unwrap();
    call(&mut host,Request::Save{session:sid,revision:3}).unwrap();
    assert_eq!(draw(&storage::open(&path).unwrap()).pixels,unshadowed.pixels);
    call(&mut host,Request::Undo{session:sid,revision:3,redo:true}).unwrap();
    call(&mut host,Request::Save{session:sid,revision:4}).unwrap();
    assert_eq!(draw(&storage::open(&path).unwrap()).pixels,shadowed.pixels);
    if let Some(root)=std::env::var_os("AF_CREATIVE_LIGHT_PROOF"){
        let root=PathBuf::from(root);std::fs::create_dir(&root).unwrap();
        for (name,doc,image) in [("Shadow Off",&off,&unshadowed),("Shadow On",&on,&shadowed)]{
            storage::SaveTarget::new(root.join(format!("{name}.afp"))).unwrap().save(doc,storage::Fault::None).unwrap();
            std::fs::write(root.join(format!("{name}.png")),render::png_bytes(image).unwrap()).unwrap();
        }
    }
    eprintln!("native off-camera shadow darkened {darkened} pixels with exact alpha and Undo/Redo/reopen");
}

#[test]
fn scoped_native_light_settings_live_ipc_keeps_owner_boundary(){
    let scratch=Scratch::new();
    let (doc,id)=aetherflow_headless::scene_lights::create(&editor::blank(),aetherflow_headless::scene_lights::Kind::Spot).unwrap();
    let comp=doc.composition().id.clone();
    let mut session=Session::new(doc.clone()).unwrap();
    let sid=session.session_id();
    let mut grant=Grant::read_only(&session,&[comp.clone()]).unwrap();
    grant.allow_creative(&session,&[comp.clone()],scratch.resources(),false).unwrap();
    // Deliberately no autonomous commit permission.
    let mut host=Host::default();
    let client=host.connect(&session,grant).unwrap();
    let endpoint=scratch.root.join("light-endpoint.json");
    let server=ipc::Server::start(client,&endpoint,sid);
    if cfg!(windows){assert!(server.is_err());return;}
    let _server=server.unwrap();
    let (tx,rx)=std::sync::mpsc::channel();
    let worker=std::thread::spawn(move||{
        let result=(||->aetherflow_headless::Result<()>{
            let mut remote=ipc::Remote::load(&endpoint)?;
            let cancel=AtomicBool::new(false);
            let mut request=|cap:&str,args:Value,preview:Option<u64>|remote.execute(&Request::Invoke{invocation:Invocation{version:1,session_id:sid,expected_revision:0,capability:cap.into(),arguments:args},preview},&cancel);
            let discovered=request("creative.operations",json!({"kinds":["lightSettings"]}),None)?;
            assert!(discovered.value["operationSchema"].to_string().contains("shadowSamples"));
            let prepared=request("creative.edit",json!({"compositionId":comp,"operation":{"kind":"lightSettings","layer":id,"settings":{"shadows":true,"coneAngle":35}}}),None)?;
            let preview=prepared.value["previewId"].as_u64().unwrap();
            let inspected=request("layer.inspect",json!({"compositionId":comp,"layerId":id}),Some(preview))?;
            assert_eq!(inspected.value["lightSettings"]["shadows"],true);
            assert_eq!(inspected.value["lightSettings"]["coneAngle"],35.);
            assert!(remote.execute(&Request::Commit{session:sid,revision:0,preview,label:"Unauthorized".into()},&cancel).is_err());
            Ok(())
        })();let _=tx.send(result);
    });
    let start=Instant::now();
    loop{
        host.poll_mut(&mut session);
        match rx.try_recv(){
            Ok(result)=>{result.unwrap();break;},
            Err(std::sync::mpsc::TryRecvError::Empty)=>{assert!(start.elapsed()<Duration::from_secs(15));std::thread::sleep(Duration::from_millis(5));},
            Err(e)=>panic!("{e}"),
        }
    }
    worker.join().unwrap();
    assert_eq!(session.revision(),0);
    assert_eq!(session.snapshot().document,doc);
}

#[test]
fn scoped_scene_controls_schema_and_composition_boundary(){
    let scratch=Scratch::new();
    let mut session=Session::new(editor::blank()).unwrap();
    let comp=session.document().composition().id.clone();
    session.apply(0,&[Command::CreateComposition{id:"foreign-render".into(),name:"Foreign".into(),width:320,height:180,fps:aetherflow_headless::document::Time{num:30,den:1},duration:aetherflow_headless::document::Time{num:2,den:1}}]).unwrap();
    let mut grant=Grant::read_only(&session,&[comp.clone()]).unwrap();
    grant.allow_creative(&session,&[comp.clone()],scratch.resources(),false).unwrap();
    let revision=session.revision();
    let mut host=Headless::new(session,grant).unwrap();
    let ctx=context(&mut host);
    let schema=invoke(&mut host,&ctx,None,"creative.operations",json!({"kinds":["renderSettings","surfaceSettings","mappedTextMaterial","batch"]})).unwrap().value["operationSchema"].to_string();
    for word in ["renderSettings","finalRender","reflectionDenoise","diffuseBounceDepth","focusDistance","mappedTextMaterial","surfaceSettings","assetId","texture"]{assert!(schema.contains(word),"{word}");}
    let inspect=|host:&mut Headless,p:Option<u64>|invoke(host,&ctx,p,"composition.inspect",json!({"compositionId":comp,"includeRenderSettings":true})).unwrap().value;
    let before=inspect(&mut host,None);
    assert_eq!(before["renderSettings"]["preview"]["lens"]["radius"],0);
    assert_eq!(before["renderSettings"]["finalRender"]["diffuseBounceDepth"],1);
    assert_eq!(before["renderSettings"]["preview"]["directShadows"],true);
    let edit=|host:&mut Headless,p:Option<u64>,c:&str,settings:Value|invoke(host,&ctx,p,"creative.edit",json!({"compositionId":c,"operation":{"kind":"renderSettings","settings":settings}}));
    assert_eq!(edit(&mut host,None,"foreign-render",json!({"preview":{"sceneReflections":true}})).unwrap_err().code,"PERMISSION_DENIED");
    for invalid in [json!({}),json!({"preview":{}}),json!({"preview":null}),json!({"preview":{"reflectionSamples":6}}),json!({"finalRender":{"lens":{"samples":3}}}),json!({"finalRender":{"diffuseBounceDepth":4}}),json!({"preview":{"aoRadius":0}}),json!({"preview":{"directLights":null}}),json!({"preview":{"unknown":true}})]{assert!(edit(&mut host,None,&comp,invalid.clone()).is_err(),"{invalid}");}
    let p=edit(&mut host,None,&comp,json!({"preview":{"sceneReflections":true,"reflectionDenoise":true,"geometryAo":true,"aoRadius":42,"aoSamples":4,"directShadows":false,"diffuseBounce":true,"diffuseBounceDepth":2,"transportSamples":4,"lens":{"radius":3,"samples":2}}})).unwrap().value["previewId"].as_u64().unwrap();
    let after=inspect(&mut host,Some(p));
    assert_eq!(after["renderSettings"]["finalRender"],before["renderSettings"]["finalRender"]);
    assert_eq!(after["renderSettings"]["preview"]["sceneReflections"],true);
    assert_eq!(after["renderSettings"]["preview"]["lens"]["focusDistance"],1000);
    assert_eq!(after["renderSettings"]["preview"]["lens"]["radius"],3);
    let p=edit(&mut host,Some(p),&comp,json!({"finalRender":{"backgroundTransmission":false,"sceneRefraction":true,"lens":{"focusDistance":400}}})).unwrap().value["previewId"].as_u64().unwrap();
    let final_inspection=inspect(&mut host,Some(p));
    assert_eq!(final_inspection["renderSettings"]["preview"],after["renderSettings"]["preview"]);
    assert_eq!(final_inspection["renderSettings"]["finalRender"]["sceneRefraction"],true);
    assert_eq!(final_inspection["renderSettings"]["finalRender"]["lens"]["radius"],0);
    assert_eq!(context(&mut host)["revision"],revision);
    assert!(call(&mut host,Request::Commit{session:ctx["sessionId"].as_u64().unwrap(),revision,preview:p,label:"No owner grant".into()}).is_err());
    assert_eq!(inspect(&mut host,None),before);
}

#[test]
#[ignore="native GPU render passes, exact owned state, no model"]
fn scoped_scene_render_settings_match_native_preview_and_final_oracle(){
    use aetherflow_headless::{document::Time,gpu_scene,render,scene_lights,scene_render_settings::Settings};
    let scratch=Scratch::new();
    let mut doc=storage::open(std::path::Path::new("examples/native-primitives.afp")).unwrap();
    for l in &mut doc.composition_mut().layers{
        let Some(t)=l.object_transform.as_mut() else{continue};
        t.rotation=[0.;3];
        match l.name.as_str(){
            "3D cube"=>{t.position=[320.,180.,-85.];t.scale=[5.,4.,0.01];},
            "3D sphere"=>{t.position=[285.,165.,100.];t.scale=[0.45;3];},
            "3D cylinder"=>{t.position=[400.,198.,95.];t.scale=[0.35;3];},
            _=>{}
        }
    }
    let (mut doc,light)=scene_lights::create(&doc,scene_lights::Kind::Point).unwrap();
    let l=doc.composition_mut().layers.iter_mut().find(|l|l.id==light).unwrap();
    l.object_transform.as_mut().unwrap().position=[440.,130.,300.];l.light.as_mut().unwrap().shadows=true;
    let comp=doc.composition().id.clone();let session=Session::new(doc.clone()).unwrap();
    let mut grant=Grant::read_only(&session,&[comp.clone()]).unwrap();grant.allow_creative(&session,&[comp.clone()],scratch.resources(),false).unwrap();grant.allow_task_commit(&session).unwrap();
    let path=scratch.root.join("passes.afp");grant.allow_save_new(&session,path.clone()).unwrap();
    let mut host=Headless::new(session,grant).unwrap();let ctx=context(&mut host);let sid=ctx["sessionId"].as_u64().unwrap();
    let draw=|d:&aetherflow_headless::document::Document,preview:bool|{
        gpu_scene::take_used();let time=Time::new(0,1).unwrap();
        let frame=if preview{render::at_time_gpu_preview_cancelable(d,time,1,&||false)}else{render::at_time_gpu_cancelable(d,time,&||false)}.unwrap();
        let im=frame.readback_image().unwrap();assert!(gpu_scene::take_used());im.pixels
    };
    let before_preview=draw(&doc,true);let before_final=draw(&doc,false);
    let p=invoke(&mut host,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":{"kind":"renderSettings","settings":{"preview":{
        "directShadows":false,"geometryAo":true,"aoRadius":60,"aoSamples":4,"sceneReflections":true,"reflectionDenoise":true,"reflectionSamples":4,"diffuseBounce":true,"diffuseBounceDepth":2,"transportSamples":1,"lens":{"radius":1,"focusDistance":1000,"samples":2}
    }}}})).unwrap().value["previewId"].as_u64().unwrap();
    assert_eq!(call(&mut host,Request::Render{session:sid,revision:0,preview:p,composition:comp.clone(),frame:0,divisor:1}).unwrap().images.len(),1);
    assert_eq!(invoke(&mut host,&ctx,Some(p),"design.diagnostics",json!({"compositionId":comp,"frames":[0]})).unwrap().value["validDocument"],true);
    call(&mut host,Request::Commit{session:sid,revision:0,preview:p,label:"Independent preview optics".into()}).unwrap();
    call(&mut host,Request::Save{session:sid,revision:1}).unwrap();
    let actual=storage::open(&path).unwrap();
    let mut native=doc.clone();editor::feature(&mut native,"render-engine-properties.v1");
    let mut expected=Settings::default();let q=&mut expected.preview;
    q.direct_shadows=false;q.geometry_ao=true;q.ao_radius=60;q.ao_samples=4;q.scene_reflections=true;q.reflection_denoise=true;q.reflection_samples=4;
    q.diffuse_bounce=true;q.diffuse_bounce_depth=2;q.transport_samples=1;q.lens.radius=1;q.lens.focus_distance=1000;q.lens.samples=2;
    native.composition_mut().render_engine=expected;
    assert_eq!(actual.composition().render_engine,expected);
    assert_eq!(actual.composition().layers,doc.composition().layers);
    let preview=draw(&actual,true);
    // Independent direct native property oracle, no creative wrapper.
    assert_eq!(preview,draw(&native,true));
    assert_ne!(preview,before_preview);
    assert_eq!(draw(&actual,false),before_final,"authored Final untouched");
    call(&mut host,Request::Undo{session:sid,revision:1,redo:false}).unwrap();
    call(&mut host,Request::Save{session:sid,revision:2}).unwrap();assert_eq!(draw(&storage::open(&path).unwrap(),true),before_preview);
    call(&mut host,Request::Undo{session:sid,revision:2,redo:true}).unwrap();
    call(&mut host,Request::Save{session:sid,revision:3}).unwrap();assert_eq!(draw(&storage::open(&path).unwrap(),true),preview);
    let ctx=context(&mut host);
    let p=invoke(&mut host,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":{"kind":"renderSettings","settings":{"finalRender":{"directLights":false,"sceneReflections":true,"reflectionSamples":4}}}})).unwrap().value["previewId"].as_u64().unwrap();
    assert_eq!(call(&mut host,Request::Render{session:sid,revision:3,preview:p,composition:comp.clone(),frame:0,divisor:1}).unwrap().images.len(),1);
    assert_eq!(invoke(&mut host,&ctx,Some(p),"design.diagnostics",json!({"compositionId":comp,"frames":[0]})).unwrap().value["validDocument"],true);
    call(&mut host,Request::Commit{session:sid,revision:3,preview:p,label:"Independent Final optics".into()}).unwrap();
    call(&mut host,Request::Save{session:sid,revision:4}).unwrap();
    let final_edit=storage::open(&path).unwrap();
    native.composition_mut().render_engine.final_render.direct_lights=false;
    native.composition_mut().render_engine.final_render.scene_reflections=true;
    native.composition_mut().render_engine.final_render.reflection_samples=4;
    assert_eq!(draw(&final_edit,true),preview);
    assert_eq!(draw(&final_edit,false),draw(&native,false));assert_ne!(draw(&final_edit,false),before_final);
}

/// Test evidence only: preserve actual native file-backed fixture assets in a
/// new relative Media folder, then verify through native storage/open.
fn portable_scene_control_fixture(doc:&aetherflow_headless::document::Document,root:&std::path::Path)->aetherflow_headless::document::Document{
    let media=root.join("Media");std::fs::create_dir_all(&media).unwrap();
    let mut next=doc.clone();
    for a in &mut next.assets {
        if let Some(source)=a.path.as_ref(){
            let source=std::path::Path::new(source);
            let ext=source.extension().unwrap().to_string_lossy();
            let dest=media.join(format!("{}.{}",a.id,ext));
            if dest.exists(){assert_eq!(std::fs::read(&dest).unwrap(),std::fs::read(source).unwrap());}
            else{std::fs::copy(source,&dest).unwrap();}
            a.path=Some(dest.canonicalize().unwrap().to_string_lossy().into_owned());
        }
    }
    next.validate().unwrap();next
}
fn mapped_material_fixture(s:&Scratch)->(aetherflow_headless::document::Document,String,String){
    use aetherflow_headless::{document::ProjectItem,text3d,media,primitives};
    let mut doc=editor::new_project();
    doc.composition_mut().width=320;doc.composition_mut().height=180;
    doc.composition_mut().layers.clear();doc.composition_mut().layer_order.clear();doc.assets.clear();
    let svg=s.root.join("counter.svg");
    std::fs::copy(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/text3d/counter.svg"),&svg).unwrap();
    doc.assets.push(ProjectItem{id:"native-text-source".into(),name:"Editable O".into(),kind:"text".into(),size:[100.,100.],color_linear:[1.;4],path:Some(svg.to_string_lossy().into_owned()),primitive:None,path_geometry:None,shape:None,duration:None});
    for f in ["project-items.v1","media-sources.v1","live-text.v1"] {editor::feature(&mut doc,f);}
    doc.extensions.insert(aetherflow_headless::text::EXT.into(),json!({"native-text-source":aetherflow_headless::text::TextSource{content:"O".into(),..Default::default()}}));
    let (id,Command::ReplaceDocument{document})=editor::instance(&doc,"native-text-source").unwrap() else{panic!()};
    doc=text3d::set(&document,&id,Some(text3d::Extrusion{depth:24.,..Default::default()})).unwrap();
    let t=doc.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap();
    t.position=[98.,90.,0.];t.rotation=[0.,0.,0.];t.scale=[1.;3];
    let (mut doc,mesh)=primitives::add(&doc,"cube").unwrap();
    let t=doc.composition_mut().layers.iter_mut().find(|l|l.id==mesh).unwrap().object_transform.as_mut().unwrap();
    t.position=[234.,90.,0.];t.rotation=[0.;3];t.scale=[0.45;3];
    aetherflow_headless::lighting::set(&mut doc,&mesh,aetherflow_headless::lighting::Surface::default(),aetherflow_headless::lighting::Light{ambient:0.25,intensity:0.85,..Default::default()}).unwrap();
    let path=s.root.join("checker.png");
    image::ImageBuffer::from_fn(32,32,|x,y|{
        if (x/4+y/4)%2==0{image::Rgba([235u8,25,30,255])}else{image::Rgba([20u8,60,230,255])}
    }).save(&path).unwrap();
    doc.assets.push(media::import(&path,&s.root,"verified-checker".into()).unwrap());
    doc.validate().unwrap();
    (doc,id,mesh)
}
#[test]
#[ignore="native GPU texture/UV proof after explicitly granted image asset"]
fn scoped_mapped_text_and_surface_settings_native_uv_scope_and_undo(){
    use aetherflow_headless::{document::Time,gpu_scene,lighting,render,text3d,mesh_texture};
    let scratch=Scratch::new();let (doc,id,mesh)=mapped_material_fixture(&scratch);
    let comp=doc.composition().id.clone();
    let new_material=json!({"kind":"mappedTextMaterial","material":{"id":"fresh-front","name":"Native checker face","layer":id,"region":"front","texture":"verified-checker","color":[1,1,1],"roughness":0.65,"metallic":0.0,"mapping":{"address":"repeat","scale":[2,2],"offset":[0,0]},"filter":"bilinear"}});
    let edit=|host:&mut Headless,ctx:&Value,p:Option<u64>,op:Value|invoke(host,ctx,p,"creative.edit",json!({"compositionId":comp,"operation":op}));
    let session=Session::new(doc.clone()).unwrap();
    let mut grant=Grant::read_only(&session,&[comp.clone()]).unwrap();grant.allow_creative(&session,&[comp.clone()],scratch.resources(),false).unwrap();
    let mut denied=Headless::new(session,grant).unwrap();let ctx=context(&mut denied);
    assert_eq!(edit(&mut denied,&ctx,None,new_material.clone()).unwrap_err().code,"PERMISSION_DENIED");
    assert_eq!(edit(&mut denied,&ctx,None,json!({"kind":"surfaceSettings","layer":mesh,"settings":{"texture":{"kind":"image","assetId":"verified-checker"}}})).unwrap_err().code,"PERMISSION_DENIED");
    assert_eq!(context(&mut denied)["revision"],0);drop(denied);
    let session=Session::new(doc.clone()).unwrap();
    let mut grant=Grant::read_only(&session,&[comp.clone()]).unwrap();grant.allow_creative(&session,&[comp.clone()],scratch.resources(),false).unwrap();
    grant.allow_asset_sources(&session,&["verified-checker".into()]).unwrap();grant.allow_task_commit(&session).unwrap();
    let path=scratch.root.join("native-mapped.afp");grant.allow_save_new(&session,path.clone()).unwrap();
    let mut host=Headless::new(session,grant).unwrap();let ctx=context(&mut host);let sid=ctx["sessionId"].as_u64().unwrap();
    let p=edit(&mut host,&ctx,None,new_material.clone()).unwrap().value["previewId"].as_u64().unwrap();
    let inspected=invoke(&mut host,&ctx,Some(p),"layer.inspect",json!({"compositionId":comp,"layerId":id})).unwrap().value;
    assert_eq!(inspected["textRegionMaterials"][0]["materialId"],"fresh-front");
    assert_eq!(inspected["textRegionMaterials"][0]["surface"]["texture"],"verified-checker");
    assert_eq!(inspected["textRegionMaterials"][1]["materialId"],Value::Null);
    assert!(edit(&mut host,&ctx,Some(p),new_material).is_err(),"fresh material ID cannot overwrite shared state");
    assert!(edit(&mut host,&ctx,Some(p),json!({"kind":"surfaceSettings","layer":id,"settings":{"roughness":0.1}})).is_err());
    let p=edit(&mut host,&ctx,Some(p),json!({"kind":"surfaceSettings","layer":mesh,"settings":{"model":"metallicRoughness","color":[1,1,1],"roughness":0.7,"metallic":0.0,"texture":{"kind":"image","assetId":"verified-checker"},"mapping":{"address":"repeat","scale":[2,2],"offset":[0,0]}}})).unwrap().value["previewId"].as_u64().unwrap();
    let mesh_info=invoke(&mut host,&ctx,Some(p),"layer.inspect",json!({"compositionId":comp,"layerId":mesh})).unwrap().value;
    assert_eq!(mesh_info["meshSurfaceSettings"]["texture"],"verified-checker");
    assert_eq!(mesh_info["meshSurfaceSettings"]["roughness"],0.7);
    assert_eq!(call(&mut host,Request::Render{session:sid,revision:0,preview:p,composition:comp.clone(),frame:0,divisor:1}).unwrap().images.len(),1);
    assert_eq!(invoke(&mut host,&ctx,Some(p),"design.diagnostics",json!({"compositionId":comp,"frames":[0]})).unwrap().value["validDocument"],true);
    call(&mut host,Request::Commit{session:sid,revision:0,preview:p,label:"Mapped native surfaces".into()}).unwrap();
    call(&mut host,Request::Save{session:sid,revision:1}).unwrap();
    let actual=storage::open(&path).unwrap();
    assert_eq!(lighting::light(&actual),lighting::light(&doc));
    assert_eq!(actual.composition().render_engine,doc.composition().render_engine);
    let mapping=mesh_texture::Mapping{address:mesh_texture::Address::Repeat,scale:[2.,2.],..Default::default()};
    let surface=lighting::Surface{model:lighting::Model::MetallicRoughness,color:[1.;3],roughness:0.65,metallic:0.,texture:Some("verified-checker".into()),mapping:mapping.clone(),..Default::default()};
    let mut native=text3d::materials::set(&doc,"fresh-front",Some(text3d::materials::Material{name:"Native checker face".into(),surface:surface.clone(),graph:None})).unwrap();
    native=text3d::materials::assign(&native,&[id.clone()],Some(0),"fresh-front").unwrap();
    let mut mesh_surface=surface.clone();mesh_surface.roughness=0.7;
    let old_light=lighting::light(&native);lighting::set(&mut native,&mesh,mesh_surface,old_light).unwrap();
    let draw=|d:&aetherflow_headless::document::Document|{gpu_scene::take_used();let im=render::at_time_gpu_cancelable(d,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap();assert!(gpu_scene::take_used());im};
    let mapped=draw(&actual);assert_eq!(mapped.pixels,draw(&native).pixels,"same native UI material machinery");
    let mut off=actual.clone();let mut without=surface;without.texture=None;without.mapping=Default::default();
    off=text3d::materials::set(&off,"fresh-front",Some(text3d::materials::Material{name:"Native checker face".into(),surface:without,graph:None})).unwrap();
    let plain=draw(&off);let mut changed=0;
    for (a,b) in mapped.pixels.iter().zip(&plain.pixels){assert_eq!(a[3],b[3],"opaque map preserves glyph coverage");if (a[0]-b[0]).abs()+(a[1]-b[1]).abs()+(a[2]-b[2]).abs()>0.02{changed+=1;}}
    assert!(changed>50,"actual text UV map changed {changed} pixels");
    if let Some(root)=std::env::var_os("AF_CREATIVE_OPTICS_PROOF"){
        let root=PathBuf::from(root).join("Mapped Text");std::fs::create_dir_all(&root).unwrap();
        for (name,d,i) in [("Text Texture Off",&off,&plain),("Text Texture On",&actual,&mapped)]{
            let file=root.join(format!("{name}.afp"));
            let portable=portable_scene_control_fixture(d,&root);
            storage::SaveTarget::new(file.clone()).unwrap().save(&portable,storage::Fault::None).unwrap();
            assert_eq!(draw(&storage::open(&file).unwrap()).pixels,i.pixels);
            std::fs::write(root.join(format!("{name}.png")),render::png_bytes(i).unwrap()).unwrap();
        }
    }
    eprintln!("native editable mapped text UV changed {changed} RGB pixels with exact coverage");
    call(&mut host,Request::Undo{session:sid,revision:1,redo:false}).unwrap();
    call(&mut host,Request::Save{session:sid,revision:2}).unwrap();
    let undone=storage::open(&path).unwrap();assert!(text3d::materials::get(&undone,"fresh-front").is_none());assert_eq!(draw(&doc).pixels,draw(&undone).pixels);
    call(&mut host,Request::Undo{session:sid,revision:2,redo:true}).unwrap();
    call(&mut host,Request::Save{session:sid,revision:3}).unwrap();
    assert_eq!(draw(&storage::open(&path).unwrap()).pixels,mapped.pixels);
}

#[test]
#[ignore="real off-camera native scene reflection; Preview and Final authored independently"]
fn scoped_render_settings_reflects_actual_offscreen_geometry_independently(){
    use aetherflow_headless::{document::Time,gpu_scene,lighting,primitives,render};
    let scratch=Scratch::new();let mut d=editor::blank();
    let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=256;c.height=144;
    let (doc,mirror)=primitives::add(&d,"cube").unwrap();let (mut doc,target)=primitives::add(&doc,"cube").unwrap();
    for (id,position,scale) in [(&mirror,[128.,72.,0.],[3.,3.,0.01]),(&target,[245.,72.,200.],[0.25;3])] {
        let t=doc.composition_mut().layers.iter_mut().find(|l|&l.id==id).unwrap().object_transform.as_mut().unwrap();
        t.position=position;t.rotation=[0.;3];t.scale=scale;
    }
    let light=lighting::Light{ambient:0.55,intensity:0.,fill:None,..Default::default()};
    lighting::set(&mut doc,&mirror,lighting::Surface{enabled:true,color:[0.9;3],model:lighting::Model::MetallicRoughness,metallic:1.,roughness:0.04,..Default::default()},light.clone()).unwrap();
    lighting::set(&mut doc,&target,lighting::Surface{enabled:true,color:[0.82,0.12,0.04],model:lighting::Model::MetallicRoughness,roughness:0.8,emission:0.4,..Default::default()},light).unwrap();
    editor::feature(&mut doc,"render-engine-properties.v1");
    let q=&mut doc.composition_mut().render_engine;
    q.preview.environment_reflections=false;q.final_render.environment_reflections=false;
    q.preview.direct_shadows=false;q.preview.direct_lights=false;q.final_render.direct_shadows=false;q.final_render.direct_lights=false;
    let draw=|d:&aetherflow_headless::document::Document,preview:bool|{
        gpu_scene::take_used();let t=Time::new(0,1).unwrap();let f=if preview{render::at_time_gpu_preview_cancelable(d,t,1,&||false)}else{render::at_time_gpu_cancelable(d,t,&||false)}.unwrap();
        let i=f.readback_image().unwrap();assert!(gpu_scene::take_used());i
    };
    let red_count=|i:&render::Image|i.pixels.iter().filter(|p|p[0]-p[1]>0.07&&p[0]-p[2]>0.07).count();
    let off_preview=draw(&doc,true);let off_final=draw(&doc,false);assert_eq!(red_count(&off_preview),0);assert_eq!(red_count(&off_final),0);
    let comp=doc.composition().id.clone();let session=Session::new(doc.clone()).unwrap();
    let mut grant=Grant::read_only(&session,&[comp.clone()]).unwrap();grant.allow_creative(&session,&[comp.clone()],scratch.resources(),false).unwrap();grant.allow_task_commit(&session).unwrap();
    let path=scratch.root.join("independent-reflection.afp");grant.allow_save_new(&session,path.clone()).unwrap();
    let mut host=Headless::new(session,grant).unwrap();let ctx=context(&mut host);let sid=ctx["sessionId"].as_u64().unwrap();
    let prepare_commit=|host:&mut Headless,ctx:&Value,settings:Value|{
        let revision=ctx["revision"].as_u64().unwrap();
        let p=invoke(host,ctx,None,"creative.edit",json!({"compositionId":comp,"operation":{"kind":"renderSettings","settings":settings}})).unwrap().value["previewId"].as_u64().unwrap();
        assert_eq!(call(host,Request::Render{session:sid,revision,preview:p,composition:comp.clone(),frame:0,divisor:1}).unwrap().images.len(),1);
        assert_eq!(invoke(host,ctx,Some(p),"design.diagnostics",json!({"compositionId":comp,"frames":[0]})).unwrap().value["validDocument"],true);
        call(host,Request::Commit{session:sid,revision,preview:p,label:"Independent physical reflection".into()}).unwrap();
        call(host,Request::Save{session:sid,revision:revision+1}).unwrap();
        storage::open(&path).unwrap()
    };
    let preview_doc=prepare_commit(&mut host,&ctx,json!({"preview":{"sceneReflections":true}}));
    let on_preview=draw(&preview_doc,true);
    assert!(red_count(&on_preview)>50,"actual off-camera red cube becomes visible in reflected preview");
    assert_eq!(draw(&preview_doc,false).pixels,off_final.pixels);
    let mut oracle=doc.clone();oracle.composition_mut().render_engine.preview.scene_reflections=true;
    assert_eq!(draw(&oracle,true).pixels,on_preview.pixels);
    assert!(on_preview.pixels.iter().zip(&off_preview.pixels).all(|(a,b)|a[3]==b[3]));
    let ctx=context(&mut host);let final_doc=prepare_commit(&mut host,&ctx,json!({"preview":{"sceneReflections":false},"finalRender":{"sceneReflections":true}}));
    let on_final=draw(&final_doc,false);
    assert!(red_count(&on_final)>50,"actual off-camera red cube becomes visible in reflected Final");
    assert_eq!(draw(&final_doc,true).pixels,off_preview.pixels);
    oracle.composition_mut().render_engine.preview.scene_reflections=false;oracle.composition_mut().render_engine.final_render.scene_reflections=true;
    assert_eq!(draw(&oracle,false).pixels,on_final.pixels);
    assert!(on_final.pixels.iter().zip(&off_final.pixels).all(|(a,b)|a[3]==b[3]));
    call(&mut host,Request::Undo{session:sid,revision:2,redo:false}).unwrap();call(&mut host,Request::Save{session:sid,revision:3}).unwrap();
    assert_eq!(draw(&storage::open(&path).unwrap(),true).pixels,on_preview.pixels);
    call(&mut host,Request::Undo{session:sid,revision:3,redo:true}).unwrap();call(&mut host,Request::Save{session:sid,revision:4}).unwrap();
    assert_eq!(draw(&storage::open(&path).unwrap(),false).pixels,on_final.pixels);
    if let Some(root)=std::env::var_os("AF_CREATIVE_OPTICS_PROOF"){
        let root=PathBuf::from(root);std::fs::create_dir_all(&root).unwrap();
        for (name,document,image) in [("Reflection Off",&doc,&off_final),("Reflection Preview",&preview_doc,&on_preview),("Reflection Final",&final_doc,&on_final)]{
            storage::SaveTarget::new(root.join(format!("{name}.afp"))).unwrap().save(document,storage::Fault::None).unwrap();
            std::fs::write(root.join(format!("{name}.png")),render::png_bytes(image).unwrap()).unwrap();
        }
    }
    eprintln!("actual off-camera reflected RGB pixels preview={} final={}",red_count(&on_preview),red_count(&on_final));
}

#[test]
#[ignore="native existing height map displacement, exact approved asset and source geometry"]
fn scoped_height_displacement_changes_native_mesh_without_source_mutation(){
    use aetherflow_headless::{document::Time,gpu_scene,lighting,render};
    let scratch=Scratch::new();let (doc,_,mesh)=mapped_material_fixture(&scratch);
    let comp=doc.composition().id.clone();
    let source=doc.composition().layers.iter().find(|l|l.id==mesh).unwrap().source.clone().unwrap();
    let before_source=doc.assets.iter().find(|a|a.id==source).unwrap().clone();
    let mut session=Session::new(doc.clone()).unwrap();
    let mut grant=Grant::read_only(&session,&[comp.clone()]).unwrap();grant.allow_creative(&session,&[comp.clone()],scratch.resources(),false).unwrap();
    let edit=|host:&mut Headless,ctx:&Value,p:Option<u64>,settings:Value|invoke(host,ctx,p,"creative.edit",json!({"compositionId":comp,"operation":{"kind":"surfaceSettings","layer":mesh,"settings":settings}}));
    let args=json!({"model":"metallicRoughness","heightSource":{"kind":"image","assetId":"verified-checker"},"displacement":20});
    let mut denied=Headless::new(session,grant).unwrap();let ctx=context(&mut denied);
    assert_eq!(edit(&mut denied,&ctx,None,args.clone()).unwrap_err().code,"PERMISSION_DENIED");drop(denied);
    session=Session::new(doc.clone()).unwrap();let mut grant=Grant::read_only(&session,&[comp.clone()]).unwrap();
    grant.allow_creative(&session,&[comp.clone()],scratch.resources(),false).unwrap();
    grant.allow_asset_sources(&session,&["verified-checker".into()]).unwrap();grant.allow_task_commit(&session).unwrap();
    let path=scratch.root.join("height.afp");grant.allow_save_new(&session,path.clone()).unwrap();
    let mut host=Headless::new(session,grant).unwrap();let ctx=context(&mut host);let sid=ctx["sessionId"].as_u64().unwrap();
    assert!(edit(&mut host,&ctx,None,json!({"model":"metallicRoughness","displacement":20})).is_err());
    assert!(edit(&mut host,&ctx,None,json!({"model":"metallicRoughness","heightSource":{"kind":"image","assetId":"verified-checker"},"displacement":101})).is_err());
    let p=edit(&mut host,&ctx,None,args).unwrap().value["previewId"].as_u64().unwrap();
    let inspection=invoke(&mut host,&ctx,Some(p),"layer.inspect",json!({"compositionId":comp,"layerId":mesh})).unwrap().value;
    assert_eq!(inspection["meshSurfaceSettings"]["heightSource"],"verified-checker");
    assert_eq!(inspection["meshSurfaceSettings"]["displacement"],20.);
    assert!(edit(&mut host,&ctx,Some(p),json!({"heightSource":{"kind":"clear"},"displacement":5})).is_err());
    assert_eq!(call(&mut host,Request::Render{session:sid,revision:0,preview:p,composition:comp.clone(),frame:0,divisor:1}).unwrap().images.len(),1);
    assert_eq!(invoke(&mut host,&ctx,Some(p),"design.diagnostics",json!({"compositionId":comp,"frames":[0]})).unwrap().value["validDocument"],true);
    call(&mut host,Request::Commit{session:sid,revision:0,preview:p,label:"Native height geometry".into()}).unwrap();call(&mut host,Request::Save{session:sid,revision:1}).unwrap();
    let actual=storage::open(&path).unwrap();assert_eq!(actual.assets.iter().find(|a|a.id==source).unwrap(),&before_source);
    assert_eq!(actual.composition().layers,doc.composition().layers);assert_eq!(lighting::light(&actual),lighting::light(&doc));
    let mut legacy=doc.clone();let mut material=lighting::surface(&legacy,&mesh).unwrap();material.model=lighting::Model::MetallicRoughness;material.maps.height=Some("verified-checker".into());material.maps.displacement=20.;
    let light=lighting::light(&legacy);lighting::set(&mut legacy,&mesh,material.clone(),light.clone()).unwrap();
    let draw=|d:&aetherflow_headless::document::Document|{gpu_scene::take_used();let i=render::at_time_gpu_cancelable(d,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap();assert!(gpu_scene::take_used());i};
    let displaced=draw(&actual);assert_eq!(displaced.pixels,draw(&legacy).pixels);
    material.maps.displacement=0.;lighting::set(&mut legacy,&mesh,material,light).unwrap();let flat=draw(&legacy);
    assert!(displaced.pixels.iter().zip(&flat.pixels).filter(|(a,b)|a.iter().zip(*b).any(|(p,q)|(p-*q).abs()>1e-4)).count()>50);
    call(&mut host,Request::Undo{session:sid,revision:1,redo:false}).unwrap();call(&mut host,Request::Save{session:sid,revision:2}).unwrap();
    assert_eq!(draw(&storage::open(&path).unwrap()).pixels,draw(&doc).pixels);
    call(&mut host,Request::Undo{session:sid,revision:2,redo:true}).unwrap();call(&mut host,Request::Save{session:sid,revision:3}).unwrap();
    assert_eq!(draw(&storage::open(&path).unwrap()).pixels,displaced.pixels);
    if let Some(root)=std::env::var_os("AF_CREATIVE_OPTICS_PROOF"){
        let root=PathBuf::from(root);std::fs::create_dir_all(&root).unwrap();
        for (name,d,i) in [("Height Flat",&legacy,&flat),("Height Displaced",&actual,&displaced)]{
            let file=root.join(format!("{name}.afp"));
            let portable=portable_scene_control_fixture(d,&root);
            storage::SaveTarget::new(file.clone()).unwrap().save(&portable,storage::Fault::None).unwrap();
            assert_eq!(draw(&storage::open(&file).unwrap()).pixels,i.pixels);
            std::fs::write(root.join(format!("{name}.png")),render::png_bytes(i).unwrap()).unwrap();
        }
    }
}

fn creative_native_profile_path(id:&str,asset:&str,shape:bool)->Value{
    // Chamfered radial section in source-local coordinates, not a painted
    // ring. This one closed contour can be revolved around an offset axis.
    let anchors=[[4.,0.],[28.,0.],[32.,4.],[32.,12.],[28.,16.],[4.,16.],[0.,12.],[0.,4.]];
    let points=anchors.into_iter().flat_map(|p|[p;3]).collect::<Vec<_>>();
    let mut op=json!({"kind":"path","id":id,"assetId":asset,"name":id,
        "geometry":{"version":1,"closed":true,"points":points},"size":[32,16],
        "position":[20,20],"color":[0.6,0.4,0.1,1]});
    if shape{op["sourceKind"]=json!("shape");}
    op
}
fn creative_native_profile_object(id:&str,asset:&str,geometry:Value,position:[f64;3],rotation:[f64;3],dimensions:[f64;3])->Value{
    json!({"kind":"object3d","object":{"id":id,"assetId":asset,"name":id,"geometry":geometry,
        "position":position,"rotation":rotation,"dimensions":dimensions,
        "surface":{"color":[0.65,0.42,0.2],"metallic":0.7,"roughness":0.24,"smooth":true}}})
}
fn creative_native_profile_fixture(scratch:&Scratch)->aetherflow_headless::document::Document{
    use aetherflow_headless::{document::Time,geometry,lighting,primitives};
    let mut d=editor::new_project();
    let c=d.composition_mut();c.width=640;c.height=360;c.layers.clear();c.layer_order.clear();
    d.assets.clear();
    let comp=d.composition().id.clone();
    let session=Session::new(d).unwrap();
    let mut grant=Grant::read_only(&session,std::slice::from_ref(&comp)).unwrap();
    grant.allow_creative(&session,std::slice::from_ref(&comp),scratch.resources(),false).unwrap();
    grant.allow_task_commit(&session).unwrap();
    let dest=scratch.root.join("editable-compass-profiles.afp");
    grant.allow_save_new(&session,dest.clone()).unwrap();
    let mut host=Headless::new(session,grant).unwrap();let ctx=context(&mut host);
    let sid=ctx["sessionId"].as_u64().unwrap();
    let edit=|h:&mut Headless,op:Value|invoke(h,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":op}));
    let schema=invoke(&mut host,&ctx,None,"creative.operations",json!({"kinds":["path","object3d","property","batch"]})).unwrap().value;
    assert!(schema["operationSchema"].to_string().contains("sourceKind"));
    assert!(schema["operationSchema"].to_string().contains("Actual mesh subdivisions"));
    let profile=creative_native_profile_path("profile-layer","profile-source",true);
    let legacy=creative_native_profile_path("legacy-layer","legacy-source",false);
    let ring=creative_native_profile_object("rim-layer","rim-source",
        json!({"kind":"profileSolid","solid":{"shape":"profile-source","form":{"kind":"revolve","axis":"y","offset":60,"degrees":360,"segments":128}}}),
        [320.,180.,0.],[90.,0.,0.],[152.,16.,152.]);
    let extr=creative_native_profile_object("extrude-layer","extrude-source",
        json!({"kind":"extrudeShape","shape":"profile-source","depth":12}),
        [540.,70.,0.],[0.,0.,0.],[64.,32.,12.]);
    let bevel=creative_native_profile_object("bevel-layer","bevel-source",
        json!({"kind":"profileSolid","solid":{"shape":"profile-source","form":{"kind":"bevel","depth":14,"width":1}}}),
        [100.,70.,0.],[0.,0.,0.],[64.,32.,14.]);
    let cylinder=creative_native_profile_object("base-layer","base-source",
        json!({"kind":"primitive","primitive":"cylinder","segments":64}),
        [100.,180.,0.],[90.,0.,0.],[80.,20.,80.]);
    let high=creative_native_profile_object("high-layer","high-source",
        json!({"kind":"primitive","primitive":"sphere","segments":64}),
        [480.,180.,0.],[0.;3],[65.;3]);
    let default=creative_native_profile_object("default-layer","default-source",
        json!({"kind":"primitive","primitive":"sphere"}),
        [540.,280.,0.],[0.;3],[50.;3]);
    // Whole batch refusal: invalid counts, cube false subdivision, typed
    // source mismatch/open profile, global ID collision and native face cap.
    for g in [
        json!({"kind":"primitive","primitive":"sphere","segments":7}),
        json!({"kind":"primitive","primitive":"cylinder","segments":65}),
        json!({"kind":"primitive","primitive":"cube","segments":32}),
    ]{
        let bad=creative_native_profile_object("bad-layer","bad-source",g,[0.;3],[0.;3],[30.;3]);
        assert!(edit(&mut host,json!({"kind":"batch","operations":[profile.clone(),bad]})).is_err());
    }
    let mut open=profile.clone();open["geometry"]["closed"]=json!(false);
    assert!(edit(&mut host,json!({"kind":"batch","operations":[open,ring.clone()]})).is_err());
    let mut wrong=ring.clone();wrong["object"]["geometry"]["solid"]["shape"]=json!("legacy-source");
    assert!(edit(&mut host,json!({"kind":"batch","operations":[legacy.clone(),wrong]})).is_err());
    let mut collision=profile.clone();collision["assetId"]=json!("profile-layer");
    assert!(edit(&mut host,collision).is_err());
    assert!(edit(&mut host,json!({"kind":"batch","operations":[profile.clone(),profile.clone()]})).is_err());
    let mut costly=profile.clone();
    costly["geometry"]["points"]=json!((0..130).flat_map(|i|{
        let a=std::f64::consts::TAU*i as f64/130.;
        [[16.+a.cos()*6.,8.+a.sin()*6.];3]
    }).collect::<Vec<_>>());
    let mut expensive=ring.clone();expensive["object"]["geometry"]["solid"]["form"]["segments"]=json!(256);
    assert!(edit(&mut host,json!({"kind":"batch","operations":[costly,expensive]})).is_err());
    assert_eq!(context(&mut host)["revision"],0);
    assert_eq!(invoke(&mut host,&ctx,None,"composition.inspect",json!({"compositionId":comp})).unwrap().value["layers"].as_array().unwrap().len(),0);
    // Actual creation/consumption in one grant, no pre-existing Shape made
    // through Studio and no external OBJ. Profile is hidden but retained.
    let accepted=json!({"kind":"batch","operations":[
        legacy,{"kind":"property","layer":"legacy-layer","property":"visible","value":false},
        profile,{"kind":"property","layer":"profile-layer","property":"visible","value":false},
        ring,extr,bevel,cylinder,high,default
    ]});
    let preview=edit(&mut host,accepted).unwrap().value["previewId"].as_u64().unwrap();
    let inspect=|h:&mut Headless,id:&str|invoke(h,&ctx,Some(preview),"layer.inspect",json!({"compositionId":comp,"layerId":id})).unwrap().value;
    let src=inspect(&mut host,"profile-layer");assert_eq!(src["sourceId"],"profile-source");
    assert_eq!(src["type"],"solid");assert_eq!(src["visible"],false);assert!(src["pathGeometry"]["closed"].as_bool().unwrap());
    let rim=inspect(&mut host,"rim-layer");assert_eq!(rim["sourceId"],"rim-source");
    assert_eq!(rim["nativePrimitive"]["geometry"]["solid"]["shape"],"profile-source");
    let bounds=rim["nativeObjectDimensions"]["localAxesDimensionsBeforeRotation"].as_array().unwrap();
    for (n,expected) in bounds.iter().zip([152.,16.,152.]){assert!((n.as_f64().unwrap()-expected).abs()<1e-6);}
    for (id,n) in [("base-layer",64),("high-layer",64),("default-layer",32)]{
        assert_eq!(inspect(&mut host,id)["nativePrimitive"]["segments"],n);
    }
    assert_eq!(context(&mut host)["revision"],0);
    // Actual native owner-approved authoring: do not bypass the existing
    // exact scratch render and diagnostics validation gate.
    assert_eq!(call(&mut host,Request::Render{session:sid,revision:0,preview,composition:comp.clone(),frame:0,divisor:1}).unwrap().images.len(),1);
    assert_eq!(invoke(&mut host,&ctx,Some(preview),"design.diagnostics",json!({"compositionId":comp,"frames":[0]})).unwrap().value["validDocument"],true);
    call(&mut host,Request::Commit{session:sid,revision:0,preview,label:"Native editable compass rim".into()}).unwrap();
    call(&mut host,Request::Save{session:sid,revision:1}).unwrap();
    let authored=storage::open(&dest).unwrap();
    let asset=|id:&str|authored.assets.iter().find(|a|a.id==id).unwrap();
    assert_eq!(asset("legacy-source").kind,"solid");assert_eq!(asset("profile-source").kind,"shape");
    assert!(authored.required_features.iter().any(|f|f==aetherflow_headless::shape_contents::FEATURE));
    let time=Time::new(0,1).unwrap();
    for (id,count) in [("rim-source",2048),("base-source",256),("high-source",3968),("default-source",960)]{
        let a=asset(id);assert!(a.path.is_none());
        let mesh=primitives::source_geometry_at(&authored,a,time).unwrap();assert_eq!(mesh.1.len(),count,"{id}");
    }
    for id in ["rim-source","bevel-source","extrude-source"]{
        let recipe=geometry::recipe(asset(id)).unwrap();
        assert!(geometry::evaluate(&authored,recipe,time).unwrap().mesh.1.len()>0);
    }
    assert!(lighting::surface(&authored,"base-layer").unwrap().smooth);
    call(&mut host,Request::Undo{session:sid,revision:1,redo:false}).unwrap();
    let undone=context(&mut host);
    assert_eq!(invoke(&mut host,&undone,None,"composition.inspect",json!({"compositionId":comp})).unwrap().value["layers"].as_array().unwrap().len(),0);
    call(&mut host,Request::Undo{session:sid,revision:2,redo:true}).unwrap();
    call(&mut host,Request::Save{session:sid,revision:3}).unwrap();
    let reopened=storage::open(&dest).unwrap();assert_eq!(authored,reopened);

    // Existing editPath intentionally forks a source; never silently change
    // the shared live model or other users outside the grant.
    let ctx=context(&mut host);
    let fork=invoke(&mut host,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":{"kind":"editPath","layer":"profile-layer","assetId":"profile-fork","geometry":rectangle_geometry(4.,12.)}})).unwrap().value["previewId"].as_u64().unwrap();
    assert_eq!(invoke(&mut host,&ctx,Some(fork),"layer.inspect",json!({"compositionId":comp,"layerId":"profile-layer"})).unwrap().value["sourceId"],"profile-fork");
    assert_eq!(invoke(&mut host,&ctx,Some(fork),"layer.inspect",json!({"compositionId":comp,"layerId":"rim-layer"})).unwrap().value["nativePrimitive"]["geometry"]["solid"]["shape"],"profile-source");
    reopened
}
#[test]
#[ignore="native GPU owner render and diagnostics before real commit"]
fn scoped_creative_shape_profile_and_segment_authoring_are_atomic(){
    let scratch=Scratch::new();let _=creative_native_profile_fixture(&scratch);
    // An uninstanced Shape source is not authorized by access to a different
    // composition; creating a caller-named path cannot launder this ID.
    let (foreign,shape,_)=aetherflow_headless::shape_contents::create_item_layer(&editor::blank(),false).unwrap();
    let mut d=editor::new_project();d.composition_mut().layers.clear();d.composition_mut().layer_order.clear();d.assets.clear();
    let mut source=foreign.assets.iter().find(|a|a.id==shape).unwrap().clone();source.id="foreign-profile".into();
    d.assets.push(source);
    for f in foreign.required_features{editor::feature(&mut d,&f);}
    let comp=d.composition().id.clone();let session=Session::new(d).unwrap();
    let mut grant=Grant::read_only(&session,std::slice::from_ref(&comp)).unwrap();
    grant.allow_creative(&session,std::slice::from_ref(&comp),scratch.resources(),false).unwrap();
    let mut host=Headless::new(session,grant).unwrap();let ctx=context(&mut host);
    let bad=creative_native_profile_object("their-layer","their-mesh",json!({"kind":"extrudeShape","shape":"foreign-profile","depth":10}),[0.;3],[0.;3],[50.;3]);
    assert_eq!(invoke(&mut host,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":bad})).unwrap_err().code,"PERMISSION_DENIED");
    let laundering=creative_native_profile_path("their-layer","foreign-profile",true);
    assert!(invoke(&mut host,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":laundering})).is_err());
    assert_eq!(context(&mut host)["revision"],0);
}
#[test]
#[ignore="native GPU editable created revolve profile and curved primitive proof"]
fn native_creative_compass_revolve_geometry_has_real_open_center_and_smooth_curves(){
    use aetherflow_headless::{document::Time,gpu_scene,render};
    let scratch=Scratch::new();let d=creative_native_profile_fixture(&scratch);
    gpu_scene::take_used();
    let f=render::at_time_gpu_cancelable(&d,Time::new(0,1).unwrap(),&||false).unwrap();
    assert!(gpu_scene::take_used());
    let im=f.readback_image().unwrap();
    assert_eq!((im.width,im.height),(640,360));
    // Scene-space rim facing camera; it has real annular geometry, no
    // 2D alpha trick or opaque disk.
    let pixel=|x:usize,y:usize|im.pixels[y*640+x];
    assert_eq!(pixel(320,180)[3],0.);
    assert!(pixel(380,180)[3]>0.9);
    assert!(im.pixels.iter().filter(|p|p[3]>0.9).count()>1000);
    let p=scratch.root.join("editable-compass-profiles.afp");
    let reopened=storage::open(&p).unwrap();
    assert_eq!(im.pixels,render::at_time_gpu_cancelable(&reopened,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap().pixels);
    if let Some(root)=std::env::var_os("AF_NATIVE_OBJECT3D_EVIDENCE"){
        let root=PathBuf::from(root);std::fs::create_dir_all(&root).unwrap();
        let dest=root.join("Editable Native Compass Rim.afp");
        storage::atomic_write_new(&dest,&storage::project_bytes(&reopened,&dest).unwrap()).unwrap();
        std::fs::write(root.join("Editable Native Compass Rim.png"),render::png_bytes(&im).unwrap()).unwrap();
    }
}

mod grazing_renderer_native {
use super::*;
use aetherflow_headless::{document::{Document,Time}, lighting,render,gpu_scene,primitives,scene_lights};
pub(super) fn grazing_save_draw(d:&Document,t:Time,dir:&std::path::Path,name:&str)->render::Image {
    d.validate().unwrap();
    let file=dir.join(format!("{name}.afp")); storage::SaveTarget::new(file.clone()).unwrap().save(d,storage::Fault::None).unwrap();
    let d=storage::open(&file).unwrap();
    gpu_scene::take_used();
    let image=render::at_time_gpu_cancelable(&d,t,&||false).unwrap().readback_image().unwrap();
    assert!(gpu_scene::take_used());
    std::fs::write(dir.join(format!("{name}.png")),render::png_bytes(&image).unwrap()).unwrap();
    image
}
pub(super) fn grazing_edit_native(d:Document,dir:&std::path::Path,name:&str,op:Value)->Document {
    let c=d.composition().id.clone(); let scratch=Scratch::new();let s=Session::new(d.clone()).unwrap();let mut g=Grant::read_only(&s,&d.compositions.iter().map(|x|x.id.clone()).collect::<Vec<_>>()).unwrap();g.allow_asset_sources(&s,&d.assets.iter().map(|a|a.id.clone()).collect::<Vec<_>>()).unwrap();
    g.allow_creative(&s,&[c.clone()],scratch.resources(),false).unwrap(); g.allow_task_commit(&s).unwrap();
    let dest=dir.join(format!("{name}-native.afp"));g.allow_save_new(&s,dest.clone()).unwrap();let mut h=Headless::new(s,g).unwrap();let ctx=context(&mut h);let sid=ctx["sessionId"].as_u64().unwrap();
    let p=invoke(&mut h,&ctx,None,"creative.edit",json!({"compositionId":c,"operation":op})).unwrap().value["previewId"].as_u64().unwrap();
    call(&mut h,Request::Render{session:sid,revision:0,preview:p,composition:c.clone(),frame:0,divisor:1}).unwrap();
    assert_eq!(invoke(&mut h,&ctx,Some(p),"design.diagnostics",json!({"compositionId":c,"frames":[0]})).unwrap().value["validDocument"],true);
    call(&mut h,Request::Commit{session:sid,revision:0,preview:p,label:"Native controlled study".into()}).unwrap();call(&mut h,Request::Save{session:sid,revision:1}).unwrap();
    let actual=storage::open(&dest).unwrap();
    call(&mut h,Request::Undo{session:sid,revision:1,redo:false}).unwrap();call(&mut h,Request::Save{session:sid,revision:2}).unwrap();assert_eq!(storage::open(&dest).unwrap(),d);
    call(&mut h,Request::Undo{session:sid,revision:2,redo:true}).unwrap();call(&mut h,Request::Save{session:sid,revision:3}).unwrap();assert_eq!(storage::open(&dest).unwrap(),actual);
    actual
}
fn grazing_planar_fixture(root:&std::path::Path)->(Document,String) {
    let mut d=editor::blank();let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=320;c.height=240;
    let obj=root.join("wall.obj");
    std::fs::write(&obj,"v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nf 1/1 2/2 3/3\nf 1/1 3/3 4/4\n").unwrap();
    let managed=root.join("Media");std::fs::create_dir_all(&managed).unwrap();
    let a=aetherflow_headless::media::import(&obj,&managed,"proof-plane".into()).unwrap();d.assets.push(a);
    for f in ["project-items.v1","media-sources.v1"] {editor::feature(&mut d,f);}
    let (id,Command::ReplaceDocument{document})=editor::instance(&d,"proof-plane").unwrap()else{panic!()};d=document;
    d=aetherflow_headless::scene3d::toggle(&d,&[id.clone()],true).unwrap();
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();l.size=[160.,160.];
    let t=l.object_transform.as_mut().unwrap();t.position=[160.,120.,0.];t.rotation=[0.,60.,0.];t.scale=[1.;3];
    lighting::set(&mut d,&id,lighting::Surface{model:lighting::Model::MetallicRoughness,color:[0.8,0.6,0.3],roughness:0.5,..Default::default()},lighting::Light{ambient:0.1,intensity:1.,direction:[0.8,0.2,0.6],fill:None,..Default::default()}).unwrap();
    for (name,pixels) in [("height",image::GrayImage::from_pixel(16,16,image::Luma([255]))),("ramp",image::GrayImage::from_fn(16,16,|x,y|image::Luma([if x>7&&y>7{255}else{0}])))]{
       let path=root.join(format!("{name}.png"));pixels.save(&path).unwrap();
       d.assets.push(aetherflow_headless::media::import(&path,&managed,name.into()).unwrap());
    }
    d.validate().unwrap();(d,id)
}
fn grazing_planar(out:&std::path::Path){
    let (d,id)=grazing_planar_fixture(out);let t=Time::new(0,1).unwrap();
    let base=grazing_save_draw(&d,t,out,"planar-base");
    let legacy=grazing_edit_native(d.clone(),out,"planar-worldZ",json!({"kind":"surfaceSettings","layer":id,"settings":{"heightSource":{"kind":"image","assetId":"height"},"displacement":1.}}));
    let zi=grazing_save_draw(&legacy,t,out,"planar-worldZ");
    let normal=grazing_edit_native(d.clone(),out,"planar-normal",json!({"kind":"surfaceSettings","layer":id,"settings":{"heightSource":{"kind":"image","assetId":"height"},"displacement":1.,"displacementDirection":"surfaceNormal"}}));
    let ni=grazing_save_draw(&normal,t,out,"planar-normal");
    let alpha_center=|i:&render::Image|{let (mut x,mut y,mut w)=(0.,0.,0.);for (k,p) in i.pixels.iter().enumerate(){let a=p[3] as f64;x+=k as f64%320.*a;y+=(k/320)as f64*a;w+=a;}(x/w,y/w,w)};
    let b=alpha_center(&base);let z=alpha_center(&zi);let n=alpha_center(&ni);
    println!("rotated plane base centroid {b:?}; worldZ {z:?}; normal {n:?}");
    // Normal orientation exactly matches the transformed geometric source
    // winding (Y conversion reflects orientation). Determine signed side by
    // the known native transformed front face.
    let offset=0.5*160.*0.32;
    let mut oracle=d.clone();
    let obj=oracle.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap();
    obj.position[0]-=offset*60f64.to_radians().sin();obj.position[2]-=offset*60f64.to_radians().cos();
    let oi=grazing_save_draw(&oracle,t,out,"planar-normal-oracle");
    let o=alpha_center(&oi);
    println!("independent translated planar oracle centroid {o:?}");assert!((n.0-o.0).abs()<0.4 && (n.1-o.1).abs()<0.4);assert!((n.0-z.0).abs()>10.);
    assert!(ni.pixels.iter().zip(&oi.pixels).all(|(a,b)|a[3]==b[3]));
    let err=ni.pixels.iter().zip(&oi.pixels).flat_map(|(a,b)|[0,1,2].map(|i|(a[i]-b[i]).abs())).fold(0f32,f32::max);
    println!("Independent translated geometry oracle maximum RGB error {err}");assert!(err<0.0001);
    // Imported source replacement must not launder a curved, reversed or
    // UV-cracked mesh into this explicitly certified planar edit.
    let asset=d.composition().layers.iter().find(|l|l.id==id).unwrap().source.clone().unwrap();
    let original=std::fs::read_to_string(out.join("wall.obj")).unwrap();
    for (tag,contents) in [
        ("curved",original.replace("v -1 1 0","v -1 1 0.35")),
        ("reverse",original.replace("f 1/1 3/3 4/4","f 1/1 4/4 3/3")),
        ("seam",original.replace("f 1/1 3/3 4/4","vt 0.1 0\nf 1/5 3/3 4/4")),
    ] {
        let file=out.join(format!("refusal-{tag}.obj"));std::fs::write(&file,contents).unwrap();
        let mut bad=d.clone();bad.assets.iter_mut().find(|a|a.id==asset).unwrap().path=Some(file.to_string_lossy().into_owned());
        let before=bad.clone();let mut s=lighting::surface(&bad,&id).unwrap();
        s.maps.height=Some("height".into());s.maps.displacement=1.;s.maps.displacement_direction=lighting::DisplacementDirection::SurfaceNormal;
        let light=lighting::light(&bad);
        let error=lighting::set(&mut bad,&id,s,light).unwrap_err();println!("Expected {tag} refusal: {}",error.code);assert_eq!(error.code,"UNSUPPORTED_DISPLACEMENT");assert_eq!(bad,before);
    }

    let varied=grazing_edit_native(normal.clone(),out,"planar-varied",json!({"kind":"surfaceSettings","layer":id,"settings":{"heightSource":{"kind":"image","assetId":"ramp"}}}));
    let vi=grazing_save_draw(&varied,t,out,"planar-varied");assert_ne!(vi.pixels,ni.pixels);
    let (mut receiver,rid)=primitives::add(&varied,"cube").unwrap();let l=receiver.composition_mut().layers.iter_mut().find(|l|l.id==rid).unwrap();let t1=l.object_transform.as_mut().unwrap();t1.position=[160.,120.,-90.];t1.rotation=[0.;3];t1.scale=[4.,3.,0.01];
    lighting::set(&mut receiver,&rid,lighting::Surface{model:lighting::Model::MetallicRoughness,color:[0.75;3],roughness:0.8,..Default::default()},lighting::Light{ambient:0.,intensity:0.,..Default::default()}).unwrap();
    let (mut receiver,lid)=scene_lights::create(&receiver,scene_lights::Kind::Point).unwrap();
    let l=receiver.composition_mut().layers.iter_mut().find(|l|l.id==lid).unwrap();l.object_transform.as_mut().unwrap().position=[270.,30.,120.];let ls=l.light.as_mut().unwrap();ls.distance=200.;ls.intensity=4.;ls.shadows=true;
    let sh=grazing_save_draw(&receiver,t,out,"planar-normal-shadow");
    receiver.composition_mut().layers.iter_mut().find(|l|l.id==lid).unwrap().light.as_mut().unwrap().shadows=false;let ns=grazing_save_draw(&receiver,t,out,"planar-normal-no-shadow");
    let darker=ns.pixels.iter().zip(&sh.pixels).filter(|(a,b)|a[0]>b[0]+0.005).count();println!("actual receiver/shadow changed {darker}");assert!(darker>100);
    // Existing native surface validation refuses a closed cube for this mode.
    let mut bad=receiver.clone();let before=bad.clone();let mut s=lighting::surface(&bad,&rid).unwrap();s.maps.height=Some("height".into());s.maps.displacement=1.;s.maps.displacement_direction=lighting::DisplacementDirection::SurfaceNormal;
    let light=lighting::light(&bad);assert!(lighting::set(&mut bad,&rid,s,light).is_err());assert_eq!(bad,before);
}

#[test]
#[ignore="requires actual native GPU"]
fn scoped_planar_surface_normal_displacement_native_geometry_shadow_and_scope() {
    let scratch=Scratch::new();
    let dir=std::env::var_os("AF_PLANAR_PROOFS").map(PathBuf::from).unwrap_or_else(||scratch.root.join("proof"));
    std::fs::create_dir_all(&dir).unwrap();
    grazing_planar(&dir);
}
pub(super) fn assert_closed_native_alpha(im:&render::Image){
    let (w,h)=(im.width as usize,im.height as usize);
    let mut seen=vec![false;w*h];let mut q=std::collections::VecDeque::new();
    for x in 0..w{q.push_back(x);q.push_back(x+(h-1)*w);}
    for y in 0..h{q.push_back(y*w);q.push_back(y*w+w-1);}
    while let Some(i)=q.pop_front(){if seen[i]||im.pixels[i][3]>0.5{continue}seen[i]=true;
        if i%w>0{q.push_back(i-1)}if i%w<w-1{q.push_back(i+1)}
        if i>=w{q.push_back(i-w)}if i+w<seen.len(){q.push_back(i+w)}
    }
    let holes=im.pixels.iter().zip(seen).filter(|(p,s)|p[3]<=0.5&&!*s).count();
    assert_eq!(holes,0,"closed mesh produced disconnected interior alpha holes");
}
// Native authoring + actual production GPU raster, depth and receiver shadow.
// The CPU topology tests independently verify seam welds and rigid rotation.
#[test]
#[ignore="requires actual native GPU"]
fn scoped_closed_normal_displacement_watertight_primitive_relief() {
    let scratch=Scratch::new();
    let root=std::env::var_os("AF_CLOSED_DISPLACEMENT_PROOFS").map(PathBuf::from).unwrap_or_else(||scratch.root.join("closed"));
    std::fs::create_dir_all(&root).unwrap();
    let managed=root.join("Media");std::fs::create_dir_all(&managed).unwrap();
    // A technical scalar test height, not a generated color/image workaround:
    // visibly asymmetric broad relief plus finer ridges and mismatched seam U.
    let height=root.join("height.png");
    image::GrayImage::from_fn(256,256,|x,y|{
        let q=((x as f64/255.)*0.55+(y as f64/255.)*0.20
            +(x as f64*0.11).sin()*(y as f64*0.09).cos()*0.13+0.13).clamp(0.,1.);
        image::Luma([(q*255.).round() as u8])
    }).save(&height).unwrap();
    let t=Time::new(0,1).unwrap();
    for kind in ["cube","sphere","cylinder"]{
        let mut d=editor::blank();
        {let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=480;c.height=320;}
        d.assets.push(aetherflow_headless::media::import(&height,&managed,format!("{kind}-height")).unwrap());
        for feature in ["project-items.v1","media-sources.v1"]{editor::feature(&mut d,feature);}
        let (mut d,id)=primitives::add(&d,kind).unwrap();
        let layer=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();
        let tr=layer.object_transform.as_mut().unwrap();
        tr.position=[235.,155.,0.];tr.rotation=[24.,43.,-12.];tr.scale=[0.8;3];
        lighting::set(&mut d,&id,lighting::Surface{model:lighting::Model::MetallicRoughness,color:[0.55,0.31,0.10],roughness:0.53,smooth:true,..Default::default()},
            lighting::Light{ambient:0.11,intensity:1.,direction:[0.8,0.2,0.6],..Default::default()}).unwrap();
        let original=grazing_save_draw(&d,t,&root,&format!("{kind}-no-displacement"));
        let amount=if kind=="cube"{0.48}else{0.14};
        let displaced=grazing_edit_native(d.clone(),&root,&format!("{kind}-closed"),json!({
            "kind":"surfaceSettings","layer":id,"settings":{"heightSource":{"kind":"image","assetId":format!("{kind}-height")},
                "displacement":amount,"displacementDirection":"closedSurfaceNormal"}}));
        assert!(displaced.required_features.iter().any(|f|f=="closed-normal-displacement.v1"));
        let authored=lighting::surface(&displaced,&id).unwrap();
        assert_eq!(authored.maps.displacement_direction,lighting::DisplacementDirection::ClosedSurfaceNormal);
        let relief=grazing_save_draw(&displaced,t,&root,&format!("{kind}-closed"));
        assert_closed_native_alpha(&relief);
        let rgb_diff=original.pixels.iter().zip(&relief.pixels).filter(|(a,b)|a[3]>0.99&&b[3]>0.99&&(0..3).any(|i|(a[i]-b[i]).abs()>0.02)).count();
        let silhouette=original.pixels.iter().zip(&relief.pixels).filter(|(a,b)|(a[3]-b[3]).abs()>0.5).count();
        println!("{kind} closed normal displacement: {rgb_diff} interior RGB and {silhouette} silhouette pixels changed");
        assert!(rgb_diff>200&&silhouette>10);
        let independent=render::at_time_gpu_cancelable(&displaced,t,&||false).unwrap().readback_image().unwrap();
        assert!(relief.pixels==independent.pixels,"saved/reopen changed {} pixels",relief.pixels.iter().zip(&independent.pixels).filter(|(a,b)|a!=b).count());
        // Zero amount preserves original geometry and images even with the
        // new enum and still height enrolled; zero is never fake displacement.
        let zero=grazing_edit_native(displaced.clone(),&root,&format!("{kind}-zero"),json!({"kind":"surfaceSettings","layer":id,"settings":{"displacement":0.}}));
        let z=grazing_save_draw(&zero,t,&root,&format!("{kind}-zero"));
        assert!(original.pixels==z.pixels,"zero amount changed {} pixels",original.pixels.iter().zip(&z.pixels).filter(|(a,b)|a!=b).count());
        // A native receiver/light uses the same moved triangles as raster.
        // Keep light above the oblique object and receiver immediately behind.
        let (mut sh,rid)=primitives::add(&displaced,"cube").unwrap();
        let l=sh.composition_mut().layers.iter_mut().find(|l|l.id==rid).unwrap();
        let tr=l.object_transform.as_mut().unwrap();tr.position=[240.,160.,-105.];tr.scale=[2.3,1.8,0.01];
        lighting::set(&mut sh,&rid,lighting::Surface{model:lighting::Model::MetallicRoughness,color:[0.72;3],roughness:0.85,..Default::default()},lighting::Light{ambient:0.0,intensity:0.0,..Default::default()}).unwrap();
        let (mut sh,lid)=scene_lights::create(&sh,scene_lights::Kind::Point).unwrap();
        let light=sh.composition_mut().layers.iter_mut().find(|l|l.id==lid).unwrap();
        light.object_transform.as_mut().unwrap().position=[390.,70.,145.];
        let ls=light.light.as_mut().unwrap();ls.distance=460.;ls.intensity=4.;ls.shadows=true;
        let shadow=grazing_save_draw(&sh,t,&root,&format!("{kind}-receiver-shadow"));
        let mut base_shadow=sh.clone();let mut surface=lighting::surface(&base_shadow,&id).unwrap();surface.maps.displacement=0.;
        let light=lighting::light(&base_shadow);lighting::set(&mut base_shadow,&id,surface,light).unwrap();
        let original_shadow=grazing_save_draw(&base_shadow,t,&root,&format!("{kind}-receiver-original-shadow"));
        let moved=original_shadow.pixels.iter().zip(&shadow.pixels).enumerate().filter(|(i,(a,b))|
            relief.pixels[*i][3]<0.01&&original.pixels[*i][3]<0.01&&(a[0]-b[0]).abs()>0.002).count();
        println!("{kind} external receiver pixels changed by displacement geometry {moved}");
        assert!(moved>5);
        sh.composition_mut().layers.iter_mut().find(|l|l.id==lid).unwrap().light.as_mut().unwrap().shadows=false;
        let lit=grazing_save_draw(&sh,t,&root,&format!("{kind}-receiver-no-shadow"));
        let changed=lit.pixels.iter().zip(&shadow.pixels).enumerate().filter(|(i,(a,b))|
            relief.pixels[*i][3]<0.01&&a[0]>b[0]+0.005).count();
        println!("{kind} actual external receiver shadow pixels {changed}");
        assert!(changed>20);
    }
}
#[test]
#[ignore="requires actual native GPU"]
fn scoped_closed_normal_displacement_thin_native_slate(){
    let scratch=Scratch::new();let root=std::env::var_os("AF_CLOSED_DISPLACEMENT_PROOFS").map(PathBuf::from).unwrap_or_else(||scratch.root.join("slate"));
    std::fs::create_dir_all(&root).unwrap();let managed=root.join("SlateMedia");std::fs::create_dir_all(&managed).unwrap();
    let height=root.join("slate-height.png");
    image::GrayImage::from_fn(256,256,|x,y|{let a=(x as f64*0.105).sin();let b=(y as f64*0.092).cos();
        image::Luma([((a*b*0.38+0.5)*255.).round() as u8])}).save(&height).unwrap();
    let mut d=editor::blank();{let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=640;c.height=480;}
    d.assets.push(aetherflow_headless::media::import(&height,&managed,"slate-height".into()).unwrap());
    for f in ["project-items.v1","media-sources.v1"]{editor::feature(&mut d,f);}
    let (mut d,id)=primitives::add(&d,"cube").unwrap();
    let layer=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();
    let tr=layer.object_transform.as_mut().unwrap();tr.position=[320.,230.,0.];tr.rotation=[45.,0.,-12.];tr.scale=[1.6,1.25,0.16];
    lighting::set(&mut d,&id,lighting::Surface{model:lighting::Model::MetallicRoughness,color:[0.055,0.21,0.27],roughness:0.78,smooth:true,..Default::default()},
        lighting::Light{ambient:0.12,intensity:2.,direction:[0.7,0.2,0.55],..Default::default()}).unwrap();
    let t=Time::new(0,1).unwrap();let original=grazing_save_draw(&d,t,&root,"slate-flat");
    let actual=grazing_edit_native(d,&root,"slate-relief",json!({"kind":"surfaceSettings","layer":id,"settings":{"heightSource":{"kind":"image","assetId":"slate-height"},"displacement":0.125,"displacementDirection":"closedSurfaceNormal"}}));
    let relief=grazing_save_draw(&actual,t,&root,"slate-relief");
    assert_closed_native_alpha(&relief);
    let changed=original.pixels.iter().zip(&relief.pixels).filter(|(a,b)|a[3]>0.99&&b[3]>0.99&&(0..3).any(|i|(a[i]-b[i]).abs()>0.015)).count();
    println!("Thin native slate actual relief changed {changed} interior pixels");assert!(changed>1500);
}
#[test]
#[ignore="native GPU; closed relief cache correctness under image replacement, UV edit and motion"]
fn scoped_closed_relief_cache_invalidates_actual_height_replacement_and_mapping(){
    let scratch=Scratch::new();let root=scratch.root.join("cache");std::fs::create_dir_all(&root).unwrap();
    let managed=root.join("Media");std::fs::create_dir_all(&managed).unwrap();
    let path=root.join("height.png");
    image::GrayImage::from_fn(128,128,|x,y|image::Luma([((x*2+y)%256) as u8])).save(&path).unwrap();
    let mut d=editor::blank();{let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=320;c.height=240;}
    d.assets.push(aetherflow_headless::media::import(&path,&managed,"cache-height".into()).unwrap());
    for f in ["project-items.v1","media-sources.v1"]{editor::feature(&mut d,f);}
    let (mut d,id)=primitives::add(&d,"cube").unwrap();
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();
    let tr=l.object_transform.as_mut().unwrap();tr.position=[160.,120.,0.];tr.scale=[0.58;3];tr.rotation=[20.,32.,5.];
    let mut surface=lighting::Surface{model:lighting::Model::MetallicRoughness,color:[0.6,0.4,0.2],roughness:0.7,smooth:true,..Default::default()};
    surface.maps.height=Some("cache-height".into());surface.maps.displacement=0.3;
    surface.maps.displacement_direction=lighting::DisplacementDirection::ClosedSurfaceNormal;
    lighting::set(&mut d,&id,surface,lighting::Light::default()).unwrap();
    let t=Time::new(0,1).unwrap();
    let draw=|d:&Document,q:u32|{
        let cap=aetherflow_headless::profile_capture::begin();gpu_scene::take_used();
        let im=render::at_time_gpu_preview_cancelable(d,t,q,&||false).unwrap().readback_image().unwrap();assert!(gpu_scene::take_used());
        (im,cap.finish_report())
    };
    let count=|p:&aetherflow_headless::profile_capture::CaptureReport,label:&str|p.counters.iter().find(|c|c.label==label).map(|c|c.sum).unwrap_or(0);
    let (original,_)=draw(&d,1);let (warm,p)=draw(&d,1);
    assert!(count(&p,"3D closed world relief cache hit")>0);assert_eq!(count(&p,"3D closed world relief built faces"),0);
    assert!(warm.pixels==original.pixels);
    // Spatial edits are independent of height values. The local template and
    // exact sampled values can be reused, but the transformed mesh must change.
    let mut moved=d.clone();moved.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap().position[0]+=8.;
    let (shifted,p)=draw(&moved,1);assert!(shifted.pixels!=original.pixels);
    assert!(count(&p,"3D closed local topology cache hit")>0&&count(&p,"3D closed local height sample cache hit")>0);
    assert!(count(&p,"3D closed world relief built faces")>0);
    let mut mapped=d.clone();let mut s=lighting::surface(&mapped,&id).unwrap();s.mapping.offset=[0.18,0.08];
    let light=lighting::light(&mapped);lighting::set(&mut mapped,&id,s,light).unwrap();
    let (diff,_)=draw(&mapped,1);assert!(diff.pixels!=original.pixels);
    // Actual source content replacement under the same project asset ID and
    // dimensions. Only this test's managed copy is overwritten.
    let source=PathBuf::from(d.assets.iter().find(|a|a.id=="cache-height").unwrap().path.as_ref().unwrap());
    let bytes=std::fs::read(&source).unwrap();
    let replacement=root.join("replacement.png");
    image::GrayImage::from_fn(128,128,|x,y|image::Luma([255-((x*2+y)%256) as u8])).save(&replacement).unwrap();
    std::fs::rename(&replacement,&source).unwrap();
    let (changed,p)=draw(&d,1);assert!(changed.pixels!=original.pixels);
    assert!(count(&p,"3D closed height numeric map cache miss")>0&&count(&p,"3D closed local height queried")>0);
    let restored=root.join("restore.png");std::fs::write(&restored,bytes).unwrap();std::fs::rename(restored,&source).unwrap();
    let (again,_)=draw(&d,1);assert!(again.pixels==original.pixels);
    // Actual proxy geometry, Layout same alpha and final exact when parked.
    let mut motion=d.clone();render::request_cpu_projected_preview(&mut motion);
    aetherflow_headless::scene_render_settings::request_closed_relief_motion(&mut motion);
    let (proxy,p)=draw(&motion,4);assert_eq!(count(&p,"3D world faces / visible"),192);
    aetherflow_headless::scene_render_settings::request_layout_viewport(&mut motion);
    let (gray,p)=draw(&motion,4);assert_eq!(count(&p,"3D world faces / visible"),192);
    assert!(proxy.pixels.iter().zip(gray.pixels).all(|(a,b)|a[3]==b[3]),"neutral Layout must keep real relief alpha");
    let (final_again,p)=draw(&d,1);assert_eq!(count(&p,"3D world faces / visible"),3072);
    assert!(final_again.pixels==original.pixels);
}

#[test]
#[ignore="native GPU; genuine off-camera displaced geometry in secondary ray collection"]
fn scoped_closed_relief_offscreen_reflection_geometry(){
    let scratch=Scratch::new();let root=std::env::var_os("AF_CLOSED_DISPLACEMENT_PROOFS").map(PathBuf::from).unwrap_or_else(||scratch.root.join("reflect"));
    std::fs::create_dir_all(&root).unwrap();let managed=root.join("ReflectionMedia");std::fs::create_dir_all(&managed).unwrap();
    let path=root.join("reflect-height.png");
    image::GrayImage::from_fn(128,128,|x,y|image::Luma([if (x/17+y/13)%2==0{255}else{160}])).save(&path).unwrap();
    let mut d=editor::blank();{let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=256;c.height=144;}
    d.assets.push(aetherflow_headless::media::import(&path,&managed,"reflection-height".into()).unwrap());
    for f in ["project-items.v1","media-sources.v1","render-engine-properties.v1"]{editor::feature(&mut d,f);}
    let (d,mirror)=primitives::add(&d,"cube").unwrap();let (mut d,target)=primitives::add(&d,"cube").unwrap();
    for (id,pos,scale) in [(&mirror,[128.,72.,0.],[3.,3.,0.01]),(&target,[245.,72.,200.],[0.25;3])]{
        let l=d.composition_mut().layers.iter_mut().find(|l|&l.id==id).unwrap();let tr=l.object_transform.as_mut().unwrap();tr.position=pos;tr.scale=scale;
    }
    let light=lighting::Light{ambient:0.55,intensity:0.,..Default::default()};
    lighting::set(&mut d,&mirror,lighting::Surface{enabled:true,color:[0.9;3],model:lighting::Model::MetallicRoughness,metallic:1.,roughness:0.04,..Default::default()},light.clone()).unwrap();
    lighting::set(&mut d,&target,lighting::Surface{enabled:true,color:[0.82,0.12,0.04],model:lighting::Model::MetallicRoughness,roughness:0.8,emission:0.4,..Default::default()},light).unwrap();
    {let q=&mut d.composition_mut().render_engine;q.preview.environment_reflections=false;q.final_render.environment_reflections=false;q.final_render.direct_shadows=false;q.final_render.direct_lights=false;}
    let t=Time::new(0,1).unwrap();
    let off=grazing_save_draw(&d,t,&root,"reflection-off");
    let mut normal=d.clone();normal.composition_mut().render_engine.final_render.scene_reflections=true;
    let before=grazing_save_draw(&normal,t,&root,"reflection-flat-target");
    let actual=grazing_edit_native(normal,&root,"reflection-relief-target",json!({"kind":"surfaceSettings","layer":target,"settings":{
        "heightSource":{"kind":"image","assetId":"reflection-height"},"displacement":0.19,"displacementDirection":"closedSurfaceNormal"}}));
    let profile=aetherflow_headless::profile_capture::begin();
    let after=grazing_save_draw(&actual,t,&root,"reflection-relief-target");let profile=profile.finish_report();
    assert!(profile.counters.iter().any(|c|c.label=="3D reflection and refraction faces"&&c.sum>=3084));
    let red=|p:&[f32;4]|p[0]-p[1]>0.07&&p[0]-p[2]>0.07;
    assert!(before.pixels.iter().filter(|p|red(p)).count()>50);
    assert!(after.pixels.iter().filter(|p|red(p)).count()>50);
    let changed=before.pixels.iter().zip(&after.pixels).filter(|(a,b)|red(a)!=red(b)).count();
    println!("offscreen native closed relief changed {changed} reflected silhouette pixels");assert!(changed>5);
    assert!(off.pixels.iter().zip(&after.pixels).all(|(a,b)|a[3]==b[3]));
    let mut disabled=actual;disabled.composition_mut().render_engine.final_render.scene_reflections=false;
    let disabled=grazing_save_draw(&disabled,t,&root,"reflection-disabled-relief");
    assert!(disabled.pixels==off.pixels,"direct view changed despite secondary offscreen geometry");
}
#[test]
fn object_field_discovery_and_scope_reject_invalid_or_ungranted_fields(){
    let scratch=Scratch::new();
    let (mut d,target)=primitives::add(&editor::blank(),"cube").unwrap();
    let light=lighting::light(&d);
    lighting::set(&mut d,&target,lighting::Surface{model:lighting::Model::MetallicRoughness,..Default::default()},light).unwrap();
    let comp=d.composition().id.clone();
    let session=Session::new(d.clone()).unwrap();
    let grant=Grant::read_only(&session,&[comp.clone()]).unwrap();
    let mut denied=Headless::new(session,grant).unwrap();let ctx=context(&mut denied);
    let good=json!({"kind":"surfaceSettings","layer":target,"settings":{"objectField":{"kind":"set","field":{"seed":17,"frequency":5.,"colorContrast":0.65,"roughnessContrast":0.4,"bump":0.7}}}});
    assert!(invoke(&mut denied,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":good})).is_err());
    let session=Session::new(d.clone()).unwrap();
    let mut grant=Grant::read_only(&session,&[comp.clone()]).unwrap();grant.allow_asset_sources(&session,&d.assets.iter().map(|a|a.id.clone()).collect::<Vec<_>>()).unwrap();grant.allow_creative(&session,&[comp.clone()],scratch.resources(),false).unwrap();
    let mut host=Headless::new(session,grant).unwrap();let ctx=context(&mut host);
    let schema=invoke(&mut host,&ctx,None,"creative.operations",json!({"kinds":["surfaceSettings"]})).unwrap().value;
    assert!(schema["operationSchema"].to_string().contains("objectField"));
    let mut bad=good.clone();bad["settings"]["objectField"]["field"]["frequency"]=json!(1000.);
    assert!(invoke(&mut host,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":bad})).is_err());
    let mut bad=good.clone();bad["settings"]["objectField"]["field"]["displacement"]=json!(101.);
    assert!(invoke(&mut host,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":bad})).is_err());
    let p=invoke(&mut host,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":good})).unwrap().value["previewId"].as_u64().unwrap();
    let inspect=invoke(&mut host,&ctx,Some(p),"layer.inspect",json!({"compositionId":comp,"layerId":target})).unwrap().value;
    assert!(inspect.to_string().contains("objectField"));
}
#[test]
#[ignore="requires native GPU: actual object-space material primary/secondary/Undo/reopen"]
fn native_object_field_mcp_primary_and_offscreen_reflection() {
    use aetherflow_headless::scene3d;
    let scratch=Scratch::new();
    let out=std::env::var_os("AF_OBJECT_FIELD_PROOFS").map(PathBuf::from).unwrap_or_else(||scratch.root.join("field"));
    std::fs::create_dir_all(&out).unwrap();
    let mut d=editor::blank();
    let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=256;c.height=144;
    let (d,mirror)=primitives::add(&d,"cube").unwrap();
    let (mut d,target)=primitives::add(&d,"cube").unwrap();
    for (id,position,scale) in [(&mirror,[128.,72.,0.],[3.,3.,0.01]),(&target,[245.,72.,200.],[0.25;3])] {
        let l=d.composition_mut().layers.iter_mut().find(|l|&l.id==id).unwrap();
        let t=l.object_transform.as_mut().unwrap();t.position=position;t.rotation=[0.;3];t.scale=scale;
    }
    let light=lighting::Light{ambient:0.65,intensity:0.7,direction:[0.5,-0.4,0.8],fill:None,..Default::default()};
    lighting::set(&mut d,&mirror,lighting::Surface{enabled:true,color:[0.9;3],model:lighting::Model::MetallicRoughness,metallic:1.,roughness:0.04,..Default::default()},light.clone()).unwrap();
    lighting::set(&mut d,&target,lighting::Surface{enabled:true,color:[0.55,0.18,0.04],model:lighting::Model::MetallicRoughness,roughness:0.5,..Default::default()},light.clone()).unwrap();
    editor::feature(&mut d,"render-engine-properties.v1");
    let q=&mut d.composition_mut().render_engine;
    q.preview.environment_reflections=false;q.final_render.environment_reflections=false;
    q.final_render.direct_shadows=false;q.final_render.direct_lights=true;q.final_render.diffuse_bounce=false;q.final_render.geometry_ao=false;q.final_render.scene_reflections=true;
    q.preview=q.final_render.clone();
    let t=Time::new(0,1).unwrap();
    let field=json!({"seed":17,"frequency":5.,"colorContrast":0.65,"roughnessContrast":0.4,"bump":0.7});
    let varied=grazing_edit_native(d.clone(),&out,"Object field",json!({"kind":"surfaceSettings","layer":target,"settings":{"objectField":{"kind":"set","field":field}}}));
    assert_eq!(varied.assets,d.assets);assert_eq!(varied.composition().layers,d.composition().layers);
    assert_eq!(lighting::light(&varied),light);
    let plain=grazing_save_draw(&d,t,&out,"Reflection plain");
    let reflected=grazing_save_draw(&varied,t,&out,"Reflection field");
    let changes=|a:&render::Image,b:&render::Image|a.pixels.iter().zip(&b.pixels).filter(|(a,b)|a[..3].iter().zip(&b[..3]).any(|(x,y)|(x-y).abs()>0.002)).count();
    assert!(changes(&plain,&reflected)>40,"off-camera reflection must show field");
    assert!(plain.pixels.iter().zip(&reflected.pixels).all(|(a,b)|a[3]==b[3]));
    let mut off=varied.clone();off.composition_mut().render_engine.final_render.scene_reflections=false;
    let mut off_plain=d.clone();off_plain.composition_mut().render_engine.final_render.scene_reflections=false;
    assert!(grazing_save_draw(&off,t,&out,"Reflection disabled field").pixels==grazing_save_draw(&off_plain,t,&out,"Reflection disabled plain").pixels,"same native off-screen target with reflections disabled");
    let mut primary=varied.clone();
    let l=primary.composition_mut().layers.iter_mut().find(|l|l.id==target).unwrap();
    l.object_transform.as_mut().unwrap().position=[128.,72.,0.];
    l.object_transform.as_mut().unwrap().scale=[0.5;3];
    // Remove mirror from the separate primary diagnostic, retaining the exact field asset.
    primary.composition_mut().layers.iter_mut().find(|l|l.id==mirror).unwrap().opacity=0.;
    let base=primary.clone();
    let mut surface=lighting::surface(&primary,&target).unwrap();
    surface.object_field=None;lighting::set(&mut primary,&target,surface,light.clone()).unwrap();
    let a=grazing_save_draw(&base,t,&out,"Primary Object Field");
    let b=grazing_save_draw(&primary,t,&out,"Primary Plain");
    assert!(changes(&a,&b)>200);
    assert!(a.pixels.iter().zip(&b.pixels).all(|(a,b)|a[3]==b[3]));
    let layers:Vec<_>=base.composition().layer_order.iter().filter_map(|id|base.composition().layers.iter().find(|l|l.id==*id)).collect();
    let mut cpu=vec![[0.;4];256*144];
    scene3d::composite_cpu(&base,&layers,t,&mut cpu,0).unwrap();
    let mean=a.pixels.iter().zip(&cpu).flat_map(|(a,b)|a.iter().zip(b).map(|(x,y)|(x-y).abs() as f64)).sum::<f64>()/(256.*144.*4.);
    assert!(mean<0.003,"CPU/GPU mean delta {mean}");
    let preview=render::at_time_gpu_preview_cancelable(&base,t,1,&||false).unwrap().readback_image().unwrap();
    assert_eq!(preview.pixels,a.pixels);
    // Each independently disabled response must actually change native RGB.
    for (name,mutate) in [("color",0u8),("roughness",1),("bump",2)] {
        let mut ab=base.clone();let mut s=lighting::surface(&ab,&target).unwrap();let f=s.object_field.as_mut().unwrap();
        match mutate {0=>f.color_contrast=0.,1=>f.roughness_contrast=0.,_=>f.bump=0.}
        lighting::set(&mut ab,&target,s,light.clone()).unwrap();
        let image=grazing_save_draw(&ab,t,&out,&format!("No {name}"));
        assert!(changes(&a,&image)>20,"{name} must change real shading");
    }
}

#[test]
#[ignore="native GPU: coupled stone material and real welded geometry, cache, shadow and reflection"]
fn scoped_object_field_stone_relief_geometry_shadow_reflection_and_adaptive_cache(){
    use aetherflow_headless::{object_field::Field,profile_capture,scene_render_settings};
    let scratch=Scratch::new();
    let root=std::env::var_os("AF_OBJECT_FIELD_RELIEF_PROOFS").map(PathBuf::from).unwrap_or_else(||scratch.root.join("stone"));
    std::fs::create_dir_all(&root).unwrap();
    let mut d=editor::blank();{let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=480;c.height=320;}
    let (mut d,id)=primitives::add(&d,"cube").unwrap();
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();
    let tr=l.object_transform.as_mut().unwrap();tr.position=[235.,155.,0.];tr.rotation=[24.,43.,-12.];tr.scale=[0.8;3];
    let light=lighting::Light{ambient:0.11,intensity:1.,direction:[0.8,0.2,0.6],..Default::default()};
    lighting::set(&mut d,&id,lighting::Surface{model:lighting::Model::MetallicRoughness,color:[0.42,0.32,0.24],roughness:0.65,smooth:true,..Default::default()},light.clone()).unwrap();
    let t=Time::new(0,1).unwrap();
    let field=Field{seed:19,frequency:3.,color_contrast:0.65,roughness_contrast:0.25,bump:1.,displacement:35.};
    let op=|field_value:Field|json!({"kind":"surfaceSettings","layer":id,"settings":{"objectField":{"kind":"set","field":field_value}}});
    let relief=grazing_edit_native(d.clone(),&root,"Stone - material and geometry",op(field));
    assert_eq!(d.assets,relief.assets);assert_eq!(d.composition().layers,relief.composition().layers);
    let s=lighting::surface(&relief,&id).unwrap();
    assert_eq!(s.object_field,Some(field));assert!(s.maps.is_empty()&&s.texture.is_none());
    assert!(relief.required_features.iter().any(|f|f=="closed-normal-displacement.v1"));
    let material_only=grazing_edit_native(relief.clone(),&root,"Stone - material only",op(Field{displacement:0.,..field}));
    let im=grazing_save_draw(&relief,t,&root,"Stone full relief");
    let flat=grazing_save_draw(&material_only,t,&root,"Stone material only");
    assert_closed_native_alpha(&im);
    let changed=im.pixels.iter().zip(&flat.pixels).filter(|(a,b)|(a[3]-b[3]).abs()>0.5).count();
    println!("Object field real silhouette pixels changed {changed}");
    assert!(changed>10,"actual silhouette difference {changed}");
    let cleared=grazing_edit_native(material_only.clone(),&root,"Stone clear field",json!({"kind":"surfaceSettings","layer":id,"settings":{"objectField":{"kind":"clear"}}}));
    assert_eq!(grazing_save_draw(&cleared,t,&root,"Stone cleared").pixels,grazing_save_draw(&d,t,&root,"Stone baseline").pixels);
    let draw=|d:&Document,q:u32|{
        let cap=profile_capture::begin();gpu_scene::take_used();
        let im=render::at_time_gpu_preview_cancelable(d,t,q,&||false).unwrap().readback_image().unwrap();assert!(gpu_scene::take_used());
        (im,cap.finish_report())
    };
    let count=|p:&profile_capture::CaptureReport,name:&str|p.counters.iter().find(|c|c.label==name).map(|c|c.sum).unwrap_or(0);
    let (a,_)=draw(&relief,1);let (b,p)=draw(&relief,1);assert_eq!(a.pixels,b.pixels);
    assert!(count(&p,"3D object-field world relief cache hit")>0);
    assert_eq!(count(&p,"3D object-field unique height sampled"),0);
    let mut moved=relief.clone();moved.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap().position[0]+=11.;
    let (b,p)=draw(&moved,1);assert_ne!(a.pixels,b.pixels);
    assert!(count(&p,"3D object-field local sample cache hit")>0);assert_eq!(count(&p,"3D object-field unique height sampled"),0);
    let mut shade=relief.clone();let mut surf=lighting::surface(&shade,&id).unwrap();surf.object_field.as_mut().unwrap().color_contrast=0.;
    let light=lighting::light(&shade);lighting::set(&mut shade,&id,surf,light.clone()).unwrap();
    let (shade_image,p)=draw(&shade,1);assert_ne!(shade_image.pixels,a.pixels);
    assert!(shade_image.pixels.iter().zip(&a.pixels).all(|(a,b)|a[3]==b[3]));
    assert!(count(&p,"3D object-field world relief cache hit")>0);
    let mut seeded=relief.clone();let mut surf=lighting::surface(&seeded,&id).unwrap();surf.object_field.as_mut().unwrap().seed+=1;
    lighting::set(&mut seeded,&id,surf,light).unwrap();
    let (_,p)=draw(&seeded,1);assert!(count(&p,"3D object-field unique height sampled")>0);
    let mut motion=relief.clone();render::request_cpu_projected_preview(&mut motion);scene_render_settings::request_closed_relief_motion(&mut motion);
    let (proxy,p)=draw(&motion,4);assert_eq!(count(&p,"3D world faces / visible"),192);
    scene_render_settings::request_layout_viewport(&mut motion);
    let (gray,p)=draw(&motion,4);assert_eq!(count(&p,"3D world faces / visible"),192);
    assert!(proxy.pixels.iter().zip(&gray.pixels).all(|(a,b)|a[3]==b[3]));
    let (parked,p)=draw(&relief,1);assert_eq!(count(&p,"3D world faces / visible"),3072);assert_eq!(a.pixels,parked.pixels);
    // Same actual receiver, light and field, only geometric amount differs.
    let (mut sh,rid)=primitives::add(&relief,"cube").unwrap();
    let l=sh.composition_mut().layers.iter_mut().find(|l|l.id==rid).unwrap();
    let tr=l.object_transform.as_mut().unwrap();tr.position=[240.,160.,-105.];tr.scale=[2.3,1.8,0.01];
    lighting::set(&mut sh,&rid,lighting::Surface{model:lighting::Model::MetallicRoughness,color:[0.72;3],roughness:0.85,..Default::default()},lighting::Light{ambient:0.,intensity:0.,..Default::default()}).unwrap();
    let (mut sh,lid)=scene_lights::create(&sh,scene_lights::Kind::Point).unwrap();
    let l=sh.composition_mut().layers.iter_mut().find(|l|l.id==lid).unwrap();l.object_transform.as_mut().unwrap().position=[300.,120.,260.];
    let ls=l.light.as_mut().unwrap();ls.distance=460.;ls.intensity=1.;ls.shadows=true;
    let shadow=grazing_save_draw(&sh,t,&root,"Stone real receiver shadow");
    let mut sh_flat=sh.clone();let mut surf=lighting::surface(&sh_flat,&id).unwrap();surf.object_field.as_mut().unwrap().displacement=0.;
    let light=lighting::light(&sh_flat);lighting::set(&mut sh_flat,&id,surf,light).unwrap();
    let zero=grazing_save_draw(&sh_flat,t,&root,"Stone flat receiver shadow");
    let changed=shadow.pixels.iter().zip(&zero.pixels).enumerate().filter(|(i,(a,b))|im.pixels[*i][3]<0.01&&flat.pixels[*i][3]<0.01&&(a[0]-b[0]).abs()>0.002).count();
    println!("Object field displaced external receiver pixels changed {changed}");
    assert!(changed>5,"actual external receiver pixels changed by geometry: {changed}");
    sh.composition_mut().layers.iter_mut().find(|l|l.id==lid).unwrap().light.as_mut().unwrap().shadows=false;
    let no_shadow=grazing_save_draw(&sh,t,&root,"Stone receiver shadow disabled");
    let shadow_pixels=shadow.pixels.iter().zip(&no_shadow.pixels).enumerate().filter(|(i,(a,b))|im.pixels[*i][3]<0.01&&b[0]-a[0]>0.005).count();
    println!("Object field actual external receiver shadow pixels {shadow_pixels}");
    assert!(shadow_pixels>20);

    // Offscreen native reflection proof: only geometry amount changes,
    // color/roughness/bump contrasts disabled.
    let mut d=editor::blank();{let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=256;c.height=144;}
    let (d,mirror)=primitives::add(&d,"cube").unwrap();let (mut d,target)=primitives::add(&d,"cube").unwrap();
    for (id,pos,scale) in [(&mirror,[128.,72.,0.],[3.,3.,0.01]),(&target,[245.,72.,200.],[0.25;3])]{
        let l=d.composition_mut().layers.iter_mut().find(|l|&l.id==id).unwrap();let tr=l.object_transform.as_mut().unwrap();tr.position=pos;tr.rotation=[0.;3];tr.scale=scale;
    }
    let light=lighting::Light{ambient:0.9,intensity:0.,..Default::default()};
    lighting::set(&mut d,&mirror,lighting::Surface{enabled:true,color:[0.9;3],model:lighting::Model::MetallicRoughness,metallic:1.,roughness:0.04,..Default::default()},light.clone()).unwrap();
    let f=Field{color_contrast:0.,roughness_contrast:0.,bump:0.,displacement:0.,..field};
    lighting::set(&mut d,&target,lighting::Surface{enabled:true,color:[0.82,0.12,0.04],model:lighting::Model::MetallicRoughness,roughness:0.8,object_field:Some(f),..Default::default()},light.clone()).unwrap();
    editor::feature(&mut d,"render-engine-properties.v1");
    {let q=&mut d.composition_mut().render_engine;q.preview.environment_reflections=false;q.final_render.environment_reflections=false;q.final_render.direct_shadows=false;q.final_render.direct_lights=false;q.final_render.scene_reflections=true;}
    let before=grazing_save_draw(&d,t,&root,"Stone reflected flat geometry");
    let after_doc=grazing_edit_native(d.clone(),&root,"Stone reflected relief geometry",json!({"kind":"surfaceSettings","layer":target,"settings":{"objectField":{"kind":"set","field":Field{displacement:18.,..f}}}}));
    let after=grazing_save_draw(&after_doc,t,&root,"Stone reflected relief geometry");
    let red=|p:&[f32;4]|p[0]-p[1]>0.07&&p[0]-p[2]>0.07;
    assert!(before.pixels.iter().filter(|p|red(p)).count()>50&&after.pixels.iter().filter(|p|red(p)).count()>50);
    assert!(before.pixels.iter().zip(&after.pixels).filter(|(a,b)|red(a)!=red(b)).count()>5);
    let mut off_a=d;off_a.composition_mut().render_engine.final_render.scene_reflections=false;
    let mut off_b=after_doc;off_b.composition_mut().render_engine.final_render.scene_reflections=false;
    assert!(grazing_save_draw(&off_a,t,&root,"Stone reflection off A").pixels==grazing_save_draw(&off_b,t,&root,"Stone reflection off B").pixels);
}
#[test]
#[ignore="requires actual native GPU"]
fn scoped_smooth_bevel_native_schema_and_history() {
    let scratch=Scratch::new();let (doc,id,_)=mapped_material_fixture(&scratch);
    let c=doc.composition().id.clone();
    let session=Session::new(doc.clone()).unwrap();let mut g=Grant::read_only(&session,&[c.clone()]).unwrap();
    g.allow_creative(&session,&[c.clone()],scratch.resources(),false).unwrap();
    let mut h=Headless::new(session,g).unwrap();let ctx=context(&mut h);
    let schema=invoke(&mut h,&ctx,None,"creative.operations",json!({"kinds":["textExtrusion"]})).unwrap().value;
    assert!(schema["operationSchema"].to_string().contains("smooth"));
    let dir=scratch.root.join("bevel");std::fs::create_dir(&dir).unwrap();
    let e=aetherflow_headless::text3d::Extrusion{depth:24.,bevel:Some(aetherflow_headless::text3d::Bevel{width:2.,depth:2.,segments:4,smooth:true,adaptive:false,adaptive_transition:None,controls:[[0.,0.55228475],[0.44771525,1.]]}),..Default::default()};
    let after=grazing_edit_native(doc.clone(),&dir,"smooth",json!({"kind":"textExtrusion","layer":id,"value":e}));
    assert!(after.required_features.iter().any(|f|f=="text-bevel-smooth.v1"));
    assert_eq!(after.composition().layers.iter().find(|l|l.id==id).unwrap().extrusion,Some(e));
}
/// Author the exact real editable Shape/profileSolid route also used by MCP.
pub(super) fn native_beveled_relief_asset(d:Document,root:&std::path::Path,prefix:&str,size:[f64;2],depth:f64,width:f64,position:[f64;3],rotation:[f64;3])->Document {
    native_bevel_options(d,root,prefix,size,depth,width,position,rotation,false,false)
}
pub(super) fn native_bevel_options(d:Document,root:&std::path::Path,prefix:&str,size:[f64;2],depth:f64,width:f64,position:[f64;3],rotation:[f64;3],metric:bool,fine:bool)->Document {
    let profile=format!("{prefix}-profile");let asset=format!("{prefix}-shape");
    let [w,h]=size;let points=[[0.,0.],[w,0.],[w,h],[0.,h]].into_iter().flat_map(|p|[p;3]).collect::<Vec<_>>();
    let d=grazing_edit_native(d,root,&format!("{prefix}-actual-shape"),json!({"kind":"path","id":profile,"assetId":asset,"sourceKind":"shape","name":"Editable slate profile","geometry":{"version":1,"closed":true,"points":points},"size":size,"position":[0,0],"color":[1,1,1,1]}));
    let d=grazing_edit_native(d,root,&format!("{prefix}-hidden-construction"),json!({"kind":"property","layer":profile,"property":"visible","value":false}));
    grazing_edit_native(d,root,&format!("{prefix}-actual-bevel"),json!({"kind":"object3d","object":{"id":prefix,"assetId":format!("{prefix}-mesh"),"name":"Physical Bevel Profile","geometry":{"kind":"profileSolid","solid":{"shape":asset,"metricUvs":metric,"fineRelief":fine,"form":{"kind":"bevel","depth":depth,"width":width}}},"position":position,"rotation":rotation,"scale":[1,1,1],"surface":{"color":[0.6,0.4,0.2],"roughness":0.7,"metallic":0,"smooth":true}}}))
}

/// Same typed live Shape/object3d route as artist native MCP; never write
/// a baked substitute mesh or use a special render route.
fn native_rounded_relief_asset(d:Document,root:&std::path::Path,prefix:&str,size:[f64;2],depth:f64,width:f64,radius:f64,position:[f64;3],rotation:[f64;3])->Document{
    native_rounded_cap_asset(d,root,prefix,size,depth,width,radius,position,rotation,false)
}
fn native_rounded_cap_asset(d:Document,root:&std::path::Path,prefix:&str,size:[f64;2],depth:f64,width:f64,radius:f64,position:[f64;3],rotation:[f64;3],dense:bool)->Document{
    let profile=format!("{prefix}-profile");let asset=format!("{prefix}-shape");
    let [w,h]=size;let points=[[0.,0.],[w,0.],[w,h],[0.,h]].into_iter().flat_map(|p|[p;3]).collect::<Vec<_>>();
    let d=grazing_edit_native(d,root,&format!("{prefix}-actual-shape"),json!({"kind":"path","id":profile,"assetId":asset,"sourceKind":"shape","name":"Editable rounded profile","geometry":{"version":1,"closed":true,"points":points},"size":size,"position":[0,0],"color":[1,1,1,1]}));
    let d=grazing_edit_native(d,root,&format!("{prefix}-hidden-construction"),json!({"kind":"property","layer":profile,"property":"visible","value":false}));
    grazing_edit_native(d,root,&format!("{prefix}-rounded-bevel"),json!({"kind":"object3d","object":{"id":prefix,"assetId":format!("{prefix}-mesh"),"name":"Genuine rounded stone","geometry":{"kind":"profileSolid","solid":{"shape":asset,"metricUvs":true,"fineRelief":dense,"form":{"kind":"roundedBevel","depth":depth,"width":width,"cornerRadius":radius,"segments":3,"cornerSegments":3}}},"position":position,"rotation":rotation,"scale":[1,1,1],"surface":{"color":[0.65,0.55,0.42],"roughness":0.7,"metallic":0,"smooth":true}}}))
}

#[test]
#[ignore="actual native dense rounded cap three-stone macro-relief, CPU/GPU, scope, cache, motion and portable reopen"]
fn scoped_dense_rounded_cap_height_wall_study(){
    let scratch=Scratch::new();let root=std::env::var_os("AF_DENSE_CAP_PROOFS").map(PathBuf::from).unwrap_or_else(||scratch.root.join("dense-cap"));
    let managed=root.join("Media");std::fs::create_dir_all(&managed).unwrap();
    let height=root.join("cap-height.png");
    // Band-limited coarse fractures and ridges; no baked lighting. A
    // separately supplied actual FLUX Height may be tested in a new folder.
    if let Some(path)=std::env::var_os("AF_DENSE_CAP_HEIGHT"){std::fs::copy(path,&height).unwrap();}else{
        image::GrayImage::from_fn(256,256,|x,y|{let x=x as f64/255.;let y=y as f64/255.;
            let ridge=((x*17.+y*7.).sin()+(y*12.-x*5.).sin()*0.65)*0.18;
            let crevice=(1.-((x-0.45+0.1*(y*9.).sin()).abs()*13.).min(1.)).powi(2)*0.27;
            image::Luma([((0.56+ridge-crevice).clamp(0.,1.)*255.).round()as u8])}).save(&height).unwrap();
    }
    let mut d=editor::blank();{let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=720;c.height=400;}
    d.assets.push(aetherflow_headless::media::import(&height,&managed,"cap-height".into()).unwrap());
    let base=root.join("cap-base.png");if let Some(path)=std::env::var_os("AF_DENSE_CAP_BASE"){std::fs::copy(path,&base).unwrap();}else{image::RgbImage::from_pixel(32,32,image::Rgb([177,173,161])).save(&base).unwrap();}
    d.assets.push(aetherflow_headless::media::import(&base,&managed,"cap-base".into()).unwrap());
    for f in ["project-items.v1","media-sources.v1","render-engine-properties.v1"]{editor::feature(&mut d,f);}
    let ids=["cap-a","cap-b","cap-c"];
    for (i,id) in ids.iter().enumerate(){d=native_rounded_cap_asset(d,&root,id,[200.,150.],60.,10.,22.,[144.+216.*i as f64,200.,0.],[10.,24.+i as f64*5.,-5.+i as f64*4.],true);}
    assert!(d.required_features.iter().any(|f|f=="rounded-cap-relief.v1"));
    for id in ids{lighting::set(&mut d,id,lighting::Surface{model:lighting::Model::MetallicRoughness,color:[0.60,0.57,0.52],roughness:0.88,smooth:true,..Default::default()},lighting::Light{ambient:0.12,intensity:1.4,direction:[0.9,-0.25,0.35],..Default::default()}).unwrap();
        d=grazing_edit_native(d,&root,&format!("{id}-base"),json!({"kind":"surfaceSettings","layer":id,"settings":{"texture":{"kind":"image","assetId":"cap-base"},"mapping":{"projection":"triplanar","address":"repeat","scale":[1,1],"offset":[0,0]}}}));}
    let t=Time::new(0,1).unwrap();let flat=grazing_save_draw(&d,t,&root,"three-stones-no-height");
    let amount=std::env::var("AF_DENSE_CAP_AMOUNT").ok().and_then(|s|s.parse::<f64>().ok()).unwrap_or(0.28);
    for id in ids{d=grazing_edit_native(d,&root,&format!("{id}-deep-height"),json!({"kind":"surfaceSettings","layer":id,"settings":{"heightSource":{"kind":"image","assetId":"cap-height"},"displacement":amount,"displacementDirection":"closedSurfaceNormal"}}));}
    let capture=aetherflow_headless::profile_capture::begin();let deep=grazing_save_draw(&d,t,&root,"three-stones-deep-height");let report=capture.finish_report();
    let total=report.counters.iter().find(|v|v.label=="3D world faces / visible").unwrap().sum;assert!(total>12000&&total<=3*8192);
    let changed=flat.pixels.iter().zip(&deep.pixels).filter(|(a,b)|a[3]>0.99&&b[3]>0.99&&(0..3).any(|i|(a[i]-b[i]).abs()>0.02)).count();assert!(changed>1000);
    let mut motion=d.clone();render::request_cpu_projected_preview(&mut motion);aetherflow_headless::scene_render_settings::request_closed_relief_motion(&mut motion);
    let capture=aetherflow_headless::profile_capture::begin();let _proxy=render::at_time_gpu_preview_cancelable(&motion,t,4,&||false).unwrap().readback_image().unwrap();let report=capture.finish_report();let proxy=report.counters.iter().find(|v|v.label=="3D world faces / visible").unwrap().sum;assert!(proxy<total);
    let capture=aetherflow_headless::profile_capture::begin();let parked=render::at_time_gpu_cancelable(&d,t,&||false).unwrap().readback_image().unwrap();let report=capture.finish_report();assert_eq!(parked.pixels,deep.pixels);assert!(report.counters.iter().any(|v|v.label=="3D triplanar world relief cache hit"&&v.sum>0));
    let cpu=render::at_time(&d,t).unwrap();let delta=cpu.pixels.iter().zip(&deep.pixels).map(|(a,b)|(a[3]-b[3]).abs()).sum::<f32>()/cpu.pixels.len() as f32;assert!(delta<0.02,"CPU/GPU alpha diff {delta}");
    println!("Dense native 3-stone actual faces {total}, motion {proxy}, changed {changed}, CPU/GPU alpha MAE {delta}");
    let (mut sh,receiver)=primitives::add(&d,"cube").unwrap();let l=sh.composition_mut().layers.iter_mut().find(|l|l.id==receiver).unwrap();let tr=l.object_transform.as_mut().unwrap();tr.position=[360.,200.,-115.];tr.rotation=[0.;3];tr.scale=[3.6,2.2,0.01];
    lighting::set(&mut sh,&receiver,lighting::Surface{model:lighting::Model::MetallicRoughness,color:[0.72;3],roughness:0.85,..Default::default()},lighting::Light{ambient:0.,intensity:0.,..Default::default()}).unwrap();
    let (mut sh,lid)=scene_lights::create(&sh,scene_lights::Kind::Point).unwrap();let l=sh.composition_mut().layers.iter_mut().find(|l|l.id==lid).unwrap();l.object_transform.as_mut().unwrap().position=[90.,90.,180.];let ls=l.light.as_mut().unwrap();ls.distance=800.;ls.intensity=1.;ls.shadows=true;
    let shadow=grazing_save_draw(&sh,t,&root,"deep-receiver-shadow");let mut no=sh.clone();for id in ids{let mut s=lighting::surface(&no,id).unwrap();s.maps.displacement=0.;let light=lighting::light(&no);lighting::set(&mut no,id,s,light).unwrap();}
    let before=grazing_save_draw(&no,t,&root,"flat-receiver-shadow");let changed=shadow.pixels.iter().zip(&before.pixels).enumerate().filter(|(i,(a,b))|deep.pixels[*i][3]<0.01&&flat.pixels[*i][3]<0.01&&(a[0]-b[0]).abs()>0.002).count();assert!(changed>0);println!("Dense true external receiver shadow changed {changed} pixels");
    let mut edge=sh.clone();
    for id in ids{edge=grazing_edit_native(edge,&root,&format!("{id}-edge-receiver-native"),json!({"kind":"editRoundedEdgeRelief","layer":id,"assetId":format!("{id}-edge-source"),"enabled":true,"linearLevels":[1,2]}));}
    let edge_shadow=grazing_save_draw(&edge,t,&root,"edge-receiver-shadow");
    let shadow_changes=edge_shadow.pixels.iter().zip(&before.pixels).enumerate().filter(|(i,(a,b))|deep.pixels[*i][3]<0.01&&flat.pixels[*i][3]<0.01&&(a[0]-b[0]).abs()>0.002).count();
    let incremental=edge_shadow.pixels.iter().zip(&shadow.pixels).enumerate().filter(|(i,(a,b))|deep.pixels[*i][3]<0.01&&flat.pixels[*i][3]<0.01&&(a[0]-b[0]).abs()>0.002).count();
    println!("Edge-local actual external receiver Height-on/off differences {shadow_changes}; incremental edge policy {incremental}");
    // This receiver is largely illuminated from the side; the modified
    // front-cap interior may not change its outline. Require the new
    // actual geometry to cast an independent shadow relative to zero
    // Height, keeping the prior independent legacy assertion above.
    assert!(shadow_changes>0);
    let reopen=storage::open(&root.join("three-stones-deep-height.afp")).unwrap();assert_eq!(render::at_time_gpu_cancelable(&reopen,t,&||false).unwrap().readback_image().unwrap().pixels,deep.pixels);
}

#[test]
#[ignore="actual native GPU rounded outline, curved shoulder, continuous Height, motion, shadow and reopen"]
fn scoped_rounded_bevel_height_primary_shadow_motion(){
    let scratch=Scratch::new();let root=std::env::var_os("AF_ROUNDED_BEVEL_PROOFS").map(PathBuf::from).unwrap_or_else(||scratch.root.join("rounded-height"));
    std::fs::create_dir_all(&root).unwrap();let managed=root.join("Media");std::fs::create_dir_all(&managed).unwrap();
    let height=root.join("rounded-height.png");
    image::GrayImage::from_fn(256,256,|x,y|image::Luma([((0.5+0.35*(x as f64*0.041).sin()*(y as f64*0.03).cos())*255.).round() as u8])).save(&height).unwrap();
    let mut d=editor::blank();{let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=480;c.height=320;}
    d.assets.push(aetherflow_headless::media::import(&height,&managed,"round-height".into()).unwrap());
    let base=root.join("rounded-flat-base.png");image::RgbImage::from_pixel(32,32,image::Rgb([180,180,180])).save(&base).unwrap();
    d.assets.push(aetherflow_headless::media::import(&base,&managed,"round-base".into()).unwrap());
    for f in ["project-items.v1","media-sources.v1"]{editor::feature(&mut d,f);}
    let mut d=native_rounded_relief_asset(d,&root,"rounded",[210.,145.],60.,20.,40.,[240.,160.,0.],[24.,43.,-12.]);
    assert!(d.required_features.iter().any(|f|f=="rounded-convex-bevel.v1"));
    let t=Time::new(0,1).unwrap();
    let surface=lighting::Surface{model:lighting::Model::MetallicRoughness,color:[0.65,0.55,0.42],roughness:0.7,smooth:true,..Default::default()};
    lighting::set(&mut d,"rounded",surface,lighting::Light{ambient:0.12,intensity:1.,direction:[0.8,0.2,0.6],..Default::default()}).unwrap();
    let d=grazing_edit_native(d,&root,"rounded-project-base",json!({"kind":"surfaceSettings","layer":"rounded","settings":{"texture":{"kind":"image","assetId":"round-base"},"mapping":{"projection":"triplanar","address":"repeat","scale":[1,1],"offset":[0,0]}}}));
    let original=grazing_save_draw(&d,t,&root,"rounded-flat");
    let displaced=grazing_edit_native(d.clone(),&root,"rounded-relief",json!({"kind":"surfaceSettings","layer":"rounded","settings":{"heightSource":{"kind":"image","assetId":"round-height"},"displacement":0.06,"displacementDirection":"closedSurfaceNormal","mapping":{"projection":"triplanar","address":"repeat","scale":[1,1],"offset":[0,0]}}}));
    let actual=grazing_save_draw(&displaced,t,&root,"rounded-relief");assert_closed_native_alpha(&actual);
    let delta=original.pixels.iter().zip(&actual.pixels).filter(|(a,b)|a[3]>0.99&&b[3]>0.99&&(0..3).any(|i|(a[i]-b[i]).abs()>0.005)).count();
    assert!(delta>100);
    // Rounded boundary itself is displaced, unlike pinned hard-profile rim.
    let silhouette=original.pixels.iter().zip(&actual.pixels).filter(|(a,b)|(a[3]-b[3]).abs()>0.5).count();
    println!("Rounded native visible changes {delta}, actual silhouette {silhouette}");assert!(silhouette>0);
    let zero=grazing_edit_native(displaced.clone(),&root,"rounded-zero",json!({"kind":"surfaceSettings","layer":"rounded","settings":{"displacement":0.}}));
    assert_eq!(grazing_save_draw(&zero,t,&root,"rounded-zero").pixels,original.pixels);
    let mut motion=displaced.clone();render::request_cpu_projected_preview(&mut motion);
    aetherflow_headless::scene_render_settings::request_closed_relief_motion(&mut motion);
    let capture=aetherflow_headless::profile_capture::begin();
    let _proxy=render::at_time_gpu_preview_cancelable(&motion,t,4,&||false).unwrap().readback_image().unwrap();
    let report=capture.finish_report();assert!(report.counters.iter().any(|v|v.label=="3D world faces / visible"&&v.sum==1008));
    assert_eq!(render::at_time_gpu_cancelable(&displaced,t,&||false).unwrap().readback_image().unwrap().pixels,actual.pixels);
    let (mut sh,receiver)=primitives::add(&displaced,"cube").unwrap();
    let l=sh.composition_mut().layers.iter_mut().find(|l|l.id==receiver).unwrap();let tr=l.object_transform.as_mut().unwrap();tr.position=[240.,160.,-105.];tr.rotation=[0.;3];tr.scale=[2.3,1.8,0.01];
    lighting::set(&mut sh,&receiver,lighting::Surface{model:lighting::Model::MetallicRoughness,color:[0.72;3],roughness:0.85,..Default::default()},lighting::Light{ambient:0.,intensity:0.,..Default::default()}).unwrap();
    let (mut sh,lid)=scene_lights::create(&sh,scene_lights::Kind::Point).unwrap();
    let l=sh.composition_mut().layers.iter_mut().find(|l|l.id==lid).unwrap();l.object_transform.as_mut().unwrap().position=[90.,110.,160.];let ls=l.light.as_mut().unwrap();ls.distance=460.;ls.intensity=1.;ls.shadows=true;
    let shadow=grazing_save_draw(&sh,t,&root,"rounded-shadow-relief");let mut flat=sh.clone();let mut s=lighting::surface(&flat,"rounded").unwrap();s.maps.displacement=0.;let light=lighting::light(&flat);lighting::set(&mut flat,"rounded",s,light).unwrap();
    let base=grazing_save_draw(&flat,t,&root,"rounded-shadow-flat");
    let changed=shadow.pixels.iter().zip(&base.pixels).enumerate().filter(|(i,(a,b))|actual.pixels[*i][3]<0.01&&original.pixels[*i][3]<0.01&&(a[0]-b[0]).abs()>0.002).count();
    println!("Rounded actual external shadow changes {changed}");assert!(changed>0);
    let reopen=aetherflow_headless::storage::parse_project(&displaced.serialize().unwrap()).unwrap();
    assert_eq!(render::at_time_gpu_cancelable(&reopen,t,&||false).unwrap().readback_image().unwrap().pixels,actual.pixels);
}

/// Actual host-scoped native stone recipe with real editable Shape source.
fn stone_native_source(d:Document,dir:&std::path::Path,size:[f64;2],depth:f64,position:[f64;3],rotation:[f64;3],steps:Value)->Document{
    let [w,h]=size;let points=[[0.,0.],[w,0.],[w,h],[0.,h]].into_iter().flat_map(|p|[p;3]).collect::<Vec<_>>();
    let d=grazing_edit_native(d,dir,"stone-shape",json!({"kind":"path","id":"stone-profile","assetId":"stone-shape","sourceKind":"shape","name":"Editable Stone Outline","geometry":{"version":1,"closed":true,"points":points},"size":size,"position":[0,0],"color":[1,1,1,1]}));
    let d=grazing_edit_native(d,dir,"hide-profile",json!({"kind":"property","layer":"stone-profile","property":"visible","value":false}));
    grazing_edit_native(d,dir,"stone-mesh",json!({"kind":"object3d","object":{"id":"stone-target","assetId":"stone-mesh","name":"Editable Native Stone Modifiers","geometry":{"kind":"stoneModifiers","source":{"kind":"profile","shape":"stone-shape","depth":depth},"steps":steps},"position":position,"rotation":rotation,"scale":[1,1,1],"surface":{"color":[0.55,0.46,0.36],"roughness":0.85,"metallic":0,"smooth":true}}}))
}
fn stone_steps_native(bypass:bool)->Value{json!([
    {"id":"chip","kind":"fractureChip","seed":17,"count":1,"depth":8.,"scale":1.4,"irregularity":0.3,"frontOnly":true,"focus":[-0.8,-0.8],"bypass":bypass},
    {"id":"bevel","kind":"edgeBevel","width":0.8,"bypass":bypass},
    {"id":"recess","kind":"surfaceDeform","seed":23,"depth":3.,"scale":2.5,"irregularity":0.3,"subdivisions":2,"recess":{"focus":[0,0],"radius":0.8},"bypass":bypass}
])}
#[test]
#[ignore="actual native MCP create/editStoneModifiers scoped fork and Undo/Save/reopen"]
fn scoped_stone_modifier_native_create_fork_and_denial(){
    let scratch=Scratch::new();let dir=scratch.root.join("stone-mcp");std::fs::create_dir_all(&dir).unwrap();let mut d=editor::blank();let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=480;c.height=360;
    d=stone_native_source(d,&dir,[200.,140.],60.,[230.,180.,0.],[15.,28.,0.],stone_steps_native(true));
    let base=d.assets.iter().find(|a|a.id=="stone-mesh").unwrap().clone();
    // Remove only the fixture's direct source layer, leaving a real transitive
    // Shape dependency requiring host grant to edit or fork this recipe.
    d.composition_mut().layers.retain(|l|l.id!="stone-profile");d.composition_mut().layer_order.retain(|id|id!="stone-profile");d.validate().unwrap();
    let op=json!({"kind":"editStoneModifiers","layer":"stone-target","assetId":"stone-fork","steps":stone_steps_native(false)});
    let comp=d.composition().id.clone();let s=Session::new(d.clone()).unwrap();let mut grant=Grant::read_only(&s,&[comp.clone()]).unwrap();grant.allow_asset_sources(&s,&["stone-mesh".into()]).unwrap();grant.allow_creative(&s,&[comp.clone()],scratch.resources(),false).unwrap();let mut h=Headless::new(s,grant).unwrap();let ctx=context(&mut h);
    assert_eq!(invoke(&mut h,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":op})).unwrap_err().code,"PERMISSION_DENIED");
    let actual=grazing_edit_native(d.clone(),&dir,"stone-fork",op);
    assert_eq!(actual.assets.iter().find(|a|a.id=="stone-mesh").unwrap(),&base);assert_eq!(actual.composition().layers.iter().find(|l|l.id=="stone-target").unwrap().source.as_deref(),Some("stone-fork"));
    let r=aetherflow_headless::geometry::recipe(actual.assets.iter().find(|a|a.id=="stone-fork").unwrap()).unwrap();let aetherflow_headless::geometry::Geometry::StoneModifiers(stack)=r else{panic!()};assert_eq!(stack.steps.len(),3);
    let before=grazing_save_draw(&d,Time::new(0,1).unwrap(),&dir,"stone-base");let after=grazing_save_draw(&actual,Time::new(0,1).unwrap(),&dir,"stone-after");assert!(before.pixels.iter().zip(&after.pixels).filter(|(a,b)|a!=b).count()>500);
}
#[test]
#[ignore="actual off-screen native stone fractured/recessed reflection, no direct red and disabled exact"]
fn scoped_stone_modifier_offscreen_reflection(){
    let scratch=Scratch::new();let dir=std::env::var_os("AF_STONE_REFLECTION_PROOFS").map(PathBuf::from).unwrap_or_else(||scratch.root.join("stone-reflection"));std::fs::create_dir_all(&dir).unwrap();let mut d=editor::blank();let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=256;c.height=144;editor::feature(&mut d,"render-engine-properties.v1");
    let d=stone_native_source(d,&dir,[84.,64.],60.,[305.,72.,200.],[0.,90.,0.],stone_steps_native(true));
    let(mut d,mirror)=primitives::add(&d,"cube").unwrap();let l=d.composition_mut().layers.iter_mut().find(|l|l.id==mirror).unwrap();let tr=l.object_transform.as_mut().unwrap();tr.position=[128.,72.,0.];tr.scale=[3.,3.,0.01];
    let light=lighting::Light{ambient:0.55,intensity:0.,..Default::default()};lighting::set(&mut d,&mirror,lighting::Surface{enabled:true,color:[0.9;3],model:lighting::Model::MetallicRoughness,metallic:1.,roughness:0.04,..Default::default()},light.clone()).unwrap();lighting::set(&mut d,"stone-target",lighting::Surface{enabled:true,color:[0.82,0.12,0.04],model:lighting::Model::MetallicRoughness,roughness:0.8,emission:0.4,..Default::default()},light).unwrap();
    {let q=&mut d.composition_mut().render_engine;q.preview.environment_reflections=false;q.final_render.environment_reflections=false;q.final_render.direct_shadows=false;q.final_render.direct_lights=false;}
    let t=Time::new(0,1).unwrap();let off=grazing_save_draw(&d,t,&dir,"stone-reflection-off");d.composition_mut().render_engine.final_render.scene_reflections=true;
    let before=grazing_save_draw(&d,t,&dir,"stone-reflection-base");let mut actual=grazing_edit_native(d,&dir,"stone-reflection-edit",json!({"kind":"editStoneModifiers","layer":"stone-target","assetId":"stone-fractured","steps":stone_steps_native(false)}));let after=grazing_save_draw(&actual,t,&dir,"stone-reflection-cut");
    let red=|p:&[f32;4]|p[0]-p[1]>0.07&&p[0]-p[2]>0.07;assert!(off.pixels.iter().all(|p|!red(p)));assert!(before.pixels.iter().filter(|p|red(p)).count()>50&&after.pixels.iter().filter(|p|red(p)).count()>50);let changed=before.pixels.iter().zip(&after.pixels).filter(|(a,b)|(0..3).any(|i|(a[i]-b[i]).abs()>0.004)).count();assert!(changed>0);println!("Actual offscreen stone reflection changed {changed} pixels");actual.composition_mut().render_engine.final_render.scene_reflections=false;assert_eq!(grazing_save_draw(&actual,t,&dir,"stone-reflection-disabled").pixels,off.pixels);
}

fn fissure_steps_native(bypass:bool)->Value{json!([
    {"id":"chip","kind":"fractureChip","seed":17,"count":1,"depth":8.,"scale":1.4,"irregularity":0.3,"frontOnly":true,"focus":[-0.8,-0.8],"bypass":false},
    {"id":"bevel","kind":"edgeBevel","width":0.8,"bypass":false},
    {"id":"native-fissure","kind":"fissureGroove","seed":29,"irregularity":0.3,"profile":1.0,"paths":[{"knots":[{"point":[-0.95,-0.5],"width":12.,"depth":2.5},{"point":[-0.35,-0.25],"width":14.,"depth":4.},{"point":[0.15,-0.4],"width":11.,"depth":3.5},{"point":[0.8,0.3],"width":10.,"depth":2.}]},{"knots":[{"point":[0.15,-0.4],"width":10.,"depth":2.8},{"point":[0.05,0.25],"width":9.,"depth":2.}]}],"bypass":bypass}
])}
#[test]
#[ignore="actual native MCP fissure typed create and scoped fork, transitive grant denial, exact Save/Undo/reopen"]
fn scoped_fissure_groove_native_create_and_edit(){
    let scratch=Scratch::new();let dir=scratch.root.join("fissure-native");std::fs::create_dir_all(&dir).unwrap();let mut d=editor::blank();let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=480;c.height=360;
    d=stone_native_source(d,&dir,[200.,140.],60.,[230.,180.,0.],[10.,18.,0.],fissure_steps_native(true));let before=d.assets.iter().find(|a|a.id=="stone-mesh").unwrap().clone();
    d.composition_mut().layers.retain(|l|l.id!="stone-profile");d.composition_mut().layer_order.retain(|id|id!="stone-profile");d.validate().unwrap();
    let op=json!({"kind":"editStoneModifiers","layer":"stone-target","assetId":"fissure-fresh","steps":fissure_steps_native(false)});
    let comp=d.composition().id.clone();let s=Session::new(d.clone()).unwrap();let mut grant=Grant::read_only(&s,&[comp.clone()]).unwrap();grant.allow_asset_sources(&s,&["stone-mesh".into()]).unwrap();grant.allow_creative(&s,&[comp.clone()],scratch.resources(),false).unwrap();let mut h=Headless::new(s,grant).unwrap();let ctx=context(&mut h);
    assert_eq!(invoke(&mut h,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":op})).unwrap_err().code,"PERMISSION_DENIED");
    let actual=grazing_edit_native(d.clone(),&dir,"fissure-fork",op);assert_eq!(actual.assets.iter().find(|a|a.id=="stone-mesh").unwrap(),&before);assert!(actual.required_features.iter().any(|f|f=="stone-fissure-groove.v1"));assert_eq!(actual.composition().layers.iter().find(|l|l.id=="stone-target").unwrap().source.as_deref(),Some("fissure-fresh"));
    let a=grazing_save_draw(&d,Time::new(0,1).unwrap(),&dir,"fissure-before");let b=grazing_save_draw(&actual,Time::new(0,1).unwrap(),&dir,"fissure-after");assert!(a.pixels.iter().zip(&b.pixels).filter(|(a,b)|a!=b).count()>500);
}
#[test]
#[ignore="actual offscreen native fissure reflection and disabled exact"]
fn scoped_fissure_groove_offscreen_reflection(){
    let scratch=Scratch::new();let dir=std::env::var_os("AF_FISSURE_REFLECTION_PROOFS").map(PathBuf::from).unwrap_or_else(||scratch.root.join("fissure-reflection"));std::fs::create_dir_all(&dir).unwrap();let mut d=editor::blank();let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=256;c.height=144;editor::feature(&mut d,"render-engine-properties.v1");
    let d=stone_native_source(d,&dir,[84.,64.],60.,[305.,72.,200.],[0.,180.,0.],fissure_steps_native(true));
    let mut d=d;let managed=dir.join("Media");std::fs::create_dir_all(&managed).unwrap();let path=dir.join("actual-red-checker.png");image::RgbImage::from_fn(128,128,|x,y|image::Rgb(if(x/12+y/16)%2==0{[220,35,15]}else{[105,12,5]})).save(&path).unwrap();d.assets.push(aetherflow_headless::media::import(&path,&managed,"fissure-red-checker".into()).unwrap());editor::feature(&mut d,"media-sources.v1");editor::feature(&mut d,"project-items.v1");
    let(mut d,mirror)=primitives::add(&d,"cube").unwrap();let l=d.composition_mut().layers.iter_mut().find(|l|l.id==mirror).unwrap();let tr=l.object_transform.as_mut().unwrap();tr.position=[128.,72.,0.];tr.scale=[3.,3.,0.01];
    let light=lighting::Light{ambient:0.55,intensity:0.,..Default::default()};lighting::set(&mut d,&mirror,lighting::Surface{enabled:true,color:[0.9;3],model:lighting::Model::MetallicRoughness,metallic:1.,roughness:0.04,..Default::default()},light.clone()).unwrap();lighting::set(&mut d,"stone-target",lighting::Surface{enabled:true,color:[0.82,0.12,0.04],model:lighting::Model::MetallicRoughness,roughness:0.8,emission:0.12,texture:Some("fissure-red-checker".into()),..Default::default()},light).unwrap();
    {let q=&mut d.composition_mut().render_engine;q.preview.environment_reflections=false;q.final_render.environment_reflections=false;q.final_render.direct_shadows=false;q.final_render.direct_lights=false;}
    let t=Time::new(0,1).unwrap();let off=grazing_save_draw(&d,t,&dir,"fissure-reflection-off");d.composition_mut().render_engine.final_render.scene_reflections=true;
    let before=grazing_save_draw(&d,t,&dir,"fissure-reflection-base");let mut actual=grazing_edit_native(d,&dir,"fissure-reflection-edit",json!({"kind":"editStoneModifiers","layer":"stone-target","assetId":"fissure-fractured","steps":fissure_steps_native(false)}));let after=grazing_save_draw(&actual,t,&dir,"fissure-reflection-cut");
    let red=|p:&[f32;4]|p[0]-p[1]>0.07&&p[0]-p[2]>0.07;assert!(off.pixels.iter().all(|p|!red(p)));assert!(before.pixels.iter().filter(|p|red(p)).count()>50&&after.pixels.iter().filter(|p|red(p)).count()>50);let changed=before.pixels.iter().zip(&after.pixels).filter(|(a,b)|(0..3).any(|i|(a[i]-b[i]).abs()>0.004)).count();assert!(changed>0);println!("Actual offscreen fissure reflection changed {changed} pixels");actual.composition_mut().render_engine.final_render.scene_reflections=false;assert_eq!(grazing_save_draw(&actual,t,&dir,"fissure-reflection-disabled").pixels,off.pixels);
}

#[test]
#[ignore="Actual native creative scope: linked geometry graph fork, reflection/render, host commit, undo and saved reopen"]
fn scoped_linked_stone_graph_attach_edit_secondary(){
    use aetherflow_headless::{modeling_nodes as mn,workflows as wf};
    let scratch=Scratch::new();let dir=std::env::var_os("AF_LINKED_STONE_PROOFS").map(PathBuf::from).unwrap_or_else(||scratch.root.join("linked-stone"));std::fs::create_dir_all(&dir).unwrap();
    let mut d=editor::blank();let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=256;c.height=144;editor::feature(&mut d,"render-engine-properties.v1");
    let d=stone_native_source(d,&dir,[84.,64.],60.,[305.,72.,200.],[0.,180.,0.],fissure_steps_native(true));
    let mut d=d;let managed=dir.join("Media");std::fs::create_dir_all(&managed).unwrap();let path=dir.join("actual-red-checker.png");image::RgbImage::from_fn(128,128,|x,y|image::Rgb(if(x/12+y/16)%2==0{[220,35,15]}else{[105,12,5]})).save(&path).unwrap();d.assets.push(aetherflow_headless::media::import(&path,&managed,"fissure-red-checker".into()).unwrap());editor::feature(&mut d,"media-sources.v1");editor::feature(&mut d,"project-items.v1");
    let(mut d,mirror)=primitives::add(&d,"cube").unwrap();let l=d.composition_mut().layers.iter_mut().find(|l|l.id==mirror).unwrap();let tr=l.object_transform.as_mut().unwrap();tr.position=[128.,72.,0.];tr.scale=[3.,3.,0.01];
    let light=lighting::Light{ambient:0.55,intensity:0.,..Default::default()};lighting::set(&mut d,&mirror,lighting::Surface{enabled:true,color:[0.9;3],model:lighting::Model::MetallicRoughness,metallic:1.,roughness:0.04,..Default::default()},light.clone()).unwrap();lighting::set(&mut d,"stone-target",lighting::Surface{enabled:true,color:[0.82,0.12,0.04],model:lighting::Model::MetallicRoughness,roughness:0.8,emission:0.12,texture:Some("fissure-red-checker".into()),..Default::default()},light).unwrap();
    {let q=&mut d.composition_mut().render_engine;q.preview.environment_reflections=false;q.final_render.environment_reflections=false;q.final_render.direct_shadows=false;q.final_render.direct_lights=false;}
    d.composition_mut().layers.retain(|l|l.id!="stone-profile");d.composition_mut().layer_order.retain(|id|id!="stone-profile");
    let t=Time::new(0,1).unwrap();let off=grazing_save_draw(&d,t,&dir,"linked-reflection-off");d.composition_mut().render_engine.final_render.scene_reflections=true;
    let before=grazing_save_draw(&d,t,&dir,"linked-reflection-before");let old=d.assets.iter().find(|a|a.id=="stone-mesh").unwrap().clone();
    let op=json!({"kind":"attachStoneGraph","layer":"stone-target","assetId":"linked-fresh"});
    let comp=d.composition().id.clone();let s=Session::new(d.clone()).unwrap();let mut grant=Grant::read_only(&s,&[comp.clone()]).unwrap();grant.allow_asset_sources(&s,&["stone-mesh".into()]).unwrap();grant.allow_creative(&s,&[comp.clone()],scratch.resources(),false).unwrap();let mut h=Headless::new(s,grant).unwrap();let ctx=context(&mut h);
    assert_eq!(invoke(&mut h,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":op})).unwrap_err().code,"PERMISSION_DENIED");
    let linked=grazing_edit_native(d.clone(),&dir,"linked-fresh",op);
    let id=mn::source_workflow(&linked,"linked-fresh").unwrap();assert_eq!(linked.assets.iter().find(|a|a.id=="stone-mesh").unwrap(),&old);assert_eq!(grazing_save_draw(&linked,t,&dir,"linked-reflection-attached").pixels,before.pixels);
    assert_eq!(linked.composition().layers.iter().find(|l|l.id=="stone-target").unwrap().source.as_deref(),Some("linked-fresh"));
    let actual=grazing_edit_native(linked.clone(),&dir,"linked-edit",json!({"kind":"editStoneModifiers","layer":"stone-target","assetId":"linked-edited","steps":fissure_steps_native(false)}));
    let id2=mn::source_workflow(&actual,"linked-edited").unwrap();assert_ne!(id,id2);assert_eq!(wf::read(&actual).unwrap().workflows.iter().find(|w|w.id==id),wf::read(&linked).unwrap().workflows.iter().find(|w|w.id==id));
    let after=grazing_save_draw(&actual,t,&dir,"linked-reflection-cut");let red=|p:&[f32;4]|p[0]-p[1]>0.07&&p[0]-p[2]>0.07;
    assert!(off.pixels.iter().all(|p|!red(p)));assert!(before.pixels.iter().filter(|p|red(p)).count()>50&&after.pixels.iter().filter(|p|red(p)).count()>50);
    let changed=before.pixels.iter().zip(&after.pixels).filter(|(a,b)|(0..3).any(|i|(a[i]-b[i]).abs()>0.004)).count();assert!(changed>0);println!("Linked graph offscreen physical reflection {changed} pixels");
    // An actual edit on the attached original graph produces the same
    // native secondary result as the scoped edit which forked it.
    let mut via_graph=linked.clone();let mut b=wf::read(&via_graph).unwrap();
    let n=b.workflows.iter_mut().find(|w|w.id==id).unwrap().nodes.iter_mut().find(|n|n.kind=="fissure_groove").unwrap();
    let Some(mn::Settings::StoneModifier{step:aetherflow_headless::stone_modifiers::Step::FissureGroove{bypass,..}})=&mut n.modeling else{panic!()};*bypass=false;
    wf::store(&mut via_graph,&b).unwrap();assert_eq!(grazing_save_draw(&via_graph,t,&dir,"linked-reflection-graph-edit").pixels,after.pixels);
    via_graph.composition_mut().render_engine.final_render.scene_reflections=false;assert_eq!(grazing_save_draw(&via_graph,t,&dir,"linked-reflection-disabled").pixels,off.pixels);
}

#[test]
#[ignore="Actual native scoped directional facet, attached Modeling graph, and secondary reflection"]
fn scoped_directional_facet_native_graph_secondary(){
    use aetherflow_headless::{modeling_nodes as mn,workflows as wf};
    let scratch=Scratch::new();let dir=std::env::var_os("AF_DIRECTIONAL_FACET_PROOFS").map(PathBuf::from).unwrap_or_else(||scratch.root.join("facet"));std::fs::create_dir_all(&dir).unwrap();
    let mut d=editor::blank();let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=256;c.height=144;editor::feature(&mut d,"render-engine-properties.v1");
    let mut steps=stone_steps_native(true);steps.as_array_mut().unwrap().truncate(2);
    steps.as_array_mut().unwrap().push(json!({"id":"facet","kind":"directionalFacet","paths":[{"knots":[{"point":[-0.8,0.],"width":24.,"depth":5.},{"point":[0.,-0.15],"width":28.,"depth":6.},{"point":[0.8,-0.2],"width":22.,"depth":5.}]}],"section":[[-1.,0.],[-0.65,-0.45],[-0.25,1.],[0.15,0.8],[1.,0.]],"taper":0.15,"bypass":true}));
    let d=stone_native_source(d,&dir,[84.,64.],60.,[305.,72.,200.],[0.,180.,0.],steps.clone());
    let mut d=d;let managed=dir.join("Media");std::fs::create_dir_all(&managed).unwrap();let path=dir.join("actual-red-checker.png");image::RgbImage::from_fn(128,128,|x,y|image::Rgb(if(x/12+y/16)%2==0{[220,35,15]}else{[105,12,5]})).save(&path).unwrap();d.assets.push(aetherflow_headless::media::import(&path,&managed,"facet-red-checker".into()).unwrap());editor::feature(&mut d,"media-sources.v1");editor::feature(&mut d,"project-items.v1");
    let(mut d,mirror)=primitives::add(&d,"cube").unwrap();let l=d.composition_mut().layers.iter_mut().find(|l|l.id==mirror).unwrap();let tr=l.object_transform.as_mut().unwrap();tr.position=[128.,72.,0.];tr.scale=[3.,3.,0.01];
    let light=lighting::Light{ambient:0.55,intensity:0.,..Default::default()};lighting::set(&mut d,&mirror,lighting::Surface{enabled:true,color:[0.9;3],model:lighting::Model::MetallicRoughness,metallic:1.,roughness:0.04,..Default::default()},light.clone()).unwrap();lighting::set(&mut d,"stone-target",lighting::Surface{enabled:true,color:[0.82,0.12,0.04],model:lighting::Model::MetallicRoughness,roughness:0.8,emission:0.12,texture:Some("facet-red-checker".into()),..Default::default()},light).unwrap();
    {let q=&mut d.composition_mut().render_engine;q.preview.environment_reflections=false;q.final_render.environment_reflections=false;q.final_render.direct_shadows=false;q.final_render.direct_lights=false;}
    let t=Time::new(0,1).unwrap();let off=grazing_save_draw(&d,t,&dir,"facet-reflection-off");d.composition_mut().render_engine.final_render.scene_reflections=true;
    let prior=grazing_save_draw(&d,t,&dir,"facet-reflection-before");
    let linked=grazing_edit_native(d,&dir,"facet-linked",json!({"kind":"attachStoneGraph","layer":"stone-target","assetId":"facet-linked-mesh"}));
    let wid=mn::source_workflow(&linked,"facet-linked-mesh").unwrap();assert!(wf::read(&linked).unwrap().workflows.iter().find(|w|w.id==wid).unwrap().nodes.iter().any(|n|n.kind=="directional_facet"));
    steps.as_array_mut().unwrap().last_mut().unwrap()["bypass"]=json!(false);
    let mut edited=grazing_edit_native(linked.clone(),&dir,"facet-edited",json!({"kind":"editStoneModifiers","layer":"stone-target","assetId":"facet-fresh","steps":steps}));
    assert!(mn::source_workflow(&edited,"facet-fresh").is_some());
    let after=grazing_save_draw(&edited,t,&dir,"facet-reflection-after");let red=|p:&[f32;4]|p[0]-p[1]>0.07&&p[0]-p[2]>0.07;assert!(off.pixels.iter().all(|p|!red(p)));
    let changed=prior.pixels.iter().zip(&after.pixels).filter(|(a,b)|(0..3).any(|i|(a[i]-b[i]).abs()>0.004)).count();println!("Actual directional facet reflected changes {changed}");assert!(changed>0);
    edited.composition_mut().render_engine.final_render.scene_reflections=false;assert_eq!(grazing_save_draw(&edited,t,&dir,"facet-reflection-disabled").pixels,off.pixels);
}

#[test]
#[ignore="Optional reproduction of authorized artist's native locked crop; supply exact local project and graph-material operation"]
fn directional_facet_actual_artist_crop(){
    let ids=["com.aetherflow.builtin.gradient","com.aetherflow.builtin.turbulence-noise","com.aetherflow.builtin.voronoi-noise","studio.aetherflow.levels","studio.aetherflow.invert"];let registry=gpu_test_support::GpuRegistry::new(&ids);registry.enable(&ids);
    let source=std::env::var_os("AF_DIRECTIONAL_ARTIST_SOURCE").expect("authorized crop path");
    let dir=PathBuf::from(std::env::var_os("AF_DIRECTIONAL_ARTIST_PROOF").expect("fresh proof output"));std::fs::create_dir_all(&dir).unwrap();
    let mut d=storage::open(std::path::Path::new(&source)).unwrap();
    let lid="h-stone-0-2";
    let t=Time::new(143,24).unwrap();
    let op:Value=serde_json::from_slice(&std::fs::read(std::env::var_os("AF_DIRECTIONAL_ARTIST_MATERIAL").unwrap()).unwrap()).unwrap();
    d=grazing_edit_native(d,&dir,"artist-normal-off",op);
    let before=grazing_save_draw(&d,t,&dir,"artist-before");
    let layer=d.composition().layers.iter().find(|l|l.id==lid).unwrap();
    let Some(aetherflow_headless::geometry::Geometry::StoneModifiers(stack))=aetherflow_headless::geometry::recipe(d.assets.iter().find(|a|Some(&a.id)==layer.source.as_ref()).unwrap())else{panic!()};
    let mut steps=serde_json::to_value(&stack.steps).unwrap();
    steps.as_array_mut().unwrap().truncate(2);
    steps.as_array_mut().unwrap().push(json!({"id":"directed-ledged-cap","kind":"directionalFacet","paths":[{"knots":[{"point":[0.31,-0.61],"width":32.,"depth":6.},{"point":[0.26,-0.68],"width":40.,"depth":9.},{"point":[0.31,-0.75],"width":42.,"depth":9.},{"point":[0.4,-0.81],"width":36.,"depth":8.},{"point":[0.54,-0.85],"width":30.,"depth":5.}]}],"section":[[-1.,0.],[-0.72,0.2],[-0.20,1.],[0.12,0.88],[0.40,-0.38],[0.64,-0.18],[1.,0.]],"taper":0.12}));
    // Optional alternative author-authored native profile, not raw project mutation.
    if let Some(path)=std::env::var_os("AF_DIRECTIONAL_ARTIST_STEP"){*steps.as_array_mut().unwrap().last_mut().unwrap()=serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();}
    let mut edited=grazing_edit_native(d,&dir,"artist-facet",json!({"kind":"editStoneModifiers","layer":lid,"assetId":"artist-directed-ledge-mesh","steps":steps}));
    if aetherflow_headless::modeling_nodes::source_workflow(&edited,"artist-directed-ledge-mesh").is_none(){edited=grazing_edit_native(edited,&dir,"artist-facet-graph",json!({"kind":"attachStoneGraph","layer":lid,"assetId":"artist-directed-ledge-linked"}));}
    let after=grazing_save_draw(&edited,t,&dir,"artist-after");
    let w=before.width;let changed=before.pixels.iter().zip(&after.pixels).enumerate().filter(|(i,(a,b))|*i as u32%w>=895&&*i as u32%w<940&&*i as u32/w>=70&&*i as u32/w<125&&a!=b).count();println!("Actual artist locked target changed {changed} pixels");assert!(changed>0);
}

#[test]
#[ignore="actual native scoped Fracture Shoulder linked source and off-screen mirror"]
fn scoped_fracture_shoulder_native_secondary(){
    let scratch=Scratch::new();let dir=std::env::var_os("AF_SHOULDER_REFLECTION_PROOFS").map(PathBuf::from).unwrap_or_else(||scratch.root.join("shoulder"));std::fs::create_dir_all(&dir).unwrap();
    let mut d=editor::blank();let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=256;c.height=144;editor::feature(&mut d,"render-engine-properties.v1");
    let mut steps=stone_steps_native(true);steps.as_array_mut().unwrap().truncate(2);
    let d=stone_native_source(d,&dir,[84.,64.],60.,[305.,72.,200.],[0.,180.,0.],steps.clone());
    let mut d=d;let managed=dir.join("Media");std::fs::create_dir_all(&managed).unwrap();let path=dir.join("actual-red-checker.png");image::RgbImage::from_fn(128,128,|x,y|image::Rgb(if(x/12+y/16)%2==0{[220,35,15]}else{[105,12,5]})).save(&path).unwrap();d.assets.push(aetherflow_headless::media::import(&path,&managed,"shoulder-red-checker".into()).unwrap());editor::feature(&mut d,"media-sources.v1");editor::feature(&mut d,"project-items.v1");
    let(mut d,mirror)=primitives::add(&d,"cube").unwrap();let l=d.composition_mut().layers.iter_mut().find(|l|l.id==mirror).unwrap();let tr=l.object_transform.as_mut().unwrap();tr.position=[128.,72.,0.];tr.scale=[3.,3.,0.01];
    let light=lighting::Light{ambient:0.55,intensity:0.,..Default::default()};lighting::set(&mut d,&mirror,lighting::Surface{enabled:true,color:[0.9;3],model:lighting::Model::MetallicRoughness,metallic:1.,roughness:0.04,..Default::default()},light.clone()).unwrap();lighting::set(&mut d,"stone-target",lighting::Surface{enabled:true,color:[0.82,0.12,0.04],model:lighting::Model::MetallicRoughness,roughness:0.8,emission:0.12,texture:Some("shoulder-red-checker".into()),..Default::default()},light).unwrap();
    {let q=&mut d.composition_mut().render_engine;q.preview.environment_reflections=false;q.final_render.environment_reflections=false;q.final_render.direct_shadows=false;q.final_render.direct_lights=false;}
    let t=Time::new(0,1).unwrap();let off=grazing_save_draw(&d,t,&dir,"shoulder-reflection-off");d.composition_mut().render_engine.final_render.scene_reflections=true;
    let before=grazing_save_draw(&d,t,&dir,"shoulder-reflection-before");
    let linked=grazing_edit_native(d,&dir,"shoulder-linked",json!({"kind":"attachStoneGraph","layer":"stone-target","assetId":"shoulder-old"}));
    // Broad actual cap witness corresponds to the previously qualified
    // reflected directional facet footprint; the tiny old strip was
    // outside this mirror's visible patch, not a renderer failure.
    let rows=[([-0.82,0.0],0.),([-0.55,-0.05],5.),([0.,-0.15],6.),([0.55,-0.18],5.),([0.80,-0.20],0.)].into_iter().map(|(point,h)|json!({"point":point,"section":[[-14.,0.],[-9.1,-0.45*h],[-3.5,h],[2.1,0.8*h],[14.,0.]]})).collect::<Vec<_>>();
    steps.as_array_mut().unwrap().push(json!({"kind":"fractureShoulder","id":"shoulder","rows":rows}));
    let mut edited=grazing_edit_native(linked,&dir,"shoulder-mesh",json!({"kind":"editStoneModifiers","layer":"stone-target","assetId":"shoulder-fresh","steps":steps}));assert!(aetherflow_headless::modeling_nodes::source_workflow(&edited,"shoulder-fresh").is_some());
    let after=grazing_save_draw(&edited,t,&dir,"shoulder-reflection-after");let changed=before.pixels.iter().zip(&after.pixels).filter(|(a,b)|(0..3).any(|i|(a[i]-b[i]).abs()>0.004)).count();println!("Actual shoulder mirror changed {changed}");assert!(changed>0);
    edited.composition_mut().render_engine.final_render.scene_reflections=false;assert_eq!(grazing_save_draw(&edited,t,&dir,"shoulder-reflection-disabled").pixels,off.pixels);
}

#[test]
#[ignore="actual native strong connected cleavage neutral-clay geometry with selected smooth bevel seams"]
fn scoped_fracture_shoulder_strong_connected_clay(){
    let scratch=Scratch::new();let dir=std::env::var_os("AF_SHOULDER_STRONG_PROOFS").map(PathBuf::from).unwrap_or_else(||scratch.root.join("strong-shoulder"));std::fs::create_dir_all(&dir).unwrap();
    let mut d=editor::blank();let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=480;c.height=320;editor::feature(&mut d,"render-engine-properties.v1");
    let mut steps=stone_steps_native(true);steps.as_array_mut().unwrap().truncate(2);
    let d=stone_native_source(d,&dir,[220.,150.],60.,[240.,160.,0.],[14.,24.,-4.],steps.clone());
    let (mut d,light)=scene_lights::create(&d,scene_lights::Kind::Point).unwrap();editor::feature(&mut d,"soft-shadows.v1");
    {let l=d.composition_mut().layers.iter_mut().find(|l|l.id==light).unwrap();l.object_transform.as_mut().unwrap().position=[70.,60.,250.];let s=l.light.as_mut().unwrap();s.color=[1.;3];s.distance=420.;s.intensity=0.65;s.shadows=true;s.softness=2.;s.shadow_samples=8;}
    lighting::set(&mut d,"stone-target",lighting::Surface{enabled:true,model:lighting::Model::MetallicRoughness,color:[0.58;3],roughness:0.58,metallic:0.,ior:1.42,smooth:true,..Default::default()},lighting::Light{ambient:0.12,intensity:0.,..Default::default()}).unwrap();
    let t=Time::new(0,1).unwrap();let flat=grazing_save_draw(&d,t,&dir,"strong-shoulder-before");
    let rows=[([-0.62,0.38],0.),([-0.41,0.24],10.),([-0.17,0.08],12.),([0.10,-0.10],12.),([0.37,-0.28],10.),([0.60,-0.42],0.)].into_iter()
      .map(|(point,h)|json!({"point":point,"section":[[-22.,0.],[-13.,0.],[-6.,-0.25*h],[-3.,0.],[0.,0.85*h],[3.,h],[6.,0.92*h],[12.,0.7*h],[24.,0.]]})).collect::<Vec<_>>();
    steps.as_array_mut().unwrap().push(json!({"kind":"fractureShoulder","id":"strong-connected-cleavage","rows":rows,"smoothSeams":[4,5,6]}));
    let d=grazing_edit_native(d,&dir,"strong-shoulder-edit",json!({"kind":"editStoneModifiers","layer":"stone-target","assetId":"strong-shoulder-asset","steps":steps}));
    let asset=d.assets.iter().find(|a|a.id=="strong-shoulder-asset").unwrap();
    let g=aetherflow_headless::geometry::evaluate(&d,aetherflow_headless::geometry::recipe(asset).unwrap(),t).unwrap();
    let high=g.mesh.0.iter().map(|v|v[2]).fold(f32::NEG_INFINITY,f32::max);assert!(high>=11.99);
    assert!(g.mesh.0.iter().any(|v|v[2]< -2.5&&v[2]>-3.01));assert!(g.mesh.1.len()<=8192);
    println!("Strong genuine native cleavage height {high} local px, {} faces",g.mesh.1.len());
    let actual=grazing_save_draw(&d,t,&dir,"strong-shoulder-clay");
    let bright=flat.pixels.iter().zip(&actual.pixels).filter(|(a,b)|a[3]>0.99&&b[3]>0.99&&b[0]>a[0]+0.03).count();
    let dark=flat.pixels.iter().zip(&actual.pixels).filter(|(a,b)|a[3]>0.99&&b[3]>0.99&&a[0]>b[0]+0.03).count();
    println!("Strong actual native clay bright {bright}, dark {dark}");assert!(bright>10&&dark>10);
    let mut no_shadow=d.clone();no_shadow.composition_mut().render_engine.final_render.direct_shadows=false;
    let off=grazing_save_draw(&no_shadow,t,&dir,"strong-shoulder-clay-shadow-off");
    assert!(actual.pixels.iter().zip(&off.pixels).any(|(a,b)|(a[0]-b[0]).abs()>0.01));
}

#[test]
#[ignore="actual native GPU off-screen rounded target in secondary rays"]
fn scoped_rounded_bevel_height_offscreen_reflection(){
    let scratch=Scratch::new();let root=std::env::var_os("AF_ROUNDED_BEVEL_PROOFS").map(PathBuf::from).unwrap_or_else(||scratch.root.join("rounded-reflect"));
    std::fs::create_dir_all(&root).unwrap();let managed=root.join("RoundedReflectionMedia");std::fs::create_dir_all(&managed).unwrap();
    let path=root.join("rounded-reflect-height.png");
    image::GrayImage::from_fn(128,128,|x,y|image::Luma([if (x/17+y/13)%2==0{255}else{160}])).save(&path).unwrap();
    let mut d=editor::blank();{let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=256;c.height=144;}
    d.assets.push(aetherflow_headless::media::import(&path,&managed,"round-reflect-height".into()).unwrap());
    for f in ["project-items.v1","media-sources.v1","render-engine-properties.v1"]{editor::feature(&mut d,f);}
    let d=native_rounded_relief_asset(d,&root,"rounded-target",[84.,64.],60.,12.,24.,[305.,72.,200.],[0.,90.,0.]);
    let (mut d,mirror)=primitives::add(&d,"cube").unwrap();let l=d.composition_mut().layers.iter_mut().find(|l|l.id==mirror).unwrap();let tr=l.object_transform.as_mut().unwrap();tr.position=[128.,72.,0.];tr.scale=[3.,3.,0.01];
    let light=lighting::Light{ambient:0.55,intensity:0.,..Default::default()};
    lighting::set(&mut d,&mirror,lighting::Surface{enabled:true,color:[0.9;3],model:lighting::Model::MetallicRoughness,metallic:1.,roughness:0.04,..Default::default()},light.clone()).unwrap();
    lighting::set(&mut d,"rounded-target",lighting::Surface{enabled:true,color:[0.82,0.12,0.04],model:lighting::Model::MetallicRoughness,roughness:0.8,emission:0.4,..Default::default()},light).unwrap();
    {let q=&mut d.composition_mut().render_engine;q.preview.environment_reflections=false;q.final_render.environment_reflections=false;q.final_render.direct_shadows=false;q.final_render.direct_lights=false;}
    let t=Time::new(0,1).unwrap();let off=grazing_save_draw(&d,t,&root,"rounded-reflection-off");d.composition_mut().render_engine.final_render.scene_reflections=true;
    let before=grazing_save_draw(&d,t,&root,"rounded-reflection-flat");
    let mut displaced=grazing_edit_native(d,&root,"rounded-reflection-relief",json!({"kind":"surfaceSettings","layer":"rounded-target","settings":{"heightSource":{"kind":"image","assetId":"round-reflect-height"},"displacement":0.035,"displacementDirection":"closedSurfaceNormal"}}));
    let capture=aetherflow_headless::profile_capture::begin();let after=grazing_save_draw(&displaced,t,&root,"rounded-reflection-relief");let report=capture.finish_report();
    assert!(report.counters.iter().any(|c|c.label=="3D reflection and refraction faces"&&c.sum>=4044));
    let red=|p:&[f32;4]|p[0]-p[1]>0.07&&p[0]-p[2]>0.07;
    assert!(before.pixels.iter().filter(|p|red(p)).count()>50&&after.pixels.iter().filter(|p|red(p)).count()>50&&off.pixels.iter().all(|p|!red(p)));
    let changed=before.pixels.iter().zip(&after.pixels).filter(|(a,b)|(0..3).any(|i|(a[i]-b[i]).abs()>0.004)).count();
    println!("Actual offscreen rounded height changes {changed} pixels");assert!(changed>0);
    displaced.composition_mut().render_engine.final_render.scene_reflections=false;
    assert_eq!(grazing_save_draw(&displaced,t,&root,"rounded-reflection-disabled").pixels,off.pixels);
}

#[test]
#[ignore="actual native GPU off-screen dense rounded cap target in secondary rays"]
fn scoped_dense_rounded_cap_offscreen_reflection(){
    let scratch=Scratch::new();let root=std::env::var_os("AF_DENSE_CAP_REFLECTION_PROOFS").map(PathBuf::from).unwrap_or_else(||scratch.root.join("rounded-reflect"));
    std::fs::create_dir_all(&root).unwrap();let managed=root.join("RoundedReflectionMedia");std::fs::create_dir_all(&managed).unwrap();
    let path=root.join("rounded-reflect-height.png");
    image::GrayImage::from_fn(128,128,|x,y|image::Luma([((0.6+0.30*(x as f64*0.047).sin()*(y as f64*0.031).cos())*255.).round() as u8])).save(&path).unwrap();
    let mut d=editor::blank();{let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=256;c.height=144;}
    d.assets.push(aetherflow_headless::media::import(&path,&managed,"round-reflect-height".into()).unwrap());
    for f in ["project-items.v1","media-sources.v1","render-engine-properties.v1"]{editor::feature(&mut d,f);}
    let d=native_rounded_cap_asset(d,&root,"rounded-target",[84.,64.],60.,12.,24.,[305.,72.,200.],[0.,90.,0.],true);
    let (mut d,mirror)=primitives::add(&d,"cube").unwrap();let l=d.composition_mut().layers.iter_mut().find(|l|l.id==mirror).unwrap();let tr=l.object_transform.as_mut().unwrap();tr.position=[128.,72.,0.];tr.scale=[3.,3.,0.01];
    let light=lighting::Light{ambient:0.55,intensity:0.,..Default::default()};
    lighting::set(&mut d,&mirror,lighting::Surface{enabled:true,color:[0.9;3],model:lighting::Model::MetallicRoughness,metallic:1.,roughness:0.04,..Default::default()},light.clone()).unwrap();
    lighting::set(&mut d,"rounded-target",lighting::Surface{enabled:true,color:[0.82,0.12,0.04],model:lighting::Model::MetallicRoughness,roughness:0.8,emission:0.4,..Default::default()},light).unwrap();
    {let q=&mut d.composition_mut().render_engine;q.preview.environment_reflections=false;q.final_render.environment_reflections=false;q.final_render.direct_shadows=false;q.final_render.direct_lights=false;}
    let t=Time::new(0,1).unwrap();let off=grazing_save_draw(&d,t,&root,"rounded-reflection-off");d.composition_mut().render_engine.final_render.scene_reflections=true;
    let before=grazing_save_draw(&d,t,&root,"rounded-reflection-flat");
    let mut displaced=grazing_edit_native(d,&root,"rounded-reflection-relief",json!({"kind":"surfaceSettings","layer":"rounded-target","settings":{"heightSource":{"kind":"image","assetId":"round-reflect-height"},"displacement":0.13,"displacementDirection":"closedSurfaceNormal"}}));
    let capture=aetherflow_headless::profile_capture::begin();let after=grazing_save_draw(&displaced,t,&root,"rounded-reflection-relief");let report=capture.finish_report();
    assert!(report.counters.iter().any(|c|c.label=="3D reflection and refraction faces"&&c.sum>=4044));
    let red=|p:&[f32;4]|p[0]-p[1]>0.07&&p[0]-p[2]>0.07;
    assert!(before.pixels.iter().filter(|p|red(p)).count()>50&&after.pixels.iter().filter(|p|red(p)).count()>50&&off.pixels.iter().all(|p|!red(p)));
    let changed=before.pixels.iter().zip(&after.pixels).filter(|(a,b)|(0..3).any(|i|(a[i]-b[i]).abs()>0.004)).count();
    println!("Actual offscreen rounded height changes {changed} pixels");assert!(changed>0);
    // Reverse the offscreen target so its edited front cap faces the
    // mirror rather than the unchanged back cap in the legacy fixture.
    let transform=displaced.composition().layers.iter().find(|l|l.id=="rounded-target").unwrap().object_transform.as_ref().unwrap().clone();
    let front=grazing_edit_native(displaced.clone(),&root,"rounded-reflection-front-facing",json!({"kind":"transform3d","layer":"rounded-target","position":transform.position,"rotation":[0,-90,0],"scale":transform.scale}));
    let front_before=grazing_save_draw(&front,t,&root,"rounded-edge-reflection-old-facing");
    let edge=grazing_edit_native(front,&root,"rounded-edge-reflection-native",json!({"kind":"editRoundedEdgeRelief","layer":"rounded-target","assetId":"rounded-target-edge-source","enabled":true,"linearLevels":[1,2]}));
    let edge_image=grazing_save_draw(&edge,t,&root,"rounded-edge-reflection");
    assert!(edge_image.pixels.iter().filter(|p|red(p)).count()>50);
    let edge_changed=edge_image.pixels.iter().zip(&front_before.pixels).filter(|(a,b)|(0..3).any(|i|(a[i]-b[i]).abs()>0.004)).count();
    let zero=grazing_edit_native(edge.clone(),&root,"rounded-edge-reflection-zero",json!({"kind":"surfaceSettings","layer":"rounded-target","settings":{"displacement":0.}}));
    let zero_image=grazing_save_draw(&zero,t,&root,"rounded-edge-reflection-zero");
    let height_changed=edge_image.pixels.iter().zip(&zero_image.pixels).filter(|(a,b)|(0..3).any(|i|(a[i]-b[i]).abs()>0.004)).count();
    println!("Edge-local actual offscreen reflection differences: incremental {edge_changed}, Height-on/off {height_changed}");
    assert!(height_changed>0);
    let mut edge_disabled=edge;edge_disabled.composition_mut().render_engine.final_render.scene_reflections=false;
    assert_eq!(grazing_save_draw(&edge_disabled,t,&root,"rounded-edge-reflection-disabled").pixels,off.pixels);
    displaced.composition_mut().render_engine.final_render.scene_reflections=false;
    assert_eq!(grazing_save_draw(&displaced,t,&root,"rounded-reflection-disabled").pixels,off.pixels);
}


#[test]
#[ignore="requires explicit isolated copy of registered native hybrid project and actual GPU"]
fn scoped_edge_relief_actual_hybrid_artist_comparison(){
    let ids=["com.aetherflow.builtin.gradient","com.aetherflow.builtin.turbulence-noise","com.aetherflow.builtin.voronoi-noise","studio.aetherflow.levels","studio.aetherflow.invert"];
    let registry=gpu_test_support::GpuRegistry::new(&ids);registry.enable(&ids);
    let path=PathBuf::from(std::env::var_os("AF_EDGE_RELIEF_ARTIST_SOURCE").expect("isolated actual hybrid .afp"));
    let root=path.parent().unwrap();let layer=std::env::var("AF_EDGE_RELIEF_TARGET").expect("exact authored target layer ID");
    let d=storage::open(&path).unwrap();let original=d.clone();let t=Time::new(143,24).unwrap();
    let before=grazing_save_draw(&d,t,root,"edge-local-legacy");
    let source=d.composition().layers.iter().find(|l|l.id==layer).unwrap().source.clone().unwrap();
    let fresh="edge-local-artist-fork";
    let after=grazing_edit_native(d.clone(),root,"edge-local-fork",json!({"kind":"editRoundedEdgeRelief","layer":layer,"assetId":fresh,"enabled":true,"linearLevels":[1,2]}));
    let old=d.composition().layers.iter().find(|l|l.id==layer).unwrap();let mut expected=old.clone();expected.source=Some(fresh.into());
    assert_eq!(after.composition().layers.iter().find(|l|l.id==layer).unwrap(),&expected);
    assert_eq!(after.extensions,d.extensions,"exact existing shader, graph and render controls remain unchanged");
    assert_eq!(after.assets.iter().find(|a|a.id==source),d.assets.iter().find(|a|a.id==source));
    assert_eq!(after.assets.len(),d.assets.len()+1);
    let mut normalized=after.clone();normalized.assets.pop();normalized.required_features=d.required_features.clone();*normalized.composition_mut().layers.iter_mut().find(|l|l.id==layer).unwrap()=old.clone();assert_eq!(normalized,d);
    let capture=aetherflow_headless::profile_capture::begin();let actual=grazing_save_draw(&after,t,root,"edge-local-actual-hybrid");let report=capture.finish_report();
    assert!(original==storage::open(&path).unwrap());
    let changed=before.pixels.iter().zip(&actual.pixels).filter(|(a,b)|(0..3).any(|i|(a[i]-b[i]).abs()>0.004)).count();
    assert!(changed>0,"new native geometry must alter actual hybrid render; visual gate remains separate");
    println!("Actual hybrid edge relief RGB changes {changed}; counters {:?}",report.counters);
    let c=aetherflow_headless::profile_capture::begin();let _preview=render::at_time_gpu_preview_cancelable(&after,t,1,&||false).unwrap().readback_image().unwrap();let preview_report=c.finish_report();
    println!("Actual Preview cap counters {:?}",preview_report.counters);
    let preview_count=preview_report.counters.iter().find(|v|v.label=="3D closed relief authored faces").unwrap().sum;
    let final_count=report.counters.iter().find(|v|v.label=="3D closed relief authored faces").unwrap().sum;
    assert!(preview_count<final_count&&final_count<=4*8192);
    // Motion uses lowest bounded tier while a parked Preview still honors
    // the authored Preview level; final re-render remains exact.
    let mut motion=after.clone();aetherflow_headless::scene_render_settings::request_closed_relief_motion(&mut motion);
    let m=aetherflow_headless::profile_capture::begin();let _=render::at_time_gpu_preview_cancelable(&motion,t,4,&||false).unwrap().readback_image().unwrap();let motion_report=m.finish_report();
    let motion_count=motion_report.counters.iter().find(|v|v.label=="3D closed relief motion faces").unwrap().sum;
    assert!(motion_count<preview_count);println!("Actual hybrid authored relief faces: motion {motion_count}, Preview {preview_count}, Final {final_count}");
    assert_eq!(render::at_time_gpu_cancelable(&after,t,&||false).unwrap().readback_image().unwrap().pixels,actual.pixels);

    // Actual R48 native viewport marker, not an externally plotted wireframe.
    for (name,doc) in [("edge-local-legacy-wire",d.clone()),("edge-local-actual-wire",after.clone())] {
        let mut w=doc.clone();aetherflow_headless::scene_render_settings::request_wireframe_viewport(&mut w,0.8);
        let render_preview=|doc:&Document|render::at_time_gpu_preview_cancelable(doc,t,1,&||false).unwrap().readback_image().unwrap();
        let plain=render_preview(&doc);let wire=render_preview(&w);
        assert!(plain.pixels.iter().zip(&wire.pixels).any(|(a,b)|a[..3]!=b[..3]));
        assert!(plain.pixels.iter().zip(&wire.pixels).all(|(a,b)|a[3]==b[3]));
        std::fs::write(root.join(format!("{name}.png")),render::png_bytes(&wire).unwrap()).unwrap();
    }
    let reverted=grazing_edit_native(after,root,"edge-local-disable",json!({"kind":"editRoundedEdgeRelief","layer":layer,"assetId":"edge-local-artist-revert","enabled":false}));
    assert_eq!(grazing_save_draw(&reverted,t,root,"edge-local-reverted").pixels,before.pixels);
}


#[test]
#[ignore="requires isolated native R49 registered terraced artist .24/.36 AFP+Media and actual GPU"]
fn scoped_edge_relief_terraced_final_quality_actual(){
    let ids=["com.aetherflow.builtin.gradient","com.aetherflow.builtin.turbulence-noise","com.aetherflow.builtin.voronoi-noise","studio.aetherflow.levels","studio.aetherflow.invert"];
    let registry=gpu_test_support::GpuRegistry::new(&ids);registry.enable(&ids);
    for (env,label) in [("AF_TERRACE_FINAL_SOURCE_24","terrace-24"),("AF_TERRACE_FINAL_SOURCE_36","terrace-36")] {
        if std::env::var("AF_TERRACE_ONLY").is_ok_and(|v|v!=label){continue}
        let path=PathBuf::from(std::env::var_os(env).expect("isolated exact terraced native project"));
        let root=path.parent().unwrap();let d=storage::open(&path).unwrap();let raw=d.serialize().unwrap();
        let layer=d.composition().layers.iter().find(|l|l.id=="h-stone-0-2").unwrap();
        let asset=d.assets.iter().find(|a|Some(&a.id)==layer.source.as_ref()).unwrap();
        let Some(aetherflow_headless::geometry::Geometry::Solid(s))=aetherflow_headless::geometry::recipe(asset) else{panic!("expected native rounded source")};
        assert!(s.edge_relief&&s.fine_relief&&s.linear_levels==Some([1,2]));
        let t=Time::new(143,24).unwrap();
        let c=aetherflow_headless::profile_capture::begin();
        let actual=grazing_save_draw(&d,t,root,&format!("{label}-certified-Final"));
        let report=c.finish_report();println!("Terraced actual native repaired profile counters {:?}",report.counters);
        assert!(report.counters.iter().any(|v|v.label=="3D closed relief authored faces"&&v.max<=8192&&v.sum>0));
        // Native wireframe is preview-only. Use the same native Properties
        // source edit to set preview=final=2 on a disposable copy, so the
        // visible wireframe reflects the repaired Final topology.
        let mut p=asset.primitive.clone().unwrap();
        let Some(aetherflow_headless::geometry::Geometry::Solid(s))=&mut p.geometry else{panic!()};
        s.linear_levels=Some([2,2]);
        let mut wire=aetherflow_headless::primitives::edit_source(&d,&asset.id,asset.name.clone(),p).unwrap();
        aetherflow_headless::scene_render_settings::request_wireframe_viewport(&mut wire,0.8);
        let w=render::at_time_gpu_preview_cancelable(&wire,t,1,&||false).unwrap().readback_image().unwrap();
        std::fs::write(root.join(format!("{label}-native-wire-final-density.png")),render::png_bytes(&w).unwrap()).unwrap();
        // The actual artist layer uses a reusable named graph material,
        // not an unshared mesh material. Re-author the same *typed*
        // graph recipe at zero Height under a fresh material identity.
        let recipe_env=if label=="terrace-24"{"AF_TERRACE_BEAUTY_RECIPE_24"}else{"AF_TERRACE_BEAUTY_RECIPE_36"};
        let authored:Value=serde_json::from_slice(&std::fs::read(std::env::var_os(recipe_env).expect("copied exact authored graphMaterial recipe")).unwrap()).unwrap();
        let mut zero_op=authored.as_array().unwrap()[0].clone();
        assert_eq!(zero_op["kind"],"graphMaterial");assert_eq!(zero_op["settings"]["layers"],json!(["h-stone-0-2"]));
        zero_op["settings"]["materialId"]=json!(format!("{label}-repaired-beauty-zero"));
        zero_op["settings"]["name"]=json!("Matched native beauty, zero Height");
        zero_op["settings"]["displacement"]=json!(0.);
        let zero=grazing_edit_native(d.clone(),root,&format!("{label}-native-zero-height"),zero_op);
        let z=grazing_save_draw(&zero,t,root,&format!("{label}-native-zero-Final"));
        let changed=actual.pixels.iter().zip(&z.pixels).filter(|(a,b)|(0..3).any(|i|(a[i]-b[i]).abs()>0.004)).count();
        println!("Actual terraced {label} Final changes vs zero Height: {changed}");assert!(changed>0);
        // Same actual authored independent image Height, exact existing
        // camera, lights and geometry, but neutral clay with no normal map.
        // This mirrors the earlier real artist diagnostic via native MCP.
        let amount=if label=="terrace-24"{0.24}else{0.36};
        let mut operations=vec![json!({"kind":"property","layer":"solid-3","property":"visible","value":false})];
        for i in 1..=7{operations.push(json!({"kind":"property","layer":format!("h-bar-{i}"),"property":"visible","value":false}));}
        operations.push(json!({"kind":"property","layer":"h-transverse","property":"visible","value":false}));
        operations.push(json!({"kind":"light","lightKind":"directional"}));
        let lit=grazing_edit_native(d.clone(),root,&format!("{label}-native-clay-light"),json!({"kind":"batch","operations":operations}));
        let lamp=lit.composition().layers.iter().find(|l|l.light.is_some()&&!d.composition().layers.iter().any(|o|o.id==l.id)).unwrap().id.clone();
        let lit=grazing_edit_native(lit,root,&format!("{label}-native-clay-key"),json!({"kind":"batch","operations":[
            {"kind":"transform3d","layer":lamp,"position":[1450,-120,970],"rotation":[7.,62.,0.],"scale":[1.,1.,1.]},
            {"kind":"lightSettings","layer":lamp,"settings":{"color":[1.,1.,1.],"intensity":1.8,"shadows":true}}
        ]}));
        let clay_op=|name:&str,amount:f64|json!({"kind":"graphMaterial","settings":{
            "materialId":name,"name":"Neutral clay, same terraced image Height","layers":["h-stone-0-2"],"resolution":[640,640],
            "color":[0.62,0.62,0.62],"roughness":1.0,"metallic":0.,"ior":1.0,"projection":"triplanar",
            "channels":[{"role":"albedo","source":{"kind":"pattern","pattern":{"kind":"gradient","start":[0.,0.],"end":[1.,1.],"low":0.75,"high":0.75}}},
                {"role":"height","source":{"kind":"asset","assetId":"import-aacced8e-5688-4e9e-965f-cebe62caafb0"}}],
            "displacement":amount
        }});
        let clay=grazing_edit_native(lit.clone(),root,&format!("{label}-native-clay"),clay_op(&format!("{label}-repaired-native-clay"),amount));
        let c=grazing_save_draw(&clay,t,root,&format!("{label}-native-clay-Final"));
        let clay_zero=grazing_edit_native(lit,root,&format!("{label}-native-clay-zero"),clay_op(&format!("{label}-repaired-native-clay-zero"),0.));
        let cz=grazing_save_draw(&clay_zero,t,root,&format!("{label}-native-clay-zero-Final"));
        let no_shadow=grazing_edit_native(clay,root,&format!("{label}-native-clay-no-shadow"),json!({"kind":"lightSettings","layer":lamp,"settings":{"shadows":false}}));
        let ns=grazing_save_draw(&no_shadow,t,root,&format!("{label}-native-clay-no-shadow-Final"));
        let shadow_changed=c.pixels.iter().zip(&ns.pixels).filter(|(a,b)|(0..3).any(|i|(a[i]-b[i]).abs()>0.004)).count();
        assert!(shadow_changed>0);println!("Actual terraced {label} clay shadow differences {shadow_changed}");

        let clay_changed=c.pixels.iter().zip(&cz.pixels).filter(|(a,b)|(0..3).any(|i|(a[i]-b[i]).abs()>0.004)).count();
        println!("Actual native terraced clay {label} Final geometry changes {clay_changed}");assert!(clay_changed>0);
        let parked=render::at_time_gpu_cancelable(&d,t,&||false).unwrap().readback_image().unwrap();assert_eq!(parked.pixels,actual.pixels);
        assert_eq!(storage::open(&path).unwrap().serialize().unwrap(),raw);
    }
}
#[test]
#[ignore="requires actual native GPU; authored bevel relief, shadow, alpha, adaptive, reopen"]
fn scoped_closed_bevel_relief_actual_profile_geometry() {
    let scratch=Scratch::new();
    let root=std::env::var_os("AF_BEVEL_PROOFS").map(PathBuf::from).unwrap_or_else(||scratch.root.join("bevel"));
    std::fs::create_dir_all(&root).unwrap();
    let managed=root.join("Media");std::fs::create_dir_all(&managed).unwrap();
    let height=root.join("bevel-height.png");
    image::GrayImage::from_fn(256,256,|x,y|image::Luma([((0.52+0.41*(x as f64*0.043).sin()*(y as f64*0.035).cos())*255.).round() as u8])).save(&height).unwrap();
    let mut d=editor::blank();{let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=480;c.height=320;}
    d.assets.push(aetherflow_headless::media::import(&height,&managed,"bevel-height".into()).unwrap());
    for f in ["project-items.v1","media-sources.v1"]{editor::feature(&mut d,f);}
    let mut d=native_beveled_relief_asset(d,&root,"beveled",[210.,145.],60.,22.,[240.,160.,0.],[24.,43.,-12.]);
    let t=Time::new(0,1).unwrap();
    let surface=lighting::Surface{model:lighting::Model::MetallicRoughness,color:[0.65,0.55,0.42],roughness:0.7,smooth:true,..Default::default()};
    lighting::set(&mut d,"beveled",surface,lighting::Light{ambient:0.12,intensity:1.,direction:[0.8,0.2,0.6],..Default::default()}).unwrap();
    let original=grazing_save_draw(&d,t,&root,"beveled-flat");
    let displaced=grazing_edit_native(d.clone(),&root,"beveled-relief",json!({"kind":"surfaceSettings","layer":"beveled","settings":{"heightSource":{"kind":"image","assetId":"bevel-height"},"displacement":0.16,"displacementDirection":"closedSurfaceNormal"}}));
    assert!(displaced.required_features.iter().any(|f|f=="beveled-normal-displacement.v1"));
    let actual=grazing_save_draw(&displaced,t,&root,"beveled-relief");
    assert_closed_native_alpha(&actual);
    let rgb=original.pixels.iter().zip(&actual.pixels).filter(|(a,b)|a[3]>0.99&&b[3]>0.99&&(0..3).any(|i|(a[i]-b[i]).abs()>0.02)).count();
    let contour=original.pixels.iter().zip(&actual.pixels).filter(|(a,b)|(a[3]-b[3]).abs()>0.5).count();
    let subtle=original.pixels.iter().zip(&actual.pixels).filter(|(a,b)|a[3]>0.99&&b[3]>0.99&&(0..3).any(|i|(a[i]-b[i]).abs()>0.005)).count();
    // Numeric-height material channel correction removes the false
    // extreme brightness. Keep strict real visible shading witnesses.
    println!("Native beveled solid actual relief: {rgb} strong, {subtle} subtle RGB; {contour} hard-hull silhouette");
    assert!(rgb>100&&subtle>1000);
    // Correct witness: at grazing incidence interior relief is projected
    // beyond the pinned hard hull. Ordinary oblique hard-edge silhouette
    // is intentionally unchanged, not evidence against true displacement.
    let mut side=displaced.clone();let mut side_base=d.clone();
    for doc in [&mut side,&mut side_base]{doc.composition_mut().layers.iter_mut().find(|l|l.id=="beveled").unwrap().object_transform.as_mut().unwrap().rotation=[90.,0.,0.];}
    let side=grazing_save_draw(&side,t,&root,"beveled-relief-grazing");let side_base=grazing_save_draw(&side_base,t,&root,"beveled-flat-grazing");
    let silhouette=side.pixels.iter().zip(&side_base.pixels).filter(|(a,b)|(a[3]-b[3]).abs()>0.5).count();
    println!("Native true grazing silhouette changes {silhouette}");assert!(silhouette>5);
    let raw=render::at_time_gpu_cancelable(&displaced,t,&||false).unwrap().readback_image().unwrap();assert_eq!(raw.pixels,actual.pixels);
    let zero=grazing_edit_native(displaced.clone(),&root,"beveled-zero",json!({"kind":"surfaceSettings","layer":"beveled","settings":{"displacement":0.}}));
    assert_eq!(grazing_save_draw(&zero,t,&root,"beveled-zero").pixels,original.pixels);
    let mut motion=displaced.clone();render::request_cpu_projected_preview(&mut motion);
    aetherflow_headless::scene_render_settings::request_closed_relief_motion(&mut motion);
    let capture=aetherflow_headless::profile_capture::begin();
    let p=render::at_time_gpu_preview_cancelable(&motion,t,4,&||false).unwrap().readback_image().unwrap();
    let report=capture.finish_report();assert!(report.counters.iter().any(|v|v.label=="3D world faces / visible"&&v.sum==448));
    aetherflow_headless::scene_render_settings::request_layout_viewport(&mut motion);
    let g=render::at_time_gpu_preview_cancelable(&motion,t,4,&||false).unwrap().readback_image().unwrap();
    assert!(p.pixels.iter().zip(g.pixels).all(|(a,b)|a[3]==b[3]));
    assert_eq!(render::at_time_gpu_cancelable(&displaced,t,&||false).unwrap().readback_image().unwrap().pixels,actual.pixels);
    let (mut sh,receiver)=primitives::add(&displaced,"cube").unwrap();
    let layer=sh.composition_mut().layers.iter_mut().find(|l|l.id==receiver).unwrap();
    let tr=layer.object_transform.as_mut().unwrap();tr.position=[240.,160.,-105.];tr.rotation=[0.;3];tr.scale=[2.3,1.8,0.01];
    lighting::set(&mut sh,&receiver,lighting::Surface{model:lighting::Model::MetallicRoughness,color:[0.72;3],roughness:0.85,..Default::default()},lighting::Light{ambient:0.,intensity:0.,..Default::default()}).unwrap();
    let (mut sh,lid)=scene_lights::create(&sh,scene_lights::Kind::Point).unwrap();
    let l=sh.composition_mut().layers.iter_mut().find(|l|l.id==lid).unwrap();l.object_transform.as_mut().unwrap().position=[90.,110.,160.];
    let ls=l.light.as_mut().unwrap();ls.distance=460.;ls.intensity=1.;ls.shadows=true;
    let shadow=grazing_save_draw(&sh,t,&root,"beveled-receiver-relief");
    let mut flat=sh.clone();let mut s=lighting::surface(&flat,"beveled").unwrap();s.maps.displacement=0.;let light=lighting::light(&flat);
    lighting::set(&mut flat,"beveled",s,light).unwrap();
    let base=grazing_save_draw(&flat,t,&root,"beveled-receiver-flat");
    let changed=shadow.pixels.iter().zip(&base.pixels).enumerate().filter(|(i,(a,b))|actual.pixels[*i][3]<0.01&&original.pixels[*i][3]<0.01&&(a[0]-b[0]).abs()>0.002).count();
    println!("Native bevel true external shadow delta: {changed}");assert!(changed>5);
    sh.composition_mut().layers.iter_mut().find(|l|l.id==lid).unwrap().light.as_mut().unwrap().shadows=false;
    let lit=grazing_save_draw(&sh,t,&root,"beveled-receiver-no-shadow");
    assert!(lit.pixels.iter().zip(&shadow.pixels).enumerate().filter(|(i,(a,b))|actual.pixels[*i][3]<0.01&&a[0]>b[0]+0.005).count()>20);
}

#[test]
#[ignore="actual offscreen native beveled target in reflection rays"]
fn scoped_closed_bevel_relief_offscreen_reflection(){
    let scratch=Scratch::new();let root=std::env::var_os("AF_BEVEL_PROOFS").map(PathBuf::from).unwrap_or_else(||scratch.root.join("bevel-reflect"));
    std::fs::create_dir_all(&root).unwrap();let managed=root.join("ReflectionMedia");std::fs::create_dir_all(&managed).unwrap();
    let path=root.join("beveled-reflect-height.png");
    image::GrayImage::from_fn(128,128,|x,y|image::Luma([if (x/17+y/13)%2==0{255}else{160}])).save(&path).unwrap();
    let mut d=editor::blank();{let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=256;c.height=144;}
    d.assets.push(aetherflow_headless::media::import(&path,&managed,"bevel-reflection-height".into()).unwrap());
    for f in ["project-items.v1","media-sources.v1","render-engine-properties.v1"]{editor::feature(&mut d,f);}
    let d=native_beveled_relief_asset(d,&root,"beveled-target",[84.,64.],60.,16.,[305.,72.,200.],[0.,90.,0.]);
    let (mut d,mirror)=primitives::add(&d,"cube").unwrap();
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==mirror).unwrap();let tr=l.object_transform.as_mut().unwrap();tr.position=[128.,72.,0.];tr.scale=[3.,3.,0.01];
    let light=lighting::Light{ambient:0.55,intensity:0.,..Default::default()};
    lighting::set(&mut d,&mirror,lighting::Surface{enabled:true,color:[0.9;3],model:lighting::Model::MetallicRoughness,metallic:1.,roughness:0.04,..Default::default()},light.clone()).unwrap();
    lighting::set(&mut d,"beveled-target",lighting::Surface{enabled:true,color:[0.82,0.12,0.04],model:lighting::Model::MetallicRoughness,roughness:0.8,emission:0.4,..Default::default()},light).unwrap();
    {let q=&mut d.composition_mut().render_engine;q.preview.environment_reflections=false;q.final_render.environment_reflections=false;q.final_render.direct_shadows=false;q.final_render.direct_lights=false;}
    let t=Time::new(0,1).unwrap();let off=grazing_save_draw(&d,t,&root,"beveled-reflection-off");
    d.composition_mut().render_engine.final_render.scene_reflections=true;
    let before=grazing_save_draw(&d,t,&root,"beveled-reflection-flat");
    let mut actual=grazing_edit_native(d,&root,"beveled-reflection-relief",json!({"kind":"surfaceSettings","layer":"beveled-target","settings":{"heightSource":{"kind":"image","assetId":"bevel-reflection-height"},"displacement":0.12,"displacementDirection":"closedSurfaceNormal"}}));
    let cap=aetherflow_headless::profile_capture::begin();
    let after=grazing_save_draw(&actual,t,&root,"beveled-reflection-relief");let p=cap.finish_report();
    assert!(p.counters.iter().any(|c|c.label=="3D reflection and refraction faces"&&c.sum>=7180));
    let red=|p:&[f32;4]|p[0]-p[1]>0.07&&p[0]-p[2]>0.07;
    assert!(before.pixels.iter().filter(|p|red(p)).count()>50&&after.pixels.iter().filter(|p|red(p)).count()>50);
    let changed=before.pixels.iter().zip(&after.pixels).filter(|(a,b)|red(a)!=red(b)).count();println!("Actual offscreen bevel relief secondary hard-hull silhouette changes {changed}");
    // Displaced cap/side interior is directly reflected even when
    // hard perimeter edge remains pinned. Height is the sole authored
    // difference: no color, normal, roughness or emission maps changed.
    let rgb=before.pixels.iter().zip(&after.pixels).filter(|(a,b)|(0..3).any(|i|(a[i]-b[i]).abs()>0.004)).count();
    println!("Actual secondary geometric-radiance changed pixels {rgb}");assert!(rgb>20);
    assert!(off.pixels.iter().all(|p|!red(p)));
    actual.composition_mut().render_engine.final_render.scene_reflections=false;
    assert_eq!(grazing_save_draw(&actual,t,&root,"beveled-reflection-disabled").pixels,off.pixels);
}

#[test]
#[ignore="native GPU: coupled stone material and real welded geometry, cache, shadow and reflection"]
fn scoped_object_field_bevel_relief_geometry_shadow_reflection_and_adaptive_cache(){
    use aetherflow_headless::{object_field::Field,profile_capture,scene_render_settings};
    let scratch=Scratch::new();
    let root=std::env::var_os("AF_BEVEL_FIELD_PROOFS").map(PathBuf::from).unwrap_or_else(||scratch.root.join("stone"));
    std::fs::create_dir_all(&root).unwrap();
    let mut d=editor::blank();{let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=480;c.height=320;}
    let id="field-bevel".to_string();
    let mut d=native_beveled_relief_asset(d,&root,&id,[210.,145.],60.,22.,[240.,160.,0.],[24.,43.,-12.]);
    let light=lighting::Light{ambient:0.11,intensity:1.,direction:[0.8,0.2,0.6],..Default::default()};
    lighting::set(&mut d,&id,lighting::Surface{model:lighting::Model::MetallicRoughness,color:[0.42,0.32,0.24],roughness:0.65,smooth:true,..Default::default()},light.clone()).unwrap();
    let t=Time::new(0,1).unwrap();
    let field=Field{seed:19,frequency:3.,color_contrast:0.65,roughness_contrast:0.25,bump:1.,displacement:16.};
    let op=|field_value:Field|json!({"kind":"surfaceSettings","layer":id,"settings":{"objectField":{"kind":"set","field":field_value}}});
    let relief=grazing_edit_native(d.clone(),&root,"Stone - material and geometry",op(field));
    assert_eq!(d.assets,relief.assets);assert_eq!(d.composition().layers,relief.composition().layers);
    let s=lighting::surface(&relief,&id).unwrap();
    assert_eq!(s.object_field,Some(field));assert!(s.maps.is_empty()&&s.texture.is_none());
    assert!(relief.required_features.iter().any(|f|f=="closed-normal-displacement.v1"));
    assert!(relief.required_features.iter().any(|f|f=="beveled-normal-displacement.v1"));
    let material_only=grazing_edit_native(relief.clone(),&root,"Stone - material only",op(Field{displacement:0.,..field}));
    let im=grazing_save_draw(&relief,t,&root,"Stone full relief");
    let flat=grazing_save_draw(&material_only,t,&root,"Stone material only");
    assert_closed_native_alpha(&im);
    let changed=im.pixels.iter().zip(&flat.pixels).filter(|(a,b)|(a[3]-b[3]).abs()>0.5).count();
    println!("Object field real silhouette pixels changed {changed}");
    let mut grazing=relief.clone();let mut grazing_flat=material_only.clone();
    for doc in [&mut grazing,&mut grazing_flat]{doc.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap().rotation=[90.,0.,0.];}
    let side=grazing_save_draw(&grazing,t,&root,"Field relief grazing");let base=grazing_save_draw(&grazing_flat,t,&root,"Field flat grazing");
    let changed=side.pixels.iter().zip(&base.pixels).filter(|(a,b)|(a[3]-b[3]).abs()>0.5).count();
    println!("Actual object field bevel grazing silhouette changed {changed}");assert!(changed>10);
    let cleared=grazing_edit_native(material_only.clone(),&root,"Stone clear field",json!({"kind":"surfaceSettings","layer":id,"settings":{"objectField":{"kind":"clear"}}}));
    assert_eq!(grazing_save_draw(&cleared,t,&root,"Stone cleared").pixels,grazing_save_draw(&d,t,&root,"Stone baseline").pixels);
    let draw=|d:&Document,q:u32|{
        let cap=profile_capture::begin();gpu_scene::take_used();
        let im=render::at_time_gpu_preview_cancelable(d,t,q,&||false).unwrap().readback_image().unwrap();assert!(gpu_scene::take_used());
        (im,cap.finish_report())
    };
    let count=|p:&profile_capture::CaptureReport,name:&str|p.counters.iter().find(|c|c.label==name).map(|c|c.sum).unwrap_or(0);
    let (a,_)=draw(&relief,1);let (b,p)=draw(&relief,1);assert_eq!(a.pixels,b.pixels);
    assert!(count(&p,"3D object-field world relief cache hit")>0);
    assert_eq!(count(&p,"3D object-field unique height sampled"),0);
    let mut moved=relief.clone();moved.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap().rotation[1]+=18.;
    let (b,p)=draw(&moved,1);assert_ne!(a.pixels,b.pixels);
    assert!(count(&p,"3D object-field local sample cache hit")>0);assert_eq!(count(&p,"3D object-field unique height sampled"),0);
    let mut shade=relief.clone();let mut surf=lighting::surface(&shade,&id).unwrap();surf.object_field.as_mut().unwrap().color_contrast=0.;
    let light=lighting::light(&shade);lighting::set(&mut shade,&id,surf,light.clone()).unwrap();
    let (shade_image,p)=draw(&shade,1);assert_ne!(shade_image.pixels,a.pixels);
    assert!(shade_image.pixels.iter().zip(&a.pixels).all(|(a,b)|a[3]==b[3]));
    assert!(count(&p,"3D object-field world relief cache hit")>0);
    let mut seeded=relief.clone();let mut surf=lighting::surface(&seeded,&id).unwrap();surf.object_field.as_mut().unwrap().seed+=1;
    lighting::set(&mut seeded,&id,surf,light).unwrap();
    let (seeded_image,p)=draw(&seeded,1);assert!(count(&p,"3D object-field unique height sampled")>0);assert_ne!(a.pixels,seeded_image.pixels);
    assert_eq!(draw(&relief,1).0.pixels,a.pixels);
    let mut motion=relief.clone();render::request_cpu_projected_preview(&mut motion);scene_render_settings::request_closed_relief_motion(&mut motion);
    let (proxy,p)=draw(&motion,4);assert_eq!(count(&p,"3D world faces / visible"),448);
    scene_render_settings::request_layout_viewport(&mut motion);
    let (gray,p)=draw(&motion,4);assert_eq!(count(&p,"3D world faces / visible"),448);
    assert!(proxy.pixels.iter().zip(&gray.pixels).all(|(a,b)|a[3]==b[3]));
    let (parked,p)=draw(&relief,1);assert_eq!(count(&p,"3D world faces / visible"),7168);assert_eq!(a.pixels,parked.pixels);
    // Same actual receiver, light and field, only geometric amount differs.
    let (mut sh,rid)=primitives::add(&relief,"cube").unwrap();
    let l=sh.composition_mut().layers.iter_mut().find(|l|l.id==rid).unwrap();
    let tr=l.object_transform.as_mut().unwrap();tr.position=[240.,160.,-105.];tr.scale=[2.3,1.8,0.01];
    lighting::set(&mut sh,&rid,lighting::Surface{model:lighting::Model::MetallicRoughness,color:[0.72;3],roughness:0.85,..Default::default()},lighting::Light{ambient:0.,intensity:0.,..Default::default()}).unwrap();
    let (mut sh,lid)=scene_lights::create(&sh,scene_lights::Kind::Point).unwrap();
    let l=sh.composition_mut().layers.iter_mut().find(|l|l.id==lid).unwrap();l.object_transform.as_mut().unwrap().position=[300.,120.,260.];
    let ls=l.light.as_mut().unwrap();ls.distance=460.;ls.intensity=1.;ls.shadows=true;
    let shadow=grazing_save_draw(&sh,t,&root,"Stone real receiver shadow");
    let mut sh_flat=sh.clone();let mut surf=lighting::surface(&sh_flat,&id).unwrap();surf.object_field.as_mut().unwrap().displacement=0.;
    let light=lighting::light(&sh_flat);lighting::set(&mut sh_flat,&id,surf,light).unwrap();
    let zero=grazing_save_draw(&sh_flat,t,&root,"Stone flat receiver shadow");
    let changed=shadow.pixels.iter().zip(&zero.pixels).enumerate().filter(|(i,(a,b))|im.pixels[*i][3]<0.01&&flat.pixels[*i][3]<0.01&&(a[0]-b[0]).abs()>0.002).count();
    println!("Object field displaced external receiver pixels changed {changed}");
    assert!(changed>5,"actual external receiver pixels changed by geometry: {changed}");
    sh.composition_mut().layers.iter_mut().find(|l|l.id==lid).unwrap().light.as_mut().unwrap().shadows=false;
    let no_shadow=grazing_save_draw(&sh,t,&root,"Stone receiver shadow disabled");
    let shadow_pixels=shadow.pixels.iter().zip(&no_shadow.pixels).enumerate().filter(|(i,(a,b))|im.pixels[*i][3]<0.01&&b[0]-a[0]>0.005).count();
    println!("Object field actual external receiver shadow pixels {shadow_pixels}");
    assert!(shadow_pixels>20);

    // Offscreen native reflection proof: only geometry amount changes,
    // color/roughness/bump contrasts disabled.
    let mut d=editor::blank();{let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=256;c.height=144;}
    let target="field-target".to_string();
    let d=native_beveled_relief_asset(d,&root,&target,[84.,64.],60.,16.,[305.,72.,200.],[0.,90.,0.]);
    let (mut d,mirror)=primitives::add(&d,"cube").unwrap();
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==mirror).unwrap();let tr=l.object_transform.as_mut().unwrap();tr.position=[128.,72.,0.];tr.rotation=[0.;3];tr.scale=[3.,3.,0.01];
    let light=lighting::Light{ambient:0.9,intensity:0.,..Default::default()};
    lighting::set(&mut d,&mirror,lighting::Surface{enabled:true,color:[0.9;3],model:lighting::Model::MetallicRoughness,metallic:1.,roughness:0.04,..Default::default()},light.clone()).unwrap();
    let f=Field{color_contrast:0.,roughness_contrast:0.,bump:0.,displacement:0.,..field};
    lighting::set(&mut d,&target,lighting::Surface{enabled:true,color:[0.82,0.12,0.04],model:lighting::Model::MetallicRoughness,roughness:0.8,object_field:Some(f),..Default::default()},light.clone()).unwrap();
    editor::feature(&mut d,"render-engine-properties.v1");
    {let q=&mut d.composition_mut().render_engine;q.preview.environment_reflections=false;q.final_render.environment_reflections=false;q.final_render.direct_shadows=false;q.final_render.direct_lights=false;q.final_render.scene_reflections=true;}
    let before=grazing_save_draw(&d,t,&root,"Stone reflected flat geometry");
    let after_doc=grazing_edit_native(d.clone(),&root,"Stone reflected relief geometry",json!({"kind":"surfaceSettings","layer":target,"settings":{"objectField":{"kind":"set","field":Field{displacement:12.5,..f}}}}));
    let after=grazing_save_draw(&after_doc,t,&root,"Stone reflected relief geometry");
    let red=|p:&[f32;4]|p[0]-p[1]>0.07&&p[0]-p[2]>0.07;
    assert!(before.pixels.iter().filter(|p|red(p)).count()>50&&after.pixels.iter().filter(|p|red(p)).count()>50);
    let secondary=before.pixels.iter().zip(&after.pixels).filter(|(a,b)|(0..3).any(|i|(a[i]-b[i]).abs()>0.004)).count();
    println!("Actual field bevel secondary geometry-only RGB changed {secondary}");assert!(secondary>20);
    // Both analytic color/roughness/bump contrasts were disabled, so
    // the secondary change can only come from actual welded relief.
    let mut off_a=d;off_a.composition_mut().render_engine.final_render.scene_reflections=false;
    let mut off_b=after_doc;off_b.composition_mut().render_engine.final_render.scene_reflections=false;
    assert!(grazing_save_draw(&off_a,t,&root,"Stone reflection off A").pixels==grazing_save_draw(&off_b,t,&root,"Stone reflection off B").pixels);
}

#[test]
#[ignore="actual GPU/CPU merged numeric material channel proof: fourth channel Height is NOT opacity"]
fn scoped_numeric_height_channels_independent_and_no_cavity_halo(){
    let scratch=Scratch::new();let root=std::env::var_os("AF_NUMERIC_HEIGHT_PROOFS").map(PathBuf::from).unwrap_or_else(||scratch.root.join("numeric-height"));
    std::fs::create_dir_all(&root).unwrap();
    let path=root.join("zero-dark-and-light-height.png");
    image::GrayImage::from_fn(64,64,|x,_|image::Luma([match x/16{0=>0,1=>1,2=>64,_=>255}])).save(&path).unwrap();
    let mut d=editor::blank();let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=160;c.height=120;
    d.assets.push(aetherflow_headless::media::import(&path,&root.join("Media"),"height-bands".into()).unwrap());
    for f in ["project-items.v1","media-sources.v1","render-engine-properties.v1"]{editor::feature(&mut d,f);}
    let (mut d,id)=primitives::add(&d,"cube").unwrap();let l=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();let tr=l.object_transform.as_mut().unwrap();tr.position=[80.,60.,0.];tr.rotation=[0.;3];tr.scale=[0.42;3];
    let mut surf=lighting::Surface{model:lighting::Model::MetallicRoughness,color:[0.40,0.28,0.16],roughness:0.65,metallic:0.0,smooth:true,..Default::default()};
    surf.filter=aetherflow_headless::mesh_texture::Filter::Trilinear;
    lighting::set(&mut d,&id,surf,lighting::Light{ambient:1.,intensity:0.,..Default::default()}).unwrap();
    {let q=&mut d.composition_mut().render_engine.final_render;q.direct_lights=false;q.direct_shadows=false;q.geometry_ao=false;q.scene_reflections=false;q.environment_diffuse=false;q.environment_reflections=false;q.diffuse_bounce=false;}
    let d=grazing_edit_native(d,&root,"height-not-opacity",json!({"kind":"surfaceSettings","layer":id,"settings":{"heightSource":{"kind":"image","assetId":"height-bands"},"displacement":0.08,"displacementDirection":"closedSurfaceNormal"}}));
    let t=Time::new(0,1).unwrap();let im=grazing_save_draw(&d,t,&root,"height-not-opacity");
    let max=im.pixels.iter().filter(|p|p[3]>0.99).map(|p|p[0]).fold(0.,f32::max);
    let min=im.pixels.iter().enumerate().filter(|(i,p)|p[3]>0.99&&(40..120).contains(&(i%160))&&(25..95).contains(&(i/160))).map(|(_,p)|p[0]).fold(f32::INFINITY,f32::min);
    println!("Numeric Height independent of AO/material channels: native ambient red min {min}, max {max}");
    assert!(max<=0.4001&&min>0.10,"height-zero/near-zero cannot divide other channels or turn off ambient shading");
    let layers=d.composition().layer_order.iter().filter_map(|id|d.composition().layers.iter().find(|l|l.id==*id)).collect::<Vec<_>>();
    let mut cpu=vec![[0.;4];160*120];aetherflow_headless::scene3d::composite_cpu(&d,&layers,t,&mut cpu,0).unwrap();
    let cpu_max=cpu.iter().filter(|p|p[3]>0.99).map(|p|p[0]).fold(0.,f32::max);
    let cpu_min=cpu.iter().enumerate().filter(|(i,p)|p[3]>0.99&&(40..120).contains(&(i%160))&&(25..95).contains(&(i/160))).map(|(_,p)|p[0]).fold(f32::INFINITY,f32::min);
    println!("Independent CPU ambient red min {cpu_min}, max {cpu_max}");assert!(cpu_max<=0.4001&&cpu_min>0.10);
    let avg=im.pixels.iter().zip(cpu).flat_map(|(a,b)|a.iter().zip(b).map(|(x,y)|(x-y).abs() as f64)).sum::<f64>()/(160.*120.*4.);
    assert!(avg<0.003,"CPU/GPU actual corrected map delta {avg}");
}

#[test]
#[ignore="actual opaque mapped displaced stone secondary material, reflection and direct-lit GI"]
fn scoped_mapped_secondary_native_stone_reflection_and_gi(){
    let scratch=Scratch::new();let root=std::env::var_os("AF_MAPPED_SECONDARY_PROOFS").map(PathBuf::from).unwrap_or_else(||scratch.root.join("mapped-stone"));
    std::fs::create_dir_all(&root).unwrap();let media=root.join("Media");std::fs::create_dir_all(&media).unwrap();
    let mut d=editor::blank();{let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=256;c.height=144;}
    for (name,im) in [
        ("stone-base",image::RgbImage::from_fn(64,64,|x,y|image::Rgb([if (x/8+y/8)%2==0{230}else{180},48,24]))),
        ("stone-normal",image::RgbImage::from_fn(64,64,|x,_|image::Rgb([if x<32{128}else{190},128,if x<32{255}else{238}]))),
        ("stone-height",image::RgbImage::from_fn(64,64,|x,y|image::Rgb([if (x/8+y/8)%2==0{255}else{180};3]))),
        ("stone-roughness",image::RgbImage::from_fn(64,64,|x,_|image::Rgb([if x<32{126}else{210};3]))),
        ("stone-visibility",image::RgbImage::from_fn(64,64,|x,y|image::Rgb([if x%9<2||y%7<2{96}else{255};3]))),
    ]{let path=root.join(format!("{name}.png"));im.save(&path).unwrap();d.assets.push(aetherflow_headless::media::import(&path,&media,name.into()).unwrap());}
    for f in ["project-items.v1","media-sources.v1","render-engine-properties.v1"]{editor::feature(&mut d,f);}
    let d=native_beveled_relief_asset(d,&root,"mapped-stone",[84.,64.],60.,16.,[305.,72.,200.],[0.,90.,0.]);
    let (mut d,mirror)=primitives::add(&d,"cube").unwrap();
    let tr=d.composition_mut().layers.iter_mut().find(|l|l.id==mirror).unwrap().object_transform.as_mut().unwrap();tr.position=[128.,72.,0.];tr.scale=[3.,3.,0.01];
    let light=lighting::Light{ambient:0.55,intensity:0.,..Default::default()};
    lighting::set(&mut d,&mirror,lighting::Surface{color:[0.9;3],model:lighting::Model::MetallicRoughness,metallic:1.,roughness:0.08,..Default::default()},light.clone()).unwrap();
    lighting::set(&mut d,"mapped-stone",lighting::Surface{color:[1.;3],model:lighting::Model::MetallicRoughness,roughness:0.8,smooth:true,texture:Some("stone-base".into()),maps:lighting::Maps{
        normal:Some("stone-normal".into()),roughness:Some("stone-roughness".into()),occlusion:Some("stone-visibility".into()),cavity_strength:Some(0.65),
        height:Some("stone-height".into()),displacement:0.12,displacement_direction:lighting::DisplacementDirection::ClosedSurfaceNormal,..Default::default()
    },..Default::default()},light.clone()).unwrap();
    let p=&mut d.composition_mut().render_engine.final_render;p.scene_reflections=true;p.environment_reflections=false;p.environment_diffuse=false;p.direct_shadows=false;p.direct_lights=false;
    d.validate().unwrap();let t=Time::new(0,1).unwrap();
    let old=grazing_save_draw(&d,t,&root,"mapped-stone-secondary-legacy-black");
    let on=grazing_edit_native(d.clone(),&root,"mapped-stone-secondary",json!({"kind":"renderSettings","settings":{"finalRender":{"mappedSecondary":true}}}));
    assert!(!on.composition().render_engine.preview.mapped_secondary);assert!(on.composition().render_engine.final_render.mapped_secondary);
    let im=grazing_save_draw(&on,t,&root,"mapped-stone-secondary-real");
    let red=|p:&[f32;4]|p[0]-p[1]>0.02&&p[0]-p[2]>0.02;
    let n0=old.pixels.iter().filter(|p|red(p)).count();let n1=im.pixels.iter().filter(|p|red(p)).count();eprintln!("Actual offscreen mapped stone reflected red samples legacy {n0} vs corrected {n1}");
    assert!(n1>n0+40);assert!(im.pixels.iter().zip(&old.pixels).all(|(a,b)|a[3]==b[3]));
    let mut no_map=on.clone();let mut s=lighting::surface(&no_map,"mapped-stone").unwrap();s.maps.cavity_strength=Some(0.);
    lighting::set(&mut no_map,"mapped-stone",s,light.clone()).unwrap();
    let vis=grazing_save_draw(&no_map,t,&root,"mapped-stone-cavity-zero-secondary");
    assert!(vis.pixels.iter().zip(&im.pixels).any(|(a,b)|(a[0]-b[0]).abs()>0.0001));
    let mut disabled=on.clone();disabled.composition_mut().render_engine.final_render.scene_reflections=false;
    assert!(grazing_save_draw(&disabled,t,&root,"mapped-stone-reflection-disabled").pixels.iter().all(|p|!red(p)));
    // Real bounced light from the actual mapped opaque slab, no emissive or
    // arbitrary ambient surrogate: point/direct illumination and matte receiver.
    let mut gi=on.clone();let dark=lighting::Light{ambient:0.,intensity:0.,fill:None,environment:None,..Default::default()};
    let stone=lighting::surface(&gi,"mapped-stone").unwrap();lighting::set(&mut gi,"mapped-stone",stone,dark.clone()).unwrap();
    lighting::set(&mut gi,&mirror,lighting::Surface{color:[0.75;3],model:lighting::Model::MetallicRoughness,roughness:0.7,..Default::default()},dark).unwrap();
    let (mut gi,point)=scene_lights::create(&gi,scene_lights::Kind::Point).unwrap();
    let l=gi.composition_mut().layers.iter_mut().find(|l|l.id==point).unwrap();l.object_transform.as_mut().unwrap().position=[235.,72.,200.];
    let light=l.light.as_mut().unwrap();light.intensity=5.;light.distance=100.;light.shadows=true;
    let p=&mut gi.composition_mut().render_engine.final_render;p.direct_lights=true;p.direct_shadows=true;p.scene_reflections=false;p.diffuse_bounce=false;p.transport_samples=16;
    let gi_off=grazing_save_draw(&gi,t,&root,"mapped-stone-direct-only");
    gi.composition_mut().render_engine.final_render.diffuse_bounce=true;
    let gi_on=grazing_save_draw(&gi,t,&root,"mapped-stone-direct-lit-bounced-gi");
    let count=gi_on.pixels.iter().zip(&gi_off.pixels).filter(|(a,b)|a[0]>b[0]+0.002).count();
    eprintln!("Real direct-lit mapped stone diffuse GI red changes {count}");assert!(count>20);
    let mut legacy=gi.clone();legacy.composition_mut().render_engine.final_render.mapped_secondary=false;
    let black=grazing_save_draw(&legacy,t,&root,"mapped-stone-legacy-gi");
    assert!(gi_on.pixels.iter().zip(&black.pixels).filter(|(a,b)|a[0]>b[0]+0.002).count()>20);
}

#[test]
#[ignore="actual opaque mapped title text region secondary rays and independent wall contact shadow"]
fn scoped_mapped_secondary_text_regions_and_contact_shadow(){
    use aetherflow_headless::text3d;
    let scratch=Scratch::new();let root=std::env::var_os("AF_MAPPED_TEXT_PROOFS").map(PathBuf::from).unwrap_or_else(||scratch.root.join("mapped-text"));
    std::fs::create_dir_all(&root).unwrap();let (mut d,id,mirror)=super::mapped_material_fixture(&scratch);
    let media=root.join("Media");std::fs::create_dir_all(&media).unwrap();
    for(name,color)in[("front-red",[240,20,16]),("bevel-green",[20,240,20]),("side-blue",[20,30,240])]{
        let path=root.join(format!("{name}.png"));image::RgbImage::from_pixel(32,32,image::Rgb(color)).save(&path).unwrap();
        d.assets.push(aetherflow_headless::media::import(&path,&media,name.into()).unwrap());
    }
    let e=text3d::Extrusion{depth:30.,bevel:Some(text3d::Bevel{width:4.,depth:4.,segments:6,smooth:true,adaptive:false,adaptive_transition:None,controls:[[0.,0.55228475],[0.44771525,1.]]}),..Default::default()};
    d=text3d::set(&d,&id,Some(e)).unwrap();
    let t=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap();t.position=[350.,90.,185.];t.rotation=[0.,75.,0.];t.scale=[1.;3];
    let t=d.composition_mut().layers.iter_mut().find(|l|l.id==mirror).unwrap().object_transform.as_mut().unwrap();t.position=[160.,90.,0.];t.scale=[3.,3.,0.01];t.rotation=[0.;3];
    lighting::set(&mut d,&mirror,lighting::Surface{color:[0.9;3],model:lighting::Model::MetallicRoughness,metallic:1.,roughness:0.08,..Default::default()},lighting::Light{ambient:0.8,intensity:0.,fill:None,..Default::default()}).unwrap();
    let mut ops=vec![];
    for (name,region,asset) in [("mapped-front","front","front-red"),("mapped-back","back","front-red"),("mapped-bevel","bevel","bevel-green"),("mapped-side","side","side-blue")]{
        ops.push(json!({"kind":"mappedTextMaterial","material":{"id":name,"name":name,"layer":id,"region":region,"texture":asset,"color":[1,1,1],"roughness":0.65,"metallic":0.0}}));
    }
    d=grazing_edit_native(d,&root,"mapped-text-regions",json!({"kind":"batch","operations":ops}));
    editor::feature(&mut d,"render-engine-properties.v1");
    let p=&mut d.composition_mut().render_engine.final_render;p.scene_reflections=true;p.environment_reflections=false;p.environment_diffuse=false;p.direct_lights=false;p.direct_shadows=false;
    let t=Time::new(0,1).unwrap();let old=grazing_save_draw(&d,t,&root,"mapped-text-secondary-off");
    let on=grazing_edit_native(d.clone(),&root,"mapped-text-secondary-enabled",json!({"kind":"renderSettings","settings":{"finalRender":{"mappedSecondary":true}}}));
    let yes=grazing_save_draw(&on,t,&root,"mapped-text-secondary-on");
    let change=old.pixels.iter().zip(&yes.pixels).filter(|(a,b)|a[..3].iter().zip(&b[..3]).any(|(a,b)|(a-b).abs()>0.005)).count();
    let r=|p:&[f32;4]|p[0]>p[1]+0.01&&p[0]>p[2]+0.01;
    let g=|p:&[f32;4]|p[1]>p[0]+0.01&&p[1]>p[2]+0.01;
    let b=|p:&[f32;4]|p[2]>p[0]+0.01&&p[2]>p[1]+0.01;
    eprintln!("Mapped text native secondary changed {change}, region samples red {} green {} blue {}",yes.pixels.iter().filter(|p|r(p)).count(),yes.pixels.iter().filter(|p|g(p)).count(),yes.pixels.iter().filter(|p|b(p)).count());
    assert!(change>20);assert!(yes.pixels.iter().zip(&old.pixels).all(|(a,b)|a[3]==b[3]));
    let mut off=on.clone();off.composition_mut().render_engine.final_render.scene_reflections=false;
    let no=grazing_save_draw(&off,t,&root,"mapped-text-reflection-disabled");
    assert!(yes.pixels.iter().zip(&no.pixels).filter(|(a,b)|a[..3].iter().zip(&b[..3]).any(|(a,b)|(a-b).abs()>0.005)).count()>20);

    // Same text genuinely casts onto an independent matte wall. Fix all
    // materials and lights; change only mapped secondary admission.
    let mut shadow=on;
    let t0=shadow.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap();t0.position=[160.,90.,45.];t0.rotation=[0.;3];t0.scale=[0.8;3];
    lighting::set(&mut shadow,&mirror,lighting::Surface{color:[0.7;3],model:lighting::Model::MetallicRoughness,roughness:0.75,..Default::default()},lighting::Light{ambient:0.1,intensity:0.,fill:None,..Default::default()}).unwrap();
    let (mut shadow,key)=scene_lights::create(&shadow,scene_lights::Kind::Directional).unwrap();
    let l=shadow.composition_mut().layers.iter_mut().find(|l|l.id==key).unwrap();l.light.as_mut().unwrap().intensity=2.;l.light.as_mut().unwrap().shadows=true;l.object_transform.as_mut().unwrap().rotation=[0.,35.,0.];
    let p=&mut shadow.composition_mut().render_engine.final_render;p.scene_reflections=false;p.direct_lights=true;p.direct_shadows=true;
    let mut legacy=shadow.clone();legacy.composition_mut().render_engine.final_render.mapped_secondary=false;
    let before=grazing_save_draw(&legacy,t,&root,"mapped-text-shadow-legacy");
    let after=grazing_save_draw(&shadow,t,&root,"mapped-text-real-wall-shadow");
    let wall=before.pixels.iter().zip(&after.pixels).filter(|(a,b)|(a[0]-a[1]).abs()<0.005&&(a[1]-a[2]).abs()<0.005&&a[0]>b[0]+0.025).count();
    eprintln!("Actual independent gray wall pixels darkened by opaque mapped text {wall}");assert!(wall>20);
    shadow.composition_mut().render_engine.final_render.direct_shadows=false;
    let disabled=grazing_save_draw(&shadow,t,&root,"mapped-text-wall-shadow-off");
    assert_eq!(disabled.pixels,before.pixels);
    // Alpha-bearing texture is not admitted as opaque text geometry.
    let path=root.join("alpha-clear.png");image::RgbaImage::from_pixel(8,8,image::Rgba([240,20,16,120])).save(&path).unwrap();
    shadow.assets.push(aetherflow_headless::media::import(&path,&media,"transparent-text-map".into()).unwrap());
    let mut mat=text3d::materials::list(&shadow)["mapped-front"].clone();mat.surface.texture=Some("transparent-text-map".into());
    shadow=text3d::materials::set(&shadow,"mapped-front",Some(mat)).unwrap();
    shadow.composition_mut().render_engine.final_render.direct_shadows=true;
    let a=grazing_save_draw(&shadow,t,&root,"mapped-text-transparent-reject");
    shadow.composition_mut().render_engine.final_render.mapped_secondary=false;
    let b=grazing_save_draw(&shadow,t,&root,"mapped-text-transparent-legacy");
    assert_eq!(a.pixels,b.pixels);
}


#[test]
#[ignore="real native region UV data maps, scope, reflected/direct lighting and undo"]
fn scoped_mapped_text_numeric_regions_primary_secondary_and_undo(){
    use aetherflow_headless::text3d;
    let scratch=Scratch::new();let root=std::env::var_os("AF_TEXT_NUMERIC_PROOFS").map(PathBuf::from).unwrap_or_else(||scratch.root.join("text-numeric"));
    std::fs::create_dir_all(&root).unwrap();let (mut d,id,mirror)=super::mapped_material_fixture(&scratch);
    let media=root.join("Media");std::fs::create_dir_all(&media).unwrap();
    // Preserve the actual native test source files in the portable proof folder.
    for a in &mut d.assets {if let Some(path)=&a.path{let path=std::path::Path::new(path);let dest=media.join(path.file_name().unwrap());std::fs::copy(path,&dest).unwrap();a.path=Some(dest.to_string_lossy().into_owned());}}
    // Independent raw synthetic numeric witnesses: no color-channel reinterpretation.
    for (name,a,b) in [("text-base",[180u8,138,100],[180,138,100]),("text-normal",[218,128,218],[37,128,218]),("text-rough",[38;3],[205;3]),("text-metal",[10;3],[220;3]),("text-cavity",[55;3],[255;3])]{
        let path=root.join(format!("{name}.png"));image::ImageBuffer::from_fn(32,32,|x,y|image::Rgb(if (x/4+y/4)%2==0{a}else{b})).save(&path).unwrap();
        d.assets.push(aetherflow_headless::media::import(&path,&media,name.into()).unwrap());
    }
    let e=text3d::Extrusion{depth:30.,bevel:Some(text3d::Bevel{width:5.,depth:5.,segments:6,smooth:true,adaptive:false,adaptive_transition:None,controls:[[0.,0.55228475],[0.44771525,1.]]}),..Default::default()};
    d=text3d::set(&d,&id,Some(e)).unwrap();
    let make=|name:&str,region:&str,fields:Value|{let mut m=json!({"id":name,"name":name,"layer":id,"region":region,"texture":"text-base","color":[1,1,1],"roughness":0.38,"metallic":0.5,"mapping":{"address":"repeat","scale":[2,2],"offset":[0,0]}});m.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());json!({"kind":"mappedTextMaterial","material":m})};
    let comp=d.composition().id.clone();let edit=|h:&mut Headless,ctx:&Value,preview:Option<u64>,op:Value|invoke(h,ctx,preview,"creative.edit",json!({"compositionId":comp,"operation":op}));
    let session=Session::new(d.clone()).unwrap();let mut grant=Grant::read_only(&session,&[comp.clone()]).unwrap();grant.allow_creative(&session,&[comp.clone()],scratch.resources(),false).unwrap();grant.allow_asset_sources(&session,&["text-base".into()]).unwrap();let mut denied=Headless::new(session,grant).unwrap();let ctx=context(&mut denied);
    for fields in [json!({"normalSource":"text-normal"}),json!({"roughnessSource":"text-rough"}),json!({"metallicSource":"text-metal"}),json!({"cavity":{"assetId":"text-cavity","strength":0.7}})]{assert_eq!(edit(&mut denied,&ctx,None,make("denied","bevel",fields)).unwrap_err().code,"PERMISSION_DENIED");}
    assert_eq!(context(&mut denied)["revision"],0);drop(denied);
    d=grazing_edit_native(d,&root,"text-base-all",make("base-all","all",json!({})));
    let both=json!({"normalSource":"text-normal","roughnessSource":"text-rough","metallicSource":"text-metal","cavity":{"assetId":"text-cavity","strength":0.7}});
    // Exact native permission and inspector witness plus fresh region isolation.
    let session=Session::new(d.clone()).unwrap();let mut grant=Grant::read_only(&session,&[comp.clone()]).unwrap();grant.allow_creative(&session,&[comp.clone()],scratch.resources(),false).unwrap();grant.allow_asset_sources(&session,&d.assets.iter().map(|a|a.id.clone()).collect::<Vec<_>>()).unwrap();
    let mut host=Headless::new(session,grant).unwrap();let ctx=context(&mut host);let p=edit(&mut host,&ctx,None,make("fresh-region","bevel",both.clone())).unwrap().value["previewId"].as_u64().unwrap();let i=invoke(&mut host,&ctx,Some(p),"layer.inspect",json!({"compositionId":comp,"layerId":id})).unwrap().value;
    assert_eq!(i["textRegionMaterials"][3]["materialId"],"fresh-region");assert_eq!(i["textRegionMaterials"][0]["materialId"],"base-all");let m=&i["textRegionMaterials"][3]["surface"]["maps"];
    assert_eq!(m["normal"],"text-normal");assert_eq!(m["roughness"],"text-rough");assert_eq!(m["metallic"],"text-metal");assert_eq!(m["occlusion"],"text-cavity");assert_eq!(m["cavity_strength"],0.7);
    assert!(edit(&mut host,&ctx,Some(p),make("base-all","front",both.clone())).is_err());
    assert!(edit(&mut host,&ctx,Some(p),make("invalid-cavity","front",json!({"cavity":{"assetId":"text-cavity","strength":2.0}}))).is_err());drop(host);
    // Actual rendered direct shading, no reflections, so the map-induced changes
    // cannot be substituted by a secondary ray or base-texture difference.
    let tr=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap();tr.position=[160.,90.,35.];tr.rotation=[0.,-18.,0.];tr.scale=[1.;3];
    let tr=d.composition_mut().layers.iter_mut().find(|l|l.id==mirror).unwrap().object_transform.as_mut().unwrap();tr.position=[-500.,-500.,0.];
    // The scene's legacy ambient/fill controls are independent of environment diffuse.
    // Remove them explicitly for a true direct-only witness.
    let surface=lighting::surface(&d,&mirror).unwrap();lighting::set(&mut d,&mirror,surface,lighting::Light{ambient:0.,intensity:0.,fill:None,..Default::default()}).unwrap();
    let (mut d,key)=scene_lights::create(&d,scene_lights::Kind::Directional).unwrap();let l=d.composition_mut().layers.iter_mut().find(|l|l.id==key).unwrap();l.light.as_mut().unwrap().intensity=2.;l.light.as_mut().unwrap().shadows=false;l.object_transform.as_mut().unwrap().rotation=[0.,-25.,0.];
    editor::feature(&mut d,"render-engine-properties.v1");let p=&mut d.composition_mut().render_engine.final_render;p.scene_reflections=false;p.environment_reflections=false;p.environment_diffuse=false;p.direct_lights=true;p.direct_shadows=false;
    let t=Time::new(0,1).unwrap();let old=grazing_save_draw(&d,t,&root,"Direct base only");
    let delta=|a:&render::Image,b:&render::Image|{assert!(a.pixels.iter().zip(&b.pixels).all(|(a,b)|a[3]==b[3]));a.pixels.iter().zip(&b.pixels).filter(|(a,b)|a[..3].iter().zip(&b[..3]).any(|(a,b)|(a-b).abs()>0.005)).count()};
    for (name,fields) in [("Direct normal",json!({"normalSource":"text-normal"})),("Direct roughness",json!({"roughnessSource":"text-rough"})),("Direct metallic",json!({"metallicSource":"text-metal"}))]{
        let n=grazing_edit_native(d.clone(),&root,&format!("{name} bind"),make(&name.replace(' ',"-"),"front",fields));let img=grazing_save_draw(&n,t,&root,name);let count=delta(&old,&img);eprintln!("{name} actual region shader changed {count} RGB pixels");assert!(count>12,"{name}");
    }
    let cavity=grazing_edit_native(d.clone(),&root,"Cavity front",make("cavity-front","front",json!({"cavity":{"assetId":"text-cavity","strength":1.0}})));
    let direct_cavity=grazing_save_draw(&cavity,t,&root,"Direct cavity only");assert!(old.pixels==direct_cavity.pixels,"local cavity cannot darken the direct-light-only pass");
    let ambient=|mut doc:Document|{let surface=lighting::surface(&doc,&mirror).unwrap();lighting::set(&mut doc,&mirror,surface,lighting::Light{ambient:0.35,intensity:0.,fill:None,..Default::default()}).unwrap();let p=&mut doc.composition_mut().render_engine.final_render;p.direct_lights=false;p.environment_diffuse=false;doc};
    let a=grazing_save_draw(&ambient(d.clone()),t,&root,"Ambient base only");let b=grazing_save_draw(&ambient(cavity),t,&root,"Ambient cavity");let count=delta(&a,&b);eprintln!("Actual text local cavity ambient-only changed {count} RGB pixels; direct-only exact");assert!(count>12);
    let decorated=grazing_edit_native(d.clone(),&root,"Both face bevel",json!({"kind":"batch","operations":[make("pitted-front","front",both.clone()),make("pitted-bevel","bevel",both.clone())]}));
    let direct=grazing_save_draw(&decorated,t,&root,"Direct pitted face and bevel");assert!(delta(&old,&direct)>20);
    // Off-camera text mirrored by actual primary visible native cube plane.
    // Fix transforms and light; compare only fresh region material data maps.
    let mirror_pose=|mut doc:Document|{let tr=doc.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap();tr.position=[350.,90.,185.];tr.rotation=[0.,75.,0.];let tr=doc.composition_mut().layers.iter_mut().find(|l|l.id==mirror).unwrap().object_transform.as_mut().unwrap();tr.position=[160.,90.,0.];tr.scale=[3.,3.,0.01];tr.rotation=[0.;3];lighting::set(&mut doc,&mirror,lighting::Surface{color:[0.9;3],model:lighting::Model::MetallicRoughness,metallic:1.,roughness:0.08,..Default::default()},lighting::Light{ambient:0.2,intensity:0.,fill:None,..Default::default()}).unwrap();let l=doc.composition_mut().layers.iter_mut().find(|l|l.id==key).unwrap();l.object_transform.as_mut().unwrap().rotation=[0.,65.,0.];editor::feature(&mut doc,aetherflow_headless::scene_render_settings::MAPPED_SECONDARY_FEATURE);let p=&mut doc.composition_mut().render_engine.final_render;p.scene_reflections=true;p.mapped_secondary=true;doc};
    let mirrored=mirror_pose(d);let old=grazing_save_draw(&mirrored,t,&root,"Mirror base only");
    for (name,fields) in [("Mirror normal",json!({"normalSource":"text-normal"})),("Mirror roughness",json!({"roughnessSource":"text-rough"})),("Mirror metallic",json!({"metallicSource":"text-metal"}))]{
        let next=grazing_edit_native(mirrored.clone(),&root,&format!("{name} bind"),make(&name.replace(' ',"-"),"all",fields));let img=grazing_save_draw(&next,t,&root,name);let mut off=next.clone();off.composition_mut().render_engine.final_render.scene_reflections=false;let a=grazing_save_draw(&off,t,&root,&format!("{name} reflection off"));let mut base_off=mirrored.clone();base_off.composition_mut().render_engine.final_render.scene_reflections=false;let b=grazing_save_draw(&base_off,t,&root,&format!("{name} base reflection off"));assert_eq!(a.pixels,b.pixels,"off-camera material only affects actual reflection");let count=delta(&old,&img);eprintln!("{name} actual secondary shader changed {count} RGB pixels");assert!(count>12,"{name}");
    }
}

}

#[test]
#[ignore="native MCP host actual SDR rendered preview and approved history"]
fn scoped_sdr_tone_mapping_discovery_preview_scope_undo_and_raw_render(){
    use aetherflow_headless::{document::Time,render,color_finishing,export};
    let scratch=Scratch::new();let mut d=editor::blank();d.composition_mut().width=64;d.composition_mut().height=64;
    d.composition_mut().layers[0].size=[64.,64.];d.composition_mut().layers[0].color_linear=[0.3,0.2,0.1,1.];
    let comp=d.composition().id.clone();
    let s=Session::new(d).unwrap();let original=s.document().clone();
    let mut g=Grant::read_only(&s,&[comp.clone()]).unwrap();g.allow_creative(&s,&[comp.clone()],scratch.resources(),false).unwrap();g.allow_task_commit(&s).unwrap();
    let path=scratch.root.join("tone.afp");g.allow_save_new(&s,path.clone()).unwrap();
    let mut h=Headless::new(s,g).unwrap();let ctx=context(&mut h);let sid=ctx["sessionId"].as_u64().unwrap();
    let desc=invoke(&mut h,&ctx,None,"creative.operations",json!({"kinds":["renderSettings"]})).unwrap().value;
    let schema=desc["operationSchema"].to_string();for x in ["toneMapping","exposureEv","filmic","gamutCompression"]{assert!(schema.contains(x));}
    let inspect=|h:&mut Headless,p:Option<u64>|invoke(h,&ctx,p,"composition.inspect",json!({"compositionId":comp,"includeRenderSettings":true})).unwrap().value;
    let before=inspect(&mut h,None);
    assert_eq!(before["renderSettings"]["toneMapping"]["exposureEv"],0.);
    let edit=|h:&mut Headless,p:Option<u64>,value:Value|invoke(h,&ctx,p,"creative.edit",json!({"compositionId":comp,"operation":{"kind":"renderSettings","settings":{"toneMapping":value}}}));
    for invalid in [json!({"exposureEv":10.01}),json!({"exposureEv":null}),json!({"filmic":null}),json!({"gamutCompression":null}),json!({}),json!({"unknown":true})]{assert!(edit(&mut h,None,invalid).is_err());}
    assert!(invoke(&mut h,&ctx,None,"creative.edit",json!({"compositionId":"foreign-composition","operation":{"kind":"renderSettings","settings":{"toneMapping":{"filmic":true}}}})).is_err());
    let p=edit(&mut h,None,json!({"exposureEv":2.,"filmic":true,"gamutCompression":true})).unwrap().value["previewId"].as_u64().unwrap();
    let after=inspect(&mut h,Some(p));
    assert_eq!(after["renderSettings"]["preview"],before["renderSettings"]["preview"]);
    assert_eq!(after["renderSettings"]["finalRender"],before["renderSettings"]["finalRender"]);
    assert_eq!(after["renderSettings"]["toneMapping"]["filmic"],true);
    assert_eq!(after["renderSettings"]["toneMapping"]["gamutCompression"],true);
    assert_eq!(after["renderSettings"]["toneMapping"]["exposureEv"],2.);
    assert_eq!(context(&mut h)["revision"],0);
    let observed=call(&mut h,Request::Render{session:sid,revision:0,preview:p,composition:comp.clone(),frame:0,divisor:1}).unwrap();
    assert_eq!(invoke(&mut h,&ctx,Some(p),"design.diagnostics",json!({"compositionId":comp,"frames":[0]})).unwrap().value["validDocument"],true);
    call(&mut h,Request::Commit{session:sid,revision:0,preview:p,label:"SDR look".into()}).unwrap();
    call(&mut h,Request::Save{session:sid,revision:1}).unwrap();let doc=storage::open(&path).unwrap();
    let t=Time::new(0,1).unwrap();let before_raw=render::at_time_gpu_cancelable(&original,t,&||false).unwrap().readback_image().unwrap();
    let r=render::at_time_gpu_preview_cancelable(&doc,t,1,&||false).unwrap();
    assert_eq!(r.readback_image().unwrap().pixels,before_raw.pixels);
    let tone=doc.composition().render_engine.tone_mapping;let mut expected_tone=color_finishing::ToneMapping::from_ev(2.,true).unwrap();expected_tone.gamut_compression=true;assert_eq!(tone,expected_tone);assert!(doc.required_features.iter().any(|f|f==color_finishing::GAMUT_FEATURE));
    let stop=AtomicBool::new(false);
    let expected=export::gpu_image_bytes_profile_tone(&r,export::ImageFormat::Png8,color_finishing::OutputProfile::Legacy,tone,None,&stop).unwrap();
    let raw=export::gpu_image_bytes(&r,export::ImageFormat::Png8,None,&stop).unwrap();
    assert_ne!(expected,raw,"Actual SDR look changed presentation");
    let alphabet=b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let encoded=expected.chunks(3).flat_map(|c|{
        let a=c[0] as u32;let b=c.get(1).copied().unwrap_or(0)as u32;let d=c.get(2).copied().unwrap_or(0)as u32;
        let w=(a<<16)|(b<<8)|d;
        [alphabet[((w>>18)&63)as usize],alphabet[((w>>12)&63)as usize],if c.len()>1{alphabet[((w>>6)&63)as usize]}else{b'='},if c.len()>2{alphabet[(w&63)as usize]}else{b'='}]
    }).collect::<Vec<_>>();
    assert_eq!(observed.images[0].data,String::from_utf8(encoded).unwrap(),"Actual native MCP preview matches intended output transformation");
    call(&mut h,Request::Undo{session:sid,revision:1,redo:false}).unwrap();call(&mut h,Request::Save{session:sid,revision:2}).unwrap();assert_eq!(storage::open(&path).unwrap(),original);
    call(&mut h,Request::Undo{session:sid,revision:2,redo:true}).unwrap();call(&mut h,Request::Save{session:sid,revision:3}).unwrap();assert_eq!(storage::open(&path).unwrap(),doc);
}


#[test]
#[ignore="native MCP typed procedural Height actual graph geometry, render and commit"]
fn scoped_procedural_height_mcp_creates_live_editable_graph_and_preserves_scope(){
    let ids=["com.aetherflow.builtin.voronoi-noise","com.aetherflow.builtin.gradient"];
    let registry=gpu_test_support::GpuRegistry::new(&ids);registry.enable(&ids);
    use aetherflow_headless::{document::Time,lighting,render,workflows,primitives,gpu_scene};
    let scratch=Scratch::new();let mut d=editor::new_project();
    let c=d.composition_mut();c.width=320;c.height=240;c.layers.clear();c.layer_order.clear();d.assets.clear();
    let comp=d.composition().id.clone();let initial=d.clone();let session=Session::new(d).unwrap();
    let mut grant=Grant::read_only(&session,std::slice::from_ref(&comp)).unwrap();
    grant.allow_creative(&session,std::slice::from_ref(&comp),scratch.resources(),false).unwrap();
    grant.allow_task_commit(&session).unwrap();
    let dest=scratch.root.join("native-procedural-height.afp");grant.allow_save_new(&session,dest.clone()).unwrap();
    let mut host=Headless::new(session,grant).unwrap();let ctx=context(&mut host);
    let sid=ctx["sessionId"].as_u64().unwrap();
    let create=json!({"kind":"object3d","object":{"id":"hero-mesh","assetId":"hero-source","name":"Native PBR sphere",
        "geometry":{"kind":"primitive","primitive":"sphere","segments":32},"position":[160,120,0],"rotation":[10,25,0],"dimensions":[118,118,118],
        "surface":{"color":[0.42,0.31,0.2],"roughness":0.62,"metallic":0.1,"smooth":true}}});
    let height=json!({"kind":"proceduralHeight","layer":"hero-mesh","settings":{"pattern":{"kind":"voronoi","scale":18,"evolution":1.8,"seed":19,"jitter":0.8},"resolution":[96,96],"displacement":0.62}});
    let tool=|h:&mut Headless,p,op:Value|invoke(h,&ctx,p,"creative.edit",json!({"compositionId":comp,"operation":op}));
    let schema=invoke(&mut host,&ctx,None,"creative.operations",json!({"kinds":["object3d","proceduralHeight","batch"]})).unwrap().value;
    assert!(schema["operationSchema"].to_string().contains("proceduralHeight"));
    let p=tool(&mut host,None,create.clone()).unwrap().value["previewId"].as_u64().unwrap();
    let inspect=|h:&mut Headless,p,id:&str|invoke(h,&ctx,Some(p),"layer.inspect",json!({"compositionId":comp,"layerId":id})).unwrap().value;
    let prior=inspect(&mut host,p,"hero-mesh");
    let mut bad=height.clone();bad["settings"]["nodeId"]=json!("foreign-node");
    assert!(tool(&mut host,Some(p),bad).is_err(),"arbitrary graph ref denied by typed wire");
    let mut bad=height.clone();bad["settings"]["resolution"]=json!([4096,16]);
    assert!(tool(&mut host,Some(p),bad).is_err());
    let mut bad=height.clone();bad["settings"]["direction"]=json!("surfaceNormal");
    assert!(tool(&mut host,Some(p),bad).is_err(),"uncertified sphere cannot use planar direction");
    let raw=json!({"kind":"material","layer":"hero-mesh","surface":lighting::Surface{maps:lighting::Maps{workflow:std::collections::BTreeMap::from([("Height".into(),"workflow:foreign-node:Image".into())]),..Default::default()},..Default::default()},"light":lighting::Light::default()});
    assert!(tool(&mut host,Some(p),raw).is_err());
    assert_eq!(inspect(&mut host,p,"hero-mesh"),prior);
    assert!(tool(&mut host,None,height.clone()).is_err(),"target not in granted composition");
    // Same-batch creation and Height binding must work without a caller
    // graph identity. Preview is not a document commit.
    let p=tool(&mut host,None,json!({"kind":"batch","operations":[create,height]})).unwrap().value["previewId"].as_u64().unwrap();
    let record=inspect(&mut host,p,"hero-mesh");
    let graph=record["proceduralHeight"]["workflowId"].as_str().unwrap().to_owned();
    let node=record["proceduralHeight"]["nodeId"].as_str().unwrap().to_owned();
    assert!(graph.starts_with("creative-height-"));assert!(node.starts_with("height-node-"));
    assert_eq!(record["proceduralHeight"]["effect"],"voronoi");
    assert_eq!(record["proceduralHeight"]["displacement"],0.62);
    assert_eq!(record["nativePrimitive"]["kind"],"sphere");
    assert_eq!(call(&mut host,Request::Render{session:sid,revision:0,preview:p,composition:comp.clone(),frame:0,divisor:1}).unwrap().images.len(),1);
    assert_eq!(invoke(&mut host,&ctx,Some(p),"design.diagnostics",json!({"compositionId":comp,"frames":[0]})).unwrap().value["validDocument"],true);
    assert_eq!(context(&mut host)["revision"],0);
    call(&mut host,Request::Commit{session:sid,revision:0,preview:p,label:"Native live Voronoi Height".into()}).unwrap();
    call(&mut host,Request::Save{session:sid,revision:1}).unwrap();
    let authored=storage::open(&dest).unwrap();
    let book=workflows::read(&authored).unwrap();
    let w=book.workflows.iter().find(|w|w.id==graph).unwrap();
    assert_eq!(w.nodes.len(),2);assert!(w.nodes.iter().all(|n|n.item.is_none()));
    assert!(w.nodes.iter().any(|n|n.id==node&&n.effect.is_some()));
    let surf=lighting::surface(&authored,"hero-mesh").unwrap();
    assert_eq!(surf.maps.workflow["Height"],format!("workflow:{node}:Image"));assert!(surf.maps.height.is_none());
    assert!(authored.assets.iter().all(|a|a.path.is_none()),"no image or OBJ bake");
    let draw=|d:&aetherflow_headless::document::Document,t:Time|{
        gpu_scene::take_used();
        let f=render::at_time_gpu_cancelable(d,t,&||false).unwrap();
        assert!(gpu_scene::take_used());f.readback_image().unwrap()
    };
    let t=Time::new(0,1).unwrap();let a=draw(&authored,t);
    assert_ne!(a.pixels,draw(&authored,Time::new(1,1).unwrap()).pixels);
    let mut flat=authored.clone();let mut s=surf.clone();s.maps.displacement=0.;
    let light=lighting::light(&flat);lighting::set(&mut flat,"hero-mesh",s,light).unwrap();
    assert_ne!(a.pixels,draw(&flat,t).pixels);
    let source=authored.assets.iter().find(|a|a.id=="hero-source").unwrap();
    assert_eq!(primitives::source_geometry_at(&authored,source,t).unwrap().1.len(),960);
    call(&mut host,Request::Undo{session:sid,revision:1,redo:false}).unwrap();
    let undone=context(&mut host);
    assert_eq!(invoke(&mut host,&undone,None,"composition.inspect",json!({"compositionId":comp})).unwrap().value["layers"].as_array().unwrap().len(),initial.composition().layers.len());
    call(&mut host,Request::Undo{session:sid,revision:2,redo:true}).unwrap();
    call(&mut host,Request::Save{session:sid,revision:3}).unwrap();
    let reopened=storage::open(&dest).unwrap();assert_eq!(authored,reopened);assert_eq!(a.pixels,draw(&reopened,t).pixels);

    // Authorized raw cavity plus the exact private procedural graph remains
    // editable; no graph replacement, no legacy surface permission elevation.
    let mut combined=authored.clone();
    let cavity_dir=scratch.root.join("graph-cavity");std::fs::create_dir(&cavity_dir).unwrap();
    let cavity_file=cavity_dir.join("recess.png");
    image::GrayImage::from_fn(16,16,|x,y|image::Luma([if x%4==0||y%5==0{32}else{255}])).save(&cavity_file).unwrap();
    combined.assets.push(aetherflow_headless::media::import(&cavity_file,&cavity_dir,"graph-cavity-map".into()).unwrap());
    editor::feature(&mut combined,"media-sources.v1");
    combined.validate().unwrap();
    let both=grazing_edit_native(combined.clone(),&cavity_dir,"graph-height-and-cavity",json!({"kind":"surfaceSettings","layer":"hero-mesh","settings":{"cavitySource":{"kind":"image","assetId":"graph-cavity-map"},"cavityStrength":0.6}}));
    assert_eq!(workflows::read(&both).unwrap(),workflows::read(&combined).unwrap());
    assert_eq!(lighting::surface(&both,"hero-mesh").unwrap().maps.workflow,surf.maps.workflow);
    assert!(draw(&both,t).pixels.iter().zip(&a.pixels).all(|(x,y)|x[3]==y[3]));

    // The artist may have duplicated a layer using the previous graph.
    // Rebind only the chosen layer to a NEW graph; never mutate/delete
    // that old graph or change the duplicate's authored source.
    let (copy,cmds)=editor::duplicate(&reopened,"hero-mesh").unwrap();
    let mut session=Session::new(reopened).unwrap();session.apply(session.revision(),&cmds).unwrap();
    let mut grant=Grant::read_only(&session,std::slice::from_ref(&comp)).unwrap();
    grant.allow_creative(&session,std::slice::from_ref(&comp),scratch.resources(),false).unwrap();
    let mut host=Headless::new(session,grant).unwrap();let ctx=context(&mut host);
    let old=invoke(&mut host,&ctx,None,"layer.inspect",json!({"compositionId":comp,"layerId":copy})).unwrap().value;
    let op=json!({"kind":"proceduralHeight","layer":"hero-mesh","settings":{"pattern":{"kind":"gradient","start":[0,0],"end":[1,1],"low":0.15,"high":0.85},"resolution":[96,96],"displacement":0.7}});
    let p=invoke(&mut host,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":op})).unwrap().value["previewId"].as_u64().unwrap();
    let new=invoke(&mut host,&ctx,Some(p),"layer.inspect",json!({"compositionId":comp,"layerId":"hero-mesh"})).unwrap().value;
    assert_ne!(new["proceduralHeight"]["workflowId"],graph);
    let retained=invoke(&mut host,&ctx,Some(p),"layer.inspect",json!({"compositionId":comp,"layerId":copy})).unwrap().value;
    assert_eq!(retained["material"],old["material"]);assert_eq!(retained["proceduralHeight"],old["proceduralHeight"]);
    assert_eq!(retained["proceduralHeight"]["workflowId"],graph);
    assert_eq!(call(&mut host,Request::Render{session:ctx["sessionId"].as_u64().unwrap(),revision:ctx["revision"].as_u64().unwrap(),preview:p,composition:comp,frame:0,divisor:2}).unwrap().images.len(),1);
}

mod graph_height_native{
use super::*;
use super::grazing_renderer_native::{grazing_save_draw,grazing_edit_native,assert_closed_native_alpha};
use aetherflow_headless::{document::{Document,Time},lighting,render,primitives,scene_lights};
#[test]
#[ignore="requires actual native graph closed relief, direct numeric oracle and adaptive rendering"]
fn scoped_closed_graph_height_native_oracle_and_motion(){
    let ids=["com.aetherflow.builtin.voronoi-noise"];
    let registry=gpu_test_support::GpuRegistry::new(&ids);registry.enable(&ids);
    let scratch=Scratch::new();
    let root=std::env::var_os("AF_CLOSED_GRAPH_HEIGHT_PROOFS").map(PathBuf::from).unwrap_or_else(||scratch.root.join("graph-closed"));
    std::fs::create_dir_all(&root).unwrap();
    let mut d=editor::blank();
    {let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=480;c.height=320;}
    let (mut d,id)=primitives::add(&d,"cube").unwrap();
    let tr=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap();
    tr.position=[235.,155.,0.];tr.rotation=[24.,43.,-12.];tr.scale=[0.8;3];
    lighting::set(&mut d,&id,lighting::Surface{model:lighting::Model::MetallicRoughness,color:[0.55,0.31,0.10],roughness:0.53,smooth:true,..Default::default()},
        lighting::Light{ambient:0.11,intensity:1.,direction:[0.8,0.2,0.6],..Default::default()}).unwrap();
    let t=Time::new(0,1).unwrap();
    let flat=grazing_save_draw(&d,t,&root,"closed-graph-original");
    let relief=grazing_edit_native(d.clone(),&root,"closed-graph-height",json!({"kind":"proceduralHeight","layer":id,
        "settings":{"pattern":{"kind":"voronoi","scale":8,"seed":19,"evolution":0.2,"jitter":0.8},"resolution":[128,128],"displacement":0.22,"direction":"closedSurfaceNormal"}}));
    assert_eq!(relief.assets,d.assets);
    let surface=lighting::surface(&relief,&id).unwrap();
    assert_eq!(surface.maps.displacement_direction,lighting::DisplacementDirection::ClosedSurfaceNormal);
    let book=aetherflow_headless::workflows::read(&relief).unwrap();
    let reference=surface.maps.workflow.get("Height").unwrap();
    let node=reference.split(':').nth(1).unwrap();
    let w=book.workflows.iter().find(|w|w.nodes.iter().any(|n|n.id==node)).unwrap();
    let live=grazing_save_draw(&relief,t,&root,"closed-graph-live");
    assert_closed_native_alpha(&live);
    assert_ne!(flat.pixels,live.pixels);
    // Direct EXR oracle is the same graph's numeric red samples, not a
    // second authored or generated art asset. Compare actual world geometry.
    for (index,t) in [t,Time::new(1,2).unwrap()].into_iter().enumerate(){
        let source=aetherflow_headless::workflows::evaluate_image_branch_gpu_cancelable(&relief,w,node,"Image",t,&||false).unwrap().readback_image().unwrap();
        let f=root.join(format!("closed-graph-oracle-{index}.exr"));
        std::fs::write(&f,aetherflow_headless::export::image_bytes(&source,aetherflow_headless::export::ImageFormat::Exr32,None).unwrap()).unwrap();
        let mut oracle=relief.clone();
        let key=format!("oracle-{index}");
        oracle.assets.push(aetherflow_headless::media::import(&f,&root.join("Media"),key.clone()).unwrap());
        editor::feature(&mut oracle,"media-sources.v1");
        let mut s=surface.clone();s.maps.workflow.remove("Height");s.maps.height=Some(key);
        let light=lighting::light(&oracle);lighting::set(&mut oracle,&id,s,light).unwrap();
        let a=grazing_save_draw(&relief,t,&root,&format!("closed-graph-time-{index}"));
        let b=grazing_save_draw(&oracle,t,&root,&format!("closed-graph-direct-{index}"));
        assert_eq!(a.pixels,b.pixels,"closed graph-vs-direct numeric oracle at time {index}");
        let mut moving=relief.clone();aetherflow_headless::scene_render_settings::request_closed_relief_motion(&mut moving);
        let mut moving_direct=oracle.clone();aetherflow_headless::scene_render_settings::request_closed_relief_motion(&mut moving_direct);
        let ma=render::at_time_gpu_cancelable(&moving,t,&||false).unwrap().readback_image().unwrap();
        let mb=render::at_time_gpu_cancelable(&moving_direct,t,&||false).unwrap().readback_image().unwrap();
        assert_eq!(ma.pixels,mb.pixels,"motion graph/direct");
        assert_eq!(render::at_time_gpu_cancelable(&relief,t,&||false).unwrap().readback_image().unwrap().pixels,a.pixels,"parked exact after motion");
    }
    // Real receiver and Point shadow use the same displaced graph mesh.
    let (mut shadow,rid)=primitives::add(&relief,"cube").unwrap();
    let tr=shadow.composition_mut().layers.iter_mut().find(|l|l.id==rid).unwrap().object_transform.as_mut().unwrap();
    tr.position=[240.,160.,-105.];tr.scale=[2.3,1.8,0.01];
    lighting::set(&mut shadow,&rid,lighting::Surface{model:lighting::Model::MetallicRoughness,color:[0.72;3],roughness:0.85,..Default::default()},lighting::Light{ambient:0.,intensity:0.,..Default::default()}).unwrap();
    let (mut shadow,lid)=scene_lights::create(&shadow,scene_lights::Kind::Point).unwrap();
    let l=shadow.composition_mut().layers.iter_mut().find(|l|l.id==lid).unwrap();
    l.object_transform.as_mut().unwrap().position=[390.,70.,145.];
    let ls=l.light.as_mut().unwrap();ls.distance=460.;ls.intensity=4.;ls.shadows=true;
    let sh=grazing_save_draw(&shadow,t,&root,"closed-graph-receiver-shadow");
    let mut direct=shadow.clone();let key="oracle-shadow".to_string();
    direct.assets.push(aetherflow_headless::media::import(&root.join("closed-graph-oracle-0.exr"),&root.join("Media"),key.clone()).unwrap());
    editor::feature(&mut direct,"media-sources.v1");
    let mut s=surface.clone();s.maps.workflow.clear();s.maps.height=Some(key);
    let light=lighting::light(&direct);lighting::set(&mut direct,&id,s,light).unwrap();
    let ds=grazing_save_draw(&direct,t,&root,"closed-graph-receiver-direct-shadow");
    assert_eq!(ds.pixels,sh.pixels,"receiver shadows graph/direct exact");
    shadow.composition_mut().layers.iter_mut().find(|l|l.id==lid).unwrap().light.as_mut().unwrap().shadows=false;
    let lit=grazing_save_draw(&shadow,t,&root,"closed-graph-receiver-unshadowed");
    let changed=lit.pixels.iter().zip(&sh.pixels).enumerate().filter(|(i,(a,b))|live.pixels[*i][3]<0.01&&a[0]>b[0]+0.005).count();
    assert!(changed>20,"actual receiver shadow pixels {changed}");
    // User's source graph seed edit changes source data without stale
    // cache, and the original graph still reproduces exactly.
    let mut changed=relief.clone();let mut edit=book.clone();
    edit.workflows.iter_mut().find(|q|q.id==w.id).unwrap().nodes.iter_mut().find(|n|n.id==node).unwrap().effect.as_mut().unwrap().params.insert("seed".into(),73.);
    aetherflow_headless::workflows::store(&mut changed,&edit).unwrap();
    assert_ne!(grazing_save_draw(&changed,t,&root,"closed-graph-edited").pixels,live.pixels);
    assert_eq!(render::at_time_gpu_cancelable(&relief,t,&||false).unwrap().readback_image().unwrap().pixels,live.pixels);
}

#[test]
#[ignore="actual GPU fine metric Bevel native editable graph Height; direct EXR oracle at two times, proxy and parked"]
fn scoped_metric_fine_bevel_graph_height_oracle_and_adaptive(){
    let ids=["com.aetherflow.builtin.voronoi-noise"];let registry=gpu_test_support::GpuRegistry::new(&ids);registry.enable(&ids);
    let scratch=Scratch::new();let root=std::env::var_os("AF_METRIC_GRAPH_PROOFS").map(PathBuf::from).unwrap_or_else(||scratch.root.join("metric-graph"));
    std::fs::create_dir_all(&root).unwrap();
    let mut d=editor::blank();{let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=320;c.height=240;}
    let id="metric-bevel";
    let d=super::grazing_renderer_native::native_bevel_options(d,&root,id,[176.,124.],54.,18.,[160.,120.,20.],[15.,25.,0.],true,true);
    let t=Time::new(0,1).unwrap();
    let relief=grazing_edit_native(d,&root,"metric-fine-graph",json!({"kind":"proceduralHeight","layer":id,"settings":{"pattern":{"kind":"voronoi","scale":8,"seed":19,"evolution":0.7,"jitter":0.8},"resolution":[128,128],"displacement":0.11,"direction":"closedSurfaceNormal"}}));
    let s=lighting::surface(&relief,id).unwrap();let reference=s.maps.workflow.get("Height").unwrap();let node=reference.split(':').nth(1).unwrap();
    let book=aetherflow_headless::workflows::read(&relief).unwrap();let w=book.workflows.iter().find(|w|w.nodes.iter().any(|n|n.id==node)).unwrap();
    let mut saved=Vec::new();
    let count=|p:&aetherflow_headless::profile_capture::CaptureReport,label:&str|p.counters.iter().find(|c|c.label==label).map(|c|c.sum).unwrap_or(0);
    for (i,t) in [t,Time::new(1,2).unwrap()].into_iter().enumerate(){
        let source=aetherflow_headless::workflows::evaluate_image_branch_gpu_cancelable(&relief,w,node,"Image",t,&||false).unwrap().readback_image().unwrap();
        let exr=root.join(format!("metric-graph-numeric-{i}.exr"));std::fs::write(&exr,aetherflow_headless::export::image_bytes(&source,aetherflow_headless::export::ImageFormat::Exr32,None).unwrap()).unwrap();
        let mut direct=relief.clone();let key=format!("numeric-{i}");direct.assets.push(aetherflow_headless::media::import(&exr,&root.join("Media"),key.clone()).unwrap());editor::feature(&mut direct,"media-sources.v1");
        let mut mat=s.clone();mat.maps.workflow.clear();mat.maps.height=Some(key);let light=lighting::light(&direct);lighting::set(&mut direct,id,mat,light).unwrap();
        let p=aetherflow_headless::profile_capture::begin();let a=grazing_save_draw(&relief,t,&root,&format!("metric-graph-full-{i}"));let p=p.finish_report();
        assert_eq!(count(&p,"3D world faces / visible"),28672);assert_closed_native_alpha(&a);
        let b=grazing_save_draw(&direct,t,&root,&format!("metric-direct-full-{i}"));assert_eq!(a.pixels,b.pixels);
        let mut m=relief.clone();aetherflow_headless::scene_render_settings::request_closed_relief_motion(&mut m);
        let mut n=direct.clone();aetherflow_headless::scene_render_settings::request_closed_relief_motion(&mut n);
        let p=aetherflow_headless::profile_capture::begin();let x=render::at_time_gpu_preview_cancelable(&m,t,4,&||false).unwrap().readback_image().unwrap();let p=p.finish_report();
        assert_eq!(count(&p,"3D world faces / visible"),448);
        let y=render::at_time_gpu_preview_cancelable(&n,t,4,&||false).unwrap().readback_image().unwrap();assert_eq!(x.pixels,y.pixels);
        aetherflow_headless::scene_render_settings::request_layout_viewport(&mut m);
        let gray=render::at_time_gpu_preview_cancelable(&m,t,4,&||false).unwrap().readback_image().unwrap();
        assert!(gray.pixels.iter().zip(&x.pixels).all(|(a,b)|a[3]==b[3]));
        assert_eq!(render::at_time_gpu_cancelable(&relief,t,&||false).unwrap().readback_image().unwrap().pixels,a.pixels);
        saved.push((source.pixels,a.pixels));
    }
    assert_ne!(saved[0].0,saved[1].0,"live graph evolution actual numeric frames");
    assert_ne!(saved[0].1,saved[1].1,"live graph Height updates true native relief");
    assert_eq!(render::at_time_gpu_cancelable(&relief,t,&||false).unwrap().readback_image().unwrap().pixels,saved[0].1);
}

#[test]
#[ignore="native profiler cold/warm closed graph camera-motion and parked exact"]
fn scoped_closed_graph_height_profile_six_instances(){
    let ids=["com.aetherflow.builtin.voronoi-noise"];
    let registry=gpu_test_support::GpuRegistry::new(&ids);registry.enable(&ids);
    let root=PathBuf::from(std::env::var_os("AF_CLOSED_GRAPH_HEIGHT_PROOFS").expect("prior native fixture"));
    let mut d=storage::open(&root.join("closed-graph-height-native.afp")).unwrap();
    let id=d.composition().layers.iter().find(|l|lighting::surface(&d,&l.id).is_some_and(|s|s.maps.has_height_displacement())).unwrap().id.clone();
    {let c=d.composition_mut();c.width=640;c.height=360;}
    let mut ids=vec![id.clone()];
    for _ in 1..6{
        let (new,cmds)=editor::duplicate(&d,&id).unwrap();
        let mut s=Session::new(d).unwrap();s.apply(s.revision(),&cmds).unwrap();d=s.document().clone();ids.push(new);
    }
    for (i,id) in ids.iter().enumerate(){
        let l=d.composition_mut().layers.iter_mut().find(|l|&l.id==id).unwrap();
        let t=l.object_transform.as_mut().unwrap();t.position=[195.+(i%3)as f64*125.,125.+(i/3)as f64*115.,0.];t.scale=[0.57,0.50,0.32];
    }
    let (next,cam)=aetherflow_headless::scene3d::create_camera(&d).unwrap();
    d=aetherflow_headless::scene3d::activate_camera(&next,Some(&cam)).unwrap();
    let (mut d,light)=scene_lights::create(&d,scene_lights::Kind::Point).unwrap();
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==light).unwrap();l.object_transform.as_mut().unwrap().position=[560.,30.,270.];
    let l=l.light.as_mut().unwrap();l.intensity=2.5;l.distance=700.;l.shadows=true;
    let camera=|d:&mut Document,yaw|{let nav=aetherflow_headless::editor_camera::Navigation{target:[320.,180.,0.],yaw,pitch:-24.,distance:850.,focal:Some(950.),..Default::default()};
        let l=d.composition_mut().layers.iter_mut().find(|l|l.id==cam).unwrap();l.object_transform=Some(nav.pose());l.camera.as_mut().unwrap().zoom=950.;};
    let t=Time::new(0,1).unwrap();
    let mut rows=vec![];
    for (pose,yaw) in [-6.,-3.,0.,3.,6.,-6.,-3.,0.,3.,6.].into_iter().enumerate(){
        let mut moving=d.clone();camera(&mut moving,yaw);render::request_cpu_projected_preview(&mut moving);aetherflow_headless::scene_render_settings::request_closed_relief_motion(&mut moving);
        let capture=aetherflow_headless::profile_capture::begin();let start=Instant::now();
        let f=render::at_time_gpu_preview_cancelable(&moving,t,4,&||false).unwrap();let ms=start.elapsed().as_secs_f64()*1000.;
        let im=f.readback_image().unwrap();let full=start.elapsed().as_secs_f64()*1000.;
        let profile=capture.finish_report();let report=serde_json::to_value(profile).unwrap();
        let count=|label:&str|report["counters"].as_array().unwrap().iter().find(|v|v["label"]==label).and_then(|v|v["sum"].as_u64()).unwrap_or(0);
        assert!(count("3D standalone procedural numeric cache hit")>=5);
        assert_eq!(count("3D world faces / visible"),1152);
        println!("pose {pose} render {ms:.3}ms readback {full:.3}ms cacheHits {}",count("3D standalone procedural numeric cache hit"));
        rows.push(json!({"pose":pose,"renderMs":ms,"readbackMs":full,"profile":report}));
        if pose==9{std::fs::write(root.join("six-graph-motion.png"),render::png_bytes(&im).unwrap()).unwrap();}
    }
    camera(&mut d,6.);
    let parked=render::at_time_gpu_preview_cancelable(&d,t,1,&||false).unwrap().readback_image().unwrap();
    let final_frame=render::at_time_gpu_cancelable(&d,t,&||false).unwrap().readback_image().unwrap();
    assert_eq!(parked.pixels,final_frame.pixels);
    std::fs::write(root.join("six-graph-parked.png"),render::png_bytes(&parked).unwrap()).unwrap();
    std::fs::write(root.join("six-graph-profile.json"),serde_json::to_vec_pretty(&rows).unwrap()).unwrap();
}

}


#[test]
#[ignore="actual native GPU cavity comparison and scoped MCP"]
fn scoped_local_cavity_raw_stone_recess_visibility_and_history(){
    let scratch=Scratch::new();
    let root=std::env::var_os("AF_CAVITY_CONTROL_PROOF").map(PathBuf::from).unwrap_or_else(||scratch.root.join("cavity-proof"));std::fs::create_dir(&root).unwrap();
    let mut blank=editor::blank();
    let c=blank.composition_mut();c.width=320;c.height=240;c.layers.clear();c.layer_order.clear();
    let (mut d,id)=aetherflow_headless::primitives::add(&blank,"cube").unwrap();
    let t=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap();
    t.position=[160.,120.,0.];t.scale=[0.55,0.55,0.20];t.rotation=[12.,20.,0.];
    let mat=lighting::Surface{model:lighting::Model::MetallicRoughness,color:[0.8,0.8,0.8],roughness:0.5,..Default::default()};
    lighting::set(&mut d,&id,mat,lighting::Light{ambient:0.9,intensity:0.,fill:None,..Default::default()}).unwrap();
    let path=root.join("slate-local-cavity.png");
    image::GrayImage::from_fn(64,64,|x,y|{
        let joint=(x+((y/12)%2)*9)%22;
        let ridge=((x as i32*3+y as i32*5)%7) as u8;
        image::Luma([if joint<2 || y%12<2{48+ridge}else{160}])
    }).save(&path).unwrap();
    let asset=aetherflow_headless::media::import(&path,&root.join("Media"),"slate-cavity".into()).unwrap();
    d.assets.push(asset);
    editor::feature(&mut d,"media-sources.v1");
    let surface=lighting::surface(&d,&id).unwrap();
    lighting::set(&mut d,&id,surface,lighting::Light{ambient:0.9,intensity:0.,fill:None,..Default::default()}).unwrap();
    let t=Time::new(0,1).unwrap();
    let op=json!({"kind":"surfaceSettings","layer":id,"settings":{"cavitySource":{"kind":"image","assetId":"slate-cavity"},"cavityStrength":1.}});
    let comp=d.composition().id.clone();
    let session=Session::new(d.clone()).unwrap();
    let mut grant=Grant::read_only(&session,&[comp.clone()]).unwrap();
    grant.allow_creative(&session,&[comp.clone()],scratch.resources(),false).unwrap();
    let mut denied=Headless::new(session,grant).unwrap();let ctx=context(&mut denied);
    assert_eq!(invoke(&mut denied,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":op})).unwrap_err().code,"PERMISSION_DENIED");
    let actual=grazing_edit_native(d.clone(),&root,"local-cavity-full",op);
    assert!(actual.required_features.iter().any(|f|f==lighting::CAVITY_FEATURE));
    let bound=lighting::surface(&actual,&id).unwrap();
    assert_eq!(bound.maps.occlusion.as_deref(),Some("slate-cavity"));assert_eq!(bound.maps.cavity_strength,Some(1.));
    assert_eq!(actual.composition().render_engine,d.composition().render_engine);
    let off=grazing_edit_native(actual.clone(),&root,"local-cavity-zero",json!({"kind":"surfaceSettings","layer":id,"settings":{"cavityStrength":0.}}));
    let base=grazing_save_draw(&d,t,&root,"local-cavity-base");
    let no=grazing_save_draw(&off,t,&root,"local-cavity-zero-render");
    let yes=grazing_save_draw(&actual,t,&root,"local-cavity-full-render");
    assert_eq!(base.pixels,no.pixels,"zero strength must be exact on ambient-only surface");
    let changed=yes.pixels.iter().zip(&no.pixels).filter(|(a,b)|a[0]+0.01<b[0]).count();
    let max=yes.pixels.iter().zip(&no.pixels).map(|(a,b)|(a[0]-b[0]).abs()).fold(0_f32,f32::max);
    eprintln!("Cavity control: strong changed={changed} max={max} base peak={} active pixels={}",no.pixels.iter().map(|p|p[0]).fold(0_f32,f32::max),no.pixels.iter().filter(|p|p[3]>0.5).count());
    assert!(changed>50);
    assert!(yes.pixels.iter().zip(&no.pixels).all(|(a,b)|a[3]==b[3]));
    // Keep broad geometry AO, projection and light transforms identical.
    let mut a=actual.clone();let mut b=off.clone();
    for doc in [&mut a,&mut b]{
        let p=&mut doc.composition_mut().render_engine.final_render;p.geometry_ao=true;p.ao_radius=60;p.ao_samples=8;
        editor::feature(doc,"render-engine-properties.v1");
    }
    let ao_on=grazing_save_draw(&a,t,&root,"local-cavity-broad-ao");
    let ao_off=grazing_save_draw(&b,t,&root,"local-cavity-broad-ao-off");
    assert!(ao_on.pixels.iter().zip(&ao_off.pixels).all(|(a,b)|a[3]==b[3]));
    // Direct light independently held constant, no ambient or environment.
    for doc in [&mut a,&mut b]{
        let surface=lighting::surface(doc,&id).unwrap();
        lighting::set(doc,&id,surface,lighting::Light{ambient:0.,intensity:0.8,direction:[0.4,0.1,0.9],environment:None,fill:None,..Default::default()}).unwrap();
    }
    let direct_on=grazing_save_draw(&a,t,&root,"local-cavity-direct");
    let direct_off=grazing_save_draw(&b,t,&root,"local-cavity-direct-off");
    assert_eq!(direct_on.pixels,direct_off.pixels,"cavity must not attenuate the explicit direct light or change shadows/coverage");
    let mut invalid=actual.clone();invalid.required_features.retain(|f|f!=lighting::CAVITY_FEATURE);
    assert!(invalid.validate().is_err());
    let mut legacy=d.clone();let mut s=lighting::surface(&legacy,&id).unwrap();s.maps.occlusion=Some("slate-cavity".into());
    lighting::set(&mut legacy,&id,s,lighting::light(&d)).unwrap();
    let session=Session::new(legacy).unwrap();
    let mut grant=Grant::read_only(&session,&[comp.clone()]).unwrap();
    grant.allow_creative(&session,&[comp.clone()],scratch.resources(),false).unwrap();
    grant.allow_asset_sources(&session,&["slate-cavity".into()]).unwrap();
    let mut host=Headless::new(session,grant).unwrap();let ctx=context(&mut host);
    assert!(invoke(&mut host,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":{"kind":"surfaceSettings","layer":id,"settings":{"cavitySource":{"kind":"image","assetId":"slate-cavity"}}}})).is_err());
}

#[test]
#[ignore="native cavity on actual qualified unretouched slate proof"]
fn native_cavity_slate_hero_matched_proof(){
    let out=PathBuf::from(std::env::var_os("AF_SLATE_CAVITY_PROOF").expect("explicit disposable slate folder"));
    let dir=out.join("Original Fine Slate");let mut d=storage::open(&dir.join("Slate.afp")).unwrap();
    d.assets.push(aetherflow_headless::media::import(&out.join("Inferred Slate Local Cavity - Numeric16.png"),&dir.join("Media"),"slate-local-cavity-proof".into()).unwrap());
    assert!(lighting::surface(&d,"slate").unwrap().maps.has_height_displacement());
    let t=Time::new(0,1).unwrap();
    let base=grazing_save_draw(&d,t,&dir,"Native slate cavity off");
    let applied=grazing_edit_native(d.clone(),&dir,"Slate local cavity 65",json!({"kind":"surfaceSettings","layer":"slate","settings":{"cavitySource":{"kind":"image","assetId":"slate-local-cavity-proof"},"cavityStrength":0.65}}));
    let before=lighting::surface(&d,"slate").unwrap();let after=lighting::surface(&applied,"slate").unwrap();
    assert_eq!(before.maps.height,after.maps.height);assert_eq!(before.maps.displacement,after.maps.displacement);
    assert_eq!(before.maps.normal,after.maps.normal);assert_eq!(before.texture,after.texture);
    assert_eq!(d.composition().render_engine,applied.composition().render_engine);
    assert_eq!(d.composition().layers,applied.composition().layers);
    let beauty=grazing_save_draw(&applied,t,&dir,"Native slate cavity 65");
    assert!(beauty.pixels.iter().zip(&base.pixels).all(|(a,b)|a[3]==b[3]));
    let count=beauty.pixels.iter().zip(&base.pixels).filter(|(a,b)|a[..3].iter().zip(&b[..3]).any(|(a,b)|(a-b).abs()>0.00001)).count();
    assert!(count>100,"real slate pixel response {count}");
    let mut no=applied.clone();let mut surface=after.clone();surface.maps.cavity_strength=Some(0.);
    lighting::set(&mut no,"slate",surface,lighting::light(&applied)).unwrap();
    let no_image=grazing_save_draw(&no,t,&dir,"Native slate cavity zero");
    assert_eq!(no_image.pixels,base.pixels,"zero cavity with raw numeric atlas preserves source geometry/color");
    let mut direct_base=d.clone();let mut direct_cavity=applied.clone();
    for doc in [&mut direct_base,&mut direct_cavity]{
        let s=lighting::surface(doc,"slate").unwrap();let mut l=lighting::light(doc);l.ambient=0.;l.environment=None;
        lighting::set(doc,"slate",s,l).unwrap();
        let p=&mut doc.composition_mut().render_engine.final_render;p.environment_diffuse=false;p.environment_reflections=false;
    }
    let direct0=grazing_save_draw(&direct_base,t,&dir,"Native slate direct only off");
    let direct1=grazing_save_draw(&direct_cavity,t,&dir,"Native slate direct only cavity");
    assert_eq!(direct0.pixels,direct1.pixels,"real displaced direct shading/shadows unchanged by cavity");
    eprintln!("Slate cavity affected {count} native RGB pixels; alpha and direct-only exact; editable native proof saved at {}",dir.display());
}

#[test]
#[ignore="native Metal UV-free triplanar PBR base and numeric channels, actual scoped edit/undo/save/reopen"]
fn scoped_triplanar_uv_free_base_numeric_native(){
    use aetherflow_headless::{document::Time,gpu_scene,lighting,render,media,mesh_texture};
    let scratch=Scratch::new();let root=&scratch.root;
    let mut d=editor::blank();let c=d.composition_mut();c.width=320;c.height=240;c.layers.clear();c.layer_order.clear();
    let obj=root.join("no-uv.obj");
    std::fs::write(&obj,"v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nf 1 2 3\nf 1 3 4\n").unwrap();
    let base=root.join("asymmetric.png");let data=root.join("numeric.png");
    image::RgbImage::from_fn(32,32,|x,y|image::Rgb([(30+x*6) as u8,(20+y*7) as u8,50])).save(&base).unwrap();
    image::RgbImage::from_fn(32,32,|x,_|image::Rgb([if x<16{32}else{224};3])).save(&data).unwrap();
    for (file,id) in [(&obj,"no-uv"),(&base,"chart"),(&data,"numeric")]{d.assets.push(media::import(file,root,id.into()).unwrap());}
    for f in ["project-items.v1","media-sources.v1"]{editor::feature(&mut d,f);}
    let (id,Command::ReplaceDocument{document})=editor::instance(&d,"no-uv").unwrap()else{panic!()};d=document;
    d=aetherflow_headless::scene3d::toggle(&d,&[id.clone()],true).unwrap();
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();l.size=[160.,160.];
    let t=l.object_transform.as_mut().unwrap();t.position=[160.,120.,0.];t.rotation=[15.,30.,0.];t.scale=[1.;3];
    lighting::set(&mut d,&id,lighting::Surface{enabled:true,model:lighting::Model::MetallicRoughness,color:[1.;3],roughness:0.5,..Default::default()},
       lighting::Light{ambient:0.6,intensity:0.6,..Default::default()}).unwrap();
    let before=d.assets.clone();
    let op=json!({"kind":"surfaceSettings","layer":id,"settings":{"model":"metallicRoughness","texture":{"kind":"image","assetId":"chart"},"mapping":{"projection":"triplanar","address":"repeat","scale":[1,1],"offset":[0,0]}}});
    let denied=Session::new(d.clone()).unwrap();let comp=d.composition().id.clone();let mut g=Grant::read_only(&denied,&[comp.clone()]).unwrap();
    g.allow_creative(&denied,&[comp.clone()],scratch.resources(),false).unwrap();
    let mut host=Headless::new(denied,g).unwrap();let ctx=context(&mut host);
    assert_eq!(invoke(&mut host,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":op})).unwrap_err().code,"PERMISSION_DENIED");drop(host);
    let base=grazing_renderer_native::grazing_edit_native(d.clone(),root,"Projected base",op);
    let mapped=grazing_renderer_native::grazing_edit_native(base.clone(),root,"Projected numeric",json!({"kind":"surfaceSettings","layer":id,"settings":{"roughnessSource":{"kind":"image","assetId":"numeric"},"occlusionSource":{"kind":"image","assetId":"numeric"}}}));
    let metallic=grazing_renderer_native::grazing_edit_native(mapped.clone(),root,"Projected metallic",json!({"kind":"surfaceSettings","layer":id,"settings":{"metallicSource":{"kind":"image","assetId":"numeric"}}}));
    assert_eq!(mapped.assets,before);assert_eq!(metallic.assets,before);
    let s=lighting::surface(&mapped,&id).unwrap();assert_eq!(s.mapping.projection,mesh_texture::Projection::Triplanar);assert_eq!(s.maps.roughness.as_deref(),Some("numeric"));
    let draw=|d:&aetherflow_headless::document::Document|{
        gpu_scene::take_used();let image=render::at_time_gpu_cancelable(d,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap();assert!(gpu_scene::take_used());image
    };
    let a=draw(&d);let b=draw(&base);let c=draw(&mapped);let m=draw(&metallic);
    for (doc,gpu) in [(&base,&b),(&mapped,&c),(&metallic,&m)]{
        let mut cpu=vec![[0.;4];(doc.composition().width*doc.composition().height) as usize];
        let layers=doc.composition().layers.iter().collect::<Vec<_>>();
        aetherflow_headless::scene3d::composite_cpu(doc,&layers,Time::new(0,1).unwrap(),&mut cpu,0).unwrap();
        let core=cpu.iter().zip(&gpu.pixels).filter(|(a,b)|a[3]>0.999&&b[3]>0.999).collect::<Vec<_>>();
        assert!(core.len()>100);
        let mean=core.iter().map(|(a,b)|a[..3].iter().zip(&b[..3]).map(|(x,y)|(x-y).abs()).sum::<f32>()/3.).sum::<f32>()/core.len() as f32;
        eprintln!("UV-free primary CPU/native core mean RGB difference {mean}");
        assert!(mean<0.025);
        let mut same=doc.clone();let q=&mut same.composition_mut().render_engine;q.preview=q.final_render.clone();
        let preview=render::at_time_gpu_preview_cancelable(&same,Time::new(0,1).unwrap(),1,&||false).unwrap().readback_image().unwrap();
        assert_eq!(preview.pixels,draw(&same).pixels);
    }
    for (a,b) in [(&a,&b),(&b,&c),(&c,&m)]{
        assert!(a.pixels.iter().zip(&b.pixels).filter(|(a,b)|a[..3].iter().zip(&b[..3]).any(|(x,y)|(x-y).abs()>0.015)).count()>50);
        assert!(a.pixels.iter().zip(&b.pixels).all(|(a,b)|a[3]==b[3]));
    }
    if let Some(dir)=std::env::var_os("AF_TRIPLANAR_PROOF"){
        let dir=PathBuf::from(dir);std::fs::create_dir_all(&dir).unwrap();
        for (name,doc,img) in [("UV-free neutral",&d,&a),("UV-free triplanar",&base,&b),("UV-free triplanar numeric",&mapped,&c)]{
            let portable=portable_scene_control_fixture(doc,&dir);
            storage::SaveTarget::new(dir.join(format!("{name}.afp"))).unwrap().save(&portable,storage::Fault::None).unwrap();
            std::fs::write(dir.join(format!("{name}.png")),render::png_bytes(img).unwrap()).unwrap();
        }
    }
    let mut uv=mapped.clone();let mut s=lighting::surface(&uv,&id).unwrap();s.mapping.projection=mesh_texture::Projection::Uv;
    let l=lighting::light(&uv);assert!(lighting::set(&mut uv,&id,s,l).is_err(),"UV-free mesh does not silently accept UV mode");
    let mut illegal=mapped.clone();let mut s=lighting::surface(&illegal,&id).unwrap();s.maps.height=Some("numeric".into());
    let l=lighting::light(&illegal);assert!(lighting::set(&mut illegal,&id,s,l).is_err());
}

#[test]
#[ignore="native off-screen triplanar secondary optical material proof"]
fn scoped_triplanar_reflected_offscreen_material_native(){
    use aetherflow_headless::{document::Time,gpu_scene,lighting,render,primitives,media};
    let scratch=Scratch::new();let root=&scratch.root;
    let mut d=editor::blank();let c=d.composition_mut();c.width=256;c.height=144;c.layers.clear();c.layer_order.clear();
    let base=root.join("red-blue.png");
    image::RgbImage::from_fn(32,32,|x,y|if (x/8+y/8)%2==0{image::Rgb([230,25,15])}else{image::Rgb([25,50,230])}).save(&base).unwrap();
    d.assets.push(media::import(&base,root,"secondary-chart".into()).unwrap());
    for f in ["project-items.v1","media-sources.v1"]{editor::feature(&mut d,f);}
    let (mut d,target)=primitives::add(&d,"cube").unwrap();
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==target).unwrap();let tr=l.object_transform.as_mut().unwrap();
    tr.position=[245.,72.,200.];tr.rotation=[0.,90.,0.];tr.scale=[0.25;3];
    let (mut d,mirror)=primitives::add(&d,"cube").unwrap();
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==mirror).unwrap();let tr=l.object_transform.as_mut().unwrap();
    tr.position=[128.,72.,0.];tr.rotation=[0.;3];tr.scale=[3.,3.,0.01];
    let light=lighting::Light{ambient:0.9,intensity:0.,..Default::default()};
    lighting::set(&mut d,&mirror,lighting::Surface{enabled:true,color:[0.9;3],model:lighting::Model::MetallicRoughness,metallic:1.,roughness:0.04,..Default::default()},light.clone()).unwrap();
    lighting::set(&mut d,&target,lighting::Surface{enabled:true,color:[1.;3],model:lighting::Model::MetallicRoughness,roughness:0.8,..Default::default()},light).unwrap();
    editor::feature(&mut d,"render-engine-properties.v1");
    {let q=&mut d.composition_mut().render_engine;q.preview.environment_reflections=false;q.final_render.environment_reflections=false;q.final_render.direct_shadows=false;q.final_render.direct_lights=false;q.final_render.scene_reflections=true;}
    let mapped=grazing_renderer_native::grazing_edit_native(d.clone(),root,"Offscreen triplanar",json!({"kind":"surfaceSettings","layer":target,"settings":{"texture":{"kind":"image","assetId":"secondary-chart"},"mapping":{"projection":"triplanar","address":"repeat","scale":[1,1],"offset":[0,0]}}}));
    let draw=|d:&aetherflow_headless::document::Document|{
        gpu_scene::take_used();let image=render::at_time_gpu_cancelable(d,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap();assert!(gpu_scene::take_used());image
    };
    let numeric=grazing_renderer_native::grazing_edit_native(mapped.clone(),root,"Offscreen triplanar numeric",json!({"kind":"surfaceSettings","layer":target,"settings":{"occlusionSource":{"kind":"image","assetId":"secondary-chart"},"roughnessSource":{"kind":"image","assetId":"secondary-chart"}}}));
    let a=draw(&d);let b=draw(&mapped);let c=draw(&numeric);
    assert!(a.pixels.iter().zip(&b.pixels).filter(|(a,b)|a[..3].iter().zip(&b[..3]).any(|(x,y)|(x-y).abs()>0.01)).count()>30);
    assert!(b.pixels.iter().zip(&c.pixels).filter(|(a,b)|a[..3].iter().zip(&b[..3]).any(|(x,y)|(x-y).abs()>0.01)).count()>30,"actual offcamera numeric map affects secondary radiance");
    assert!(b.pixels.iter().filter(|p|p[0]>p[2]*2.0&&p[0]>0.02).count()>10);
    assert!(b.pixels.iter().filter(|p|p[2]>p[0]*2.0&&p[2]>0.02).count()>10);
    let mut off=mapped.clone();off.composition_mut().render_engine.final_render.scene_reflections=false;
    let mut flat=d.clone();flat.composition_mut().render_engine.final_render.scene_reflections=false;
    assert_eq!(draw(&off).pixels,draw(&flat).pixels,"material has no on-camera pixels");
    let mut cpu=vec![[0.;4];(mapped.composition().width*mapped.composition().height) as usize];
    let layers=mapped.composition().layers.iter().collect::<Vec<_>>();
    aetherflow_headless::scene3d::composite_cpu(&mapped,&layers,Time::new(0,1).unwrap(),&mut cpu,0).unwrap();
    assert!(cpu.iter().filter(|p|p[0]>p[2]*2.0&&p[0]>0.02).count()>10,"CPU reflected red");
    assert!(cpu.iter().filter(|p|p[2]>p[0]*2.0&&p[2]>0.02).count()>10,"CPU reflected blue");
    if let Some(dir)=std::env::var_os("AF_TRIPLANAR_PROOF"){
        let dir=PathBuf::from(dir);std::fs::create_dir_all(&dir).unwrap();
        for (name,doc,img) in [("Mirror neutral",&d,&a),("Mirror projected",&mapped,&b),("Mirror numeric",&numeric,&c)]{
            let portable=portable_scene_control_fixture(doc,&dir);
            storage::SaveTarget::new(dir.join(format!("{name}.afp"))).unwrap().save(&portable,storage::Fault::None).unwrap();
            std::fs::write(dir.join(format!("{name}.png")),render::png_bytes(img).unwrap()).unwrap();
        }
    }
}

#[test]
#[ignore="native triplanar opposing axes, scaled/rotated instances and continuous beveled source"]
fn scoped_triplanar_native_pose_and_bevel(){
    use aetherflow_headless::{document::Time,gpu_scene,lighting,render,media,primitives};
    let scratch=Scratch::new();let root=&scratch.root;
    let mut d=editor::blank();let c=d.composition_mut();c.width=320;c.height=240;c.layers.clear();c.layer_order.clear();
    let chart=root.join("signed-projection.png");
    image::RgbImage::from_fn(48,48,|x,y|image::Rgb([(25+x*4) as u8,(20+y*4) as u8,80])).save(&chart).unwrap();
    d.assets.push(media::import(&chart,root,"signed-axis-image".into()).unwrap());
    for f in ["project-items.v1","media-sources.v1"]{editor::feature(&mut d,f);}
    let (mut d,id)=primitives::add(&d,"cube").unwrap();
    let t=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap();
    t.position=[160.,120.,0.];t.rotation=[0.;3];t.scale=[0.5;3];
    lighting::set(&mut d,&id,lighting::Surface{enabled:true,model:lighting::Model::MetallicRoughness,color:[1.;3],roughness:1.,..Default::default()},lighting::Light{ambient:1.,intensity:0.,..Default::default()}).unwrap();
    editor::feature(&mut d,"render-engine-properties.v1");
    {let q=&mut d.composition_mut().render_engine;q.final_render.direct_lights=false;q.final_render.direct_shadows=false;q.final_render.environment_diffuse=false;q.final_render.environment_reflections=false;q.final_render.scene_reflections=false;q.preview=q.final_render.clone();}
    let edit=|doc,layer:&str,name:&str|grazing_renderer_native::grazing_edit_native(doc,root,name,json!({"kind":"surfaceSettings","layer":layer,"settings":{"texture":{"kind":"image","assetId":"signed-axis-image"},"mapping":{"projection":"triplanar","address":"clamp","scale":[1,1],"offset":[0,0]}}}));
    let d=edit(d,&id,"Signed axis cube");
    let draw=|doc:&aetherflow_headless::document::Document|{
        gpu_scene::take_used();let pixels=render::at_time_gpu_cancelable(doc,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap();assert!(gpu_scene::take_used());pixels
    };
    let front=draw(&d);
    for rotation in [[0.,180.,0.],[0.,90.,0.],[0.,-90.,0.]]{
        let mut moved=d.clone();moved.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap().rotation=rotation;
        let opposite=draw(&moved);
        let mut delta=0.;let mut count=0;
        for y in 103..137{for x in 143..177{let p=y*320+x;let a=front.pixels[p];let b=opposite.pixels[p];assert!(a[3]>0.99&&b[3]>0.99);delta+=a[..3].iter().zip(&b[..3]).map(|(x,y)|(x-y).abs()).sum::<f32>();count+=3;}}
        let mean=delta/count as f32;eprintln!("signed axis {rotation:?} camera-core mean {mean}");assert!(mean<0.02);
    }
    let mut scaled=d.clone();let t=scaled.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap();
    t.position=[190.,130.,0.];t.scale=[0.75,0.6,0.5];
    let scaled=draw(&scaled);
    let a=front.pixels[120*320+160];let b=scaled.pixels[130*320+190];assert!(a[3]>0.99&&b[3]>0.99);
    for (x,y) in a[..3].iter().zip(&b[..3]){assert!((x-y).abs()<0.025);}
    if let Some(dir)=std::env::var_os("AF_TRIPLANAR_PROOF"){
        let dir=PathBuf::from(dir);std::fs::create_dir_all(&dir).unwrap();
        let mut b=editor::blank();let comp=b.composition_mut();comp.width=320;comp.height=240;comp.layers.clear();comp.layer_order.clear();
        b.assets.push(media::import(&chart,root,"signed-axis-image".into()).unwrap());
        for f in ["project-items.v1","media-sources.v1"]{editor::feature(&mut b,f);}
        let b=grazing_renderer_native::native_beveled_relief_asset(b,root,"projected-bevel",[150.,100.],48.,14.,[160.,120.,0.],[15.,30.,0.]);
        let b=edit(b,"projected-bevel","Actual bevel triplanar");
        let image=draw(&b);assert!(image.pixels.iter().filter(|p|p[3]>0.99).count()>500);
        let portable=portable_scene_control_fixture(&b,&dir);
        storage::SaveTarget::new(dir.join("Bevel projected.afp")).unwrap().save(&portable,storage::Fault::None).unwrap();
        std::fs::write(dir.join("Bevel projected.png"),render::png_bytes(&image).unwrap()).unwrap();
        let mut profile=Vec::new();for _ in 0..5{let begin=std::time::Instant::now();let _=draw(&b);profile.push(begin.elapsed().as_secs_f64()*1000.);}
        eprintln!("bevel triplanar full warm milliseconds {profile:?}");
    }
}

#[test]
#[ignore="native triplanar raw Height + true certified closed geometry + primary/depth/shadow/reflection and adaptive cache"]
fn scoped_triplanar_welded_height_native(){
    use aetherflow_headless::{document::Time,gpu_scene,lighting,render,media,primitives,scene_lights,scene_render_settings,profile_capture};
    let scratch=Scratch::new();let root=&scratch.root;
    let mut d=editor::blank();let c=d.composition_mut();c.width=480;c.height=320;c.layers.clear();c.layer_order.clear();
    let height=root.join("triplanar-height.png");let base=root.join("triplanar-color.png");
    image::GrayImage::from_fn(128,128,|x,y|{
        let h=0.65+0.30*(x as f64*0.055).sin()*(y as f64*0.048).cos();image::Luma([(h*255.).round() as u8])
    }).save(&height).unwrap();
    image::RgbImage::from_fn(128,128,|x,y|{
        let h=0.65+0.30*(x as f64*0.055).sin()*(y as f64*0.048).cos();image::Rgb([(80.+h*150.) as u8,(60.+h*120.) as u8,(45.+h*100.) as u8])
    }).save(&base).unwrap();
    for (path,id) in [(&height,"tri-height"),(&base,"tri-color")]{d.assets.push(media::import(path,root,id.into()).unwrap());}
    for f in ["project-items.v1","media-sources.v1","render-engine-properties.v1"]{editor::feature(&mut d,f);}
    let (mut d,id)=primitives::add(&d,"cube").unwrap();
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();let tr=l.object_transform.as_mut().unwrap();
    tr.position=[240.,160.,0.];tr.scale=[0.55,0.55,0.25];tr.rotation=[20.,43.,0.];
    let light=lighting::Light{ambient:0.12,intensity:1.,direction:[0.8,0.2,0.6],..Default::default()};
    lighting::set(&mut d,&id,lighting::Surface{enabled:true,color:[1.;3],model:lighting::Model::MetallicRoughness,roughness:0.75,..Default::default()},light).unwrap();
    let flat=grazing_edit_native(d,root,"Triplanar base",json!({"kind":"surfaceSettings","layer":id,"settings":{"texture":{"kind":"image","assetId":"tri-color"},"mapping":{"projection":"triplanar","address":"repeat","scale":[1,1],"offset":[0,0]}}}));
    let before=flat.assets.clone();
    let args=json!({"kind":"surfaceSettings","layer":id,"settings":{"heightSource":{"kind":"image","assetId":"tri-height"},"displacement":0.16,"displacementDirection":"closedSurfaceNormal"}});
    let relieved=grazing_edit_native(flat.clone(),root,"Triplanar welded Height",args);
    assert_eq!(relieved.assets,before);assert!(relieved.required_features.iter().any(|f|f=="triplanar-height.v1"));
    let s=lighting::surface(&relieved,&id).unwrap();assert_eq!(s.maps.height.as_deref(),Some("tri-height"));
    let t=Time::new(0,1).unwrap();
    let draw=|doc:&aetherflow_headless::document::Document|{
        gpu_scene::take_used();let image=render::at_time_gpu_cancelable(doc,t,&||false).unwrap().readback_image().unwrap();assert!(gpu_scene::take_used());image
    };
    let a=draw(&flat);let b=draw(&relieved);
    assert!(a.pixels.iter().zip(&b.pixels).filter(|(a,b)|a[..3].iter().zip(&b[..3]).any(|(x,y)|(x-y).abs()>0.015)).count()>100);
    // Neutral Amount is exactly the old projection path, not a second
    // raster variant or a lingering data-map lighting multiplier.
    let mut zero=relieved.clone();let mut s=lighting::surface(&zero,&id).unwrap();s.maps.displacement=0.;let l=lighting::light(&zero);
    lighting::set(&mut zero,&id,s,l).unwrap();assert_eq!(draw(&zero).pixels,a.pixels);
    let mut side=relieved.clone();let mut side_base=zero.clone();
    for doc in [&mut side,&mut side_base]{
        let tr=doc.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap();tr.rotation=[0.,90.,0.];
    }
    let side0=draw(&side_base);let side1=draw(&side);
    let silhouette=side0.pixels.iter().zip(&side1.pixels).filter(|(a,b)|(a[3]-b[3]).abs()>0.1).count();
    eprintln!("projected Height grazing silhouette pixel delta {silhouette}");
    assert!(silhouette>5,"actual grazing displaced silhouette");
    let mut cpu=vec![[0.;4];(relieved.composition().width*relieved.composition().height) as usize];
    let layers=relieved.composition().layers.iter().collect::<Vec<_>>();
    aetherflow_headless::scene3d::composite_cpu(&relieved,&layers,t,&mut cpu,0).unwrap();
    let core=cpu.iter().zip(&b.pixels).filter(|(a,b)|a[3]>0.999&&b[3]>0.999).collect::<Vec<_>>();
    assert!(core.len()>100);
    let mean=core.iter().map(|(a,b)|a[..3].iter().zip(&b[..3]).map(|(x,y)|(x-y).abs()).sum::<f32>()/3.).sum::<f32>()/core.len() as f32;
    eprintln!("actual CPU/native projected Height core RGB difference {mean}");assert!(mean<0.025);
    let mut motion=relieved.clone();render::request_cpu_projected_preview(&mut motion);scene_render_settings::request_closed_relief_motion(&mut motion);
    let cap=profile_capture::begin();let _=render::at_time_gpu_preview_cancelable(&motion,t,4,&||false).unwrap().readback_image().unwrap();let report=cap.finish_report();
    assert!(report.counters.iter().any(|c|c.label=="3D closed relief motion faces"&&c.sum>0));
    let cap=profile_capture::begin();let p=render::at_time_gpu_preview_cancelable(&relieved,t,1,&||false).unwrap().readback_image().unwrap();let report=cap.finish_report();
    assert!(report.counters.iter().any(|c|c.label=="3D triplanar world relief cache hit"&&c.sum>0));
    assert!(p.pixels.iter().zip(&b.pixels).all(|(a,b)|a[3]==b[3]));
    let mut equal=relieved.clone();let q=&mut equal.composition_mut().render_engine;q.preview=q.final_render.clone();
    assert_eq!(render::at_time_gpu_preview_cancelable(&equal,t,1,&||false).unwrap().readback_image().unwrap().pixels,draw(&equal).pixels);
    assert_eq!(draw(&relieved).pixels,b.pixels);
    let (mut sh,receiver)=primitives::add(&relieved,"cube").unwrap();
    let tr=sh.composition_mut().layers.iter_mut().find(|l|l.id==receiver).unwrap().object_transform.as_mut().unwrap();tr.position=[240.,160.,-110.];tr.scale=[2.3,1.8,0.01];
    lighting::set(&mut sh,&receiver,lighting::Surface{model:lighting::Model::MetallicRoughness,color:[0.72;3],roughness:0.85,..Default::default()},lighting::Light{ambient:0.,intensity:0.,..Default::default()}).unwrap();
    let (mut sh,lid)=scene_lights::create(&sh,scene_lights::Kind::Point).unwrap();
    let l=sh.composition_mut().layers.iter_mut().find(|l|l.id==lid).unwrap();l.object_transform.as_mut().unwrap().position=[90.,110.,160.];
    let ls=l.light.as_mut().unwrap();ls.distance=460.;ls.intensity=1.;ls.shadows=true;
    let shadow=draw(&sh);let mut plain=sh.clone();let mut surf=lighting::surface(&plain,&id).unwrap();surf.maps.displacement=0.;let light=lighting::light(&plain);
    lighting::set(&mut plain,&id,surf,light).unwrap();let control=draw(&plain);
    let moved=shadow.pixels.iter().zip(&control.pixels).enumerate().filter(|(i,(x,y))|x[3]>0.99&&y[3]>0.99&&a.pixels[*i][3]<0.01&&b.pixels[*i][3]<0.01&&(x[0]-y[0]).abs()>0.002).count();
    eprintln!("independent external receiver shadow geometry delta {moved}");assert!(moved>5);
    let mut no_shadow=sh.clone();no_shadow.composition_mut().layers.iter_mut().find(|l|l.id==lid).unwrap().light.as_mut().unwrap().shadows=false;
    let lit=draw(&no_shadow);let shadowed=lit.pixels.iter().zip(&shadow.pixels).enumerate().filter(|(i,(x,y))|a.pixels[*i][3]<0.01&&b.pixels[*i][3]<0.01&&x[0]>y[0]+0.005).count();
    eprintln!("actual external cast shadow pixels {shadowed}");assert!(shadowed>20);
    if let Some(dir)=std::env::var_os("AF_TRIPLANAR_HEIGHT_PROOF"){
        let dir=PathBuf::from(dir);std::fs::create_dir_all(&dir).unwrap();
        for (name,doc,img) in [("Projected flat",&flat,&a),("Projected relief",&relieved,&b),("Projected relief shadow",&sh,&shadow)]{
            let portable=portable_scene_control_fixture(doc,&dir);
            storage::SaveTarget::new(dir.join(format!("{name}.afp"))).unwrap().save(&portable,storage::Fault::None).unwrap();
            std::fs::write(dir.join(format!("{name}.png")),render::png_bytes(img).unwrap()).unwrap();
        }
    }
}

#[test]
#[ignore="native triplanar geometric Height reflected offscreen bevel, exact zero and unchanged source"]
fn scoped_triplanar_welded_height_reflects_actual_bevel(){
    use aetherflow_headless::{document::Time,gpu_scene,lighting,render,media,primitives};
    let scratch=Scratch::new();let root=&scratch.root;
    let mut d=editor::blank();let c=d.composition_mut();c.width=256;c.height=144;c.layers.clear();c.layer_order.clear();
    let base=root.join("stone-base.png");let height=root.join("stone-height.png");
    image::RgbImage::from_pixel(128,128,image::Rgb([220,45,15])).save(&base).unwrap();
    image::GrayImage::from_fn(128,128,|x,y|image::Luma([if (x/17+y/13)%2==0{255}else{160}])).save(&height).unwrap();
    for (path,id) in [(&base,"stone-base"),(&height,"stone-height")]{d.assets.push(media::import(path,root,id.into()).unwrap());}
    for f in ["project-items.v1","media-sources.v1","render-engine-properties.v1"]{editor::feature(&mut d,f);}
    let d=grazing_renderer_native::native_beveled_relief_asset(d,root,"tri-target",[84.,64.],60.,16.,[305.,72.,200.],[0.,90.,0.]);
    let (mut d,mirror)=primitives::add(&d,"cube").unwrap();
    let tr=d.composition_mut().layers.iter_mut().find(|l|l.id==mirror).unwrap().object_transform.as_mut().unwrap();tr.position=[128.,72.,0.];tr.scale=[3.,3.,0.01];
    let light=lighting::Light{ambient:0.75,intensity:0.,..Default::default()};
    lighting::set(&mut d,&mirror,lighting::Surface{enabled:true,color:[0.9;3],model:lighting::Model::MetallicRoughness,metallic:1.,roughness:0.04,..Default::default()},light.clone()).unwrap();
    lighting::set(&mut d,"tri-target",lighting::Surface{enabled:true,color:[1.;3],model:lighting::Model::MetallicRoughness,roughness:0.8,smooth:true,..Default::default()},light).unwrap();
    {let q=&mut d.composition_mut().render_engine;q.final_render.environment_reflections=false;q.final_render.direct_shadows=false;q.final_render.direct_lights=false;q.final_render.scene_reflections=true;q.preview=q.final_render.clone();}
    let mapped=grazing_edit_native(d,root,"Offscreen projected bevel",json!({"kind":"surfaceSettings","layer":"tri-target","settings":{"texture":{"kind":"image","assetId":"stone-base"},"mapping":{"projection":"triplanar","address":"repeat","scale":[1,1],"offset":[0,0]}}}));
    let relieved=grazing_edit_native(mapped.clone(),root,"Offscreen projected bevel relief",json!({"kind":"surfaceSettings","layer":"tri-target","settings":{"heightSource":{"kind":"image","assetId":"stone-height"},"displacement":0.12,"displacementDirection":"closedSurfaceNormal"}}));
    assert_eq!(mapped.assets,relieved.assets);
    let draw=|doc:&aetherflow_headless::document::Document|{
        gpu_scene::take_used();let pixels=render::at_time_gpu_cancelable(doc,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap();assert!(gpu_scene::take_used());pixels
    };
    let a=draw(&mapped);let b=draw(&relieved);
    let red=|p:&[f32;4]|p[0]>p[2]*2.&&p[0]>0.02;
    assert!(a.pixels.iter().filter(|p|red(p)).count()>10);
    assert!(b.pixels.iter().filter(|p|red(p)).count()>10);
    let coverage=a.pixels.iter().zip(&b.pixels).filter(|(a,b)|red(a)!=red(b)).count();
    let rgb=a.pixels.iter().zip(&b.pixels).filter(|(a,b)|a[..3].iter().zip(&b[..3]).any(|(x,y)|(x-y).abs()>0.004)).count();
    eprintln!("actual offscreen projected Height changed {coverage} reflected target coverage and {rgb} RGB pixels");
    assert!(rgb>20,"uniform source color and unchanged lighting; actual displaced reflected shape/radiance");
    let mut off_a=mapped.clone();let mut off_b=relieved.clone();
    for doc in [&mut off_a,&mut off_b]{doc.composition_mut().render_engine.final_render.scene_reflections=false;}
    assert_eq!(draw(&off_a).pixels,draw(&off_b).pixels,"off-camera geometry cannot affect direct pixels when reflections disabled");
}

#[test]
#[ignore="actual UV-free oriented triplanar normal material primary native GPU and independent CPU"]
fn scoped_triplanar_oriented_normal_native(){
    use aetherflow_headless::{document::Time,gpu_scene,lighting,render,media};
    let scratch=Scratch::new();let root=&scratch.root;let mut d=editor::blank();let c=d.composition_mut();c.width=320;c.height=240;c.layers.clear();c.layer_order.clear();
    let obj=root.join("normal-no-uv.obj");std::fs::write(&obj,"v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nf 1 2 3\nf 1 3 4\n").unwrap();
    let base=root.join("normal-base.png");image::RgbImage::from_pixel(32,32,image::Rgb([185,160,130])).save(&base).unwrap();
    let normal=root.join("normal-slopes.png");image::RgbImage::from_fn(32,32,|x,y|image::Rgb([(160+x*2) as u8,(110+y) as u8,235])).save(&normal).unwrap();
    for (path,id) in [(&obj,"normal-no-uv"),(&base,"normal-base"),(&normal,"normal-slopes")]{d.assets.push(media::import(path,root,id.into()).unwrap());}
    for f in ["project-items.v1","media-sources.v1","render-engine-properties.v1"]{editor::feature(&mut d,f);}
    let (id,Command::ReplaceDocument{document})=editor::instance(&d,"normal-no-uv").unwrap()else{panic!()};d=aetherflow_headless::scene3d::toggle(&document,&[id.clone()],true).unwrap();
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();l.size=[160.,160.];let tr=l.object_transform.as_mut().unwrap();tr.position=[160.,120.,0.];tr.rotation=[15.,30.,0.];tr.scale=[1.1,0.75,0.9];
    lighting::set(&mut d,&id,lighting::Surface{enabled:true,color:[1.;3],model:lighting::Model::MetallicRoughness,roughness:0.7,..Default::default()},lighting::Light{ambient:0.08,intensity:1.,direction:[0.8,0.15,0.6],..Default::default()}).unwrap();
    let flat=grazing_edit_native(d,root,"Projected normal base",json!({"kind":"surfaceSettings","layer":id,"settings":{"texture":{"kind":"image","assetId":"normal-base"},"mapping":{"projection":"triplanar","address":"clamp","scale":[1,1],"offset":[0,0]}}}));
    let operation=json!({"kind":"surfaceSettings","layer":id,"settings":{"normalSource":{"kind":"image","assetId":"normal-slopes"}}});
    let session=Session::new(flat.clone()).unwrap();let comp=flat.composition().id.clone();let mut grant=Grant::read_only(&session,&[comp.clone()]).unwrap();
    grant.allow_creative(&session,&[comp.clone()],scratch.resources(),false).unwrap();grant.allow_asset_sources(&session,&["normal-base".into()]).unwrap();
    let mut denied=Headless::new(session,grant).unwrap();let ctx=context(&mut denied);
    assert_eq!(invoke(&mut denied,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":operation})).unwrap_err().code,"PERMISSION_DENIED");drop(denied);
    let mapped=grazing_edit_native(flat.clone(),root,"Projected oriented normal",operation);
    let mut flipped=mapped.clone();let mut surf=lighting::surface(&flipped,&id).unwrap();surf.mapping.scale=[-1.,1.];surf.mapping.offset=[1.,0.];let light=lighting::light(&flipped);lighting::set(&mut flipped,&id,surf,light).unwrap();
    let t=Time::new(0,1).unwrap();let draw=|doc:&aetherflow_headless::document::Document|{
        gpu_scene::take_used();let image=render::at_time_gpu_cancelable(doc,t,&||false).unwrap().readback_image().unwrap();assert!(gpu_scene::take_used());image
    };
    let a=draw(&flat);let b=draw(&mapped);let c=draw(&flipped);
    for (x,y) in [(&a,&b),(&b,&c)]{
        assert!(x.pixels.iter().zip(&y.pixels).all(|(a,b)|a[3]==b[3]));
        let changed=x.pixels.iter().zip(&y.pixels).filter(|(a,b)|a[..3].iter().zip(&b[..3]).any(|(x,y)|(x-y).abs()>0.01)).count();
        eprintln!("actual normal/algebra sign changed {changed} RGB pixels");assert!(changed>100);
    }
    for (doc,gpu) in [(&mapped,&b),(&flipped,&c)]{
        let mut cpu=vec![[0.;4];(doc.composition().width*doc.composition().height) as usize];let layers=doc.composition().layers.iter().collect::<Vec<_>>();
        aetherflow_headless::scene3d::composite_cpu(doc,&layers,t,&mut cpu,0).unwrap();
        let core=cpu.iter().zip(&gpu.pixels).filter(|(a,b)|a[3]>0.999&&b[3]>0.999).collect::<Vec<_>>();
        assert!(core.len()>100);
        let mean=core.iter().map(|(a,b)|a[..3].iter().zip(&b[..3]).map(|(x,y)|(x-y).abs()).sum::<f32>()/3.).sum::<f32>()/core.len() as f32;
        eprintln!("actual oriented normal CPU/native core RGB error {mean}");assert!(mean<0.015);
        let mut equal=doc.clone();let q=&mut equal.composition_mut().render_engine;q.preview=q.final_render.clone();
        assert_eq!(render::at_time_gpu_preview_cancelable(&equal,t,1,&||false).unwrap().readback_image().unwrap().pixels,draw(&equal).pixels);
    }
    let cleared=grazing_edit_native(mapped.clone(),root,"Clear projected normal",json!({"kind":"surfaceSettings","layer":id,"settings":{"normalSource":{"kind":"clear"}}}));
    assert_eq!(draw(&cleared).pixels,a.pixels);
    if let Some(dir)=std::env::var_os("AF_TRIPLANAR_NORMAL_PROOF"){
        let dir=PathBuf::from(dir);std::fs::create_dir_all(&dir).unwrap();
        for (name,doc,img) in [("Normal off",&flat,&a),("Projected normal",&mapped,&b),("Signed flip",&flipped,&c)]{
            let portable=portable_scene_control_fixture(doc,&dir);storage::SaveTarget::new(dir.join(format!("{name}.afp"))).unwrap().save(&portable,storage::Fault::None).unwrap();
            std::fs::write(dir.join(format!("{name}.png")),render::png_bytes(img).unwrap()).unwrap();
        }
    }
}
#[test]
#[ignore="actual oriented triplanar normal in opaque reflected offscreen material hit"]
fn scoped_triplanar_oriented_normal_secondary(){
    use aetherflow_headless::{document::Time,gpu_scene,lighting,render,media,primitives};
    let scratch=Scratch::new();let root=&scratch.root;let mut d=editor::blank();let c=d.composition_mut();c.width=256;c.height=144;c.layers.clear();c.layer_order.clear();
    let base=root.join("target.png");image::RgbImage::from_pixel(32,32,image::Rgb([210,145,80])).save(&base).unwrap();
    let normal=root.join("slope.png");image::RgbImage::from_pixel(32,32,image::Rgb([230,128,200])).save(&normal).unwrap();
    for (path,id) in [(&base,"target-color"),(&normal,"target-normal")]{d.assets.push(media::import(path,root,id.into()).unwrap());}
    for f in ["project-items.v1","media-sources.v1","render-engine-properties.v1"]{editor::feature(&mut d,f);}
    let (mut d,target)=primitives::add(&d,"cube").unwrap();
    let tr=d.composition_mut().layers.iter_mut().find(|l|l.id==target).unwrap().object_transform.as_mut().unwrap();tr.position=[245.,72.,200.];tr.rotation=[0.,90.,0.];tr.scale=[0.25;3];
    let (mut d,mirror)=primitives::add(&d,"cube").unwrap();
    let tr=d.composition_mut().layers.iter_mut().find(|l|l.id==mirror).unwrap().object_transform.as_mut().unwrap();tr.position=[128.,72.,0.];tr.scale=[3.,3.,0.01];
    let light=lighting::Light{ambient:0.12,intensity:1.,direction:[0.8,0.2,0.6],..Default::default()};
    lighting::set(&mut d,&mirror,lighting::Surface{enabled:true,color:[0.9;3],model:lighting::Model::MetallicRoughness,metallic:1.,roughness:0.04,..Default::default()},light.clone()).unwrap();
    lighting::set(&mut d,&target,lighting::Surface{enabled:true,color:[1.;3],model:lighting::Model::MetallicRoughness,roughness:0.8,..Default::default()},light).unwrap();
    {let q=&mut d.composition_mut().render_engine;q.final_render.direct_shadows=false;q.final_render.direct_lights=true;q.final_render.environment_reflections=false;q.final_render.scene_reflections=true;q.preview=q.final_render.clone();}
    let flat=grazing_edit_native(d,root,"Offscreen normal base",json!({"kind":"surfaceSettings","layer":target,"settings":{"texture":{"kind":"image","assetId":"target-color"},"mapping":{"projection":"triplanar","address":"clamp","scale":[1,1],"offset":[0,0]}}}));
    let mapped=grazing_edit_native(flat.clone(),root,"Offscreen projected normal",json!({"kind":"surfaceSettings","layer":target,"settings":{"normalSource":{"kind":"image","assetId":"target-normal"}}}));
    let t=Time::new(0,1).unwrap();let draw=|doc:&aetherflow_headless::document::Document|{
        gpu_scene::take_used();let image=render::at_time_gpu_cancelable(doc,t,&||false).unwrap().readback_image().unwrap();assert!(gpu_scene::take_used());image
    };
    let a=draw(&flat);let b=draw(&mapped);
    let changed=a.pixels.iter().zip(&b.pixels).filter(|(a,b)|a[..3].iter().zip(&b[..3]).any(|(x,y)|(x-y).abs()>0.01)).count();
    eprintln!("actual offscreen projected normal changed {changed} reflected RGB pixels");assert!(changed>20);
    let mut off_a=flat.clone();let mut off_b=mapped.clone();
    for doc in [&mut off_a,&mut off_b]{doc.composition_mut().render_engine.final_render.scene_reflections=false;}
    assert_eq!(draw(&off_a).pixels,draw(&off_b).pixels);
    let mut cpu=vec![[0.;4];(mapped.composition().width*mapped.composition().height) as usize];let layers=mapped.composition().layers.iter().collect::<Vec<_>>();
    aetherflow_headless::scene3d::composite_cpu(&mapped,&layers,t,&mut cpu,0).unwrap();
    let target_pixels=cpu.iter().zip(&b.pixels).filter(|(x,y)|x[0]>x[2]*1.3&&y[0]>y[2]*1.3&&x[0]>0.01&&y[0]>0.01).collect::<Vec<_>>();
    assert!(target_pixels.len()>20);
    let mean=target_pixels.iter().map(|(x,y)|x[..3].iter().zip(&y[..3]).map(|(a,b)|(a-b).abs()).sum::<f32>()/3.).sum::<f32>()/target_pixels.len() as f32;
    eprintln!("actual offscreen normal CPU/native reflected target RGB mean error {mean}");
    assert!(mean<0.035);
    if let Some(dir)=std::env::var_os("AF_TRIPLANAR_NORMAL_PROOF"){
        let dir=PathBuf::from(dir);std::fs::create_dir_all(&dir).unwrap();
        for (name,doc,img) in [("Mirror normal off",&flat,&a),("Mirror projected normal",&mapped,&b)]{
            let portable=portable_scene_control_fixture(doc,&dir);storage::SaveTarget::new(dir.join(format!("{name}.afp"))).unwrap().save(&portable,storage::Fault::None).unwrap();
            std::fs::write(dir.join(format!("{name}.png")),render::png_bytes(img).unwrap()).unwrap();
        }
    }
}

#[test]
#[ignore="native actual welded triplanar Height with independently enabled projected tangent normal"]
fn scoped_triplanar_height_plus_normal_native(){
    use aetherflow_headless::{document::Time,gpu_scene,lighting,render,media,primitives};
    let scratch=Scratch::new();let root=&scratch.root;let mut d=editor::blank();let c=d.composition_mut();c.width=320;c.height=240;c.layers.clear();c.layer_order.clear();
    let base=root.join("stone.png");image::RgbImage::from_pixel(64,64,image::Rgb([150,125,96])).save(&base).unwrap();
    let height=root.join("height.png");image::GrayImage::from_fn(64,64,|x,y|image::Luma([((0.55+0.35*(x as f64*0.11).sin()*(y as f64*0.09).cos())*255.).round() as u8])).save(&height).unwrap();
    let normal=root.join("tangent.png");image::RgbImage::from_fn(64,64,|x,y|{
        let dx=(x as f64*0.11).cos()*(y as f64*0.09).cos()*0.65;let dy=-(x as f64*0.11).sin()*(y as f64*0.09).sin()*0.55;
        let len=(1.+dx*dx+dy*dy).sqrt();image::Rgb([((0.5-dx/len*0.5)*255.).round() as u8,((0.5-dy/len*0.5)*255.).round() as u8,((0.5+0.5/len)*255.).round() as u8])
    }).save(&normal).unwrap();
    for (path,id) in [(&base,"stone-color"),(&height,"stone-height"),(&normal,"stone-normal")]{d.assets.push(media::import(path,root,id.into()).unwrap());}
    for f in ["project-items.v1","media-sources.v1","render-engine-properties.v1"]{editor::feature(&mut d,f);}
    let (mut d,id)=primitives::add(&d,"cube").unwrap();
    let tr=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap();tr.position=[160.,120.,0.];tr.rotation=[25.,35.,0.];tr.scale=[0.6,0.6,0.28];
    lighting::set(&mut d,&id,lighting::Surface{enabled:true,color:[1.;3],model:lighting::Model::MetallicRoughness,roughness:0.7,smooth:true,..Default::default()},lighting::Light{ambient:0.1,intensity:1.,direction:[0.8,0.2,0.6],..Default::default()}).unwrap();
    let relief=grazing_edit_native(d,root,"Projected physical Height",json!({"kind":"surfaceSettings","layer":id,"settings":{"texture":{"kind":"image","assetId":"stone-color"},"mapping":{"projection":"triplanar","address":"repeat","scale":[1,1],"offset":[0,0]},"heightSource":{"kind":"image","assetId":"stone-height"},"displacement":0.16,"displacementDirection":"closedSurfaceNormal"}}));
    let both=grazing_edit_native(relief.clone(),root,"Projected physical Height and tangent normal",json!({"kind":"surfaceSettings","layer":id,"settings":{"normalSource":{"kind":"image","assetId":"stone-normal"}}}));
    let t=Time::new(0,1).unwrap();let draw=|doc:&aetherflow_headless::document::Document|{
        gpu_scene::take_used();let image=render::at_time_gpu_cancelable(doc,t,&||false).unwrap().readback_image().unwrap();assert!(gpu_scene::take_used());image
    };
    let a=draw(&relief);let b=draw(&both);
    assert!(a.pixels.iter().zip(&b.pixels).all(|(a,b)|a[3]==b[3]),"normal may not change actual displaced coverage");
    assert!(a.pixels.iter().zip(&b.pixels).filter(|(a,b)|a[..3].iter().zip(&b[..3]).any(|(x,y)|(x-y).abs()>0.01)).count()>100);
    let mut cleared=both.clone();let mut s=lighting::surface(&cleared,&id).unwrap();s.maps.normal=None;let light=lighting::light(&cleared);lighting::set(&mut cleared,&id,s,light).unwrap();
    assert_eq!(draw(&cleared).pixels,a.pixels);
    if let Some(dir)=std::env::var_os("AF_TRIPLANAR_NORMAL_PROOF"){
        let dir=PathBuf::from(dir);std::fs::create_dir_all(&dir).unwrap();
        for (name,doc,img) in [("Welded Height alone",&relief,&a),("Welded Height and normal",&both,&b)]{
            let portable=portable_scene_control_fixture(doc,&dir);storage::SaveTarget::new(dir.join(format!("{name}.afp"))).unwrap().save(&portable,storage::Fault::None).unwrap();
            std::fs::write(dir.join(format!("{name}.png")),render::png_bytes(img).unwrap()).unwrap();
        }
    }
}

#[test]
#[ignore="actual GPU composition/effect image shader branch and native cache"]
fn scoped_rendered_shader_composition_effect_branch(){
    let ids=["studio.aetherflow.invert"];let registry=gpu_test_support::GpuRegistry::new(&ids);registry.enable(&ids);
    use aetherflow_headless::{document::{Time,Track,Key},lighting,primitives,workflows as wf,text3d::materials,profile_capture};
    let scratch=Scratch::new();let root=std::env::var_os("AF_SHADER_BRANCH_PROOFS").map(PathBuf::from).unwrap_or_else(||scratch.root.join("shader-branch"));std::fs::create_dir_all(&root).unwrap();
    let mut d=editor::blank();let mut source=d.composition().clone();source.id="shader-source".into();source.name="Live shader source".into();source.width=64;source.height=64;
    let l=&mut source.layers[0];l.id="shader-source-solid".into();l.size=[64.,64.];l.position=[0.,0.];l.color_linear=[0.85,0.15,0.05,1.];l.tracks=vec![Track{property:"opacity".into(),interpolation:"linear".into(),keys:vec![Key{time:Time::new(0,1).unwrap(),value:json!(1.),tangents:None},Key{time:Time::new(1,1).unwrap(),value:json!(0.25),tangents:None}]}];source.layer_order=vec![l.id.clone()];
    {let c=d.composition_mut();c.width=320;c.height=240;c.layer_order.clear();c.layers.clear();}d.compositions.push(source);editor::feature(&mut d,"composition-instances.v1");
    let (mut d,id)=primitives::add(&d,"cube").unwrap();let t=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap();t.position=[160.,120.,0.];t.rotation=[15.,35.,0.];t.scale=[0.6;3];
    let mut w=wf::new_workflow("shader-image-test","Live image shader");w.width=64;w.height=64;
    let mut comp=wf::new_node(&w,"composition");wf::bind(&d,&mut comp,"shader-source").unwrap();let compid=comp.id.clone();w.nodes.push(comp);
    let mut invert=wf::new_node(&w,"effect:invert");invert.inputs[0]=Some(wf::Link{node:compid.clone(),port:"Layer".into()});let image=invert.id.clone();w.nodes.push(invert);
    let mut mat=wf::new_node(&w,"mesh_material");mat.material.as_mut().unwrap().smooth=false;mat.inputs[1]=Some(wf::Link{node:image.clone(),port:"Image".into()});mat.inputs[3]=Some(wf::Link{node:compid.clone(),port:"Layer".into()});let matid=mat.id.clone();w.nodes.push(mat);
    let mut other=wf::new_workflow("shader-other","Other graph");let mut node=wf::new_node(&other,"composition");wf::bind(&d,&mut node,"shader-source").unwrap();assert_eq!(node.id,compid);other.nodes.push(node);
    let book=wf::Book{version:1,workflows:vec![w,other]};wf::store(&mut d,&book).unwrap();let scope=wf::image_reference("shader-image-test",&compid,"Image");assert_eq!(wf::resolve_image_reference(&book,&scope).unwrap().0.id,"shader-image-test");assert!(wf::resolve_image_reference(&book,&format!("workflow:{compid}:Image")).is_err());
    let surface=lighting::Surface{model:lighting::Model::MetallicRoughness,smooth:false,..Default::default()};d=materials::set(&d,"graph-live-test",Some(materials::Material{name:"Live image shader".into(),surface,graph:Some(materials::GraphSource{workflow:"shader-image-test".into(),node:matid})})).unwrap();d=materials::assign(&d,&[id],None,"graph-live-test").unwrap();
    let t0=Time::new(0,1).unwrap();let a=grazing_renderer_native::grazing_save_draw(&d,t0,&root,"branch-first");assert!(a.pixels.iter().any(|p|p[3]>0.5));
    let p=profile_capture::begin();let b=grazing_renderer_native::grazing_save_draw(&d,t0,&root,"branch-warm");let p=p.finish_report();assert_eq!(a.pixels,b.pixels);println!("branch profile {:?}",p.counters.iter().filter(|c|c.label.contains("shader branch")).map(|c|(&c.label,c.sum)).collect::<Vec<_>>());
    let c=grazing_renderer_native::grazing_save_draw(&d,Time::new(1,2).unwrap(),&root,"branch-animated");assert_ne!(a.pixels,c.pixels);
    d.compositions.iter_mut().find(|c|c.id=="shader-source").unwrap().layers[0].color_linear=[0.1,0.3,0.9,1.];let e=grazing_renderer_native::grazing_save_draw(&d,t0,&root,"branch-source-edited");assert_ne!(a.pixels,e.pixels);
    let main=d.composition().id.clone();let mut cycle=d.clone();cycle.active_composition=Some("shader-source".into());
    let (_,Command::ReplaceDocument{document})=editor::instance(&cycle,&main).unwrap()else{panic!()};cycle=document;cycle.active_composition=Some(main);
    let err=match aetherflow_headless::render::at_time_gpu_cancelable(&cycle,t0,&||false){Ok(_)=>panic!("recursive shader accepted"),Err(e)=>e};
    println!("recursive shader rejected: {err}");
}

#[test]
#[ignore="actual GPU reusable Material image channels shared by native meshes and override"]
fn reusable_material_channels_shared_native_meshes(){
    let ids=["studio.aetherflow.invert"];let registry=gpu_test_support::GpuRegistry::new(&ids);registry.enable(&ids);
    use aetherflow_headless::{document::{Time,Track,Key},lighting,primitives,workflows as wf,text3d::materials,profile_capture};
    let scratch=Scratch::new();let root=std::env::var_os("AF_REUSABLE_SHADER_PROOFS").map(PathBuf::from).unwrap_or_else(||scratch.root.join("shader-branch"));std::fs::create_dir_all(&root).unwrap();
    let mut d=editor::blank();let mut source=d.composition().clone();source.id="shader-source".into();source.name="Live shader source".into();source.width=64;source.height=64;
    let l=&mut source.layers[0];l.id="shader-source-solid".into();l.size=[64.,64.];l.position=[0.,0.];l.color_linear=[0.85,0.15,0.05,1.];l.tracks=vec![Track{property:"opacity".into(),interpolation:"linear".into(),keys:vec![Key{time:Time::new(0,1).unwrap(),value:json!(1.),tangents:None},Key{time:Time::new(1,1).unwrap(),value:json!(0.25),tangents:None}]}];source.layer_order=vec![l.id.clone()];
    {let c=d.composition_mut();c.width=320;c.height=240;c.layer_order.clear();c.layers.clear();}d.compositions.push(source);editor::feature(&mut d,"composition-instances.v1");
    let (mut d,id)=primitives::add(&d,"cube").unwrap();let t=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap();t.position=[95.,120.,0.];t.rotation=[15.,35.,0.];t.scale=[0.45;3];
    let (mut d,other_id)=primitives::add(&d,"cube").unwrap();let t=d.composition_mut().layers.iter_mut().find(|l|l.id==other_id).unwrap().object_transform.as_mut().unwrap();t.position=[225.,120.,0.];t.rotation=[15.,35.,0.];t.scale=[0.45;3];
    let mut w=wf::new_workflow("shader-image-test","Live image shader");w.width=64;w.height=64;
    let mut comp=wf::new_node(&w,"composition");wf::bind(&d,&mut comp,"shader-source").unwrap();let compid=comp.id.clone();w.nodes.push(comp);
    let mut invert=wf::new_node(&w,"effect:invert");invert.inputs[0]=Some(wf::Link{node:compid.clone(),port:"Layer".into()});let image=invert.id.clone();w.nodes.push(invert);
    let mut mat=wf::new_node(&w,"material");mat.material.as_mut().unwrap().smooth=false;mat.inputs[0]=Some(wf::Link{node:image.clone(),port:"Image".into()});mat.inputs[2]=Some(wf::Link{node:compid.clone(),port:"Layer".into()});let matid=mat.id.clone();w.nodes.push(mat);
    let mut wrapper=wf::new_node(&w,"mesh_material");wrapper.inputs[6]=Some(wf::Link{node:matid.clone(),port:"Material".into()});wrapper.inputs[3]=Some(wf::Link{node:image.clone(),port:"Image".into()});let wrapperid=wrapper.id.clone();w.nodes.push(wrapper);
    let mut other=wf::new_workflow("shader-other","Other graph");let mut node=wf::new_node(&other,"composition");wf::bind(&d,&mut node,"shader-source").unwrap();assert_eq!(node.id,compid);other.nodes.push(node);
    let book=wf::Book{version:1,workflows:vec![w,other]};wf::store(&mut d,&book).unwrap();let scope=wf::image_reference("shader-image-test",&compid,"Image");assert_eq!(wf::resolve_image_reference(&book,&scope).unwrap().0.id,"shader-image-test");assert!(wf::resolve_image_reference(&book,&format!("workflow:{compid}:Image")).is_err());
    let surface=lighting::Surface{model:lighting::Model::MetallicRoughness,smooth:false,..Default::default()};d=materials::set(&d,"graph-live-test",Some(materials::Material{name:"Live image shader".into(),surface,graph:Some(materials::GraphSource{workflow:"shader-image-test".into(),node:matid})})).unwrap();d=materials::assign(&d,&[id.clone(),other_id.clone()],None,"graph-live-test").unwrap();
    let direct=lighting::surface(&d,&id).unwrap();assert_eq!(direct,lighting::surface(&d,&other_id).unwrap());assert_eq!(direct.maps.workflow["Image"],wf::image_reference("shader-image-test",&image,"Image"));
    let wrapper=materials::Material{name:"Wrapper override".into(),surface:lighting::Surface::default(),graph:Some(materials::GraphSource{workflow:"shader-image-test".into(),node:wrapperid})};let overridden=wrapper.resolved(&d).unwrap();assert_eq!(overridden.maps.workflow["Image"],direct.maps.workflow["Image"]);assert_ne!(overridden.maps.workflow["Roughness"],direct.maps.workflow["Roughness"]);
    let t0=Time::new(0,1).unwrap();let a=grazing_renderer_native::grazing_save_draw(&d,t0,&root,"branch-first");assert!(a.pixels.iter().any(|p|p[3]>0.5));
    let p=profile_capture::begin();let b=grazing_renderer_native::grazing_save_draw(&d,t0,&root,"branch-warm");let p=p.finish_report();assert_eq!(a.pixels,b.pixels);println!("branch profile {:?}",p.counters.iter().filter(|c|c.label.contains("shader branch")).map(|c|(&c.label,c.sum)).collect::<Vec<_>>());
    let c=grazing_renderer_native::grazing_save_draw(&d,Time::new(1,2).unwrap(),&root,"branch-animated");assert_ne!(a.pixels,c.pixels);
    d.compositions.iter_mut().find(|c|c.id=="shader-source").unwrap().layers[0].color_linear=[0.1,0.3,0.9,1.];let e=grazing_renderer_native::grazing_save_draw(&d,t0,&root,"branch-source-edited");assert_ne!(a.pixels,e.pixels);
}

#[test]
#[ignore="actual GPU graph triplanar base, tangent Normal and welded closed Height on shared native meshes"]
fn reusable_triplanar_graph_native_height_normal(){
    use aetherflow_headless::{document::Time,lighting,primitives,workflows as wf,text3d::materials,mesh_texture,profile_capture};
    let ids=["studio.aetherflow.invert","com.aetherflow.builtin.voronoi-noise"];let registry=gpu_test_support::GpuRegistry::new(&ids);registry.enable(&ids);
    let scratch=Scratch::new();let root=std::env::var_os("AF_GRAPH_TRIPLANAR_PROOFS").map(PathBuf::from).unwrap_or_else(||scratch.root.join("graph-triplanar"));std::fs::create_dir_all(&root).unwrap();
    let mut d=editor::blank();for (id,col) in [("source-base",[0.81,0.38,0.12,1.]),("source-normal",[0.74,0.29,0.94,1.])]{
        let mut source=d.composition().clone();source.id=id.into();source.name=id.into();source.width=64;source.height=64;
        let l=&mut source.layers[0];l.id=format!("{id}-solid");l.size=[64.,64.];l.position=[0.,0.];l.color_linear=col;l.tracks.clear();source.layer_order=vec![l.id.clone()];d.compositions.push(source);
    }
    {let c=d.composition_mut();c.width=320;c.height=240;c.layers.clear();c.layer_order.clear();}editor::feature(&mut d,"composition-instances.v1");
    let (mut d,id)=primitives::add(&d,"cube").unwrap();let t=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap();t.position=[160.,120.,0.];t.rotation=[25.,35.,0.];t.scale=[0.6,0.6,0.3];
    let mut w=wf::new_workflow("shared-stone","Shared projected shader");w.width=64;w.height=64;
    let mut base=wf::new_node(&w,"composition");wf::bind(&d,&mut base,"source-base").unwrap();let base_id=base.id.clone();w.nodes.push(base);
    let mut fx=wf::new_node(&w,"effect:invert");fx.inputs[0]=Some(wf::Link{node:base_id,port:"Layer".into()});let albedo=fx.id.clone();w.nodes.push(fx);
    let mut normal=wf::new_node(&w,"composition");wf::bind(&d,&mut normal,"source-normal").unwrap();let normal_id=normal.id.clone();w.nodes.push(normal);
    let h=wf::new_node(&w,"effect:com.aetherflow.builtin.voronoi-noise");let hid=h.id.clone();w.nodes.push(h);
    let mut mat=wf::new_node(&w,"material");let s=mat.material.as_mut().unwrap();s.smooth=false;s.color=[1.;3];s.mapping.projection=mesh_texture::Projection::Triplanar;s.maps.displacement_direction=lighting::DisplacementDirection::ClosedSurfaceNormal;s.maps.displacement=0.13;
    mat.inputs[0]=Some(wf::Link{node:albedo,port:"Image".into()});mat.inputs[1]=Some(wf::Link{node:normal_id,port:"Layer".into()});mat.inputs[5]=Some(wf::Link{node:hid,port:"Image".into()});let matid=mat.id.clone();w.nodes.push(mat);
    let mut book=wf::Book{version:1,workflows:vec![w]};wf::store(&mut d,&book).unwrap();
    let link=materials::GraphSource{workflow:"shared-stone".into(),node:matid.clone()};d=materials::set(&d,"shared-projected",Some(materials::Material{name:"Projected shader".into(),surface:lighting::Surface{smooth:false,..Default::default()},graph:Some(link)})).unwrap();d=materials::assign(&d,&[id.clone()],None,"shared-projected").unwrap();
    let actual=lighting::surface(&d,&id).unwrap();assert!(actual.mapping.triplanar()&&actual.maps.has_height_displacement()&&actual.maps.workflow.contains_key("Normal"));
    let t=Time::new(0,1).unwrap();let both=grazing_renderer_native::grazing_save_draw(&d,t,&root,"graph-normal-height");let p=profile_capture::begin();let warm=grazing_renderer_native::grazing_save_draw(&d,t,&root,"graph-normal-height-warm");let report=p.finish_report();assert_eq!(both.pixels,warm.pixels);println!("warm graph triplanar: {:?}",report.counters.iter().filter(|c|c.label.contains("shader branch")||c.label.contains("triplanar")).map(|c|(&c.label,c.sum)).collect::<Vec<_>>());
    let mut no_normal=d.clone();book.workflows[0].nodes.iter_mut().find(|n|n.id==matid).unwrap().inputs[1]=None;wf::store(&mut no_normal,&book).unwrap();let h=grazing_renderer_native::grazing_save_draw(&no_normal,t,&root,"graph-height-only");assert!(both.pixels.iter().zip(&h.pixels).all(|(a,b)|a[3]==b[3]));assert_ne!(both.pixels,h.pixels);
    let n=book.workflows[0].nodes.iter_mut().find(|n|n.id==matid).unwrap();n.material.as_mut().unwrap().maps.displacement=0.;let mut flat=no_normal.clone();wf::store(&mut flat,&book).unwrap();let flat=grazing_renderer_native::grazing_save_draw(&flat,t,&root,"graph-flat");assert!(h.pixels.iter().zip(&flat.pixels).any(|(a,b)|a[3]!=b[3]),"actual closed Height silhouette must change");
    // Independent CPU scene oracle uses renderer-supported simple source
    // comps rather than the GPU-only Invert/Noise effect test packages.
    let mut oracle=d.clone();let mut hs=oracle.compositions.iter().find(|c|c.id=="source-base").unwrap().clone();hs.id="source-height-cpu".into();hs.name="Height chart".into();hs.layers[0].id="height-background".into();hs.layers[0].color_linear=[0.25,0.25,0.25,1.];let mut high=hs.layers[0].clone();high.id="height-band".into();high.size=[32.,64.];high.color_linear=[0.8,0.8,0.8,1.];hs.layer_order=vec![hs.layers[0].id.clone(),high.id.clone()];hs.layers.push(high);oracle.compositions.push(hs);
    let mut ob=wf::read(&oracle).unwrap();let w=&mut ob.workflows[0];let base=w.nodes.iter().find(|n|n.item.as_deref()==Some("source-base")).unwrap().id.clone();let mut hn=wf::new_node(w,"composition");wf::bind(&oracle,&mut hn,"source-height-cpu").unwrap();let hnid=hn.id.clone();w.nodes.push(hn);let n=w.nodes.iter_mut().find(|n|n.id==matid).unwrap();n.inputs[0]=Some(wf::Link{node:base,port:"Layer".into()});n.inputs[5]=Some(wf::Link{node:hnid,port:"Layer".into()});wf::store(&mut oracle,&ob).unwrap();
    let oracle_gpu=grazing_renderer_native::grazing_save_draw(&oracle,t,&root,"graph-simple-composition-oracle");let mut cpu=vec![[0.;4];(oracle.composition().width*oracle.composition().height)as usize];let layers=oracle.composition().layers.iter().collect::<Vec<_>>();aetherflow_headless::scene3d::composite_cpu(&oracle,&layers,t,&mut cpu,0).unwrap();
    let core=cpu.iter().zip(&oracle_gpu.pixels).filter(|(a,b)|a[3]>0.999&&b[3]>0.999).collect::<Vec<_>>();assert!(core.len()>100);let mean=core.iter().map(|(a,b)|a[..3].iter().zip(&b[..3]).map(|(x,y)|(x-y).abs()).sum::<f32>()/3.).sum::<f32>()/core.len()as f32;println!("graph triplanar CPU/native core RGB error {mean}");assert!(mean<0.035);
    // An empty Normal composition is a neutral slope in both native primary
    // GPU and independent CPU reference; same scene and Height kept intact.
    let mut empty=oracle.clone();empty.compositions.iter_mut().find(|c|c.id=="source-normal").unwrap().layers[0].opacity=0.;
    let mut disconnected=empty.clone();let mut eb=wf::read(&disconnected).unwrap();eb.workflows[0].nodes.iter_mut().find(|n|n.id==matid).unwrap().inputs[1]=None;wf::store(&mut disconnected,&eb).unwrap();
    let a=grazing_renderer_native::grazing_save_draw(&empty,t,&root,"graph-empty-normal");let b=grazing_renderer_native::grazing_save_draw(&disconnected,t,&root,"graph-disconnected-normal");assert!(a.pixels==b.pixels,"empty triplanar Normal GPU must be neutral");
    let cpu_draw=|d:&aetherflow_headless::document::Document|{let c=d.composition();let mut out=vec![[0.;4];(c.width*c.height)as usize];let layers=c.layers.iter().collect::<Vec<_>>();aetherflow_headless::scene3d::composite_cpu(d,&layers,t,&mut out,0).unwrap();out};
    assert!(cpu_draw(&empty)==cpu_draw(&disconnected),"empty triplanar Normal CPU must be neutral");
    println!("Rendered empty triplanar Normal exact to disconnected in native GPU and CPU oracle");
    let mut motion=d.clone();aetherflow_headless::render::request_cpu_projected_preview(&mut motion);aetherflow_headless::scene_render_settings::request_closed_relief_motion(&mut motion);let p=profile_capture::begin();aetherflow_headless::render::at_time_gpu_preview_cancelable(&motion,t,4,&||false).unwrap();let p=p.finish_report();assert!(p.counters.iter().any(|c|c.label=="3D closed relief motion faces"&&c.sum>0));
    let mut parked=d.clone();let q=&mut parked.composition_mut().render_engine;q.preview=q.final_render.clone();editor::feature(&mut parked,"render-engine-properties.v1");let p=aetherflow_headless::render::at_time_gpu_preview_cancelable(&parked,t,1,&||false).unwrap().readback_image().unwrap();assert_eq!(p.pixels,grazing_renderer_native::grazing_save_draw(&parked,t,&root,"graph-parked-final").pixels);
    let (mut sh,receiver)=primitives::add(&no_normal,"cube").unwrap();let tr=sh.composition_mut().layers.iter_mut().find(|l|l.id==receiver).unwrap().object_transform.as_mut().unwrap();tr.position=[240.,160.,-110.];tr.scale=[2.3,1.8,0.01];lighting::set(&mut sh,&receiver,lighting::Surface{model:lighting::Model::MetallicRoughness,color:[0.72;3],roughness:0.85,..Default::default()},lighting::Light{ambient:0.,intensity:0.,..Default::default()}).unwrap();
    let (mut sh,lid)=aetherflow_headless::scene_lights::create(&sh,aetherflow_headless::scene_lights::Kind::Point).unwrap();let l=sh.composition_mut().layers.iter_mut().find(|l|l.id==lid).unwrap();l.object_transform.as_mut().unwrap().position=[90.,110.,160.];let ls=l.light.as_mut().unwrap();ls.distance=460.;ls.intensity=1.;ls.shadows=true;
    let shadow=grazing_renderer_native::grazing_save_draw(&sh,t,&root,"graph-height-cast-shadow");let mut plain=sh.clone();wf::store(&mut plain,&book).unwrap();let control=grazing_renderer_native::grazing_save_draw(&plain,t,&root,"graph-flat-cast-shadow");let moved=shadow.pixels.iter().zip(&control.pixels).enumerate().filter(|(i,(x,y))|x[3]>0.99&&y[3]>0.99&&flat.pixels[*i][3]<0.01&&h.pixels[*i][3]<0.01&&(x[0]-y[0]).abs()>0.002).count();println!("graph Height changed external shadow {moved} receiver pixels");assert!(moved>5);
    // Repeat with actual off-camera target and mirror. The same provider
    // normal branch changes only reflected transport when target is offscreen.
    let mut mirror_scene=d.clone();{let c=mirror_scene.composition_mut();c.width=256;c.height=144;let tr=c.layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap();tr.position=[245.,72.,200.];tr.rotation=[0.,90.,0.];tr.scale=[0.25;3];}
    let mut reflect_book=wf::read(&mirror_scene).unwrap();reflect_book.workflows[0].nodes.iter_mut().find(|n|n.id==matid).unwrap().material.as_mut().unwrap().maps.displacement=0.05;wf::store(&mut mirror_scene,&reflect_book).unwrap();
    let (mut mirror_scene,mirror)=primitives::add(&mirror_scene,"cube").unwrap();let tr=mirror_scene.composition_mut().layers.iter_mut().find(|l|l.id==mirror).unwrap().object_transform.as_mut().unwrap();tr.position=[128.,72.,0.];tr.scale=[3.,3.,0.01];
    lighting::set(&mut mirror_scene,&mirror,lighting::Surface{enabled:true,color:[0.9;3],model:lighting::Model::MetallicRoughness,metallic:1.,roughness:0.04,..Default::default()},lighting::Light{ambient:0.12,intensity:1.,direction:[0.8,0.2,0.6],..Default::default()}).unwrap();
    editor::feature(&mut mirror_scene,"render-engine-properties.v1");{let q=&mut mirror_scene.composition_mut().render_engine;q.final_render.direct_shadows=false;q.final_render.direct_lights=true;q.final_render.environment_reflections=false;q.final_render.scene_reflections=true;q.preview=q.final_render.clone();}
    let mut mirror_normal_off=mirror_scene.clone();reflect_book.workflows[0].nodes.iter_mut().find(|n|n.id==matid).unwrap().inputs[1]=None;wf::store(&mut mirror_normal_off,&reflect_book).unwrap();
    let r0=grazing_renderer_native::grazing_save_draw(&mirror_normal_off,t,&root,"graph-mirror-normal-off");let r1=grazing_renderer_native::grazing_save_draw(&mirror_scene,t,&root,"graph-mirror-normal-on");
    let changed=r0.pixels.iter().zip(&r1.pixels).filter(|(a,b)|a[..3].iter().zip(&b[..3]).any(|(x,y)|(x-y).abs()>0.002)).count();println!("Graph off-camera normal changed {changed} reflected pixels");assert!(changed>20);
    let mut mirror_empty=mirror_scene.clone();mirror_empty.compositions.iter_mut().find(|c|c.id=="source-normal").unwrap().layers[0].opacity=0.;
    let re=grazing_renderer_native::grazing_save_draw(&mirror_empty,t,&root,"graph-mirror-empty-normal");assert!(re.pixels==r0.pixels,"empty Normal is neutral at actual off-camera reflection hit");
    for v in [&mut mirror_scene,&mut mirror_normal_off]{v.composition_mut().render_engine.final_render.scene_reflections=false;}
    assert_eq!(grazing_renderer_native::grazing_save_draw(&mirror_scene,t,&root,"graph-reflections-off-normal-on").pixels,grazing_renderer_native::grazing_save_draw(&mirror_normal_off,t,&root,"graph-reflections-off-normal-off").pixels);
    // Alpha-capable source time is a hard refusal, never flattened, opaque
    // secondary transport through a transparent composition branch.
    let mut bad=d.clone();bad.compositions.iter_mut().find(|c|c.id=="source-base").unwrap().layers[0].opacity=0.5;
    assert!(aetherflow_headless::render::at_time_gpu_cancelable(&bad,t,&||false).is_err());
}

#[test]
#[ignore="actual native MCP typed graph material source scope, create assign render undo reopen"]
fn scoped_typed_graph_material_native_authoring(){
    use aetherflow_headless::{document::Time,lighting,primitives,workflows as wf};
    let ids=["studio.aetherflow.invert","com.aetherflow.builtin.voronoi-noise"];let registry=gpu_test_support::GpuRegistry::new(&ids);registry.enable(&ids);
    let scratch=Scratch::new();let root=std::env::var_os("AF_MCP_SHADER_PROOFS").map(PathBuf::from).unwrap_or_else(||scratch.root.join("mcp-graph"));std::fs::create_dir_all(&root).unwrap();
    let mut d=editor::blank();let mut c=d.composition().clone();c.id="shader-source".into();c.name="Authored source".into();c.width=64;c.height=64;
    let l=&mut c.layers[0];l.id="shader-source-solid".into();l.size=[64.,64.];l.position=[0.,0.];l.color_linear=[0.78,0.21,0.05,1.];l.tracks.clear();c.layer_order=vec![l.id.clone()];d.compositions.push(c);editor::feature(&mut d,"composition-instances.v1");
    {let c=d.composition_mut();c.width=320;c.height=240;c.layers.clear();c.layer_order.clear();}
    editor::materialize_sources(&mut d).unwrap();
    // Scope includes a directly referenced composition, but not an asset
    // only reachable through its ungranted nested composition.
    let main_id=d.composition().id.clone();let mut nested=d.compositions.iter().find(|c|c.id=="shader-source").unwrap().clone();nested.id="shader-nested".into();nested.layers[0].id="nested-solid".into();nested.layer_order=vec!["nested-solid".into()];d.compositions.push(nested);
    let src=d.compositions.iter_mut().find(|c|c.id=="shader-source").unwrap();src.layers.clear();src.layer_order.clear();d.active_composition=Some("shader-source".into());let (_,Command::ReplaceDocument{document})=editor::instance(&d,"shader-nested").unwrap()else{panic!()};d=document;d.active_composition=Some(main_id);
    let (mut d,a)=primitives::add(&d,"cube").unwrap();let (mut d,b)=primitives::add(&d,"cube").unwrap();
    for (i,id) in [&a,&b].into_iter().enumerate(){let t=d.composition_mut().layers.iter_mut().find(|l|&l.id==id).unwrap().object_transform.as_mut().unwrap();t.position=[95.+130.*i as f64,120.,0.];t.rotation=[15.,35.,0.];t.scale=[0.45;3];}
    let op=json!({"kind":"graphMaterial","settings":{"materialId":"fresh-native-graph","name":"Native projected graph","layers":[a,b],"resolution":[64,64],"color":[1.,1.,1.],"roughness":0.5,"metallic":0.1,"ior":1.5,"projection":"triplanar","displacement":0.05,"channels":[{"role":"albedo","source":{"kind":"composition","compositionId":"shader-source"},"effect":"invert"},{"role":"height","source":{"kind":"pattern","pattern":{"kind":"voronoi","scale":8,"evolution":0.2,"seed":19,"jitter":0.8}}}]}});
    let comp=d.composition().id.clone();let s=Session::new(d.clone()).unwrap();let mut g=Grant::read_only(&s,&[comp.clone()]).unwrap();g.allow_creative(&s,&[comp.clone()],scratch.resources(),false).unwrap();let mut denied=Headless::new(s,g).unwrap();let ctx=context(&mut denied);
    assert_eq!(invoke(&mut denied,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":op})).unwrap_err().code,"PERMISSION_DENIED");
    let mut cycle=op.clone();cycle["settings"]["channels"][0]["source"]["compositionId"]=json!(comp);assert!(invoke(&mut denied,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":cycle})).is_err());drop(denied);
    let s=Session::new(d.clone()).unwrap();let mut g=Grant::read_only(&s,&[comp.clone(),"shader-source".into()]).unwrap();g.allow_creative(&s,&[comp.clone()],scratch.resources(),false).unwrap();let mut denied=Headless::new(s,g).unwrap();let ctx=context(&mut denied);
    assert_eq!(invoke(&mut denied,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":op})).unwrap_err().code,"PERMISSION_DENIED","transitive asset grant needed");drop(denied);
    let actual=grazing_renderer_native::grazing_edit_native(d.clone(),&root,"native-shader-graph",op.clone());
    for id in [&a,&b]{let l=actual.composition().layers.iter().find(|l|&l.id==id).unwrap();assert_eq!(l.material.as_deref(),Some("fresh-native-graph"));let s=lighting::surface(&actual,id).unwrap();assert!(s.mapping.triplanar()&&s.maps.workflow.contains_key("Image")&&s.maps.workflow.contains_key("Height"));}
    let before=wf::read(&d).unwrap();let book=wf::read(&actual).unwrap();assert_eq!(book.workflows.len(),before.workflows.len()+1);assert_eq!(&book.workflows[..before.workflows.len()],&before.workflows);let owned=book.workflows.last().unwrap();assert_eq!(owned.nodes.iter().filter(|n|n.kind=="material").count(),1);assert_eq!(actual.assets,d.assets);
    let s=Session::new(actual.clone()).unwrap();let mut g=Grant::read_only(&s,&[comp.clone(),"shader-source".into()]).unwrap();g.allow_asset_sources(&s,&actual.assets.iter().map(|a|a.id.clone()).collect::<Vec<_>>()).unwrap();g.allow_creative(&s,&[comp.clone()],scratch.resources(),false).unwrap();let mut host=Headless::new(s,g).unwrap();let ctx=context(&mut host);
    let a0=invoke(&mut host,&ctx,None,"layer.inspect",json!({"compositionId":comp,"layerId":a})).unwrap().value;let b0=invoke(&mut host,&ctx,None,"layer.inspect",json!({"compositionId":comp,"layerId":b})).unwrap().value;assert_eq!(a0["graphMaterial"],b0["graphMaterial"]);assert_eq!(a0["graphMaterial"]["materialId"],"fresh-native-graph");assert_eq!(a0["graphMaterial"]["channels"].as_array().unwrap().len(),2);
    assert!(invoke(&mut host,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":op})).is_err(),"fresh material ID cannot mutate existing source");
    let t=Time::new(0,1).unwrap();let proof=grazing_renderer_native::grazing_save_draw(&actual,t,&root,"actual-mcp-graph");assert!(proof.pixels.iter().any(|p|p[3]>0.5));
}

#[test]
fn fresh_named_graph_preserves_target_geometry_smoothing(){
    use aetherflow_headless::{lighting,primitives,workflows as wf,text3d::materials};
    let mut d=editor::blank();let (mut d,id)=primitives::add(&d,"sphere").unwrap();
    let prior=lighting::surface(&d,&id).unwrap().smooth;let mut w=wf::new_workflow("fresh-artist-graph","Fresh Material");let n=wf::new_node(&w,"material");assert!(n.material.as_ref().unwrap().smooth);let node=n.id.clone();let surface=n.material.clone().unwrap();w.nodes.push(n);let mut book=wf::read(&d).unwrap();book.workflows.push(w);wf::store(&mut d,&book).unwrap();
    let link=materials::GraphSource{workflow:"fresh-artist-graph".into(),node};let material=materials::Material{name:"Fresh Material".into(),surface,graph:Some(link)};let d=materials::set(&d,"fresh-named-graph",Some(material)).unwrap();let d=materials::assign(&d,&[id.clone()],None,"fresh-named-graph").unwrap();assert_eq!(lighting::surface(&d,&id).unwrap().smooth,prior);assert!(!materials::get(&d,"fresh-named-graph").unwrap().resolved(&d).unwrap().smooth);assert!(wf::read(&d).unwrap().workflows.last().unwrap().nodes[0].material.as_ref().unwrap().smooth);d.validate().unwrap();
}

#[test]
#[ignore="actual native typed Light Linking provider, scope, render, history and save/reopen"]
fn scoped_light_link_group_native_provider_receivers_and_undo(){
    use aetherflow_headless::{lighting,primitives,scene_lights::{self,Kind},light_linking};
    let scratch=Scratch::new();let (mut d,receiver)=primitives::add(&editor::blank(),"cube").unwrap();
    let (next,spot)=scene_lights::create(&d,Kind::Spot).unwrap();d=next;
    let comp=d.composition().id.clone();let original=d.clone();let s=Session::new(d).unwrap();
    let mut grant=Grant::read_only(&s,&[comp.clone()]).unwrap();grant.allow_creative(&s,&[comp.clone()],scratch.resources(),false).unwrap();grant.allow_task_commit(&s).unwrap();
    let file=scratch.root.join("light-link.afp");grant.allow_save_new(&s,file.clone()).unwrap();
    let mut host=Headless::new(s,grant).unwrap();let ctx=context(&mut host);let sid=ctx["sessionId"].as_u64().unwrap();
    let op=|h:&mut Headless,p,settings:Value|invoke(h,&ctx,p,"creative.edit",json!({"compositionId":comp,"operation":{"kind":"lightLinkGroup","settings":settings}}));
    let schema=invoke(&mut host,&ctx,None,"creative.operations",json!({"kinds":["lightLinkGroup"]})).unwrap().value;
    assert!(schema["operationSchema"].to_string().contains("lightLinkGroup"));
    for bad in [json!({"name":"Wrong","lights":["foreign"],"receivers":[receiver]}),json!({"name":"Wrong","lights":[spot],"receivers":[spot]}),json!({"name":"Wrong","lights":[spot,spot],"receivers":[receiver]}),json!({"name":"Wrong","lights":[],"receivers":[receiver],"workflowId":"external"})]{assert!(op(&mut host,None,bad).is_err());}
    let p=op(&mut host,None,json!({"name":"Hero only key","lights":[spot],"receivers":[receiver]})).unwrap().value["previewId"].as_u64().unwrap();
    let l=invoke(&mut host,&ctx,Some(p),"layer.inspect",json!({"compositionId":comp,"layerId":receiver})).unwrap().value;
    assert_eq!(l["lightLinkGroup"]["lightIds"],json!([spot]));
    assert!(op(&mut host,Some(p),json!({"name":"Overlap","lights":[],"receivers":[receiver]})).is_err());
    assert_eq!(call(&mut host,Request::Render{session:sid,revision:0,preview:p,composition:comp.clone(),frame:0,divisor:1}).unwrap().images.len(),1);
    assert_eq!(invoke(&mut host,&ctx,Some(p),"design.diagnostics",json!({"compositionId":comp,"frames":[0]})).unwrap().value["validDocument"],true);
    call(&mut host,Request::Commit{session:sid,revision:0,preview:p,label:"Native light link".into()}).unwrap();call(&mut host,Request::Save{session:sid,revision:1}).unwrap();
    let authored=storage::open(&file).unwrap();let g=light_linking::membership(&authored,&receiver).unwrap();assert_eq!(g["name"],"Hero only key");
    assert_eq!(authored.assets,original.assets);assert_eq!(authored.compositions,original.compositions);
    assert_eq!(lighting::surface(&authored,&receiver),lighting::surface(&original,&receiver));
    call(&mut host,Request::Undo{session:sid,revision:1,redo:false}).unwrap();call(&mut host,Request::Save{session:sid,revision:2}).unwrap();assert_eq!(storage::open(&file).unwrap(),original);
    call(&mut host,Request::Undo{session:sid,revision:2,redo:true}).unwrap();call(&mut host,Request::Save{session:sid,revision:3}).unwrap();assert_eq!(storage::open(&file).unwrap(),authored);
}

/// The model-facing operation uses the actual scoped dispatcher; the owned
/// graph remains editable and material assignment is a single transaction.
#[test]
#[ignore="native GPU scoped MCP Holdout render/approval regression"]
fn scoped_geometry_holdout_provider_undo_and_invalid_assignment(){
    use aetherflow_headless::{lighting,primitives,text3d::materials,workflows as wf};
    let scratch=Scratch::new();let dir=scratch.root.join("holdout");std::fs::create_dir_all(&dir).unwrap();
    let mut d=editor::blank();
    let (next,target)=primitives::add(&d,"cube").unwrap();d=next;
    let comp=d.composition().id.clone();
    let op=json!({"kind":"graphMaterial","settings":{"materialId":"native-holdout","name":"Alpha / Holdout","layers":[target],"resolution":[64,64],"color":[1.,1.,1.],"roughness":1.,"metallic":0.,"ior":1.5,"projection":"uv","channels":[],"holdout":true}});
    let s=Session::new(d.clone()).unwrap();let mut grant=Grant::read_only(&s,&[comp.clone()]).unwrap();
    grant.allow_creative(&s,&[comp.clone()],scratch.resources(),false).unwrap();
    let mut host=Headless::new(s,grant).unwrap();let ctx=context(&mut host);
    let mut invalid=op.clone();invalid["settings"]["channels"]=json!([{"role":"albedo","source":{"kind":"pattern","pattern":{"kind":"voronoi","scale":8,"evolution":0.,"seed":19,"jitter":0.8}}}]);
    assert!(invoke(&mut host,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":invalid})).is_err());
    let actual=grazing_renderer_native::grazing_edit_native(d.clone(),&dir,"native-holdout",op.clone());
    assert_eq!(lighting::surface(&actual,&target).unwrap().model,lighting::Model::Holdout);
    assert_eq!(actual.assets,d.assets);
    let book=wf::read(&actual).unwrap();
    let node=book.workflows.last().unwrap().nodes.last().unwrap();
    assert_eq!(node.material.as_ref().unwrap().model,lighting::Model::Holdout);
    assert!(node.inputs.iter().all(Option::is_none));
    let reopened=aetherflow_headless::document::Document::parse(&actual.serialize().unwrap()).unwrap();assert_eq!(actual,reopened);
    let mut session=Session::new(d.clone()).unwrap();
    let rev=session.apply(session.revision(),&[Command::ReplaceDocument{document:actual.clone()}]).unwrap();
    let rev=session.undo(rev).unwrap();assert_eq!(session.snapshot().document,d);
    session.redo(rev).unwrap();assert_eq!(session.snapshot().document,actual);
    let mut unsupported=actual.clone();unsupported.composition_mut().layers.iter_mut().find(|l|l.id==target).unwrap().opacity=0.5;
    assert!(unsupported.validate().is_err());
    let default=materials::assign(&actual,&[target],None,materials::DEFAULT_ID).unwrap();
    assert_ne!(lighting::surface(&default,op["settings"]["layers"][0].as_str().unwrap()).unwrap().model,lighting::Model::Holdout);
}

#[test]
#[ignore="actual native adaptive title bevel, typed MCP, save undo, real grazing and reflected rim"]
fn scoped_adaptive_text_bevel_actual_hollow_and_secondary(){
    use aetherflow_headless::{document::ProjectItem,text3d::{self,Bevel,Extrusion,materials},text,scene_lights,primitives};
    if !cfg!(target_os="macos"){return;}
    let scratch=Scratch::new();let root=std::env::var_os("AF_ADAPTIVE_BEVEL_PROOFS").map(PathBuf::from).unwrap_or_else(||scratch.root.join("adaptive-bevel"));std::fs::create_dir_all(&root).unwrap();
    let mut d=editor::blank();{let c=d.composition_mut();c.width=1280;c.height=720;c.layers.clear();c.layer_order.clear();}
    let style=text::TextSource{content:"HOLLOW".into(),font:"/System/Library/Fonts/Times.ttc".into(),size:244.,weight:700,spacing:1.,alignment:"middle".into(),color:[224,223,216,255],..Default::default()};
    let (svg,size)=text::outlined_text_with_size(&style,1280,720).unwrap();let file=root.join("hollow-native.svg");std::fs::write(&file,svg).unwrap();
    d.assets.push(ProjectItem{id:"native-hollow-source".into(),name:"Editable HOLLOW".into(),kind:"text".into(),size,color_linear:[1.;4],path:Some(file.to_string_lossy().into()),primitive:None,path_geometry:None,shape:None,duration:None});
    for f in ["project-items.v1","media-sources.v1","live-text.v1"]{editor::feature(&mut d,f);}d.extensions.insert(text::EXT.into(),json!({"native-hollow-source":style}));
    let (id,Command::ReplaceDocument{document})=editor::instance(&d,"native-hollow-source").unwrap()else{panic!()};d=document;
    for (key,name,color,metal,rough) in [("title-face","Pitted face",[0.18,0.16,0.14],0.1,0.67),("title-bevel","Polished broad bevel",[0.82,0.76,0.63],0.7,0.30),("title-side","Dark side",[0.09,0.08,0.07],0.2,0.64)]{d=materials::set(&d,key,Some(materials::Material{name:name.into(),surface:lighting::Surface{color,metallic:metal,roughness:rough,model:lighting::Model::MetallicRoughness,smooth:false,..Default::default()},graph:None})).unwrap();}
    let base=Extrusion{depth:38.,side_color:[0.1;3],materials:[Some("title-face".into()),Some("title-face".into()),Some("title-side".into()),Some("title-bevel".into())],bevel:Some(Bevel{width:3.,depth:8.,segments:4,smooth:true,adaptive:false,adaptive_transition:None,controls:[[0.,0.55228475],[0.44771525,1.]]}),..Default::default()};
    d=text3d::set(&d,&id,Some(base.clone())).unwrap();let tr=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap();tr.position=[640.,360.,0.];tr.scale=[0.829,1.099,1.];
    let header_style=text::TextSource{content:"THE".into(),font:"/System/Library/Fonts/Times.ttc".into(),size:72.,weight:700,spacing:1.,alignment:"middle".into(),color:[224,223,216,255],..Default::default()};let (header_svg,header_size)=text::outlined_text_with_size(&header_style,1280,720).unwrap();let header_file=root.join("the-native.svg");std::fs::write(&header_file,header_svg).unwrap();d.assets.push(ProjectItem{id:"native-the-source".into(),name:"Editable THE".into(),kind:"text".into(),size:header_size,color_linear:[1.;4],path:Some(header_file.to_string_lossy().into()),primitive:None,path_geometry:None,shape:None,duration:None});d.extensions.get_mut(text::EXT).unwrap()["native-the-source"]=serde_json::to_value(header_style).unwrap();let (header_id,Command::ReplaceDocument{document})=editor::instance(&d,"native-the-source").unwrap()else{panic!()};d=document;
    let mut header_base=base.clone();header_base.depth=28.;let b=header_base.bevel.as_mut().unwrap();b.width=0.9;b.depth=2.5;d=text3d::set(&d,&header_id,Some(header_base.clone())).unwrap();let tr=d.composition_mut().layers.iter_mut().find(|l|l.id==header_id).unwrap().object_transform.as_mut().unwrap();tr.position=[640.,205.,-5.];tr.scale=[0.976,1.138,1.];
    lighting::set(&mut d,&id,lighting::Surface{color:[0.25;3],model:lighting::Model::MetallicRoughness,roughness:0.55,..Default::default()},lighting::Light{ambient:0.07,intensity:0.,fill:None,..Default::default()}).unwrap();
    let (mut d,lid)=scene_lights::create(&d,scene_lights::Kind::Area).unwrap();let l=d.composition_mut().layers.iter_mut().find(|l|l.id==lid).unwrap();let tr=l.object_transform.as_mut().unwrap();tr.position=[1080.,270.,240.];tr.rotation=[0.,45.,0.];let light=l.light.as_mut().unwrap();light.intensity=10.;light.area_width=140.;light.area_height=240.;light.shadows=true;
    editor::feature(&mut d,"render-engine-properties.v1");{let q=&mut d.composition_mut().render_engine;q.final_render.direct_lights=true;q.final_render.direct_shadows=true;q.final_render.environment_reflections=false;q.preview=q.final_render.clone();}
    let c=d.composition().id.clone();let session=Session::new(d.clone()).unwrap();let mut g=Grant::read_only(&session,&[c.clone()]).unwrap();g.allow_creative(&session,&[c.clone()],scratch.resources(),false).unwrap();let mut host=Headless::new(session,g).unwrap();let ctx=context(&mut host);let schema=invoke(&mut host,&ctx,None,"creative.operations",json!({"kinds":["textExtrusion"]})).unwrap().value;assert!(schema["operationSchema"].to_string().contains("adaptive"));
    let mut e=base.clone();e.bevel.as_mut().unwrap().adaptive=true;e.bevel.as_mut().unwrap().width=8.;
    let mut header_wide=header_base.clone();header_wide.bevel.as_mut().unwrap().adaptive=true;header_wide.bevel.as_mut().unwrap().width=2.5;
    let after=grazing_edit_native(d.clone(),&root,"adaptive-HOLLOW-and-THE",json!({"kind":"batch","operations":[{"kind":"textExtrusion","layer":id,"value":e},{"kind":"textExtrusion","layer":header_id,"value":header_wide}]}));assert!(after.required_features.iter().any(|f|f=="text-bevel-adaptive.v1"));let geometry=text3d::geometry(&after,after.composition().layers.iter().find(|l|l.id==id).unwrap()).unwrap();let report=geometry.bevel_report.as_ref().unwrap();assert!(report.maximum_width_px>6.&&report.mean_width_px>4.5);println!("actual title report {report:?}");let header=text3d::geometry(&after,after.composition().layers.iter().find(|l|l.id==header_id).unwrap()).unwrap();let header_report=header.bevel_report.as_ref().unwrap();println!("actual THE report {header_report:?}");assert!(header_report.maximum_width_px>2.&&header_report.mean_width_px>1.2);
    let inspect=Session::new(after.clone()).unwrap();let grant=Grant::read_only(&inspect,&[c.clone()]).unwrap();let mut h=Headless::new(inspect,grant).unwrap();let ctx=context(&mut h);let v=invoke(&mut h,&ctx,None,"layer.inspect",json!({"compositionId":c,"layerId":id})).unwrap().value;assert_eq!(v["bevelWidthReport"]["requestedWidthPx"],8.);assert!(v["bevelWidthReport"]["maximumWidthPx"].as_f64().unwrap()>6.);
    let t=Time::new(0,1).unwrap();let prior=grazing_save_draw(&d,t,&root,"Strict narrow bevel");let thick=grazing_save_draw(&after,t,&root,"Adaptive broad bevel");let delta=prior.pixels.iter().zip(&thick.pixels).filter(|(a,b)|a[3]>0.99&&b[3]>0.99&&a[..3].iter().zip(&b[..3]).any(|(x,y)|(x-y).abs()>0.015)).count();println!("native grazing title bevel interior RGB changed {delta} pixels");assert!(delta>100);
    let mut dark=after.clone();dark.composition_mut().layers.iter_mut().find(|l|l.id==lid).unwrap().light.as_mut().unwrap().intensity=0.;let dark=grazing_save_draw(&dark,t,&root,"Adaptive bevel area light off");assert!(thick.pixels.iter().zip(&dark.pixels).filter(|(a,b)|a[3]>0.99&&a[..3].iter().zip(&b[..3]).any(|(x,y)|(x-y).abs()>0.02)).count()>100);
    // Independent actual reflected glyph counter: preserve off-camera setup,
    // alter the real bevel geometry only; branch off must become exact.
    let (mut r,text_id,mirror)=mapped_material_fixture(&scratch);
    // Keep the actual native fixture sources portable with the reflected proof.
    let media=root.join("ReflectionMedia");std::fs::create_dir_all(&media).unwrap();
    for asset in &mut r.assets{if let Some(path)=&asset.path{let path=std::path::Path::new(path);let dest=media.join(path.file_name().unwrap());std::fs::copy(path,&dest).unwrap();asset.path=Some(dest.to_string_lossy().into_owned());}}
    let a=Extrusion{depth:30.,bevel:Some(Bevel{width:4.,depth:6.,segments:4,smooth:true,adaptive:false,adaptive_transition:None,controls:[[0.,0.55228475],[0.44771525,1.]]}),..Default::default()};r=text3d::set(&r,&text_id,Some(a.clone())).unwrap();
    r=materials::set(&r,"reflective-bevel",Some(materials::Material{name:"Visible rim".into(),surface:lighting::Surface{color:[0.1,0.8,0.3],roughness:0.5,smooth:false,model:lighting::Model::MetallicRoughness,..Default::default()},graph:None})).unwrap();r=materials::assign(&r,&[text_id.clone()],Some(3),"reflective-bevel").unwrap();
    let tr=r.composition_mut().layers.iter_mut().find(|l|l.id==text_id).unwrap().object_transform.as_mut().unwrap();tr.position=[350.,90.,185.];tr.rotation=[0.,75.,0.];tr.scale=[1.;3];let tr=r.composition_mut().layers.iter_mut().find(|l|l.id==mirror).unwrap().object_transform.as_mut().unwrap();tr.position=[160.,90.,0.];tr.scale=[3.,3.,0.01];tr.rotation=[0.;3];
    lighting::set(&mut r,&mirror,lighting::Surface{color:[0.9;3],model:lighting::Model::MetallicRoughness,metallic:1.,roughness:0.08,..Default::default()},lighting::Light{ambient:0.8,intensity:0.,fill:None,..Default::default()}).unwrap();editor::feature(&mut r,"render-engine-properties.v1");let q=&mut r.composition_mut().render_engine.final_render;q.scene_reflections=true;q.environment_reflections=false;q.direct_lights=false;q.direct_shadows=false;
    let mut wide=r.composition().layers.iter().find(|l|l.id==text_id).unwrap().extrusion.clone().unwrap();wide.bevel.as_mut().unwrap().width=12.;wide.bevel.as_mut().unwrap().adaptive=true;let mut broad=text3d::set(&r,&text_id,Some(wide)).unwrap();let a=grazing_save_draw(&r,t,&root,"Strict reflected rim");let b=grazing_save_draw(&broad,t,&root,"Adaptive reflected rim");let reflected=a.pixels.iter().zip(&b.pixels).filter(|(a,b)|a[..3].iter().zip(&b[..3]).any(|(x,y)|(x-y).abs()>0.004)).count();println!("actual reflected adaptive bevel changed {reflected} RGB pixels");assert!(reflected>20);
    for doc in [&mut r,&mut broad]{doc.composition_mut().render_engine.final_render.scene_reflections=false;}
    let a=grazing_save_draw(&r,t,&root,"Strict reflection disabled");let b=grazing_save_draw(&broad,t,&root,"Adaptive reflection disabled");assert_eq!(a.pixels,b.pixels);
}

/// Bounded source-local keyed native Curve3D, through the same scoped journal
/// endpoint as the Creative Assistant. No file or out-of-band project mutation.
fn keyed_curve_fixture() -> Value {
    // All poses share 12 ordered IDs; open tips avoid a forced closure during
    // morphing. Each outline is a smoothed source guide, not a mesh.
    let n=12usize;
    let pose=|time:i64,kind:u32|{
        let anchors:Vec<[f64;3]>=(0..n).map(|i|{
            let t=i as f64/(n-1) as f64;
            match kind {
                0=>if t<=0.55 {[-62.,95.-t/0.55*145.,0.]} else {
                    let a=std::f64::consts::PI*(1.-(t-0.55)/0.45);
                    [-14.+48.*a.cos(),-50.-48.*a.sin(),0.]
                },
                1=>[[-15.,105.,0.],[-52.,75.,0.],[-94.,32.,0.],[-111.,-20.,0.],[-90.,-64.,0.],[-43.,-69.,0.],[0.,-29.,0.],[43.,-69.,0.],[90.,-64.,0.],[111.,-20.,0.],[72.,45.,0.],[15.,105.,0.]][i],
                _=>{
                    let theta=std::f64::consts::PI+0.16+t*(std::f64::consts::TAU-0.32);
                    let r=94.+24.*(5.*theta).cos();
                    [r*theta.sin(),-r*theta.cos(),0.]
                }
            }
        }).collect();
        let knots:Vec<_>=(0..n).map(|i|{
            let a=anchors[i];let prev=anchors[i.saturating_sub(1)];let next=anchors[(i+1).min(n-1)];
            let tangent:[f64;3]=std::array::from_fn(|j|(next[j]-prev[j])/6.);
            json!({"id":i+1,"anchor":a,"incoming":tangent.map(|v|-v),"outgoing":tangent})
        }).collect();
        json!({"time":{"num":time,"den":1},"knots":knots})
    };
    json!({"id":"holiday-rail","assetId":"holiday-rail-source","name":"Editable Holiday Guide","closed":false,
        "up":[0,0,1],"interpolation":"linear","poses":[pose(0,0),pose(1,1),pose(2,2)]})
}


#[test]
#[ignore="native GPU preview evidence required by scoped commit"]
fn native_curve3d_scope_correspondence_edit_and_undo() {
    let scratch=Scratch::new();
    let mut d=editor::new_project();
    d.assets.clear();
    let c=d.composition_mut();c.width=640;c.height=360;c.layers.clear();c.layer_order.clear();
    let comp=c.id.clone();
    let session=Session::new(d).unwrap();
    let mut grant=Grant::read_only(&session,std::slice::from_ref(&comp)).unwrap();
    grant.allow_creative(&session,std::slice::from_ref(&comp),scratch.resources(),false).unwrap();
    grant.allow_task_commit(&session).unwrap();
    let dest=scratch.root.join("native-curve.afp");
    grant.allow_save_new(&session,dest.clone()).unwrap();
    let mut host=Headless::new(session,grant).unwrap();
    let ctx=context(&mut host);let sid=ctx["sessionId"].as_u64().unwrap();
    let settings=keyed_curve_fixture();
    let operation=|kind:&str,settings:Value|json!({"compositionId":comp,"operation":{"kind":kind,"settings":settings}});
    let mut wrong=settings.clone();wrong["poses"][1]["knots"][0]["id"]=json!(99);
    assert!(invoke(&mut host,&ctx,None,"creative.edit",operation("curve3d",wrong)).is_err());
    let mut wrong=settings.clone();wrong["poses"][1]["time"]=json!({"num":0,"den":1});
    assert!(invoke(&mut host,&ctx,None,"creative.edit",operation("curve3d",wrong)).is_err());
    let mut wrong=settings.clone();wrong["poses"][0]["knots"][0]["anchor"]=json!([10000000,0,0]);
    assert!(invoke(&mut host,&ctx,None,"creative.edit",operation("curve3d",wrong)).is_err());
    assert!(invoke(&mut host,&ctx,None,"creative.edit",operation("editCurve3d",settings.clone())).is_err());
    let p=invoke(&mut host,&ctx,None,"creative.edit",operation("curve3d",settings.clone())).unwrap().value["previewId"].as_u64().unwrap();
    let inspection=invoke(&mut host,&ctx,Some(p),"layer.inspect",json!({"compositionId":comp,"layerId":"holiday-rail"})).unwrap().value;
    assert_eq!(inspection["curve3d"]["assetId"],"holiday-rail-source");
    assert_eq!(inspection["curve3d"]["knots"].as_array().unwrap().len(),12);
    assert_eq!(inspection["curve3d"]["knots"][0]["tracks"].as_array().unwrap().len(),9);
    assert_eq!(inspection["curve3d"]["knots"][0]["tracks"][0]["keys"].as_array().unwrap().len(),3);
    call(&mut host,Request::Render{session:sid,revision:0,preview:p,composition:comp.clone(),frame:0,divisor:2}).unwrap();
    assert_eq!(invoke(&mut host,&ctx,Some(p),"design.diagnostics",json!({"compositionId":comp,"frames":[0]})).unwrap().value["validDocument"],true);
    call(&mut host,Request::Commit{session:sid,revision:0,preview:p,label:"Native animated Curve3D".into()}).unwrap();
    let ctx=context(&mut host);
    assert!(invoke(&mut host,&ctx,None,"creative.edit",operation("curve3d",settings.clone())).is_err());
    let mut stale=settings.clone();stale["assetId"]=json!("foreign-curve");
    assert!(invoke(&mut host,&ctx,None,"creative.edit",operation("editCurve3d",stale)).is_err());
    let shared=json!({"compositionId":comp,"operation":{"kind":"batch","operations":[
        {"kind":"instance","source":"holiday-rail-source","id":"shared-rail-instance","name":"Shared guide","position":[0,0]},
        {"kind":"editCurve3d","settings":settings.clone()}
    ]}});
    assert!(invoke(&mut host,&ctx,None,"creative.edit",shared).is_err());
    let mut modified=settings.clone();modified["poses"][2]["knots"][2]["anchor"][2]=json!(18);
    let p=invoke(&mut host,&ctx,None,"creative.edit",operation("editCurve3d",modified)).unwrap().value["previewId"].as_u64().unwrap();
    call(&mut host,Request::Render{session:sid,revision:1,preview:p,composition:comp.clone(),frame:0,divisor:2}).unwrap();
    assert_eq!(invoke(&mut host,&ctx,Some(p),"design.diagnostics",json!({"compositionId":comp,"frames":[0]})).unwrap().value["validDocument"],true);
    call(&mut host,Request::Commit{session:sid,revision:1,preview:p,label:"Edit native curve pose".into()}).unwrap();
    call(&mut host,Request::Undo{session:sid,revision:2,redo:false}).unwrap();
    let undo_ctx=context(&mut host);
    let undo=invoke(&mut host,&undo_ctx,None,"layer.inspect",json!({"compositionId":comp,"layerId":"holiday-rail"})).unwrap().value;
    assert_eq!(undo["curve3d"],inspection["curve3d"]);
    call(&mut host,Request::Undo{session:sid,revision:3,redo:true}).unwrap();
    call(&mut host,Request::Save{session:sid,revision:4}).unwrap();
    let saved=storage::open(&dest).unwrap();
    let curve=aetherflow_headless::curve3d::items(&saved).unwrap().remove("holiday-rail-source").unwrap();
    assert_eq!(curve.knots[2].points(aetherflow_headless::document::Time::new(2,1).unwrap()).unwrap()[0][2],18.);
}

#[test]
#[ignore="native GPU actual live Sweep and source correspondence; holiday outline fixture"]
fn native_curve3d_morph_sweep_real_gpu() {
    use aetherflow_headless::{document::Time,geometry,render,shape_contents};
    let scratch=Scratch::new();
    let mut d=editor::new_project();d.assets.clear();
    let c=d.composition_mut();c.width=640;c.height=360;c.layers.clear();c.layer_order.clear();
    let (d,profile,layer)=shape_contents::create_item_layer_at(&d,true,[0.,0.],[4.,4.]).unwrap();
    let mut d=d;
    d.composition_mut().layers.iter_mut().find(|l|l.id==layer).unwrap().visible=false;
    let comp=d.composition().id.clone();
    let session=Session::new(d).unwrap();
    let mut grant=Grant::read_only(&session,std::slice::from_ref(&comp)).unwrap();
    grant.allow_creative(&session,std::slice::from_ref(&comp),scratch.resources(),false).unwrap();
    grant.allow_task_commit(&session).unwrap();
    let dest=scratch.root.join("native-curve-sweep.afp");
    grant.allow_save_new(&session,dest.clone()).unwrap();
    let mut host=Headless::new(session,grant).unwrap();
    let ctx=context(&mut host);let sid=ctx["sessionId"].as_u64().unwrap();
    let p=invoke(&mut host,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":{"kind":"batch","operations":[
        {"kind":"curve3d","settings":keyed_curve_fixture()},
        {"kind":"object3d","object":{"id":"holiday-tube","assetId":"holiday-tube-source","name":"Live Holiday Sweep","geometry":{"kind":"profileSolid","solid":{"shape":profile,"guide":"holiday-rail-source","form":{"kind":"sweep","segments":128,"scale":2.5}}},"position":[320,180,0],"rotation":[0,0,180],"scale":[1,1,1],"surface":{"color":[0.75,0.04,0.025],"roughness":0.25,"metallic":0.1,"smooth":true}}},
        {"kind":"camera","view":{"target":[320,180,0],"yaw":0,"pitch":0,"distance":700,"focal":700}},
        {"kind":"light","lightKind":"directional"}
    ]}})).unwrap().value["previewId"].as_u64().unwrap();
    call(&mut host,Request::Render{session:sid,revision:0,preview:p,composition:comp.clone(),frame:0,divisor:2}).unwrap();
    assert_eq!(invoke(&mut host,&ctx,Some(p),"design.diagnostics",json!({"compositionId":comp,"frames":[0]})).unwrap().value["validDocument"],true);
    call(&mut host,Request::Commit{session:sid,revision:0,preview:p,label:"Native animated holiday guide and sweep".into()}).unwrap();
    call(&mut host,Request::Save{session:sid,revision:1}).unwrap();
    let authored=storage::open(&dest).unwrap();
    let mesh=authored.assets.iter().find(|a|a.id=="holiday-tube-source").unwrap();
    let recipe=geometry::recipe(mesh).unwrap();
    // Assert actual native guard passes every frame of the 2s, 24Hz morph.
    for i in 0..=48{
        geometry::evaluate(&authored,recipe,Time::new(i,24).unwrap()).unwrap();
    }
    eprintln!("49/49 native Sweep geometry samples pass at every 24Hz frame of the morph");
    let proof=std::env::var_os("AF_CURVE3D_PROOFS").map(PathBuf::from);
    if let Some(dir)=&proof{
        std::fs::create_dir_all(dir).unwrap();
        storage::SaveTarget::new(dir.join("Holiday Sweep.afp")).unwrap().save(&authored,storage::Fault::None).unwrap();
    }
    let mut images=vec![];
    for (num,den) in [(0,1),(1,2),(1,1),(3,2),(2,1)]{
        let t=Time::new(num,den).unwrap();
        let actual=geometry::evaluate(&authored,recipe,t).unwrap();
        eprintln!("Native geometry sampled at {num}/{den} seconds");
        let _=actual;
        let image=render::at_time_gpu_cancelable(&authored,t,&||false).unwrap().readback_image().unwrap();
        assert!(image.pixels.iter().filter(|p|p[3]>0.5).count()>100);
        if let Some(dir)=&proof{
            std::fs::write(dir.join(format!("Sweep {num}-{den}.png")),render::png_bytes(&image).unwrap()).unwrap();
        }
        images.push(image.pixels);
    }
    for pair in images.windows(2){assert_ne!(pair[0],pair[1]);}
    call(&mut host,Request::Undo{session:sid,revision:1,redo:false}).unwrap();
    call(&mut host,Request::Undo{session:sid,revision:2,redo:true}).unwrap();
    call(&mut host,Request::Save{session:sid,revision:3}).unwrap();
    assert_eq!(storage::open(&dest).unwrap(),authored);
    let ctx=context(&mut host);
    let mut modified=keyed_curve_fixture();modified["poses"][2]["knots"][3]["anchor"][2]=json!(8);
    let p=invoke(&mut host,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":{"kind":"editCurve3d","settings":modified}})).unwrap().value["previewId"].as_u64().unwrap();
    call(&mut host,Request::Render{session:sid,revision:3,preview:p,composition:comp.clone(),frame:0,divisor:2}).unwrap();
    assert_eq!(invoke(&mut host,&ctx,Some(p),"design.diagnostics",json!({"compositionId":comp,"frames":[0]})).unwrap().value["validDocument"],true);
    call(&mut host,Request::Commit{session:sid,revision:3,preview:p,label:"Edit live Sweep third pose".into()}).unwrap();
    call(&mut host,Request::Save{session:sid,revision:4}).unwrap();
    let edited=storage::open(&dest).unwrap();
    let actual=render::at_time_gpu_cancelable(&edited,Time::new(2,1).unwrap(),&||false).unwrap().readback_image().unwrap();
    assert_ne!(images[4],actual.pixels,"Native live Sweep consumes edited guide source without replacing mesh ID");
    assert_eq!(edited.assets.iter().find(|a|a.id=="holiday-tube-source").unwrap(),mesh);
    call(&mut host,Request::Undo{session:sid,revision:4,redo:false}).unwrap();
    call(&mut host,Request::Save{session:sid,revision:5}).unwrap();
    let reverted=storage::open(&dest).unwrap();
    let actual=render::at_time_gpu_cancelable(&reverted,Time::new(2,1).unwrap(),&||false).unwrap().readback_image().unwrap();
    assert_eq!(images[4],actual.pixels,"Undo restores exact rendered Sweep");
}

#[test]
#[ignore="native GPU scoped editable Twist/Bend source create/fork/undo/reopen"]
fn scoped_native_deformation_create_and_fork_edit(){
    use aetherflow_headless::{document::Time,geometry,primitives,deformation};
    let scratch=Scratch::new();let dir=scratch.root.join("deformation");std::fs::create_dir_all(&dir).unwrap();
    let mut d=editor::blank();{let c=d.composition_mut();c.width=400;c.height=300;c.layers.clear();c.layer_order.clear();}
    let (mut d,seed)=primitives::add(&d,"cylinder").unwrap();let source=d.composition().layers.iter().find(|l|l.id==seed).unwrap().source.clone().unwrap();
    d.composition_mut().layers.iter_mut().find(|l|l.id==seed).unwrap().visible=false;
    let step=json!({"id":"upper-bend","kind":"bend","position":[0,0,0],"rotation":[0,0,0],"lower":0,"upper":110,"angle":90,"anchor":"lower","subdivisions":2,"inputScale":[0.15,1.25,0.15]});
    let create=json!({"kind":"object3d","object":{"id":"bent-layer","assetId":"bent-source","name":"Editable bent pole","geometry":{"kind":"deform","source":source,"steps":[step]},"position":[180,150,0],"rotation":[0,0,0],"scale":[1,1,1],"surface":{"color":[0.65,0.15,0.04],"roughness":0.55,"metallic":0.1}}});
    let mut created=grazing_renderer_native::grazing_edit_native(d,&dir,"create",create);
    // A hidden direct source is still readable to the composition grant. Remove
    // its fixture layer, leaving the native base as a transitive source only.
    created.composition_mut().layers.retain(|l|l.id!=seed);
    created.composition_mut().layer_order.retain(|id|id!=&seed);
    created.validate().unwrap();
    let initial_item=created.assets.iter().find(|a|a.id=="bent-source").unwrap().clone();
    let initial_mesh=geometry::evaluate(&created,geometry::recipe(&initial_item).unwrap(),Time::new(0,1).unwrap()).unwrap();
    let mut edited_step=step;edited_step["angle"]=json!(-55.);edited_step["rotation"]=json!([0.,25.,0.]);
    let edit=json!({"kind":"editDeformation","layer":"bent-layer","assetId":"bent-source-edited","steps":[edited_step]});
    let c=created.composition().id.clone();let s=Session::new(created.clone()).unwrap();let mut g=Grant::read_only(&s,&[c.clone()]).unwrap();
    g.allow_asset_sources(&s,&["bent-source".into()]).unwrap();g.allow_creative(&s,&[c.clone()],scratch.resources(),false).unwrap();let mut denied=Headless::new(s,g).unwrap();let ctx=context(&mut denied);
    assert_eq!(invoke(&mut denied,&ctx,None,"creative.edit",json!({"compositionId":c,"operation":edit})).unwrap_err().code,"PERMISSION_DENIED");
    let actual=grazing_renderer_native::grazing_edit_native(created.clone(),&dir,"fork-edit",edit);
    assert_eq!(actual.assets.iter().find(|a|a.id=="bent-source").unwrap(),&initial_item);
    assert_eq!(actual.composition().layers.iter().find(|l|l.id=="bent-layer").unwrap().source.as_deref(),Some("bent-source-edited"));
    let g=geometry::recipe(actual.assets.iter().find(|a|a.id=="bent-source-edited").unwrap()).unwrap();let geometry::Geometry::Deform(stack)=g else{panic!()};
    assert_eq!(stack.steps[0].kind,deformation::Kind::Bend);assert_eq!(stack.steps[0].angle,-55.);
    assert_ne!(initial_mesh.mesh.0,geometry::evaluate(&actual,g,Time::new(0,1).unwrap()).unwrap().mesh.0);
}

/// Native authored procedural textures and independent typed Texture Maps
/// channels. Every pixel is produced by the existing Workflow/PBR renderer.
#[test]
#[ignore="native GPU derived Texture Maps graph, physical relief, reflection and artist channel edits"]
fn scoped_independent_procedural_texture_maps_native_stone(){
    use aetherflow_headless::{document::Time,lighting,primitives,workflows as wf,render::ImageRole};
    let ids=["com.aetherflow.builtin.turbulence-noise","com.aetherflow.builtin.voronoi-noise","com.aetherflow.builtin.gradient"];
    let registry=gpu_test_support::GpuRegistry::new(&ids);registry.enable(&ids);
    let scratch=Scratch::new();
    let root=std::env::var_os("AF_PROCEDURAL_STONE_PROOFS").map(PathBuf::from).unwrap_or_else(||scratch.root.join("procedural-stone"));
    std::fs::create_dir_all(&root).unwrap();
    let mut d=editor::blank();
    {let c=d.composition_mut();c.width=320;c.height=240;c.layers.clear();c.layer_order.clear();}
    let (mut d,id)=primitives::add(&d,"cube").unwrap();
    let pose=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap();
    pose.position=[160.,120.,0.];pose.rotation=[25.,35.,0.];pose.scale=[0.6,0.6,0.3];
    lighting::set(&mut d,&id,lighting::Surface{model:lighting::Model::MetallicRoughness,color:[0.6;3],roughness:0.5,..Default::default()},lighting::Light{ambient:0.2,intensity:1.0,direction:[0.8,0.2,0.6],..Default::default()}).unwrap();
    let pattern=|kind:&str,scale:f64,seed:u32|{
        if kind=="turbulence"{json!({"kind":"pattern","pattern":{"kind":"turbulence","scale":scale,"evolution":0.,"seed":seed,"octaves":5}})}
        else{json!({"kind":"pattern","pattern":{"kind":"voronoi","scale":scale,"evolution":0.,"seed":seed,"jitter":0.9}})}
    };
    let derive=|input:Value,normal:f64,rough:f64,height:f64,metal:f64,occ:f64|json!({"kind":"deriveMap","input":input,"settings":{"normalStrength":normal,"roughness":rough,"variation":0.7,"height":height,"metallic":metal,"occlusion":occ,"invert":false}});
    let op=json!({"kind":"graphMaterial","settings":{
        "materialId":"independent-stone","name":"Native basalt / independent procedural channels","layers":[id],"resolution":[128,128],
        "color":[0.38,0.40,0.41],"roughness":0.56,"metallic":0.,"ior":1.5,"projection":"triplanar","displacement":0.13,
        "channels":[
            {"role":"albedo","source":pattern("turbulence",46.,17)},
            {"role":"normal","source":derive(pattern("voronoi",9.,32),7.5,0.5,1.,0.,0.5)},
            {"role":"roughness","source":derive(pattern("turbulence",22.,57),2.,0.68,0.6,0.,0.5)},
            {"role":"metallic","source":derive(pattern("turbulence",65.,84),2.,0.5,0.6,0.,0.5)},
            {"role":"occlusion","source":derive(pattern("voronoi",13.,113),2.,0.5,0.9,0.,0.9)},
            {"role":"height","source":derive(pattern("turbulence",33.,281),2.,0.5,0.95,0.,0.5)}
        ]}});
    let comp=d.composition().id.clone();
    let s=Session::new(d.clone()).unwrap();let mut g=Grant::read_only(&s,&[comp.clone()]).unwrap();
    g.allow_creative(&s,&[comp.clone()],scratch.resources(),false).unwrap();
    let mut host=Headless::new(s,g).unwrap();let ctx=context(&mut host);
    let edit=|h:&mut Headless,v:Value|invoke(h,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":v}));
    let schema=invoke(&mut host,&ctx,None,"creative.operations",json!({"kinds":["graphMaterial"]})).unwrap().value;
    assert!(schema["operationSchema"].to_string().contains("deriveMap"));
    for wrong in [
        {let mut v=op.clone();v["settings"]["channels"][1]["source"]=pattern("voronoi",9.,32);v},
        {let mut v=op.clone();v["settings"]["channels"][0]["source"]=v["settings"]["channels"][1]["source"].clone();v},
        {let mut v=op.clone();v["settings"]["channels"][1]["source"]["settings"]["normalStrength"]=json!(9);v},
        {let mut v=op.clone();v["settings"]["channels"][1]["source"]["input"]=v["settings"]["channels"][2]["source"].clone();v},
        {let mut v=op.clone();v["settings"]["channels"][1]["source"]["input"]=json!({"kind":"composition","compositionId":comp});v},
        {let mut v=op.clone();v["settings"]["channels"][1]["effect"]=json!("invert");v}
    ]{assert!(edit(&mut host,wrong).is_err());}
    assert_eq!(context(&mut host)["revision"],0);drop(host);
    // Derivation must not hide a foreign dependency or bypass opacity proof.
    let mut scoped=d.clone();let mut foreign=editor::blank().composition().clone();foreign.id="foreign-stone-source".into();
    foreign.name="Foreign source chart".into();foreign.width=128;foreign.height=128;
    let l=&mut foreign.layers[0];l.id="foreign-stone-solid".into();l.size=[128.,128.];l.position=[0.,0.];l.opacity=0.5;l.tracks.clear();foreign.layer_order=vec![l.id.clone()];
    scoped.compositions.push(foreign);editor::feature(&mut scoped,"composition-instances.v1");
    for allow_foreign in [false,true]{
        let session=Session::new(scoped.clone()).unwrap();let mut comps=vec![comp.clone()];if allow_foreign{comps.push("foreign-stone-source".into());}
        let mut grant=Grant::read_only(&session,&comps).unwrap();grant.allow_creative(&session,&[comp.clone()],scratch.resources(),false).unwrap();
        let mut scoped_host=Headless::new(session,grant).unwrap();let ctx=context(&mut scoped_host);
        let mut denied=op.clone();
        if allow_foreign {denied["settings"]["channels"][0]["source"]=json!({"kind":"composition","compositionId":"foreign-stone-source"});}
        else {denied["settings"]["channels"][1]["source"]["input"]=json!({"kind":"composition","compositionId":"foreign-stone-source"});}
        let error=invoke(&mut scoped_host,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":denied})).unwrap_err();
        eprintln!("deriveMap scope/alpha rejection: {:?}",error);
        assert_eq!(error.code,if allow_foreign{"UNSUPPORTED_MATERIAL"}else{"PERMISSION_DENIED"});
    }
    let authored=grazing_renderer_native::grazing_edit_native(d.clone(),&root,"independent-stone",op.clone());
    assert_eq!(authored.assets,d.assets,"native procedural maps create no raster imports or baked source assets");
    let book=wf::read(&authored).unwrap();let w=book.workflows.last().unwrap();
    let material=w.nodes.iter().find(|n|n.kind=="material").unwrap();
    let mat_id=material.id.clone();assert_eq!(material.inputs.iter().filter(|x|x.is_some()).count(),6);
    assert_eq!(w.nodes.iter().filter(|n|n.kind=="texture_maps").count(),5);
    let time=Time::new(0,1).unwrap();
    let mut inputs=std::collections::BTreeSet::new();
    let mut maps=vec![];
    for (i,role) in [ImageRole::Color,ImageRole::Normal,ImageRole::Roughness,ImageRole::Metallic,ImageRole::Occlusion,ImageRole::Height].into_iter().enumerate(){
        let l=material.inputs[i].as_ref().unwrap();let node=w.nodes.iter().find(|n|n.id==l.node).unwrap();
        let src=if i==0{node}else{assert_eq!(node.kind,"texture_maps");let link=node.inputs[0].as_ref().unwrap();w.nodes.iter().find(|n|n.id==link.node).unwrap()};
        assert!(inputs.insert(src.id.clone()),"Every authored channel has an independent procedural source");
        assert!(src.effect.is_some()&&src.item.is_none());
        let map=wf::evaluate_image_branch_gpu_cancelable(&authored,w,&l.node,&l.port,time,&||false).unwrap().readback_image().unwrap();
        assert_eq!(map.role,role);assert_eq!((map.width,map.height),(128,128));
        if i==1{assert!(map.pixels.iter().any(|p|(p[0]-0.5).abs()>0.02&&(p[1]-0.5).abs()>0.02&&p[2]>0.5));}
        if i==3{assert!(map.pixels.iter().all(|p|p[0]==0.&&p[1]==0.&&p[2]==0.));}
        std::fs::write(root.join(format!("Authored channel {role:?}.png")),aetherflow_headless::render::png_bytes(&map).unwrap()).unwrap();
        maps.push(map);
    }
    let actual=lighting::surface(&authored,&id).unwrap();
    assert!(actual.mapping.triplanar()&&actual.maps.has_height_displacement()&&actual.maps.workflow.contains_key("Normal"));
    let draw=|doc:&aetherflow_headless::document::Document,label:&str|grazing_renderer_native::grazing_save_draw(doc,time,&root,label);
    let both=draw(&authored,"Stone - actual complete PBR");assert!(both.pixels.iter().filter(|p|p[3]>0.5).count()>100);
    let normal_node=material.inputs[1].as_ref().unwrap().node.clone();
    let rough_node=material.inputs[2].as_ref().unwrap().node.clone();
    let mut edited=authored.clone();let mut eb=book.clone();
    eb.workflows.last_mut().unwrap().nodes.iter_mut().find(|n|n.id==rough_node).unwrap().maps.as_mut().unwrap().roughness=0.08;
    wf::store(&mut edited,&eb).unwrap();
    let smooth=draw(&edited,"Stone - independently edited roughness");
    assert_ne!(both.pixels,smooth.pixels);assert!(both.pixels.iter().zip(&smooth.pixels).all(|(a,b)|a[3]==b[3]));
    let ew=eb.workflows.last().unwrap();for (i,l) in material.inputs.iter().enumerate(){
        let l=l.as_ref().unwrap();let image=wf::evaluate_image_branch_gpu_cancelable(&edited,ew,&l.node,&l.port,time,&||false).unwrap().readback_image().unwrap();
        if i==2{assert_ne!(image.pixels,maps[i].pixels);}else{assert_eq!(image.pixels,maps[i].pixels,"Roughness edit must not affect another source channel");}
    }
    let mut nb=book.clone();let mut normal_off=authored.clone();
    nb.workflows.last_mut().unwrap().nodes.iter_mut().find(|n|n.id==normal_node).unwrap().maps.as_mut().unwrap().normal_strength=0.;
    wf::store(&mut normal_off,&nb).unwrap();
    let h=draw(&normal_off,"Stone - zero derived normal strength");
    assert_ne!(both.pixels,h.pixels);assert!(both.pixels.iter().zip(&h.pixels).all(|(a,b)|a[3]==b[3]));
    let mut flat=normal_off.clone();let mut fb=nb.clone();
    fb.workflows.last_mut().unwrap().nodes.iter_mut().find(|n|n.id==mat_id).unwrap().material.as_mut().unwrap().maps.displacement=0.;
    wf::store(&mut flat,&fb).unwrap();let f=draw(&flat,"Stone - physical Height disabled");
    let silhouette=h.pixels.iter().zip(&f.pixels).filter(|(a,b)|a[3]!=b[3]).count();
    eprintln!("Physical Height silhouette changed {silhouette} pixels");assert!(silhouette>5);
    // Independent external shadow proof, with the derived normal neutral.
    let (mut sh,receiver)=primitives::add(&normal_off,"cube").unwrap();
    let tr=sh.composition_mut().layers.iter_mut().find(|l|l.id==receiver).unwrap().object_transform.as_mut().unwrap();tr.position=[240.,160.,-110.];tr.scale=[2.3,1.8,0.01];
    lighting::set(&mut sh,&receiver,lighting::Surface{model:lighting::Model::MetallicRoughness,color:[0.72;3],roughness:0.85,..Default::default()},lighting::Light{ambient:0.,intensity:0.,..Default::default()}).unwrap();
    let (mut sh,lid)=aetherflow_headless::scene_lights::create(&sh,aetherflow_headless::scene_lights::Kind::Point).unwrap();let l=sh.composition_mut().layers.iter_mut().find(|l|l.id==lid).unwrap();l.object_transform.as_mut().unwrap().position=[90.,110.,160.];let ls=l.light.as_mut().unwrap();ls.distance=460.;ls.intensity=1.;ls.shadows=true;
    let shadow=draw(&sh,"Stone - physical Height cast shadow");let mut plain=sh.clone();wf::store(&mut plain,&fb).unwrap();let control=draw(&plain,"Stone - flat cast shadow");
    let moved=shadow.pixels.iter().zip(&control.pixels).enumerate().filter(|(i,(x,y))|x[3]>0.99&&y[3]>0.99&&f.pixels[*i][3]<0.01&&h.pixels[*i][3]<0.01&&(x[0]-y[0]).abs()>0.002).count();eprintln!("Physical Height changed external receiver shadow {moved} pixels");assert!(moved>5);
    // Same real derived normal at an off-camera secondary reflection hit.
    let mut mirror_scene=authored.clone();
    {let c=mirror_scene.composition_mut();c.width=256;c.height=144;let tr=c.layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap();tr.position=[245.,72.,200.];tr.rotation=[0.,90.,0.];tr.scale=[0.25;3];}
    let mut rb=book.clone();rb.workflows.last_mut().unwrap().nodes.iter_mut().find(|n|n.id==mat_id).unwrap().material.as_mut().unwrap().maps.displacement=0.05;wf::store(&mut mirror_scene,&rb).unwrap();
    let (mut mirror_scene,mirror)=primitives::add(&mirror_scene,"cube").unwrap();let tr=mirror_scene.composition_mut().layers.iter_mut().find(|l|l.id==mirror).unwrap().object_transform.as_mut().unwrap();tr.position=[128.,72.,0.];tr.scale=[3.,3.,0.01];
    lighting::set(&mut mirror_scene,&mirror,lighting::Surface{enabled:true,color:[0.9;3],model:lighting::Model::MetallicRoughness,metallic:1.,roughness:0.04,..Default::default()},lighting::Light{ambient:0.12,intensity:1.,direction:[0.8,0.2,0.6],..Default::default()}).unwrap();
    editor::feature(&mut mirror_scene,"render-engine-properties.v1");{let q=&mut mirror_scene.composition_mut().render_engine;q.final_render.direct_shadows=false;q.final_render.direct_lights=true;q.final_render.environment_reflections=false;q.final_render.scene_reflections=true;q.preview=q.final_render.clone();}
    let mut off=mirror_scene.clone();rb.workflows.last_mut().unwrap().nodes.iter_mut().find(|n|n.id==normal_node).unwrap().maps.as_mut().unwrap().normal_strength=0.;wf::store(&mut off,&rb).unwrap();
    let r0=draw(&off,"Stone - reflected normal disabled");let r1=draw(&mirror_scene,"Stone - reflected derived normal");
    let changed=r0.pixels.iter().zip(&r1.pixels).filter(|(a,b)|a[..3].iter().zip(&b[..3]).any(|(x,y)|(x-y).abs()>0.002)).count();eprintln!("Derived Normal changed off-camera secondary {changed} pixels");assert!(changed>20);
    for doc in [&mut off,&mut mirror_scene]{doc.composition_mut().render_engine.final_render.scene_reflections=false;}
    assert_eq!(draw(&off,"Stone - reflection off control").pixels,draw(&mirror_scene,"Stone - reflection off with derived normal").pixels);
}

#[test]
#[ignore="native GPU exact long material domain, rational composition FPS, animated procedural source"]
fn scoped_material_graph_matches_composition_duration_and_time(){
    use aetherflow_headless::{document::Time,lighting,primitives,workflows as wf,render};
    let ids=["com.aetherflow.builtin.turbulence-noise","com.aetherflow.builtin.voronoi-noise"];
    let registry=gpu_test_support::GpuRegistry::new(&ids);registry.enable(&ids);
    let scratch=Scratch::new();
    let root=std::env::var_os("AF_MATERIAL_DOMAIN_PROOFS").map(PathBuf::from).unwrap_or_else(||scratch.root.join("long-provider"));std::fs::create_dir_all(&root).unwrap();
    for (label,rate,duration,expected_rate,expected_frames,evolution) in [
        ("24fps-static",Time::new(24,1).unwrap(),Time::new(6,1).unwrap(),24,144,0.),
        ("fractional-fps-animated",Time::new(30000,1001).unwrap(),Time::new(601,100).unwrap(),30,181,0.65)
    ]{
        let mut d=editor::blank();{let c=d.composition_mut();c.width=320;c.height=240;c.layers.clear();c.layer_order.clear();c.fps=rate;c.duration=duration;}
        let (mut d,id)=primitives::add(&d,"cube").unwrap();let tr=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap();tr.position=[160.,120.,0.];tr.rotation=[15.,35.,0.];tr.scale=[0.6;3];
        lighting::set(&mut d,&id,lighting::Surface{model:lighting::Model::MetallicRoughness,..Default::default()},lighting::Light{ambient:0.2,intensity:1.,direction:[0.8,0.2,0.6],..Default::default()}).unwrap();
        let op=json!({"kind":"graphMaterial","settings":{"materialId":"long-procedural-provider","name":"Long procedural provider","layers":[id],"resolution":[64,64],"color":[0.7,0.7,0.7],"roughness":0.5,"metallic":0.,"ior":1.5,"projection":"triplanar","channels":[
            {"role":"albedo","source":{"kind":"pattern","pattern":{"kind":"turbulence","scale":18,"evolution":evolution,"seed":17,"octaves":4}}},
            {"role":"normal","source":{"kind":"deriveMap","input":{"kind":"pattern","pattern":{"kind":"voronoi","scale":9,"evolution":evolution,"seed":32,"jitter":0.9}},"settings":{"normalStrength":2.5,"roughness":0.5,"variation":0.3,"height":0.8,"metallic":0.,"occlusion":0.5,"invert":false}}}
        ]}});
        let actual=grazing_renderer_native::grazing_edit_native(d.clone(),&root,label,op.clone());
        assert_eq!(actual.composition().fps,rate);assert_eq!(actual.composition().duration,duration);
        let book=wf::read(&actual).unwrap();let w=book.workflows.last().unwrap();
        assert_eq!((w.fps,w.frames),(expected_rate,expected_frames));
        let mat=w.nodes.iter().find(|n|n.kind=="material").unwrap();
        let last_frame=aetherflow_headless::evaluate::frame_count(actual.composition()).unwrap()-1;
        let end=aetherflow_headless::evaluate::frame_time(actual.composition(),last_frame).unwrap();
        if rate==Time::new(24,1).unwrap(){assert_eq!(last_frame,143);assert_eq!(end,Time::new(143,24).unwrap());}
        else{assert_eq!(last_frame,180);assert_eq!(end,Time::new(180*1001,30000).unwrap());}
        let start=Time::new(0,1).unwrap();
        let first=grazing_renderer_native::grazing_save_draw(&actual,start,&root,&format!("{label}-first"));
        let late=grazing_renderer_native::grazing_save_draw(&actual,end,&root,&format!("{label}-last"));
        assert!(late.pixels.iter().filter(|p|p[3]>0.5).count()>100);
        assert_eq!(late.time,end);assert_eq!(first.time,start);
        if evolution==0.{assert_eq!(first.pixels,late.pixels,"A still procedural material must remain exact after 4s");}
        else{assert_ne!(first.pixels,late.pixels,"Actual animated pattern and derived normal must evolve at requested rational time");}
        for link in mat.inputs.iter().flatten(){
            let a=wf::evaluate_image_branch_gpu_cancelable(&actual,w,&link.node,&link.port,start,&||false).unwrap().readback_image().unwrap();
            let b=wf::evaluate_image_branch_gpu_cancelable(&actual,w,&link.node,&link.port,end,&||false).unwrap().readback_image().unwrap();
            assert_eq!(b.time,end);assert_eq!(a.time,start);
            if evolution==0.{assert_eq!(a.pixels,b.pixels);}else{assert_ne!(a.pixels,b.pixels);}
        }
        assert!(render::at_time_gpu_cancelable(&actual,duration,&||false).is_err(),"Never clamp a request outside composition domain");
        eprintln!("{label}: provider {} fps / {} frames, actual final frame {last_frame} at {}/{} sec, exact requested time",w.fps,w.frames,end.num,end.den);
        // Workflow duration edits are bounded explicitly, not silently clamped.
        let mut too_long=d.clone();too_long.composition_mut().duration=Time::new(3601,1).unwrap();
        let comp=too_long.composition().id.clone();let s=Session::new(too_long).unwrap();let mut g=Grant::read_only(&s,&[comp.clone()]).unwrap();g.allow_creative(&s,&[comp.clone()],scratch.resources(),false).unwrap();
        let mut h=Headless::new(s,g).unwrap();let ctx=context(&mut h);let e=invoke(&mut h,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":op})).unwrap_err();
        assert!(e.message.contains("Workflow limits"));
    }
}

/// Native masked procedural variation within the same physical stone surface.
/// All branches are editable Workflow nodes, not imported raster stand-ins.
#[test]
#[ignore="native GPU scoped layered PBR graph, masked mix oracle, physical relief and secondary shading"]
fn scoped_layered_procedural_stone_native(){
    use aetherflow_headless::{document::Time,lighting,primitives,workflows as wf,render::ImageRole};
    let ids=["com.aetherflow.builtin.gradient","com.aetherflow.builtin.turbulence-noise","com.aetherflow.builtin.voronoi-noise","studio.aetherflow.levels"];
    let registry=gpu_test_support::GpuRegistry::new(&ids);registry.enable(&ids);
    let scratch=Scratch::new();let root=std::env::var_os("AF_LAYERED_STONE_PROOFS").map(PathBuf::from).unwrap_or_else(||scratch.root.join("layered-stone"));std::fs::create_dir_all(&root).unwrap();
    let mut d=editor::blank();{let c=d.composition_mut();c.width=320;c.height=240;c.duration=Time::new(6,1).unwrap();c.layers.clear();c.layer_order.clear();}
    let (mut d,id)=primitives::add(&d,"cube").unwrap();
    let tr=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap();tr.position=[160.,120.,0.];tr.rotation=[25.,35.,0.];tr.scale=[0.6,0.6,0.3];
    lighting::set(&mut d,&id,lighting::Surface{model:lighting::Model::MetallicRoughness,..Default::default()},lighting::Light{ambient:0.2,intensity:1.,direction:[0.8,0.2,0.6],..Default::default()}).unwrap();
    let flat=|value:f64|json!({"kind":"pattern","pattern":{"kind":"gradient","start":[0.,0.],"end":[1.,1.],"low":value,"high":value}});
    let noise=|scale:f64,seed:u32|json!({"kind":"pattern","pattern":{"kind":"turbulence","scale":scale,"evolution":0.,"seed":seed,"octaves":5}});
    let voro=|scale:f64,seed:u32|json!({"kind":"pattern","pattern":{"kind":"voronoi","scale":scale,"evolution":0.,"seed":seed,"jitter":0.88}});
    let recipe=|prefix:&str,base:Value,detail:Value,detail_lo:f64,detail_hi:f64|{
        let n=|suffix:&str|format!("{prefix}-{suffix}");
        json!({"kind":"layered","steps":[
            {"kind":"leaf","id":n("base"),"source":base},
            {"kind":"leaf","id":n("detail"),"source":detail},
            {"kind":"levels","id":n("detail-levels"),"input":n("detail"),"inputBlack":0.,"inputWhite":1.,"gamma":1.,"outputBlack":detail_lo,"outputWhite":detail_hi},
            {"kind":"leaf","id":n("mask"),"source":noise(48.,171)},
            {"kind":"levels","id":n("mask-levels"),"input":n("mask"),"inputBlack":0.39,"inputWhite":0.59,"gamma":1.,"outputBlack":0.,"outputWhite":1.},
            {"kind":"maskMix","id":n("mix"),"base":n("base"),"detail":n("detail-levels"),"mask":n("mask-levels")}
        ],"output":n("mix")})
    };
    let derived=|input:Value,normal:f64,height:f64|json!({"kind":"deriveMap","input":input,"settings":{"normalStrength":normal,"roughness":0.58,"variation":0.45,"height":height,"metallic":0.,"occlusion":0.5,"invert":false}});
    let mut color=recipe("color",flat(0.50),noise(6.,17),0.22,0.63);
    color["steps"].as_array_mut().unwrap().push(json!({"kind":"leaf","id":"color-gain","source":flat(0.9)}));
    color["steps"].as_array_mut().unwrap().push(json!({"kind":"multiply","id":"color-multiply","base":"color-mix","detail":"color-gain"}));
    color["output"]=json!("color-multiply");
    let op=json!({"kind":"graphMaterial","settings":{"materialId":"layered-stone","name":"Layered stone with independently authored granular patches","layers":[id],"resolution":[128,128],
      "color":[0.75,0.75,0.75],"roughness":0.55,"metallic":0.,"ior":1.5,"projection":"triplanar","displacement":0.22,"channels":[
        {"role":"albedo","source":color},
        {"role":"normal","source":derived(recipe("normal",flat(0.5),voro(6.,32),0.14,0.86),4.0,1.)},
        {"role":"roughness","source":recipe("rough",flat(0.35),noise(8.,57),0.52,0.84)},
        {"role":"height","source":derived(recipe("height",flat(0.5),voro(26.,281),0.02,0.98),2.,0.95)}
    ]}});
    let comp=d.composition().id.clone();
    let s=Session::new(d.clone()).unwrap();let mut g=Grant::read_only(&s,&[comp.clone()]).unwrap();g.allow_creative(&s,&[comp.clone()],scratch.resources(),false).unwrap();
    let mut host=Headless::new(s,g).unwrap();let ctx=context(&mut host);
    let schema=invoke(&mut host,&ctx,None,"creative.operations",json!({"kinds":["graphMaterial"]})).unwrap().value;
    assert!(schema["operationSchema"].to_string().contains("maskMix"));
    for bad in [
        {let mut v=op.clone();v["settings"]["channels"][0]["source"]["steps"][5]["mask"]=json!("color-mix");v},
        {let mut v=op.clone();v["settings"]["channels"][0]["source"]["steps"][3]["id"]=json!("color-base");v},
        {let mut v=op.clone();v["settings"]["channels"][0]["source"]["steps"][4]["inputWhite"]=json!(0.1);v},
        {let mut v=op.clone();v["settings"]["channels"][1]["source"]=v["settings"]["channels"][0]["source"].clone();v},
        {let mut v=op.clone();v["settings"]["channels"][0]["source"]["steps"][0]["source"]=json!({"kind":"composition","compositionId":comp});v},
    ]{assert!(invoke(&mut host,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":bad})).is_err());}
    assert_eq!(context(&mut host)["revision"],0);drop(host);
    // Nested authorization must inspect each leaf, including masks.
    let mut scoped=d.clone();let mut foreign=editor::blank().composition().clone();foreign.id="private-material-mask".into();foreign.layers[0].id="private-mask-solid".into();foreign.layer_order=vec![foreign.layers[0].id.clone()];scoped.compositions.push(foreign);editor::feature(&mut scoped,"composition-instances.v1");
    let s=Session::new(scoped).unwrap();let mut g=Grant::read_only(&s,&[comp.clone()]).unwrap();g.allow_creative(&s,&[comp.clone()],scratch.resources(),false).unwrap();let mut h=Headless::new(s,g).unwrap();let ctx=context(&mut h);let mut foreign=op.clone();foreign["settings"]["channels"][0]["source"]["steps"][3]["source"]=json!({"kind":"composition","compositionId":"private-material-mask"});
    assert_eq!(invoke(&mut h,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":foreign})).unwrap_err().code,"PERMISSION_DENIED");
    let actual=grazing_renderer_native::grazing_edit_native(d.clone(),&root,"layered-stone",op);
    assert_eq!(actual.assets,d.assets);
    let book=wf::read(&actual).unwrap();let w=book.workflows.last().unwrap();let mat=w.nodes.iter().find(|n|n.kind=="material").unwrap();let mat_id=mat.id.clone();
    assert_eq!(w.nodes.iter().filter(|n|n.kind=="matte").count(),4);assert_eq!(w.nodes.iter().filter(|n|n.kind=="composite").count(),5);
    let t=Time::new(143,24).unwrap();
    let eval=|w:&wf::Workflow,node:&str,port:&str,doc:&aetherflow_headless::document::Document|wf::evaluate_image_branch_gpu_cancelable(doc,w,node,port,t,&||false).unwrap().readback_image().unwrap();
    let find=|prefix:&str|w.nodes.iter().find(|n|n.name.starts_with(&format!("{prefix} ·"))).unwrap().id.clone();
    let base=eval(w,&find("color-base"),"Image",&actual);let detail=eval(w,&find("color-detail-levels"),"Image",&actual);let mask=eval(w,&find("color-mask-levels"),"Image",&actual);let mixed=eval(w,&find("color-mix"),"Image",&actual);
    assert_eq!(mixed.role,ImageRole::Color);
    let mut smooth=0;let mut granular=0;let mut max_error=0f32;
    for (((a,b),m),v) in base.pixels.iter().zip(&detail.pixels).zip(&mask.pixels).zip(&mixed.pixels){
        assert_eq!(v[3],1.);
        let weight=m[0]*0.2126+m[1]*0.7152+m[2]*0.0722;
        for i in 0..3 {max_error=max_error.max((v[i]-(a[i]*(1.-weight)+b[i]*weight)).abs());}
        if weight<0.001{smooth+=1;}if weight>0.999{granular+=1;}
    }
    eprintln!("Masked native blend max error {max_error}; smooth pixels {smooth}; granular pixels {granular}");
    assert!(max_error<0.006&&smooth>100&&granular>100);
    let gain=eval(w,&find("color-gain"),"Image",&actual);let multiplied=eval(w,&find("color-multiply"),"Image",&actual);
    let multiply_error=multiplied.pixels.iter().zip(&mixed.pixels).zip(&gain.pixels).flat_map(|((v,a),b)|(0..3).map(move|i|(v[i]-a[i]*b[i]).abs())).fold(0f32,f32::max);
    eprintln!("Native Multiply max error {multiply_error}");assert!(multiply_error<0.006);
    let mut maps=vec![];
    for (role,i) in [("Color",0),("Normal",1),("Roughness",2),("Height",5)]{
        let l=mat.inputs[i].as_ref().unwrap();let img=eval(w,&l.node,&l.port,&actual);std::fs::write(root.join(format!("Native {role}.png")),aetherflow_headless::render::png_bytes(&img).unwrap()).unwrap();maps.push((i,img));
    }
    std::fs::write(root.join("Native regional mask.png"),aetherflow_headless::render::png_bytes(&mask).unwrap()).unwrap();
    let draw=|d:&aetherflow_headless::document::Document,label:&str|grazing_renderer_native::grazing_save_draw(d,t,&root,label);
    let image=draw(&actual,"Layered stone - all channels");
    let profile=aetherflow_headless::profile_capture::begin();let warm=draw(&actual,"Layered stone - warm");let profile=profile.finish_report();assert_eq!(image.pixels,warm.pixels);
    let cached=profile.counters.iter().filter(|v|v.label=="3D rendered shader branch resident cache hit").map(|v|v.sum).sum::<u64>();eprintln!("Warm resident shader branch cache hits {cached}");assert!(cached>0);
    // Adjust the native roughness branch only (artist graph-owner mutation).
    let mut edited=actual.clone();let mut eb=book.clone();let n=eb.workflows.last_mut().unwrap().nodes.iter_mut().find(|n|n.id==find("rough-detail-levels")).unwrap();n.effect.as_mut().unwrap().params.insert("rgbOutputBlack".into(),0.06);n.effect.as_mut().unwrap().params.insert("rgbOutputWhite".into(),0.14);wf::store(&mut edited,&eb).unwrap();
    for (i,img) in &maps{let l=mat.inputs[*i].as_ref().unwrap();let current=eval(eb.workflows.last().unwrap(),&l.node,&l.port,&edited);if *i==2{assert_ne!(img.pixels,current.pixels);}else{assert_eq!(img.pixels,current.pixels);}}
    let changed=draw(&edited,"Layered stone - changed local roughness");assert_ne!(changed.pixels,image.pixels);assert!(changed.pixels.iter().zip(&image.pixels).all(|(a,b)|a[3]==b[3]));
    let mut h=actual.clone();let mut nb=book.clone();let normal=mat.inputs[1].as_ref().unwrap().node.clone();nb.workflows.last_mut().unwrap().nodes.iter_mut().find(|n|n.id==normal).unwrap().maps.as_mut().unwrap().normal_strength=0.;wf::store(&mut h,&nb).unwrap();
    let no_normal=draw(&h,"Layered stone - normal disabled");assert_ne!(no_normal.pixels,image.pixels);assert!(no_normal.pixels.iter().zip(&image.pixels).all(|(a,b)|a[3]==b[3]));
    let mut flat=h.clone();let mut fb=nb.clone();fb.workflows.last_mut().unwrap().nodes.iter_mut().find(|n|n.id==mat_id).unwrap().material.as_mut().unwrap().maps.displacement=0.;wf::store(&mut flat,&fb).unwrap();
    let flat_image=draw(&flat,"Layered stone - physical relief disabled");let silhouette=no_normal.pixels.iter().zip(&flat_image.pixels).filter(|(a,b)|a[3]!=b[3]).count();eprintln!("Layered physical Height silhouette {silhouette} pixels");assert!(silhouette>5);
    let (mut sh,receiver)=primitives::add(&h,"cube").unwrap();let tr=sh.composition_mut().layers.iter_mut().find(|l|l.id==receiver).unwrap().object_transform.as_mut().unwrap();tr.position=[240.,160.,-110.];tr.scale=[2.3,1.8,0.01];
    lighting::set(&mut sh,&receiver,lighting::Surface{model:lighting::Model::MetallicRoughness,color:[0.72;3],roughness:0.85,..Default::default()},lighting::Light{ambient:0.,intensity:0.,..Default::default()}).unwrap();
    let (mut sh,lid)=aetherflow_headless::scene_lights::create(&sh,aetherflow_headless::scene_lights::Kind::Point).unwrap();let l=sh.composition_mut().layers.iter_mut().find(|l|l.id==lid).unwrap();l.object_transform.as_mut().unwrap().position=[90.,110.,160.];let ls=l.light.as_mut().unwrap();ls.distance=460.;ls.intensity=1.;ls.shadows=true;
    let shadow=draw(&sh,"Layered stone - physical cast shadow");let mut plain=sh.clone();wf::store(&mut plain,&fb).unwrap();let control=draw(&plain,"Layered stone - flat cast shadow");
    let moved=shadow.pixels.iter().zip(&control.pixels).enumerate().filter(|(i,(x,y))|x[3]>0.99&&y[3]>0.99&&flat_image.pixels[*i][3]<0.01&&no_normal.pixels[*i][3]<0.01&&(x[0]-y[0]).abs()>0.002).count();eprintln!("Layered physical Height external shadow {moved} pixels");assert!(moved>5);
    let mut mirror_scene=actual.clone();{let c=mirror_scene.composition_mut();c.width=256;c.height=144;let tr=c.layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap();tr.position=[245.,72.,200.];tr.rotation=[0.,90.,0.];tr.scale=[0.25;3];}
    let mut rb=book.clone();rb.workflows.last_mut().unwrap().nodes.iter_mut().find(|n|n.id==mat_id).unwrap().material.as_mut().unwrap().maps.displacement=0.05;wf::store(&mut mirror_scene,&rb).unwrap();let (mut mirror_scene,mirror)=primitives::add(&mirror_scene,"cube").unwrap();let tr=mirror_scene.composition_mut().layers.iter_mut().find(|l|l.id==mirror).unwrap().object_transform.as_mut().unwrap();tr.position=[128.,72.,0.];tr.scale=[3.,3.,0.01];
    lighting::set(&mut mirror_scene,&mirror,lighting::Surface{enabled:true,color:[0.9;3],model:lighting::Model::MetallicRoughness,metallic:1.,roughness:0.04,..Default::default()},lighting::Light{ambient:0.12,intensity:1.,direction:[0.8,0.2,0.6],..Default::default()}).unwrap();
    editor::feature(&mut mirror_scene,"render-engine-properties.v1");{let q=&mut mirror_scene.composition_mut().render_engine;q.final_render.direct_shadows=false;q.final_render.direct_lights=true;q.final_render.environment_reflections=false;q.final_render.scene_reflections=true;q.preview=q.final_render.clone();}
    let mut off=mirror_scene.clone();rb.workflows.last_mut().unwrap().nodes.iter_mut().find(|n|n.id==normal).unwrap().maps.as_mut().unwrap().normal_strength=0.;wf::store(&mut off,&rb).unwrap();
    let r0=draw(&off,"Layered stone - reflected normal disabled");let r1=draw(&mirror_scene,"Layered stone - reflected normal");
    let changed=r0.pixels.iter().zip(&r1.pixels).filter(|(a,b)|a[..3].iter().zip(&b[..3]).any(|(x,y)|(x-y).abs()>0.002)).count();eprintln!("Layered normal changed reflected {changed} pixels");assert!(changed>20);
    for doc in [&mut off,&mut mirror_scene]{doc.composition_mut().render_engine.final_render.scene_reflections=false;}
    assert_eq!(draw(&off,"Layered reflection off control").pixels,draw(&mirror_scene,"Layered reflection off normal enabled").pixels);
}
