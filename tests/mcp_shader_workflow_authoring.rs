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
#[test]fn exact_stock_shader_graph_native_material_and_atomic_scope(){
 init();let mut d=editor::blank();d.composition_mut().width=160;d.composition_mut().height=120;let c=d.composition().id.clone();let e=graph();workflow::check_scope(&d,&c,&e,&|_|false).unwrap();let mut s=Session::new(d.clone()).unwrap();s.apply(s.revision(),&[Command::CreativeWorkflowEdit{composition:c.clone(),edit:Box::new(e)}]).unwrap();let before=s.document().clone();let o=af::live_geometry_output::owner(&before,"shader-proof","out").unwrap();let l=before.composition().layers.iter().find(|l|l.id==o.layer).unwrap();let material=l.material.clone().unwrap();let surface=af::lighting::surface(&before,&l.id).unwrap();assert!(surface.mapping.triplanar());assert_eq!(surface.maps.displacement,0.003);assert_eq!(surface.maps.displacement_direction,af::lighting::DisplacementDirection::ClosedSurfaceNormal);assert_eq!(surface.maps.workflow.keys().cloned().collect::<Vec<_>>(),vec!["Height","Image","Normal","Roughness"]);let book=wf::read(&before).unwrap();let w=book.workflows.iter().find(|w|w.id=="shader-proof").unwrap();assert_eq!(w.nodes.len(),8);assert_eq!(w.nodes.iter().find(|n|n.id=="cracks").unwrap().effect.as_ref().unwrap().kind,"com.aetherflow.builtin.voronoi-noise");let reference=surface.maps.workflow.get("Normal").unwrap();let (source,node,port)=wf::resolve_image_reference(&book,reference).unwrap();assert_eq!((source.id.as_str(),node.id.as_str(),port.as_str()),("shader-proof","maps","Normal"));
 let config=edit(json!({"workflowId":"shader-proof","actions":[{"action":"configure","nodeId":"cracks","effectParameters":{"mode":2,"cell_levels":5,"cell_bevel":3,"seed":19}}]}));workflow::check_scope(&before,&c,&config,&|_|false).unwrap();s.apply(s.revision(),&[Command::CreativeWorkflowEdit{composition:c.clone(),edit:Box::new(config)}]).unwrap();let after=s.document().clone();assert_eq!(af::live_geometry_output::owner(&after,"shader-proof","out"),Some(o.clone()));assert_eq!(after.composition().layers.iter().find(|l|l.id==o.layer).unwrap().material.as_ref(),Some(&material));assert_eq!(af::document::Document::parse(&after.serialize().unwrap()).unwrap(),after);
 for a in [json!({"action":"configure","nodeId":"cracks","effectParameters":{"mode":4}}),json!({"action":"configure","nodeId":"cracks","effectParameters":{"seed":2.3}}),json!({"action":"configure","nodeId":"cracks","effectParameters":{"internalShaderCode":3}}),json!({"action":"connect","fromNode":"grain","fromPort":"Image","toNode":"stone","toInput":"Normal"}),json!({"action":"connect","fromNode":"grain","fromPort":"Image","toNode":"mix","toInput":"Image"})]{let rev=s.revision();let bad=edit(json!({"workflowId":"shader-proof","actions":[a]}));assert!(s.apply(rev,&[Command::CreativeWorkflowEdit{composition:c.clone(),edit:Box::new(bad)}]).is_err());assert_eq!(s.document(),&after);assert_eq!(s.revision(),rev);}
 s.undo(s.revision()).unwrap();assert_eq!(s.document(),&before);s.redo(s.revision()).unwrap();assert_eq!(s.document(),&after);
 let catalog=workflow::catalog();assert!(catalog.as_array().unwrap().iter().any(|n|n["kind"]=="effect:com.aetherflow.builtin.voronoi-noise"&&n["stockEnabled"]==true&&n["effectParameters"].as_array().unwrap().iter().any(|p|p["id"]=="cell_levels")));
}
#[test]fn exact_gradient_levels_matte_and_shader_resolution(){
 init();let d=editor::blank();let comp=d.composition().id.clone();let e=edit(json!({"workflowId":"shade-branches","createName":"Native gradient and levels","resolution":[64,64],"actions":[
 {"action":"addNode","nodeKind":"effect:com.aetherflow.builtin.gradient","nodeId":"ramp","position":[0,0]},
 {"action":"configure","nodeId":"ramp","effectParameters":{"amount":0.8,"ramp_shape":1,"redA":0.1,"greenA":0.1,"blueA":0.1,"redB":0.8,"greenB":0.8,"blueB":0.8}},
 {"action":"addNode","nodeKind":"effect:studio.aetherflow.levels","nodeId":"levels","position":[200,0]},
 {"action":"configure","nodeId":"levels","effectParameters":{"rgbInputBlack":0.15,"rgbInputWhite":0.85,"rgbGamma":1.2}},
 {"action":"connect","fromNode":"ramp","fromPort":"Image","toNode":"levels","toInput":"Image"},
 {"action":"addNode","nodeKind":"matte","nodeId":"mask","position":[400,0]},
 {"action":"configure","nodeId":"mask","mode":"lumaInverted"},
 {"action":"connect","fromNode":"levels","fromPort":"Image","toNode":"mask","toInput":"Image","toInputIndex":0},
 {"action":"connect","fromNode":"ramp","fromPort":"Image","toNode":"mask","toInput":"Image","toInputIndex":1}
 ]}));let next=workflow::apply(&d,&comp,&e).unwrap();let book=wf::read(&next).unwrap();let w=book.workflows.iter().find(|w|w.id=="shade-branches").unwrap();assert_eq!((w.width,w.height),(64,64));let ramp=w.nodes.iter().find(|n|n.id=="ramp").unwrap().effect.as_ref().unwrap();assert_eq!(ramp.amount,0.8);assert!(!ramp.params.contains_key("amount"));assert_eq!(w.nodes.iter().find(|n|n.id=="mask").unwrap().mode,"luma-inverted");let bad=edit(json!({"workflowId":"shade-branches","actions":[{"action":"configure","nodeId":"levels","effectParameters":{"rgbInputBlack":0.9}}]}));assert!(workflow::apply(&next,&comp,&bad).is_err());
}

