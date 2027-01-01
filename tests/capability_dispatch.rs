use aetherflow_headless::{
    capabilities::{self, dispatch::*},
    editor,
    session::{Command, Session},
};
use serde_json::{json, Value};
use std::sync::atomic::AtomicBool;

fn request(session: &Session, capability: &str, arguments: Value) -> Invocation {
    serde_json::from_value(json!({"version":1,"sessionId":session.session_id(),
        "expectedRevision":session.revision(),"capability":capability,"arguments":arguments}))
    .unwrap()
}

fn scope(session: &Session) -> (String, String) {
    let composition = session.document().composition();
    (composition.id.clone(), composition.layers[0].id.clone())
}

fn prepared(
    session: &Session,
    grant: &Grant,
    composition: &str,
    layer: &str,
) -> PreparedInvocation {
    let call = request(
        session,
        "layer.rename",
        json!({"compositionId":composition,"layerId":layer,"name":"Agent review"}),
    );
    match invoke(session, grant, &call, &AtomicBool::new(false)).unwrap() {
        Outcome::Prepared(edit) => edit,
        _ => panic!("Expected prepared rename"),
    }
}

#[test]
fn discovery_is_explicit_and_scoped_inspection_does_not_change_history() {
    let session = Session::new(editor::blank()).unwrap();
    let (composition, layer) = scope(&session);
    let grant = Grant::read_only(&session, std::slice::from_ref(&composition)).unwrap();
    assert_eq!(
        discover(&session, &grant).unwrap()["capabilities"]
            .as_array()
            .unwrap()
            .len(),
        8
    );
    let empty = Grant::read_only(&session, &[]).unwrap();
    assert!(discover(&session, &empty).unwrap()["capabilities"]
        .as_array()
        .unwrap()
        .is_empty());
    let registry = capabilities::registry();
    let entries = registry["nativeDispatch"]["capabilities"]
        .as_array()
        .unwrap();
    assert_eq!(entries.len(), 24);
    assert!(entries
        .iter()
        .any(|c| c["id"] == "design.reviewRepresentative"));
    assert!(entries.iter().any(|c| c["id"] == "creative.operations"));
    for entry in entries {
        for field in [
            "id",
            "parameters",
            "result",
            "permissions",
            "preconditions",
            "sideEffects",
            "errors",
            "undo",
        ] {
            assert!(!entry[field].is_null(), "Missing {field}");
        }
        assert_eq!(entry["parameters"]["additionalProperties"], false);
        for key in entry["result"]["required"].as_array().unwrap() {
            assert!(!entry["result"]["properties"][key.as_str().unwrap()].is_null());
        }
    }
    let call = request(
        &session,
        "composition.inspect",
        json!({"compositionId":composition}),
    );
    match invoke(&session, &grant, &call, &AtomicBool::new(false)).unwrap() {
        Outcome::Inspected(value) => {
            assert_eq!(value["compositionId"], composition);
            assert_eq!(value["layers"][0]["id"], layer);
            assert!(value.get("document").is_none());
        }
        _ => panic!("Expected read result"),
    }
    assert_eq!(session.revision(), 0);
    assert!(!session.can_undo());
    let call = request(
        &session,
        "composition.inspect",
        json!({"compositionId":"outside-scope"}),
    );
    assert_eq!(
        invoke(&session, &grant, &call, &AtomicBool::new(false))
            .err()
            .unwrap()
            .code,
        "PERMISSION_DENIED"
    );
}

#[test]
fn prepared_rename_requires_grant_and_host_commit_and_is_undoable() {
    let mut session = Session::new(editor::blank()).unwrap();
    let original = session.snapshot().document;
    let (composition, layer) = scope(&session);
    let mut grant = Grant::read_only(&session, std::slice::from_ref(&composition)).unwrap();
    let call = request(
        &session,
        "layer.rename",
        json!({"compositionId":composition,"layerId":layer,"name":"Agent review"}),
    );
    assert_eq!(
        invoke(&session, &grant, &call, &AtomicBool::new(false))
            .err()
            .unwrap()
            .code,
        "PERMISSION_DENIED"
    );
    grant
        .allow_layer_rename(&session, &composition, &layer)
        .unwrap();
    assert_eq!(
        discover(&session, &grant).unwrap()["capabilities"]
            .as_array()
            .unwrap()
            .len(),
        9
    );
    let edit = prepared(&session, &grant, &composition, &layer);
    assert_eq!(edit.summary()["prepared"], true);
    assert_eq!(edit.summary()["noChange"], false);
    assert_eq!(session.snapshot().document, original);
    assert_eq!(session.revision(), 0);
    commit(
        &mut session,
        &grant,
        edit,
        "Agent: rename for review",
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(
        session.document().composition().layers[0].name,
        "Agent review"
    );
    assert_eq!(session.history().actions, ["Agent: rename for review"]);
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, original);
    session.redo(session.revision()).unwrap();
    assert_eq!(
        session.document().composition().layers[0].name,
        "Agent review"
    );
}

