use aetherflow_headless as af;
use af::{creative::workflow::{self,Edit},workflows as wf,editor,session::{Session,Command}};
use serde_json::json;
use std::{path::PathBuf,collections::BTreeSet};
fn init(){let p=PathBuf::from(std::env::var_os("AF_TEST_STOCK_EFFECTS").unwrap());let ids=["com.aetherflow.builtin.voronoi-noise","com.aetherflow.builtin.turbulence-noise","com.aetherflow.builtin.gradient","studio.aetherflow.levels"].into_iter().map(str::to_owned).collect::<BTreeSet<_>>();af::plugin_api::configure_external_effects(p,ids).unwrap();}
fn edit(value:serde_json::Value)->Edit{serde_json::from_value(value).unwrap()}
fn graph()->Edit{edit(json!({"workflowId":"shader-proof","createName":"Editable Native Stone Shader","resolution":[128,128],"actions":[
 {"action":"addNode","nodeKind":"primitive_source","nodeId":"cube","position":[0,0]},
 {"action":"configure","nodeId":"cube","primitive":{"kind":"cube","dimensions":[80,80,80],"segments":32,"color":[0.2,0.2,0.2]}},
 {"action":"addNode","nodeKind":"effect:com.aetherflow.builtin.voronoi-noise","nodeId":"cracks","position":[0,100]},
 {"action":"configure","nodeId":"cracks","effectParameters":{"scale":30,"mode":1,"seed":17,"edge_width":1.7,"edge_warp":3,"edge_raggedness":0.4,"speed":0}},
 {"action":"addNode","nodeKind":"effect:com.aetherflow.builtin.turbulence-noise","nodeId":"grain","position":[0,200]},
 {"action":"configure","nodeId":"grain","effectParameters":{"scale":12,"seed":33,"octaves":4,"speed":0}},
 {"action":"addNode","nodeKind":"composite","nodeId":"mix","position":[200,100]},
 {"action":"configure","nodeId":"mix","mode":"multiply"},
 {"action":"connect","fromNode":"cracks","fromPort":"Image","toNode":"mix","toInput":"Image","toInputIndex":0},
 {"action":"connect","fromNode":"grain","fromPort":"Image","toNode":"mix","toInput":"Image","toInputIndex":1},
 {"action":"addNode","nodeKind":"texture_maps","nodeId":"maps","position":[200,200]},
 {"action":"configure","nodeId":"maps","textureMaps":{"normalStrength":1.6,"roughness":0.7,"variation":0.2,"height":0.4,"metallic":0,"occlusion":0.4,"invert":false}},
 {"action":"connect","fromNode":"cracks","fromPort":"Image","toNode":"maps","toInput":"Image"},
 {"action":"addNode","nodeKind":"material","nodeId":"stone","position":[420,100]},
 {"action":"configure","nodeId":"stone","material":{"color":[0.25,0.25,0.25],"metallic":0,"roughness":0.7,"projection":"triplanar","displacement":0.003}},
 {"action":"connect","fromNode":"mix","fromPort":"Image","toNode":"stone","toInput":"Image"},
 {"action":"connect","fromNode":"maps","fromPort":"Normal","toNode":"stone","toInput":"Normal"},
 {"action":"connect","fromNode":"maps","fromPort":"Roughness","toNode":"stone","toInput":"Roughness"},
 {"action":"connect","fromNode":"maps","fromPort":"Height","toNode":"stone","toInput":"Height"},
 {"action":"addNode","nodeKind":"set_material","nodeId":"set","position":[650,0]},
 {"action":"connect","fromNode":"cube","fromPort":"Geometry","toNode":"set","toInput":"Geometry"},
 {"action":"connect","fromNode":"stone","fromPort":"Material","toNode":"set","toInput":"Material"},
 {"action":"addNode","nodeKind":"geometry_output","nodeId":"out","position":[850,0]},
 {"action":"connect","fromNode":"set","fromPort":"Geometry","toNode":"out","toInput":"Geometry"},
 {"action":"createOutput","nodeId":"out"}
]}))}
fn material_scale_fixture()->(Session,String){
 init();let mut d=editor::blank();d.composition_mut().width=320;d.composition_mut().height=240;let c=d.composition().id.clone();let mut s=Session::new(d).unwrap();s.apply(0,&[Command::CreativeWorkflowEdit{composition:c.clone(),edit:Box::new(graph())}]).unwrap();(s,c)
}
fn set_scale(x:f64,y:f64)->Edit{edit(json!({"workflowId":"shader-proof","actions":[{"action":"configureMaterialProjectionScale","nodeId":"stone","scale":[x,y]}]}))}
#[test]
fn native_projection_scale_scoped_same_provider_all_roles_one_undo_reopen(){
 let(mut s,c)=material_scale_fixture();let before=s.document().clone();let owner=af::live_geometry_output::owner(&before,"shader-proof","out").unwrap();
 let mut expected=af::lighting::surface(&before,&owner.layer).unwrap().clone();expected.mapping.scale=[2.,3.];
 let e=set_scale(2.,3.);workflow::check_scope(&before,&c,&e,&|_|false).unwrap();s.apply(s.revision(),&[Command::CreativeWorkflowEdit{composition:c.clone(),edit:Box::new(e)}]).unwrap();
 let after=s.document().clone();assert_eq!(af::live_geometry_output::owner(&after,"shader-proof","out"),Some(owner.clone()));assert_eq!(af::lighting::surface(&after,&owner.layer).unwrap(),expected);assert_eq!(af::document::Document::parse(&after.serialize().unwrap()).unwrap(),after);
 assert!(workflow::apply(&after,&c,&set_scale(65.,1.)).is_err());s.undo(s.revision()).unwrap();assert_eq!(s.document(),&before);
 let schema=workflow::operation_schema();assert!(schema.to_string().contains("configureMaterialProjectionScale"));assert!(schema.to_string().contains("projectionScale"));
}
#[test]
#[ignore="exclusive actual Metal"]
fn native_projected_scale_actual_mapped_height_and_normal_gpu(){
 let(mut s,c)=material_scale_fixture();let before=s.document().clone();let owner=af::live_geometry_output::owner(&before,"shader-proof","out").unwrap();
 let t=af::document::Time::new(0,1).unwrap();let draw=|d:&af::document::Document|{af::gpu_scene::take_used();let p=af::profile_capture::begin();let im=af::render::at_time_gpu_preview_cancelable(d,t,1,&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());assert!(p.finish_report().counters.iter().any(|c|c.label=="3D closed relief authored faces"&&c.sum>0));im.pixels};
 let a=draw(&before);s.apply(s.revision(),&[Command::CreativeWorkflowEdit{composition:c,edit:Box::new(set_scale(2.,3.))}]).unwrap();let b=draw(s.document());let changed=a.iter().zip(&b).filter(|(a,b)|a.iter().zip(b.iter()).any(|(x,y)|(x-y).abs()>0.005)).count();assert!(changed>30,"actual projected scale changed {changed} pixels");assert!(draw(s.document())==b);assert_eq!(af::live_geometry_output::owner(s.document(),"shader-proof","out"),Some(owner));s.undo(s.revision()).unwrap();assert!(draw(s.document())==a);
}
