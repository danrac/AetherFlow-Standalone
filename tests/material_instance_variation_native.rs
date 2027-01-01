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
fn fixture()->(af::document::Document,String,String,String){
 init();let mut d=editor::blank();d.composition_mut().width=320;d.composition_mut().height=240;let c=d.composition().id.clone();let mut session=Session::new(d).unwrap();session.apply(0,&[Command::CreativeWorkflowEdit{composition:c,edit:Box::new(graph())}]).unwrap();let d=session.document().clone();
 let first=af::live_geometry_output::owner(&d,"shader-proof","out").unwrap().layer;let master=d.composition().layers.iter().find(|l|l.id==first).unwrap().material.clone().unwrap();
 let (d,second)=af::primitives::add(&d,"cube").unwrap();let d=af::text3d::materials::assign(&d,&[second.clone()],None,&master).unwrap();
 (d,first,second,master)
}
fn variation(master:&str,seed:f64)->af::material_instance_variation::Variation{
 af::material_instance_variation::Variation{master:master.into(),projection_scale:Some([2.,3.]),parameters:std::collections::BTreeMap::from([("cracks".into(),std::collections::BTreeMap::from([("seed".into(),seed),("edge_width".into(),2.1)]))])}
}
#[test]
fn actual_native_per_owner_material_variation_master_immutable_seed_scale_wear_undo(){
 let(d,first,second,master)=fixture();let before=af::text3d::materials::get(&d,&master).unwrap();let book=wf::read(&d).unwrap();let original=af::lighting::surface(&d,&first).unwrap();
 let mut session=Session::new(d.clone()).unwrap();session.apply(0,&[Command::MaterialInstanceVariation{layer:second.clone(),value:Some(variation(&master,93.))}]).unwrap();let changed=session.document().clone();
 assert_eq!(af::text3d::materials::get(&changed,&master),Some(before));assert_eq!(wf::read(&changed).unwrap(),book);assert_eq!(af::lighting::surface(&changed,&first).unwrap(),original);
 let varied=af::lighting::surface(&changed,&second).unwrap();assert_eq!(varied.mapping.scale,[2.,3.]);assert!(varied.maps.workflow.values().all(|r|af::material_instance_variation::is_reference(r)));assert_eq!(varied.maps.displacement,original.maps.displacement);
 assert!(af::material_instance_variation::controls(&changed,&second,&master).unwrap().1.iter().any(|p|p.node=="cracks"&&p.parameter=="seed"));assert!(af::material_instance_variation::set(&changed,&second,Some(variation(&master,-1.))).is_err());
 assert!(af::material_instance_variation::set(&changed,"foreign-layer",Some(variation(&master,2.))).is_err());assert_eq!(af::document::Document::parse(&changed.serialize().unwrap()).unwrap(),changed);
 session.undo(session.revision()).unwrap();assert_eq!(session.document(),&d);session.redo(session.revision()).unwrap();assert_eq!(session.document(),&changed);
 session.apply(session.revision(),&[Command::MaterialInstanceVariation{layer:second,value:None}]).unwrap();assert!(session.document().extensions.get(af::material_instance_variation::EXT).is_none());
}
#[test]
#[ignore="exclusive actual native Metal"]
fn actual_per_owner_seed_wear_height_and_scale_native_render(){
 let(d,first,second,master)=fixture();let original=d.clone();let changed=af::material_instance_variation::set(&d,&second,Some(variation(&master,93.))).unwrap();
 let draw=|d:&af::document::Document,owner:&str|{
  let mut x=d.clone();let other=if owner==first{&second}else{&first};x.composition_mut().layers.iter_mut().find(|l|&l.id==other).unwrap().visible=false;
  af::gpu_scene::take_used();let p=af::profile_capture::begin();let im=af::render::at_time_gpu_preview_cancelable(&x,af::document::Time::new(0,1).unwrap(),1,&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());assert!(p.finish_report().counters.iter().any(|c|c.label=="3D closed relief authored faces"&&c.sum>0));im.pixels
 };
 assert!(draw(&original,&first)==draw(&changed,&first));let base=draw(&original,&second);let edited=draw(&changed,&second);assert!(base!=edited,"actual per-owner rendered map variation missing");assert!(draw(&changed,&second)==edited);
 let reset=af::material_instance_variation::set(&changed,&second,None).unwrap();assert!(draw(&reset,&second)==base);
}

#[test]
fn duplicate_material_instance_rebinds_ephemeral_refs_to_new_owner_and_undo(){
 let(d,_,second,master)=fixture();let changed=af::material_instance_variation::set(&d,&second,Some(variation(&master,93.))).unwrap();
 let(duplicate,commands)=af::editor::duplicate(&changed,&second).unwrap();let mut session=Session::new(changed.clone()).unwrap();session.apply(0,&commands).unwrap();let next=session.document().clone();
 assert_eq!(af::material_instance_variation::get(&next,&duplicate),af::material_instance_variation::get(&next,&second));
 let a=af::lighting::surface(&next,&second).unwrap();let b=af::lighting::surface(&next,&duplicate).unwrap();assert_eq!(a.mapping,b.mapping);assert_ne!(a.maps.workflow,b.maps.workflow);
 next.validate().unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.document(),&changed);
}
