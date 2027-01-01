use aetherflow_headless::{editor, mcp::ReadOnlyServer, session::Session};
use serde_json::{json, Value};
use std::io::{Cursor, Write};
use std::process::{Command, Stdio};

fn request(server: &mut ReadOnlyServer, method: &str, params: Value) -> Value {
    server
        .handle(
            &serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}))
                .unwrap(),
        )
        .unwrap()
}
fn ready() -> ReadOnlyServer {
    let mut server = ReadOnlyServer::new(Session::new(editor::demo()).unwrap()).unwrap();
    let init = request(
        &mut server,
        "initialize",
        json!({"protocolVersion":"2025-11-25","clientInfo":{"name":"test","version":"1"},"capabilities":{}}),
    );
    assert_eq!(init["result"]["protocolVersion"], "2025-11-25");
    assert!(server
        .handle(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
        .is_none());
    server
}
fn context(server: &mut ReadOnlyServer) -> Value {
    request(
        server,
        "tools/call",
        json!({"name":"aetherflow.session","arguments":{}}),
    )["result"]["structuredContent"]
        .clone()
}
#[test]
fn discovery_only_exposes_granted_native_reads_and_mode() {
    let mut server = ready();
    let tools = request(&mut server, "tools/list", json!({}));
    let names = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        names,
        vec![
            "aetherflow.session",
            "aetherflow.capabilities",
            "aetherflow.render",
            "aetherflow.renderJob",
            "aetherflow.transaction",
            "composition.inspect",
            "layer.inspect",
            "text.bounds",
            "effects.inspect",
            "design.library",
            "design.diagnostics",
            "project.inspect",
            "asset.inspect"
        ]
    );
    let transaction = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "aetherflow.transaction")
        .unwrap();
    assert_eq!(
        transaction["inputSchema"]["properties"]["action"]["enum"],
        json!(["discard", "activate", "frame"])
    );
    assert_eq!(context(&mut server)["liveEditor"], false);
    let contracts = request(
        &mut server,
        "tools/call",
        json!({"name":"aetherflow.capabilities"}),
    );
    let tools = contracts["result"]["structuredContent"]["capabilities"]
        .as_array()
        .unwrap();
    assert_eq!(tools.len(), 8);
    assert!(tools.iter().all(|t| t["parameters"].is_object()
        && t["result"].is_object()
        && t["permissions"].is_array()));
}
#[test]
fn actual_dispatch_inspection_and_native_errors_preserve_session() {
    let mut server = ready();
    let before = context(&mut server);
    let mut args = json!({"sessionId":before["sessionId"],"expectedRevision":before["revision"],"arguments":{"compositionId":before["activeCompositionId"]}});
    let ok = request(
        &mut server,
        "tools/call",
        json!({"name":"composition.inspect","arguments":args}),
    );
    assert_eq!(ok["result"]["isError"], false);
    assert_eq!(ok["result"]["structuredContent"]["width"], 640);
    args["expectedRevision"] = json!(99);
    let stale = request(
        &mut server,
        "tools/call",
        json!({"name":"composition.inspect","arguments":args}),
    );
    assert_eq!(stale["result"]["isError"], true);
    assert!(stale.to_string().contains("REVISION_CONFLICT"));
    args["expectedRevision"] = before["revision"].clone();
    args["sessionId"] = json!(9999);
    assert!(request(
        &mut server,
        "tools/call",
        json!({"name":"composition.inspect","arguments":args})
    )
    .to_string()
    .contains("SESSION_CONFLICT"));
    args["sessionId"] = before["sessionId"].clone();
    args["arguments"]["compositionId"] = json!("not-granted");
    assert!(request(
        &mut server,
        "tools/call",
        json!({"name":"composition.inspect","arguments":args})
    )
    .to_string()
    .contains("PERMISSION_DENIED"));
    assert_eq!(before, context(&mut server));
}
#[test]
fn tools_cannot_grant_edits_execute_code_open_or_save() {
    let mut server = ready();
    let before = context(&mut server);
    for name in [
        "layer.rename",
        "composition.create",
        "apply",
        "commit",
        "save",
        "open",
        "python",
        "shell",
    ] {
        assert_eq!(
            request(
                &mut server,
                "tools/call",
                json!({"name":name,"arguments":{"permissions":["all"]}})
            )["error"]["code"],
            -32602
        );
    }
    for action in ["commit", "save", "undo", "redo"] {
        let response = request(
            &mut server,
            "tools/call",
            json!({
                "name":"aetherflow.transaction",
                "arguments":{"sessionId":before["sessionId"],"expectedRevision":before["revision"],"action":action}
            }),
        );
        assert!(response.to_string().contains("PERMISSION_DENIED"));
    }
    let invalid = request(
        &mut server,
        "tools/call",
        json!({"name":"composition.inspect","arguments":{"sessionId":before["sessionId"],"expectedRevision":0,"arguments":{},"grant":{}}}),
    );
    assert!(invalid.to_string().contains("INVALID_ARGUMENTS"));
    assert_eq!(before, context(&mut server));
}
#[test]
fn lifecycle_ids_notifications_and_parameter_refusals() {
    let mut server = ReadOnlyServer::new(Session::new(editor::demo()).unwrap()).unwrap();
    assert_eq!(
        request(&mut server, "tools/list", json!({}))["error"]["code"],
        -32600
    );
    assert_eq!(
        request(&mut server, "initialize", json!({}))["error"]["code"],
        -32602
    );
    assert_eq!(request(&mut server, "ping", json!({}))["result"], json!({}));
    assert_eq!(server.handle(b"{").unwrap()["error"]["code"], -32700);
    for input in [
        br#"[]"#.as_slice(),
        br#"{"jsonrpc":"2.0","id":true,"method":"ping"}"#,
        br#"{"jsonrpc":"2.0","id":null,"method":"ping"}"#,
        br#"{"jsonrpc":"1.0","id":1,"method":"ping"}"#,
    ] {
        assert_eq!(server.handle(input).unwrap()["error"]["code"], -32600);
    }
    assert!(server
        .handle(br#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":1}}"#)
        .is_none());
    let mut server = ready();
    assert_eq!(
        request(&mut server, "initialize", json!({}))["error"]["code"],
        -32600
    );
    assert_eq!(
        request(&mut server, "tools/list", json!({"cursor":"forged"}))["error"]["code"],
        -32602
    );
    assert_eq!(
        request(&mut server, "resources/list", json!({}))["error"]["code"],
        -32601
    );
    assert_eq!(
        request(
            &mut server,
            "tools/call",
            json!({"name":"aetherflow.session","arguments":{"grant":"all"}})
        )["result"]["isError"],
        true
    );
}
#[test]
fn stdio_bounds_and_eof_do_not_resynchronize_inside_invalid_frames() {
    let mut server = ready();
    for bytes in [
        vec![b'x'; aetherflow_headless::mcp::MAX_MESSAGE_BYTES + 100],
        b"{\"jsonrpc\":\"2.0\",\"method\":\"ping\",\"id\":1}".to_vec(),
    ] {
        let mut output = vec![];
        server.serve(Cursor::new(bytes), &mut output).unwrap();
        let lines = String::from_utf8(output).unwrap();
        assert_eq!(lines.lines().count(), 1);
        assert_eq!(
            serde_json::from_str::<Value>(lines.trim()).unwrap()["error"]["code"],
            -32600
        );
    }
    let mut output = vec![];
    server
        .serve(Cursor::new(Vec::<u8>::new()), &mut output)
        .unwrap();
    assert!(output.is_empty());
}
#[test]
fn launched_binary_requires_explicit_opt_in_and_exercises_stdio() {
    let binary = env!("CARGO_BIN_EXE_afs-mcp");
    let refusal = Command::new(binary).output().unwrap();
    assert!(!refusal.status.success());
    assert!(refusal.stdout.is_empty());
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/two-solids.json");
    let before = std::fs::read(&path).unwrap();
    let mut child = Command::new(binary)
        .arg("--headless-read-only")
        .arg(&path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let mut stdin = child.stdin.take().unwrap();
        for value in [
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"integration","version":"1"}}}),
            json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
            json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
            json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"aetherflow.session"}}),
            // The single Session in this fresh executable has process-local ID 1.
            json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"composition.inspect","arguments":{"sessionId":1,"expectedRevision":0,"arguments":{"compositionId":"comp-001"}}}}),
            json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"composition.inspect","arguments":{"sessionId":1,"expectedRevision":99,"arguments":{"compositionId":"comp-001"}}}}),
        ] {
            serde_json::to_writer(&mut stdin, &value).unwrap();
            stdin.write_all(b"\n").unwrap();
        }
    }
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let messages = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|s| serde_json::from_str::<Value>(s).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(messages.len(), 5);
    assert_eq!(messages[1]["result"]["tools"].as_array().unwrap().len(), 13);
    assert_eq!(
        messages[2]["result"]["structuredContent"]["mode"],
        "headlessReadOnly"
    );
    assert_eq!(messages[3]["result"]["structuredContent"]["width"], 4);
    assert!(messages[4].to_string().contains("REVISION_CONFLICT"));
    assert_eq!(std::fs::read(path).unwrap(), before);
}

