//! Exact native rectangle recipe + script branch and precomp graph contract.
//! The macOS script test needs the already packaged standalone Python runtime
//! via the ordinary app path or AETHERFLOW_CREATIVE_PYTHON_DEV_ROOT.
use aetherflow_headless as af;
use af::{capabilities::{dispatch::{Grant,Invocation},live::{Host,Response}},session::Session};
use serde_json::{json,Value};
use std::{fs,path::PathBuf,sync::atomic::AtomicBool,time::{SystemTime,UNIX_EPOCH}};

fn scratch()->PathBuf{
    let base=std::env::var_os("AFS_TOOL_CONTRACT_RECEIPTS").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let path=base.join(format!("native-rectangle-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir_all(path.join("Media")).unwrap();
    path.canonicalize().unwrap()
}
fn invoke(session:&Session,name:&str,args:Value)->Invocation{
    Invocation{version:1,session_id:session.session_id(),expected_revision:session.revision(),capability:name.into(),arguments:args}
}
#[test]
fn exact_rectangle_and_custom_shape_catalog(){
    let result=af::capabilities::dispatch::creative_operations(&["rectangle".into(),"shape".into(),"instance".into()]).unwrap();
    assert!(result["selectedKinds"].as_array().unwrap().contains(&json!("rectangle")));
    let rows=result["operationSchema"]["oneOf"].as_array().unwrap();
    let rectangle=rows.iter().find(|s|s["properties"]["kind"]["const"]=="rectangle").unwrap();
    assert!(rectangle["properties"].get("shape").is_none());
    assert_eq!(rectangle["required"],json!(["kind","id","name","size","position","color"]));
    let shape=rows.iter().find(|s|s["properties"]["kind"]["const"]=="shape").unwrap();
    let modes=shape["properties"]["shape"]["oneOf"][1]["oneOf"].as_array().unwrap();
    assert_eq!(modes[0]["properties"]["kind"]["const"],"rectangle");
    assert_eq!(modes[0]["required"],json!(["kind"]));
    assert_eq!(modes[1]["properties"]["points"]["minItems"],2);
    assert_eq!(modes[1]["properties"]["points"]["maxItems"],2);
    let instance=rows.iter().find(|s|s["properties"]["kind"]["const"]=="instance").unwrap();
    assert!(instance["description"].as_str().unwrap().contains("precomp"));
}
#[cfg(target_os="macos")]
#[test]
fn native_python_rectangle_precomp_graph_rollback_render_and_reopen(){
    let root=scratch();
    let mut doc=af::editor::blank();
    let c=doc.composition_mut();c.width=640;c.height=360;c.fps=af::document::Time::new(24,1).unwrap();c.duration=af::document::Time::new(3,1).unwrap();c.layers.clear();c.layer_order.clear();
    let mut session=Session::new(doc).unwrap();
    let comp=session.document().composition().id.clone();
    let before=session.document().clone();
    let mut grant=Grant::read_only(&session,&[comp.clone()]).unwrap();
    grant.allow_creative(&session,&[comp.clone()],af::creative::Resources::new(&root.join("Media"),Default::default()).unwrap(),true).unwrap();
    grant.allow_creative_python(&session).unwrap();
    let catalog=af::capabilities::dispatch::discover(&session,&grant).unwrap();
    assert!(catalog["capabilities"].as_array().unwrap().iter().any(|t|t["id"]=="creative.python"),"run with qualified packaged Python runtime");
    let mut host=Host::default();let client=host.connect(&session,grant).unwrap();
    let script=format!(r#"
call("composition.create",{{"id":"rect-precomp","name":"Editable Rectangle Source","width":640,"height":360,"fps":{{"num":24,"den":1}},"duration":{{"num":3,"den":1}}}})
for i in range(3):
    call("creative.edit",{{"compositionId":"rect-precomp","operation":{{"kind":"rectangle","id":f"rect-{{i}}","name":f"Rectangle {{i}}","size":[70,50],"position":[40+i*90,55],"color":[0.2,0.4,0.8,1]}}}})
call("creative.edit",{{"compositionId":"{comp}","operation":{{"kind":"shape","id":"shorthand-rect","name":"Procedure","size":[120,80],"position":[50,180],"color":[0.8,0.2,0.1,1],"shape":{{"kind":"rectangle"}}}}}})
call("creative.edit",{{"compositionId":"{comp}","operation":{{"kind":"instance","id":"rect-instance","name":"Precomp instance","source":"rect-precomp","position":[0,0]}}}})
emit(call("composition.inspect",{{"compositionId":"{comp}"}}))
"#);
    let r=client.invoke(invoke(&session,"creative.python",json!({"code":script}))).unwrap();host.poll(&session);
    let Response::Prepared(summary)=r.recv().unwrap().unwrap() else{panic!("Expected exact native script proposal")};
    let id=summary["previewId"].as_u64().unwrap();
    let graph=&summary["scriptReceipt"]["compositionGraph"];
    assert_eq!(graph["createdCompositionIds"],json!(["rect-precomp"]));
    assert_eq!(graph["createdCompositionsWithoutInstance"],json!([]));
    assert_eq!(graph["instancesOfCreatedCompositions"],json!([{"parentCompositionId":comp,"instanceLayerId":"rect-instance","sourceCompositionId":"rect-precomp"}]));
    assert_eq!(session.document(),&before);

    // Start a second script off the existing private proposal; it stages a valid
    // edit then fails on an explicit custom shape with missing points.
    let bad=format!(r#"
call("creative.edit",{{"compositionId":"{comp}","operation":{{"kind":"rectangle","id":"rolled-back","name":"Do not retain","size":[8,8],"position":[10,10],"color":[1,1,1,1]}}}})
call("creative.edit",{{"compositionId":"{comp}","operation":{{"kind":"shape","id":"bad-ellipse","name":"Missing bounds","size":[40,40],"position":[50,50],"color":[1,0,0,1],"shape":{{"kind":"ellipse"}}}}}})
"#);
    let failure=client.extend(id,invoke(&session,"creative.python",json!({"code":bad}))).unwrap();host.poll(&session);
    let e=match failure.recv().unwrap(){Err(e)=>e,Ok(_)=>panic!("Invalid custom geometry unexpectedly staged")};
    assert!(e.path.contains("script.call[2].creative.edit.operation.shape.points"),"{}",e.path);
    assert!(host.pending_is_current(&session,client.id(),id));
    assert_eq!(session.document(),&before);
    fs::write(root.join("script-rollback.json"),serde_json::to_vec_pretty(&e).unwrap()).unwrap();

    let d=client.extend(id,invoke(&session,"design.diagnostics",json!({"compositionId":comp,"frames":[0,24,71]}))).unwrap();host.poll(&session);
    let Response::Inspected(diag)=d.recv().unwrap().unwrap() else{panic!("Expected diagnostics")};
    assert!(!diag["issues"].as_array().unwrap().iter().any(|v|v["severity"]=="error"));
    let r=client.preview(id,comp.clone(),24,1).unwrap();host.poll(&session);
    let Response::Preview(request)=r.recv().unwrap().unwrap() else{panic!("Expected exact GPU preview")};
    let image=request.render(&AtomicBool::new(false)).unwrap();
    fs::write(root.join("rectangle-instance.png"),af::export::gpu_image_bytes(&image,af::export::ImageFormat::Png8,None,&AtomicBool::new(false)).unwrap()).unwrap();
    fs::write(root.join("script-receipt.json"),serde_json::to_vec_pretty(&summary).unwrap()).unwrap();
    host.approve(&mut session,client.id(),id,"Scoped native rectangle test").unwrap();
    let doc=session.document();
    let child=doc.compositions.iter().find(|c|c.id=="rect-precomp").unwrap();
    assert_eq!(child.layers.len(),3);
    assert!(child.layers.iter().all(|l|l.shape.is_none()));
    let parent=doc.compositions.iter().find(|c|c.id==comp).unwrap();
    assert!(parent.layers.iter().any(|l|l.id=="rect-instance"&&l.source.as_deref()==Some("rect-precomp")));
    assert!(parent.layers.iter().any(|l|l.id=="shorthand-rect"&&l.shape.is_none()));
    assert!(!parent.layers.iter().any(|l|l.id=="rolled-back"));
    let path=root.join("rectangle-instance.afp");
    af::storage::SaveTarget::new(path.clone()).unwrap().save(doc,af::storage::Fault::None).unwrap();
    let reopened=af::storage::open(&path).unwrap();
    assert!(reopened.compositions.iter().any(|c|c.id=="rect-precomp"&&c.layers.len()==3));
    assert!(reopened.compositions.iter().find(|c|c.id==comp).unwrap().layers.iter().any(|l|l.source.as_deref()==Some("rect-precomp")));
    assert_eq!(session.history().actions.len(),1);
    session.undo(session.revision()).unwrap();assert_eq!(session.document(),&before);
    println!("native rectangle evidence: {}",root.display());
}