#[test]
fn displacement_map_alias_preserves_native_height_slot_accepts_direct_image_and_procedural(){
 init();let mut d=editor::blank();d.composition_mut().width=160;d.composition_mut().height=120;let c=d.composition().id.clone();
 let file=std::env::temp_dir().join(format!("native-displacement-alias-{}.png",std::process::id()));let im=af::render::Image{role:af::render::ImageRole::Color,width:32,height:32,time:af::document::Time::new(0,1).unwrap(),pixels:(0..1024).map(|i|{let v=(i%32)as f32/31.;[v,v,v,1.]}).collect()};
 std::fs::write(&file,af::export::image_bytes(&im,af::export::ImageFormat::Png8,None).unwrap()).unwrap();
 af::editor::feature(&mut d,"project-items.v1");af::editor::feature(&mut d,"media-sources.v1");
 d.assets.push(af::document::ProjectItem{id:"alias-height-image".into(),name:"Raw Height".into(),kind:"image".into(),size:[32.;2],color_linear:[1.;4],path:Some(file.to_str().unwrap().into()),duration:None,path_geometry:None,shape:None,primitive:None});
 // Existing legacy Height spelling remains unchanged and usable.
 let mut s=Session::new(d).unwrap();s.apply(0,&[Command::CreativeWorkflowEdit{composition:c.clone(),edit:Box::new(graph())}]).unwrap();
 let before=s.document().clone();let owner=af::live_geometry_output::owner(&before,"shader-proof","out").unwrap();
 let direct=edit(json!({"workflowId":"shader-proof","actions":[{"action":"connect","fromNode":"cracks","fromPort":"Image","toNode":"stone","toInput":"Displacement Map","toInputIndex":5}]}));
 workflow::check_scope(&before,&c,&direct,&|_|false).unwrap();s.apply(s.revision(),&[Command::CreativeWorkflowEdit{composition:c.clone(),edit:Box::new(direct)}]).unwrap();
 let procedural=s.document().clone();let surface=af::lighting::surface(&procedural,&owner.layer).unwrap();assert!(surface.maps.has_height_displacement());let book=wf::read(&procedural).unwrap();let (_,node,port)=wf::resolve_image_reference(&book,surface.maps.workflow.get("Height").unwrap()).unwrap();assert_eq!((node.id.as_str(),port.as_str()),("cracks","Image"));
 let node=book.workflows.iter().find(|w|w.id=="shader-proof").unwrap().nodes.iter().find(|n|n.id=="stone").unwrap();assert_eq!(wf::inputs(node)[5],"Height");assert_eq!(node.inputs[5].as_ref().unwrap().node,"cracks");assert_eq!(node.inputs.len(),9);assert_eq!(af::live_geometry_output::owner(&procedural,"shader-proof","out"),Some(owner.clone()));
 let imported=edit(json!({"workflowId":"shader-proof","actions":[{"action":"addNode","nodeKind":"project_source","nodeId":"rawheight","position":[200,300]},{"action":"bindItem","nodeId":"rawheight","assetId":"alias-height-image"},{"action":"connect","fromNode":"rawheight","fromPort":"Layer","toNode":"stone","toInput":"Displacement Map"}]}));
 assert!(workflow::check_scope(&procedural,&c,&imported,&|_|false).is_err());workflow::check_scope(&procedural,&c,&imported,&|id|id=="alias-height-image").unwrap();
 s.apply(s.revision(),&[Command::CreativeWorkflowEdit{composition:c.clone(),edit:Box::new(imported)}]).unwrap();
 let after=s.document().clone();let actual=af::lighting::surface(&after,&owner.layer).unwrap();assert_eq!(actual.maps.height.as_deref(),Some("alias-height-image"));assert!(!actual.maps.workflow.contains_key("Height"));assert_eq!(actual.maps.workflow.get("Normal"),surface.maps.workflow.get("Normal"));
 assert_eq!(af::document::Document::parse(&after.serialize().unwrap()).unwrap(),after);s.undo(s.revision()).unwrap();assert_eq!(s.document(),&procedural);
 let catalog=workflow::catalog();let material=catalog.as_array().unwrap().iter().find(|x|x["kind"]=="material").unwrap();assert_eq!(material["inputSockets"][5]["displayLabel"],"Displacement Map");assert_eq!(material["inputSockets"][5]["label"],"Height");
 let _=std::fs::remove_file(file);
}
#[test]
#[ignore="Exclusive actual native Metal"]
fn direct_procedural_displacement_map_alias_drives_real_owned_geometry(){
 init();let mut d=editor::blank();d.composition_mut().width=320;d.composition_mut().height=240;let c=d.composition().id.clone();let mut s=Session::new(d).unwrap();s.apply(0,&[Command::CreativeWorkflowEdit{composition:c.clone(),edit:Box::new(graph())}]).unwrap();
 let connect=edit(json!({"workflowId":"shader-proof","actions":[{"action":"connect","fromNode":"cracks","fromPort":"Image","toNode":"stone","toInput":"Displacement Map"},{"action":"configure","nodeId":"stone","material":{"color":[0.25,0.25,0.25],"metallic":0,"roughness":0.7,"projection":"triplanar","displacement":0.03}}]}));
 s.apply(s.revision(),&[Command::CreativeWorkflowEdit{composition:c.clone(),edit:Box::new(connect)}]).unwrap();
 let active=s.document().clone();let owner=af::live_geometry_output::owner(&active,"shader-proof","out").unwrap();
 let draw=|d:&af::document::Document|{af::gpu_scene::take_used();let p=af::profile_capture::begin();let im=af::render::at_time_gpu_preview_cancelable(d,af::document::Time::new(0,1).unwrap(),1,&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());(im,p.finish_report())};
 let(a,r)=draw(&active);assert!(r.counters.iter().any(|c|c.label=="3D closed relief authored faces"&&c.sum>0));
 let zero=edit(json!({"workflowId":"shader-proof","actions":[{"action":"configure","nodeId":"stone","material":{"color":[0.25,0.25,0.25],"metallic":0,"roughness":0.7,"projection":"triplanar","displacement":0.0}}]}));
 s.apply(s.revision(),&[Command::CreativeWorkflowEdit{composition:c,edit:Box::new(zero)}]).unwrap();assert_eq!(af::live_geometry_output::owner(s.document(),"shader-proof","out"),Some(owner));let(b,_)=draw(s.document());assert_ne!(a.pixels,b.pixels);assert_eq!(draw(&active).0.pixels,a.pixels);
}


