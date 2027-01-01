use aetherflow_headless as af;
use af::{creative::workflow::{self,Edit},workflows as wf,editor,session::{Session,Command},document::Time};
use serde_json::json;
fn init(){let p=std::path::PathBuf::from(std::env::var_os("AF_TEST_STOCK_EFFECTS").expect("exact stock fixture"));af::plugin_api::configure_external_effects(p,["com.aetherflow.builtin.voronoi-noise","com.aetherflow.builtin.fractal-noise"].into_iter().map(str::to_owned).collect()).unwrap();}
fn fixture()->af::document::Document{
 let mut d=editor::blank();d.composition_mut().width=192;d.composition_mut().height=144;
 let mut tex=editor::blank().compositions.remove(0);tex.id="texture-live".into();tex.name="Live layered texture".into();tex.width=64;tex.height=64;tex.layers.clear();tex.layer_order.clear();
 let mut base=af::creative::solid("texture-grain".into(),"Editable grain".into(),[64.,64.],[0.,0.],[0.4,0.4,0.4,1.],None);let mut grain=af::effects::new_effect("com.aetherflow.builtin.fractal-noise");grain.params.insert("seed".into(),17.);base.effects.push(grain);
 let mut cracks=af::creative::solid("texture-cracks".into(),"Editable cells".into(),[64.,64.],[0.,0.],[0.5,0.5,0.5,1.],None);let mut vor=af::effects::new_effect("com.aetherflow.builtin.voronoi-noise");vor.params.insert("scale".into(),16.);vor.params.insert("seed".into(),9.);cracks.effects.push(vor);cracks.blend="multiply".into();
 tex.layer_order=vec![base.id.clone(),cracks.id.clone()];tex.layers=vec![base,cracks];d.compositions.push(tex);for f in ["color-effects.v1","image-effects.v1","transform-2d.v1","blend-mattes.v1","composition-instances.v1",wf::FRACTAL_MATERIAL_FEATURE]{editor::feature(&mut d,f);}d.validate().unwrap();d
}
fn edit(v:serde_json::Value)->Edit{serde_json::from_value(v).unwrap()}
fn graph()->Edit{edit(json!({"workflowId":"live-texture","createName":"Native live texture material","resolution":[64,64],"actions":[
 {"action":"addNode","nodeKind":"primitive_source","nodeId":"cube","position":[0,0]},
 {"action":"addNode","nodeKind":"composition","nodeId":"precomp","position":[0,100]},
 {"action":"bindComposition","nodeId":"precomp","compositionId":"texture-live"},
 {"action":"addNode","nodeKind":"texture_maps","nodeId":"maps","position":[120,100]},
 {"action":"connect","fromNode":"precomp","fromPort":"Layer","toNode":"maps","toInput":"Image"},
 {"action":"addNode","nodeKind":"material","nodeId":"mat","position":[240,100]},
 {"action":"connect","fromNode":"precomp","fromPort":"Layer","toNode":"mat","toInput":"Image"},
 {"action":"connect","fromNode":"maps","fromPort":"Normal","toNode":"mat","toInput":"Normal"},
 {"action":"connect","fromNode":"maps","fromPort":"Roughness","toNode":"mat","toInput":"Roughness"},
 {"action":"connect","fromNode":"maps","fromPort":"Height","toNode":"mat","toInput":"Displacement Map"},
 {"action":"addNode","nodeKind":"set_material","nodeId":"set","position":[250,0]},
 {"action":"connect","fromNode":"cube","fromPort":"Geometry","toNode":"set","toInput":"Geometry"},
 {"action":"connect","fromNode":"mat","fromPort":"Material","toNode":"set","toInput":"Material"},
 {"action":"addNode","nodeKind":"geometry_output","nodeId":"out","position":[400,0]},
 {"action":"connect","fromNode":"set","fromPort":"Geometry","toNode":"out","toInput":"Geometry"},
 {"action":"createOutput","nodeId":"out"}
 ]}))}
