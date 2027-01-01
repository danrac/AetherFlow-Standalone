use aetherflow_headless as af;
use af::{document::{Document,Time},workflows::{self as wf,Book,Link}};
fn add(w:&mut wf::Workflow,k:&str)->String{let n=wf::new_node(w,k);let id=n.id.clone();w.nodes.push(n);id}
fn node<'a>(w:&'a mut wf::Workflow,id:&str)->&'a mut wf::Node{w.nodes.iter_mut().find(|n|n.id==id).unwrap()}
fn link(d:&Document,w:&mut wf::Workflow,to:&str,index:usize,from:&str,port:&str){wf::connect_in_document(d,w,to,index,Some(Link{node:from.into(),port:port.into()})).unwrap();}
fn store(d:&mut Document,w:&wf::Workflow){wf::store(d,&Book{version:1,workflows:vec![w.clone()]}).unwrap();d.validate().unwrap();}
fn layer<'a>(d:&'a Document,c:&str,id:&str)->&'a af::document::Layer{d.compositions.iter().find(|v|v.id==c).unwrap().layers.iter().find(|l|l.id==id).unwrap()}
fn fixture(instance:bool,modeled:bool)->(Document,wf::Workflow,String,String,String,String,String,String){
 let(mut d,raw)=af::starter::default_cube().unwrap();
 let center=[96.,80.,0.];{let c=d.composition_mut();c.width=192;c.height=160;c.scene_samples=1;let l=c.layers.iter_mut().find(|l|l.id==raw).unwrap();let p=l.object_transform.as_mut().unwrap();p.position=center;p.scale=[0.25;3];}
 d=af::editor_camera::preview_document(&d,&af::editor_camera::Navigation{target:center,yaw:22.,pitch:18.,distance:350.,focal:Some(220.),..Default::default()}).unwrap();
 let(mut d,other)=af::primitives::add(&d,"cube").unwrap();{let l=d.composition_mut().layers.iter_mut().find(|l|l.id==other).unwrap();l.object_transform.as_mut().unwrap().position=[48.,42.,70.];l.object_transform.as_mut().unwrap().scale=[0.15;3];}
 let c=d.composition().id.clone();let mut w=wf::new_workflow("native-render3d","Render native animated scene Image");w.width=192;w.height=160;w.fps=d.composition().fps.num as u32;w.frames=(d.composition().duration.seconds()*d.composition().fps.seconds()).round()as u32;
 let src=add(&mut w,"object_layer");wf::bind(&d,node(&mut w,&src),&c).unwrap();wf::bind_object_layer(&d,node(&mut w,&src),Some(&raw)).unwrap();
 let sine=add(&mut w,"animation_sine");node(&mut w,&sine).motion.as_mut().unwrap().amplitude=24.;
 for axis in ["Position X","Position Y","Position Z"]{let idx=wf::inputs(node(&mut w,&src)).iter().position(|p|*p==axis).unwrap();link(&d,&mut w,&src,idx,&sine,"Motion");}
 let model=add(&mut w,"extrude_face");link(&d,&mut w,&model,0,&src,"Geometry");let smooth=add(&mut w,"smooth_subdivision");link(&d,&mut w,&smooth,0,&model,"Geometry");
 let ctrl=add(&mut w,"instance_source");if instance{link(&d,&mut w,&ctrl,0,&smooth,"Geometry");}
 let render=add(&mut w,"render_3d_image");let effect=add(&mut w,"effect:blur");let viewer=add(&mut w,"image_output");
 store(&mut d,&w);w=wf::read(&d).unwrap().workflows[0].clone();
 let source=if instance{ctrl.clone()}else if modeled{smooth.clone()}else{src.clone()};let port=if instance{"Instances"}else{"Geometry"};
 link(&d,&mut w,&render,0,&source,port);link(&d,&mut w,&effect,0,&render,"Image");link(&d,&mut w,&viewer,0,&effect,"Image");
 store(&mut d,&w);w=wf::read(&d).unwrap().workflows[0].clone();
 let owner=if instance{let owner=node(&mut w,&ctrl).object_layer.clone().unwrap();let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();l.modifiers[1].copies=2;l.modifiers[1].values.insert("x".into(),45.);owner}else{raw.clone()};
 (d,w,c,owner,other,render,effect,viewer)
}
fn proof(instance:bool,modeled:bool,draw:&impl Fn(&Document,Time)->af::render::Image,branch:&impl Fn(&Document,&wf::Workflow,&str,Time)->af::render::Image){
 let(d,w,c,owner,other,render,effect,viewer)=fixture(instance,modeled);let before=d.serialize().unwrap();let t0=Time::new(0,1).unwrap();let t1=Time::new(1,4).unwrap();
 let(built,out)=wf::build_preview(&d,&w,&viewer).unwrap();assert_eq!(built.composition().id,out);assert_ne!(out,c);assert_eq!(built.compositions.len(),d.compositions.len()+1);
 let target=layer(&built,&c,&owner);assert!(target.visible);assert!(!layer(&built,&c,&other).visible);
 let original=d.composition();let pass=built.compositions.iter().find(|v|v.id==c).unwrap();
 assert_eq!(original.width,pass.width);assert_eq!(original.fps,pass.fps);assert_eq!(original.duration,pass.duration);
 for l in &original.layers{if l.camera.is_some()||l.light.is_some(){assert_eq!(l,layer(&built,&c,&l.id));}}
 if !modeled||instance{assert_eq!(target.object_transform,layer(&d,&c,&owner).object_transform);assert_eq!(target.animation_nodes,layer(&d,&c,&owner).animation_nodes);}
 let a=branch(&d,&w,&render,t0);let b=branch(&d,&w,&render,t1);
 assert!(a.pixels.iter().any(|p|p[3]>0.9)&&a.pixels.iter().any(|p|p[3]==0.),"real transparent spatial image");assert_ne!(a.pixels,b.pixels,"actual animated camera/scene time");assert_eq!(branch(&d,&w,&render,t0).pixels,a.pixels,"actual raw A/B/A exact repeat");
 let blurred=branch(&d,&w,&effect,t0);assert_ne!(blurred.pixels,a.pixels,"real Blur differs from unprocessed 3D image");
 assert_ne!(branch(&d,&w,&effect,t1).pixels,blurred.pixels,"Blur retains authored spatial time");
 // Existing Viewer route is exact same executed effect branch.
 assert_eq!(draw(&built,t0).pixels,blurred.pixels);
 assert_eq!(before,d.serialize().unwrap());assert_eq!(Document::parse(&before).unwrap(),d);
 assert!(wf::build(&d,&w,&viewer).unwrap_err().contains("preview only"));
 let mut bad=w.clone();let m=add(&mut bad,"material");assert!(wf::connect_in_document(&d,&mut bad,&m,0,Some(Link{node:render.clone(),port:"Image".into()})).unwrap_err().contains("not a Material source"));
 let mut undo=d.clone();let mut disconnected=w.clone();wf::connect_in_document(&d,&mut disconnected,&effect,0,None).unwrap();store(&mut undo,&disconnected);let mut session=af::session::Session::new(d.clone()).unwrap();session.apply(session.revision(),&[af::session::Command::ReplaceDocument{document:undo}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.document(),&d);
 println!("Native {}{}→Render 3D→Blur→Viewer: actual transparent moving pixels, same original scene camera/lights/timing and source, Undo/reopen",if instance{"3D Instance"}else{"Object Layer"},if modeled{" modeled"}else{""});
}
#[test]
fn actual_cpu_render_geometry_instances_and_blur_time(){
 let draw=|d:&Document,t|af::render::at_time(d,t).unwrap();let branch=|d:&Document,w:&wf::Workflow,n:&str,t|wf::evaluate_image_branch(d,w,n,"Image",t).unwrap();
 proof(false,false,&draw,&branch);proof(false,true,&draw,&branch);proof(true,true,&draw,&branch);
}
#[test]#[ignore="exclusive Metal qualification"]
fn actual_gpu_render_geometry_instances_and_blur_time(){
 let stock=std::env::var_os("AFS_STOCK_EFFECTS").expect("verified native stock Effects bundle");af::plugin_api::configure_external_effects(std::path::Path::new(&stock),std::collections::BTreeSet::from(["com.aetherflow.builtin.blur".into()])).unwrap();
 let draw=|d:&Document,t|af::render::at_time_gpu_cancelable(d,t,&||false).unwrap().readback_image().unwrap();
 let branch=|d:&Document,w:&wf::Workflow,n:&str,t|wf::evaluate_image_branch_gpu_cancelable(d,w,n,"Image",t,&||false).unwrap().readback_image().unwrap();
 proof(false,false,&draw,&branch);proof(false,true,&draw,&branch);proof(true,true,&draw,&branch);
}
fn live_proof(instance:bool,modeled:bool,draw:&impl Fn(&Document,Time)->af::render::Image,branch:&impl Fn(&Document,&wf::Workflow,&str,Time)->af::render::Image){
 eprintln!("LIVE start {instance} {modeled}");let(mut d,w,c,owner,other,_render,effect,viewer)=fixture(instance,modeled);eprintln!("LIVE fixture");
 let original_count=d.compositions.len();let original_assets=d.assets.len();
 eprintln!("LIVE publish");let (published,b)=af::render_3d_image::create_live(&d,&w.id,&viewer).unwrap();eprintln!("LIVE published");
 assert_eq!(published.compositions.len(),original_count);assert_eq!(published.assets.len(),original_assets);assert_eq!(published.composition().layers.len(),d.composition().layers.len()+1);
 assert_eq!(b.source,owner);assert_eq!(b.composition,c);assert_eq!(layer(&published,&c,&other),layer(&d,&c,&other),"never hide unrelated authored geometry");
 let mut expected=layer(&d,&c,&owner).clone();expected.visible=false;assert_eq!(layer(&published,&c,&owner),&expected);
 assert_eq!(af::render_3d_image::create_live(&published,&w.id,&viewer).unwrap(),(published.clone(),b.clone()));
 let mut session=af::session::Session::new(d.clone()).unwrap();session.apply(session.revision(),&[af::session::Command::ReplaceDocument{document:published.clone()}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.document(),&d);session.redo(session.revision()).unwrap();assert_eq!(session.document(),&published);
 assert_eq!(af::render_3d_image::detach_live(&published,&w.id,&viewer).unwrap(),d);
 // Compare actual same-comp output to native isolated Image branch with all
 // other drawing layers intentionally already hidden by the test artist.
 {for l in &mut d.composition_mut().layers{if l.id!=owner&&l.camera.is_none()&&l.light.is_none(){l.visible=false;}}}
 eprintln!("LIVE second publish");let (mut live,b)=af::render_3d_image::create_live(&d,&w.id,&viewer).unwrap();eprintln!("LIVE second published");let saved=Document::parse(&live.serialize().unwrap()).unwrap();assert_eq!(saved,live);
 let time0=Time::new(0,1).unwrap();let time1=Time::new(1,4).unwrap();eprintln!("LIVE render A");let img0=draw(&saved,time0);eprintln!("LIVE render B");let img1=draw(&saved,time1);
 assert!(img0.pixels.iter().any(|p|p[3]>0.8)&&img0.pixels.iter().any(|p|p[3]==0.));assert_ne!(img0.pixels,img1.pixels,"actual same-comp live Image preserves spatial time");assert_eq!(draw(&saved,time0).pixels,img0.pixels,"actual same-comp A/B/A exact repeat");
 assert_eq!(img0.pixels,branch(&d,&w,&effect,time0).pixels);assert_eq!(img1.pixels,branch(&d,&w,&effect,time1).pixels);
 let mut edit=w.clone();node(&mut edit,&effect).effect.as_mut().unwrap().amount=32.;store(&mut live,&edit);assert_eq!(af::render_3d_image::live_owner(&live,&w.id,&viewer),Some(b.clone()));let altered=draw(&live,time0);assert_ne!(altered.pixels,img0.pixels,"live effect parameters update existing same-comp layer");
 store(&mut live,&w);assert_eq!(draw(&live,time0).pixels,img0.pixels);assert_eq!(draw(&Document::parse(&live.serialize().unwrap()).unwrap(),time0).pixels,img0.pixels);
 // An independent overlay is never baked into the native Image pass.
 let mut overlay=af::editor::blank().compositions.remove(0).layers.remove(0);overlay.id=af::editor::unique_layer_id(&live);overlay.name="Independent 2D overlay".into();overlay.size=[28.,26.];overlay.position=[4.,4.];overlay.color_linear=[1.,0.,0.,1.];overlay.source=None;overlay.scene_3d=false;overlay.transform=Default::default();let overlay_id=overlay.id.clone();
 live.composition_mut().layers.push(overlay);live.composition_mut().layer_order.push(overlay_id.clone());live.validate().unwrap();
 let native_a=branch(&live,&w,&effect,time0);let outer_a=draw(&live,time0);assert_eq!(native_a.pixels,img0.pixels);assert_ne!(outer_a.pixels,native_a.pixels);
 live.composition_mut().layers.iter_mut().find(|l|l.id==overlay_id).unwrap().color_linear=[0.,1.,0.,1.];
 assert_eq!(branch(&live,&w,&effect,time0).pixels,native_a.pixels);assert_ne!(draw(&live,time0).pixels,outer_a.pixels);
 live.composition_mut().layers.retain(|l|l.id!=overlay_id);live.composition_mut().layer_order.retain(|id|id!=&overlay_id);assert_eq!(draw(&live,time0).pixels,img0.pixels);
 // Nothing can feed this live pass back into a precomp or the same native scene.
 let mut cycle=w.clone();let carrier=add(&mut cycle,"object_layer");wf::bind(&live,node(&mut cycle,&carrier),&c).unwrap();
 assert!(wf::bind_object_layer(&live,node(&mut cycle,&carrier),Some(&b.layer)).unwrap_err().contains("output-only"),"actual live carrier cannot be rebound into its own workflow");
 let mut cycle=w.clone();let pre=add(&mut cycle,"precomp");
 assert!(wf::connect_in_document(&live,&mut cycle,&pre,0,Some(Link{node:effect.clone(),port:"Image".into()})).is_err());
 let mut cycle=w.clone();let comp_node=add(&mut cycle,"composition");wf::bind(&live,node(&mut cycle,&comp_node),&c).unwrap();let mut cycle_doc=live.clone();store(&mut cycle_doc,&cycle);
 assert!(wf::connect_timeline_input(&cycle_doc,&w.id,&comp_node,0,&effect,"Image").is_err());
 let mut invalid=live.clone();invalid.composition_mut().layers.retain(|l|l.id!=b.layer);invalid.composition_mut().layer_order.retain(|id|id!=&b.layer);assert!(invalid.validate().is_err());
 let mut disconnected=w.clone();wf::connect_in_document(&live,&mut disconnected,&viewer,0,None).unwrap();let mut invalid=live.clone();let result=wf::store(&mut invalid,&Book{version:1,workflows:vec![disconnected]});assert!(result.is_err()||invalid.validate().is_err(),"detach before invalidating live branch");
 println!("Native same composition {} live Render3D Image layer, time-dependent Blur and exact Undo/reopen/detach",if instance{"Instance"}else{"Object"});
}
#[test]
fn actual_cpu_live_render3d_image_layer_keeps_animation_and_source(){
 let draw=|d:&Document,t|af::render::at_time(d,t).unwrap();let branch=|d:&Document,w:&wf::Workflow,n:&str,t|wf::evaluate_image_branch(d,w,n,"Image",t).unwrap();
 live_proof(false,false,&draw,&branch);live_proof(false,true,&draw,&branch);live_proof(true,true,&draw,&branch);
}
#[test]#[ignore="exclusive Metal qualification"]
fn actual_gpu_live_render3d_image_layer_keeps_animation_and_source(){
 let stock=std::env::var_os("AFS_STOCK_EFFECTS").expect("verified native stock Effects bundle");af::plugin_api::configure_external_effects(std::path::Path::new(&stock),std::collections::BTreeSet::from(["com.aetherflow.builtin.blur".into()])).unwrap();
 let draw=|d:&Document,t|af::render::at_time_gpu_cancelable(d,t,&||false).unwrap().readback_image().unwrap();
 let branch=|d:&Document,w:&wf::Workflow,n:&str,t|wf::evaluate_image_branch_gpu_cancelable(d,w,n,"Image",t,&||false).unwrap().readback_image().unwrap();
 live_proof(false,false,&draw,&branch);live_proof(false,true,&draw,&branch);live_proof(true,true,&draw,&branch);
}