#[test]
fn mcp_native_emission_mask_catalog_and_authorized_project_image_wires(){
 let mut d=editor::blank();d.composition_mut().width=160;d.composition_mut().height=120;let c=d.composition().id.clone();
 let file=std::env::temp_dir().join(format!("native-mcp-emission-window-{}.png",std::process::id()));let im=af::render::Image{role:af::render::ImageRole::Color,width:16,height:16,time:af::document::Time::new(0,1).unwrap(),pixels:(0..256).map(|i|if i%16<8{[0.,0.,0.,1.]}else{[1.;4]}).collect()};
 std::fs::write(&file,af::export::image_bytes(&im,af::export::ImageFormat::Png8,None).unwrap()).unwrap();
 for id in ["base-window-fixture","actual-window-mask"]{d.assets.push(af::document::ProjectItem{id:id.into(),name:id.into(),kind:"image".into(),size:[16.;2],color_linear:[1.;4],path:Some(file.to_str().unwrap().into()),duration:None,path_geometry:None,shape:None,primitive:None});}
 for f in ["project-items.v1","media-sources.v1","primitive-textures.v1"]{editor::feature(&mut d,f);}
 let e=edit(json!({"workflowId":"native-emission-provider","createName":"Native Window Mask","resolution":[32,32],"actions":[
 {"action":"addNode","nodeKind":"primitive_source","nodeId":"cube","position":[0,0]},
 {"action":"configure","nodeId":"cube","primitive":{"kind":"cube","dimensions":[80,80,80],"segments":32,"color":[0.2,0.2,0.2]}},
 {"action":"addNode","nodeKind":"project_source","nodeId":"base","position":[0,100]},{"action":"bindItem","nodeId":"base","assetId":"base-window-fixture"},
 {"action":"addNode","nodeKind":"project_source","nodeId":"mask","position":[0,200]},{"action":"bindItem","nodeId":"mask","assetId":"actual-window-mask"},
 {"action":"addNode","nodeKind":"material","nodeId":"windows","position":[200,0]},
 {"action":"connect","fromNode":"base","fromPort":"Layer","toNode":"windows","toInput":"Image"},
 {"action":"connect","fromNode":"mask","fromPort":"Layer","toNode":"windows","toInput":"Emission Mask","toInputIndex":8},
 {"action":"configure","nodeId":"windows","material":{"color":[0.15,0.15,0.15],"metallic":0,"roughness":0.6,"emission":3}},
 {"action":"addNode","nodeKind":"set_material","nodeId":"set","position":[400,0]},
 {"action":"connect","fromNode":"cube","fromPort":"Geometry","toNode":"set","toInput":"Geometry"},
 {"action":"connect","fromNode":"windows","fromPort":"Material","toNode":"set","toInput":"Material"},
 {"action":"addNode","nodeKind":"geometry_output","nodeId":"out","position":[600,0]},
 {"action":"connect","fromNode":"set","fromPort":"Geometry","toNode":"out","toInput":"Geometry"},{"action":"createOutput","nodeId":"out"}]}));
 assert!(workflow::check_scope(&d,&c,&e,&|_|false).is_err());workflow::check_scope(&d,&c,&e,&|id|id=="base-window-fixture"||id=="actual-window-mask").unwrap();
 let mut session=Session::new(d.clone()).unwrap();session.apply(0,&[Command::CreativeWorkflowEdit{composition:c,edit:Box::new(e)}]).unwrap();let after=session.document().clone();
 let o=af::live_geometry_output::owner(&after,"native-emission-provider","out").unwrap();let surface=af::lighting::surface(&after,&o.layer).unwrap();assert_eq!(surface.emission,3.);assert_eq!(surface.texture.as_deref(),Some("base-window-fixture"));let b=wf::read(&after).unwrap();let (_,n,port)=wf::resolve_image_reference(&b,&surface.maps.workflow[af::lighting::EMISSION_MASK_ROLE]).unwrap();assert_eq!(n.item.as_deref(),Some("actual-window-mask"));assert_eq!(port,"Image");
 assert_eq!(af::document::Document::parse(&after.serialize().unwrap()).unwrap(),after);session.undo(1).unwrap();assert_eq!(session.document(),&d);session.redo(2).unwrap();assert_eq!(session.document(),&after);
 let _=std::fs::remove_file(file);
}