#[test]
fn malformed_unknown_and_invalid_invocations_leave_state_unchanged() {
    let session = Session::new(editor::blank()).unwrap();
    let (composition, layer) = scope(&session);
    let mut grant = Grant::read_only(&session, std::slice::from_ref(&composition)).unwrap();
    grant
        .allow_layer_rename(&session, &composition, &layer)
        .unwrap();
    let mut envelope = json!({"version":1,"sessionId":session.session_id(),"expectedRevision":0,
        "capability":"layer.rename","arguments":{}});
    envelope["approval"] = json!(true);
    assert!(serde_json::from_value::<Invocation>(envelope).is_err());
    for (capability, arguments, expected) in [
        ("replaceDocument", json!({}), "UNKNOWN_CAPABILITY"),
        ("history.goto", json!({}), "UNKNOWN_CAPABILITY"),
        (
            "layer.rename",
            json!({"compositionId":composition,"layerId":layer,"name":"x","approved":true}),
            "INVALID_ARGUMENTS",
        ),
        (
            "layer.rename",
            json!({"compositionId":composition,"layerId":layer,"name":"bad\nname"}),
            "INVALID_ARGUMENTS",
        ),
        (
            "layer.rename",
            json!({"compositionId":composition,"layerId":layer,"name":"x".repeat(257)}),
            "INVALID_ARGUMENTS",
        ),
        (
            "layer.rename",
            json!({"compositionId":composition,"layerId":"ungranted-layer","name":"x"}),
            "PERMISSION_DENIED",
        ),
    ] {
        assert_eq!(
            invoke(
                &session,
                &grant,
                &request(&session, capability, arguments),
                &AtomicBool::new(false)
            )
            .err()
            .unwrap()
            .code,
            expected
        );
    }
    assert_eq!(session.revision(), 0);
    assert!(!session.can_undo());
}

#[test]
fn stale_revision_wrong_session_replaced_grant_revocation_and_cancellation_refuse_commit() {
    let mut session = Session::new(editor::blank()).unwrap();
    let (composition, layer) = scope(&session);
    let mut grant = Grant::read_only(&session, std::slice::from_ref(&composition)).unwrap();
    grant
        .allow_layer_rename(&session, &composition, &layer)
        .unwrap();
    let stale = request(
        &session,
        "composition.inspect",
        json!({"compositionId":composition}),
    );
    let edit = prepared(&session, &grant, &composition, &layer);
    session
        .apply(
            0,
            &[Command::Name {
                layer: layer.clone(),
                value: "User edit".into(),
            }],
        )
        .unwrap();
    assert_eq!(
        invoke(&session, &grant, &stale, &AtomicBool::new(false))
            .err()
            .unwrap()
            .code,
        "REVISION_CONFLICT"
    );
    assert_eq!(
        commit(&mut session, &grant, edit, "Agent", &AtomicBool::new(false))
            .unwrap_err()
            .code,
        "REVISION_CONFLICT"
    );
    let edit = prepared(&session, &grant, &composition, &layer);
    let mut other = Session::new(session.snapshot().document).unwrap();
    assert_eq!(
        commit(&mut other, &grant, edit, "Agent", &AtomicBool::new(false))
            .unwrap_err()
            .code,
        "SESSION_CONFLICT"
    );
    let edit = prepared(&session, &grant, &composition, &layer);
    let mut replacement = Grant::read_only(&session, std::slice::from_ref(&composition)).unwrap();
    replacement
        .allow_layer_rename(&session, &composition, &layer)
        .unwrap();
    assert_eq!(
        commit(
            &mut session,
            &replacement,
            edit,
            "Agent",
            &AtomicBool::new(false)
        )
        .unwrap_err()
        .code,
        "PERMISSION_DENIED"
    );
    let edit = prepared(&session, &grant, &composition, &layer);
    assert_eq!(
        commit(&mut session, &grant, edit, "Agent", &AtomicBool::new(true))
            .unwrap_err()
            .code,
        "CANCELLED"
    );
    let edit = prepared(&session, &grant, &composition, &layer);
    grant.revoke();
    assert_eq!(
        commit(&mut session, &grant, edit, "Agent", &AtomicBool::new(false))
            .unwrap_err()
            .code,
        "PERMISSION_DENIED"
    );
    assert_eq!(session.document().composition().layers[0].name, "User edit");
    assert_eq!(session.revision(), 1);
}