#[test]
fn exact_native_scoped_precomp_binding_no_bake_and_single_undo(){
 init();let d=fixture();let comp=d.composition().id.clone();let g=graph();assert!(workflow::check_scope(&d,&comp,&g,&|_|false).is_err());workflow::check_scope(&d,&comp,&g,&|id|id=="texture-live").unwrap();let mut s=Session::new(d.clone()).unwrap();s.apply(s.revision(),&[Command::CreativeWorkflowEdit{composition:comp.clone(),edit:Box::new(g)}]).unwrap();let after=s.document().clone();let owner=af::live_geometry_output::owner(&after,"live-texture","out").unwrap();
 let old_tex=d.compositions.iter().find(|c|c.id=="texture-live").unwrap();assert_eq!(after.compositions.iter().find(|c|c.id=="texture-live").unwrap(),old_tex);assert_eq!(after.compositions.len(),d.compositions.len());assert!(after.assets.iter().all(|a|a.path.is_none()));let native=wf::read(&after).unwrap();let w=native.workflows.iter().find(|w|w.id=="live-texture").unwrap();assert_eq!(w.nodes.iter().find(|n|n.id=="precomp").unwrap().item.as_deref(),Some("texture-live"));
 let mat=af::lighting::surface(&after,&owner.layer).unwrap();assert_eq!(mat.maps.workflow.keys().cloned().collect::<Vec<_>>(),vec!["Height","Image","Normal","Roughness"]);assert_eq!(workflow::inspect(&after,&comp,&|_|false).unwrap().as_array().unwrap().len(),0);assert_eq!(workflow::inspect(&after,&comp,&|id|id=="texture-live").unwrap().as_array().unwrap().len(),1);
 let wrong=edit(json!({"workflowId":"live-texture","actions":[{"action":"connect","fromNode":"precomp","fromPort":"Layer","toNode":"mat","toInput":"Normal"}]}));assert!(workflow::apply(&after,&comp,&wrong).is_err());
 let self_cycle=edit(json!({"workflowId":"live-texture","actions":[{"action":"bindComposition","nodeId":"precomp","compositionId":comp}]}));assert!(workflow::check_scope(&after,&comp,&self_cycle,&|_|true).is_err());
 assert_eq!(af::document::Document::parse(&after.serialize().unwrap()).unwrap(),after);s.undo(s.revision()).unwrap();assert_eq!(s.document(),&d);s.redo(s.revision()).unwrap();assert_eq!(s.document(),&after);
}
#[test]
#[ignore="exclusive native Metal render and role proof"]
fn actual_live_texture_precomp_gpu_independent_roles_and_source_edit_changes_native_material(){
 init();let d=fixture();let comp=d.composition().id.clone();let mut s=Session::new(d.clone()).unwrap();s.apply(s.revision(),&[Command::CreativeWorkflowEdit{composition:comp.clone(),edit:Box::new(graph())}]).unwrap();let before=s.document().clone();let time=Time::new(0,1).unwrap();let render=|d:&af::document::Document|af::render::at_time_gpu_preview_cancelable(d,time,1,&||false).unwrap().readback_image().unwrap().pixels;
 let book=wf::read(&before).unwrap();let w=book.workflows.iter().find(|w|w.id=="live-texture").unwrap();for (node,port,role) in [("precomp","Image",af::render::ImageRole::Color),("maps","Height",af::render::ImageRole::Height),("maps","Roughness",af::render::ImageRole::Roughness),("maps","Normal",af::render::ImageRole::Normal)]{let f=wf::evaluate_image_branch_gpu_cancelable(&before,w,node,port,time,&||false).unwrap();assert_eq!(f.role(),role);assert_eq!([f.width(),f.height()],[64,64]);}
 let base=render(&before);assert_eq!(base,render(&before));let mut changed=before.clone();let tex=changed.compositions.iter_mut().find(|c|c.id=="texture-live").unwrap();tex.layers[0].effects[0].params.insert("seed".into(),39.);changed.validate().unwrap();let after=render(&changed);assert_ne!(after,base);assert_eq!(after,render(&changed));assert_eq!(wf::read(&changed).unwrap(),book);assert_eq!(af::live_geometry_output::owner(&changed,"live-texture","out"),af::live_geometry_output::owner(&before,"live-texture","out"));assert_eq!(base,render(&before));
}
#[test]
fn actual_server_nested_composition_read_scope_and_cycle_refusal(){
 use af::{capabilities::dispatch::Grant,mcp::Server,creative};
 use serde_json::Value;
 let mut d=fixture();init();
 let mut nested=editor::blank().compositions.remove(0);nested.id="nested-texture".into();nested.name="Nested editable texture".into();nested.width=64;nested.height=64;nested.layers=vec![creative::solid("nested-base".into(),"Nested grain".into(),[64.,64.],[0.,0.],[0.2,0.2,0.2,1.],None)];nested.layer_order=vec!["nested-base".into()];
 let comp=d.composition().id.clone();let mut instance=creative::solid("nested-instance".into(),"Nested texture".into(),[64.,64.],[0.,0.],[1.;4],None);instance.source=Some(nested.id.clone());let tex=d.compositions.iter_mut().find(|c|c.id=="texture-live").unwrap();tex.layer_order.push(instance.id.clone());tex.layers.push(instance);d.compositions.push(nested);
 for f in ["project-items.v1","composition-instances.v1","transform-2d.v1","blend-mattes.v1"]{editor::feature(&mut d,f);}
 d.validate().unwrap();
 let root=std::env::temp_dir().canonicalize().unwrap();
 let rpc=|s:&mut Server,method:&str,params:Value|->Value{s.handle(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":method,"params":params})).unwrap()).unwrap()["result"].clone()};
 for (scope,allowed) in [(vec![comp.clone()],false),(vec![comp.clone(),"texture-live".into()],false),(vec![comp.clone(),"texture-live".into(),"nested-texture".into()],true)]{
 let session=Session::new(d.clone()).unwrap();let mut grant=Grant::read_only(&session,&scope).unwrap();grant.allow_creative(&session,&[comp.clone()],creative::Resources::new(&root,Default::default()).unwrap(),false).unwrap();
 let mut s=Server::with_grant(session,grant,"r78Nested").unwrap();rpc(&mut s,"initialize",json!({"protocolVersion":"2025-11-25","clientInfo":{"name":"native nested","version":"1"},"capabilities":{}}));assert!(s.handle(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());let ctx=rpc(&mut s,"tools/call",json!({"name":"aetherflow.session","arguments":{}}));let sid=ctx["structuredContent"]["sessionId"].as_u64().unwrap();
 let v=rpc(&mut s,"tools/call",json!({"name":"creative.edit","arguments":{"sessionId":sid,"expectedRevision":0,"arguments":{"compositionId":comp,"operation":{"kind":"workflowEdit","edit":graph()}}}}));assert_eq!(v["isError"],!allowed,"{v}");
 }
 let mut cycle=d.clone();let mut l=creative::solid("cycle-instance".into(),"Forbidden cycle".into(),[64.,64.],[0.,0.],[1.;4],None);l.source=Some(comp.clone());let c=cycle.compositions.iter_mut().find(|c|c.id=="nested-texture").unwrap();c.layer_order.push(l.id.clone());c.layers.push(l);assert!(workflow::check_scope(&cycle,&comp,&graph(),&|_|true).is_err());
}