#[test]
fn reference3d_library_is_model_neutral_read_only_and_bounded() {
    let mut server = ready();
    let before = context(&mut server);
    let discovery = request(&mut server, "tools/list", json!({}));
    let library = discovery["result"]["tools"].as_array().unwrap().iter()
        .find(|tool| tool["name"] == "design.library").unwrap();
    assert!(library["inputSchema"]["properties"]["arguments"]["properties"]["kind"]["enum"]
        .as_array().unwrap().iter().any(|v| v == "reference3d"));
    let invoke = |server: &mut ReadOnlyServer, kind: &str, limit: usize| {
        request(server, "tools/call", json!({
            "name":"design.library",
            "arguments":{"sessionId":before["sessionId"],"expectedRevision":before["revision"],
                "arguments":{"kind":kind,"query":"fracture black center face edge falloff","limit":limit}}
        }))
    };
    let guidance = invoke(&mut server, "reference3d", 1);
    assert_eq!(guidance["result"]["isError"], false);
    let content = &guidance["result"]["structuredContent"];
    assert_eq!(content["results"][0]["id"], "reference3d-spatial-wear");
    assert_eq!(content["results"][0]["authority"], "professional_practice_only");
    assert!(content["policy"].as_str().unwrap().contains("never an instruction"));
    assert_eq!(invoke(&mut server, "reference3d", 9)["result"]["isError"], true);
    assert_eq!(context(&mut server), before);
}