#[test]
fn scoped_inactive_composition_rename_is_prepared_without_switching_selection() {
    let mut document = editor::blank();
    let mut second = document.composition().clone();
    second.id = "second-composition".into();
    for layer in &mut second.layers {
        let previous = layer.id.clone();
        layer.id = format!("second-{}", previous);
        for ordered in &mut second.layer_order {
            if *ordered == previous {
                *ordered = layer.id.clone();
            }
        }
    }
    let second_layer = second.layers[0].id.clone();
    document.compositions.push(second);
    editor::feature(&mut document, "composition-instances.v1");
    let session = Session::new(document).unwrap();
    let active = session.document().composition().id.clone();
    let mut grant = Grant::read_only(&session, &["second-composition".into()]).unwrap();
    grant
        .allow_layer_rename(&session, "second-composition", &second_layer)
        .unwrap();
    let read = request(
        &session,
        "composition.inspect",
        json!({"compositionId":"second-composition"}),
    );
    assert!(matches!(
        invoke(&session, &grant, &read, &AtomicBool::new(false)).unwrap(),
        Outcome::Inspected(_)
    ));
    let rename = request(
        &session,
        "layer.rename",
        json!({"compositionId":"second-composition","layerId":second_layer,"name":"New name"}),
    );
    assert!(matches!(
        invoke(&session, &grant, &rename, &AtomicBool::new(false)).unwrap(),
        Outcome::Prepared(_)
    ));
    assert_eq!(session.document().composition().id, active);
    assert_eq!(session.revision(), 0);
}

#[test]
fn cancellation_and_bad_version_are_rejected_before_any_preparation() {
    let session = Session::new(editor::blank()).unwrap();
    let (composition, _) = scope(&session);
    let grant = Grant::read_only(&session, std::slice::from_ref(&composition)).unwrap();
    let mut read = request(
        &session,
        "composition.inspect",
        json!({"compositionId":composition}),
    );
    assert_eq!(
        invoke(&session, &grant, &read, &AtomicBool::new(true))
            .err()
            .unwrap()
            .code,
        "CANCELLED"
    );
    read.version = 2;
    assert_eq!(
        invoke(&session, &grant, &read, &AtomicBool::new(false))
            .err()
            .unwrap()
            .code,
        "PROTOCOL_VERSION"
    );
    assert_eq!(session.revision(), 0);
}

#[test]
fn operator_protection_manifest_captures_atomically_and_refuses_symlinks() {
    let session = Session::new(editor::blank()).unwrap();
    let (comp, layer) = scope(&session);
    let mut grant = Grant::read_only(&session, std::slice::from_ref(&comp)).unwrap();
    let root = std::env::temp_dir().join(format!("afs-protection-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&root).unwrap();
    let file = root.join("constraints.json");
    std::fs::write(&file,serde_json::to_vec(&json!([{"compositionId":comp,"layerId":layer,"property":"position"},{"compositionId":comp,"layerId":"missing-layer","property":"layer"}])).unwrap()).unwrap();
    assert!(grant.protect_manifest(&session, &file).is_err());
    assert!(grant.context(&session).unwrap()["protectedProperties"]
        .as_array()
        .unwrap()
        .is_empty());
    std::fs::write(
        &file,
        serde_json::to_vec(&json!([{"compositionId":comp,"layerId":layer,"property":"position"}]))
            .unwrap(),
    )
    .unwrap();
    grant.protect_manifest(&session, &file).unwrap();
    assert_eq!(
        grant.context(&session).unwrap()["protectedProperties"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    #[cfg(unix)]
    {
        let link = root.join("symlink.json");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        assert!(grant.protect_manifest(&session, &link).is_err());
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn project_asset_inspection_pages_only_host_authorized_sources_and_refuses_stale_revisions() {
    use aetherflow_headless::document::ProjectItem;
    let mut doc = editor::blank();
    for id in ["visible-source", "approved-source", "private-source"] {
        doc.assets.push(ProjectItem {
            id: id.into(),
            name: id.into(),
            kind: "solid".into(),
            size: [16., 16.],
            color_linear: [1.; 4],
            path: None,
            duration: None,
            shape: None,
            primitive: None,
            path_geometry: None,
        });
    }
    doc.composition_mut().layers[0].source = Some("visible-source".into());
    editor::feature(&mut doc, "project-items.v1");
    let mut session = Session::new(doc).unwrap();
    let before = session.snapshot().document;
    let (composition, layer) = scope(&session);
    let mut grant = Grant::read_only(&session, std::slice::from_ref(&composition)).unwrap();
    grant
        .allow_asset_sources(&session, &["approved-source".into()])
        .unwrap();
    let inspect = |session: &Session, grant: &Grant, cap: &str, args: Value| match invoke(
        session,
        grant,
        &request(session, cap, args),
        &AtomicBool::new(false),
    )
    .unwrap()
    {
        Outcome::Inspected(value) => value,
        _ => panic!("Read-only inspection expected"),
    };
    let first = inspect(&session, &grant, "project.inspect", json!({"limit":1}));
    assert_eq!(first["assetCount"], 2);
    assert_eq!(first["nextAssetOffset"], 1);
    assert_eq!(first["assets"][0]["id"], "visible-source");
    assert_eq!(first["view"], "live");
    let second = inspect(
        &session,
        &grant,
        "project.inspect",
        json!({"offset":1,"limit":1}),
    );
    assert_eq!(second["assets"][0]["id"], "approved-source");
    assert!(second["nextAssetOffset"].is_null());
    let detail = inspect(
        &session,
        &grant,
        "asset.inspect",
        json!({"assetId":"approved-source"}),
    );
    assert_eq!(detail["asset"]["size"], json!([16., 16.]));
    assert!(!first.to_string().contains("private-source"));
    for id in ["private-source", "missing-source"] {
        let error = invoke(
            &session,
            &grant,
            &request(&session, "asset.inspect", json!({"assetId":id})),
            &AtomicBool::new(false),
        )
        .err()
        .unwrap();
        assert_eq!(error.code, "PERMISSION_DENIED");
        assert_eq!(
            error.message,
            "Asset is outside the host-approved readable project view"
        );
    }
    for args in [
        json!({"limit":0}),
        json!({"limit":129}),
        json!({"offset":3}),
    ] {
        assert_eq!(
            invoke(
                &session,
                &grant,
                &request(&session, "project.inspect", args),
                &AtomicBool::new(false)
            )
            .err()
            .unwrap()
            .code,
            "INVALID_ARGUMENTS"
        );
    }
    let empty = Grant::read_only(&session, &[]).unwrap();
    assert_eq!(
        invoke(
            &session,
            &empty,
            &request(&session, "project.inspect", json!({})),
            &AtomicBool::new(false)
        )
        .err()
        .unwrap()
        .code,
        "PERMISSION_DENIED"
    );
    let mut asset_only = Grant::read_only(&session, &[]).unwrap();
    asset_only
        .allow_asset_sources(&session, &["approved-source".into()])
        .unwrap();
    let only = inspect(&session, &asset_only, "project.inspect", json!({}));
    assert_eq!(only["assetCount"], 1);
    assert_eq!(only["assets"][0]["id"], "approved-source");
    let mut restricted = Grant::read_only(&session, std::slice::from_ref(&composition)).unwrap();
    restricted
        .restrict_tools(&["composition.inspect".into()])
        .unwrap();
    assert_eq!(
        invoke(
            &session,
            &restricted,
            &request(&session, "project.inspect", json!({})),
            &AtomicBool::new(false)
        )
        .err()
        .unwrap()
        .code,
        "PERMISSION_DENIED"
    );
    assert_eq!(
        invoke(
            &session,
            &grant,
            &request(&session, "project.inspect", json!({})),
            &AtomicBool::new(true)
        )
        .err()
        .unwrap()
        .code,
        "CANCELLED"
    );
    assert_eq!(session.snapshot().document, before);
    assert!(session.history().actions.is_empty());
    let stale = request(&session, "project.inspect", json!({}));
    session
        .apply(
            session.revision(),
            &[Command::RenameLayer {
                composition,
                layer,
                name: "User edit".into(),
            }],
        )
        .unwrap();
    assert_eq!(
        invoke(&session, &grant, &stale, &AtomicBool::new(false))
            .err()
            .unwrap()
            .code,
        "REVISION_CONFLICT"
    );
}

#[test]
fn oversized_authorized_project_metadata_is_refused_without_editing() {
    use aetherflow_headless::document::ProjectItem;
    let mut doc = editor::blank();
    doc.assets.push(ProjectItem {
        id: "large-metadata".into(),
        name: "x".repeat(70000),
        kind: "solid".into(),
        size: [16., 16.],
        color_linear: [1.; 4],
        path: None,
        duration: None,
        shape: None,
        primitive: None,
        path_geometry: None,
    });
    editor::feature(&mut doc, "project-items.v1");
    let session = Session::new(doc).unwrap();
    let before = session.snapshot().document;
    let mut grant = Grant::read_only(&session, &[]).unwrap();
    grant
        .allow_asset_sources(&session, &["large-metadata".into()])
        .unwrap();
    for (cap, args) in [
        ("project.inspect", json!({})),
        ("asset.inspect", json!({"assetId":"large-metadata"})),
    ] {
        assert_eq!(
            invoke(
                &session,
                &grant,
                &request(&session, cap, args),
                &AtomicBool::new(false)
            )
            .err()
            .unwrap()
            .code,
            "LIMIT_EXCEEDED"
        );
    }
    assert_eq!(session.snapshot().document, before);
    assert!(session.history().actions.is_empty());
}

#[test]
fn authored_layer_context_is_opt_in_bounded_scoped_and_revision_checked() {
    let mut document = editor::blank();
    let composition = &mut document.compositions[0];
    composition.fps = aetherflow_headless::document::Time { num: 24, den: 1 };
    composition.duration = aetherflow_headless::document::Time { num: 4, den: 1 };
    let mut layer = composition.layers[0].clone();
    layer.name = "é".repeat(64);
    composition.layers = (0..20)
        .map(|index| {
            let mut copy = layer.clone();
            copy.id = format!("context-{index}");
            copy
        })
        .collect();
    composition.layer_order = composition
        .layers
        .iter()
        .map(|layer| layer.id.clone())
        .collect();
    let session = Session::new(document).unwrap();
    let comp = session.document().composition().id.clone();
    let grant = Grant::read_only(&session, std::slice::from_ref(&comp)).unwrap();
    let plain = request(
        &session,
        "composition.inspect",
        json!({"compositionId":comp}),
    );
    let Outcome::Inspected(plain) =
        invoke(&session, &grant, &plain, &AtomicBool::new(false)).unwrap()
    else {
        panic!("Expected inspect");
    };
    assert!(plain.get("layerContext").is_none());
    assert_eq!(plain["frameCount"], 96);
    assert_eq!(plain["lastFrameIndex"], 95);
    let call = request(
        &session,
        "composition.inspect",
        json!({"compositionId":comp,"includeLayerContext":true}),
    );
    let Outcome::Inspected(value) =
        invoke(&session, &grant, &call, &AtomicBool::new(false)).unwrap()
    else {
        panic!("Expected inspect");
    };
    let context = &value["layerContext"];
    assert!(serde_json::to_vec(context).unwrap().len() <= 6144);
    let included = context["layers"].as_array().unwrap().len();
    assert!(included > 0 && included <= 16);
    assert_eq!(
        included + context["omittedLayerCount"].as_u64().unwrap() as usize,
        20
    );
    assert_eq!(context["layers"][0]["id"], "context-0");
    assert_eq!(context["layers"][0]["name"], "é".repeat(64));
    let empty = Grant::read_only(&session, &[]).unwrap();
    assert_eq!(
        invoke(&session, &empty, &call, &AtomicBool::new(false))
            .err()
            .unwrap()
            .code,
        "PERMISSION_DENIED"
    );
    let mut stale = call.clone();
    stale.expected_revision += 1;
    assert_eq!(
        invoke(&session, &grant, &stale, &AtomicBool::new(false))
            .err()
            .unwrap()
            .code,
        "REVISION_CONFLICT"
    );
    assert_eq!(session.revision(), 0);
    assert!(!session.can_undo());
}

#[test]
fn composition_and_animation_schemas_keep_time_units_at_the_field_boundary() {
    let registry = capabilities::registry();
    let entries = registry["nativeDispatch"]["capabilities"]
        .as_array()
        .unwrap();
    let update = entries
        .iter()
        .find(|entry| entry["id"] == "composition.update")
        .unwrap();
    let patch = &update["parameters"]["properties"]["patch"]["properties"];
    assert!(patch["duration"]["description"]
        .as_str()
        .unwrap()
        .contains("seconds"));
    assert!(patch["fps"]["description"]
        .as_str()
        .unwrap()
        .contains("frames per second"));
    assert_ne!(
        patch["duration"]["description"],
        patch["fps"]["description"]
    );
    let creative = entries
        .iter()
        .find(|entry| entry["id"] == "creative.edit")
        .unwrap();
    let operations = creative["parameters"]["properties"]["operation"]["oneOf"]
        .as_array()
        .unwrap();
    let track = operations
        .iter()
        .find(|operation| operation["properties"]["kind"]["const"] == "track")
        .unwrap();
    assert!(
        track["properties"]["track"]["properties"]["keys"]["items"]["properties"]["time"]
            ["description"]
            .as_str()
            .unwrap()
            .contains("seconds")
    );
}

#[test]
fn settings_receipts_preserve_actual_latest_scratch_state_and_frame_range() {
    let session = Session::new(editor::blank()).unwrap();
    let comp = session.document().composition().id.clone();
    let original = session.snapshot().document;
    let mut grant = Grant::read_only(&session, std::slice::from_ref(&comp)).unwrap();
    grant.allow_composition_update(&session, &comp).unwrap();
    let call = request(
        &session,
        "composition.update",
        json!({"compositionId":comp,"patch":{"duration":{"num":10,"den":1},"fps":{"num":30,"den":1},"width":1920,"height":1080}}),
    );
    let Outcome::Prepared(proposal) =
        invoke(&session, &grant, &call, &AtomicBool::new(false)).unwrap()
    else {
        panic!("Expected prepared settings");
    };
    let summary = proposal.summary();
    let state = &summary["compositionState"];
    assert_eq!(state["duration"], json!({"num":10,"den":1}));
    assert_eq!(state["frameCount"], 300);
    assert_eq!(state["lastFrameIndex"], 299);
    assert_eq!(state["width"], 1920);
    assert_eq!(state["height"], 1080);
    assert_eq!(state["layerCount"], original.composition().layers.len());
    assert_eq!(session.snapshot().document, original);
    assert_eq!(session.revision(), 0);
}

#[test]
fn native_target_lookup_distinguishes_omitted_inventory_from_absence() {
    let mut doc = editor::blank();
    let c = &mut doc.compositions[0];
    let prototype = c.layers[0].clone();
    c.layers = (0..40)
        .map(|i| {
            let mut layer = prototype.clone();
            layer.id = format!("bounded-{i}");
            layer
        })
        .collect();
    c.layer_order = c.layers.iter().map(|layer| layer.id.clone()).collect();
    let session = Session::new(doc).unwrap();
    let comp = session.document().composition().id.clone();
    let grant = Grant::read_only(&session, std::slice::from_ref(&comp)).unwrap();
    for (id, exists) in [("bounded-39", true), ("actually-missing", false)] {
        let call = request(
            &session,
            "composition.inspect",
            json!({"compositionId":comp,"stateOnly":true,"targetLayerId":id}),
        );
        let Outcome::Inspected(value) =
            invoke(&session, &grant, &call, &AtomicBool::new(false)).unwrap()
        else {
            panic!("Expected native target lookup")
        };
        let state = &value["nativeExecutionState"];
        assert_eq!(state["target"]["exists"], exists);
        assert_eq!(state["inventory"]["complete"], false);
        assert_eq!(state["inventory"]["omittedLayerCount"], 8);
        assert!(!state["inventory"]["ids"]
            .as_array()
            .unwrap()
            .contains(&json!(id)));
        assert_eq!(state["target"]["fingerprint"].as_str().unwrap().len(), 64);
        assert!(serde_json::to_vec(&value).unwrap().len() < 8192);
        let empty = Grant::read_only(&session, &[]).unwrap();
        assert_eq!(
            invoke(&session, &empty, &call, &AtomicBool::new(false))
                .err()
                .unwrap()
                .code,
            "PERMISSION_DENIED"
        );
    }
}
