use aetherflow_headless as af;
use af::{creative::workflow::{self,Edit},workflows as wf,editor,session::{Session,Command},document::{Time,Track,Key}};
use serde_json::json;
fn t(n:i64)->Time{Time::new(n,1).unwrap()}
fn fixture()->af::document::Document{
 let mut d=editor::blank();let c=d.composition_mut();c.width=192;c.height=144;c.duration=t(4);c.layers.clear();c.layer_order.clear();
 let mut tex=editor::blank().compositions.remove(0);tex.id="texture-motion".into();tex.name="Live animated panel".into();tex.width=64;tex.height=64;tex.duration=t(3);tex.layers.clear();tex.layer_order.clear();
 let base=af::creative::solid("base".into(),"Blue base".into(),[64.,64.],[0.,0.],[0.05,0.1,0.85,1.],None);
 let mut overlay=af::creative::solid("panel".into(),"Animated red panel".into(),[36.,64.],[0.,0.],[0.85,0.15,0.05,1.],None);
 overlay.tracks=vec![Track{property:"opacity".into(),interpolation:"linear".into(),keys:[0.,0.5,1.].into_iter().enumerate().map(|(i,v)|Key{time:t(i as i64),value:json!(v),tangents:None}).collect()}];
 tex.layer_order=vec![base.id.clone(),overlay.id.clone()];tex.layers=vec![base,overlay];d.compositions.push(tex);
 for f in ["composition-instances.v1","transform-2d.v1","blend-mattes.v1"]{editor::feature(&mut d,f);}d.validate().unwrap();d
}
fn graph()->Edit{serde_json::from_value(json!({"workflowId":"live-motion","createName":"Animated shader","resolution":[64,64],"actions":[
 {"action":"addNode","nodeKind":"primitive_source","nodeId":"cube","position":[0,0]},
 {"action":"addNode","nodeKind":"composition","nodeId":"precomp","position":[0,100]},
 {"action":"bindComposition","nodeId":"precomp","compositionId":"texture-motion"},
 {"action":"addNode","nodeKind":"texture_maps","nodeId":"maps","position":[120,100]},
 {"action":"connect","fromNode":"precomp","fromPort":"Layer","toNode":"maps","toInput":"Image"},
 {"action":"addNode","nodeKind":"material","nodeId":"mat","position":[240,100]},
 {"action":"connect","fromNode":"precomp","fromPort":"Layer","toNode":"mat","toInput":"Image"},
 {"action":"connect","fromNode":"maps","fromPort":"Normal","toNode":"mat","toInput":"Normal"},
 {"action":"connect","fromNode":"maps","fromPort":"Roughness","toNode":"mat","toInput":"Roughness"},
 {"action":"addNode","nodeKind":"set_material","nodeId":"set","position":[250,0]},
 {"action":"connect","fromNode":"cube","fromPort":"Geometry","toNode":"set","toInput":"Geometry"},
 {"action":"connect","fromNode":"mat","fromPort":"Material","toNode":"set","toInput":"Material"},
 {"action":"addNode","nodeKind":"geometry_output","nodeId":"out","position":[400,0]},
 {"action":"connect","fromNode":"set","fromPort":"Geometry","toNode":"out","toInput":"Geometry"},
 {"action":"createOutput","nodeId":"out"}]})).unwrap()}
#[test]
fn actual_live_animated_composition_texture_seek_save_undo(){
 let d=fixture();let comp=d.composition().id.clone();let g=graph();workflow::check_scope(&d,&comp,&g,&|id|id=="texture-motion").unwrap();
 let mut s=Session::new(d.clone()).unwrap();s.apply(s.revision(),&[Command::CreativeWorkflowEdit{composition:comp.clone(),edit:Box::new(g)}]).unwrap();let mut authored=s.document().clone();
 let owner=af::live_geometry_output::owner(&authored,"live-motion","out").unwrap();
 let surface=af::lighting::surface(&authored,&owner.layer).unwrap();assert_eq!(surface.maps.workflow.keys().cloned().collect::<Vec<_>>(),vec!["Image","Normal","Roughness"]);
 // Fit the native object to the camera, instead of testing offscreen coverage.
 let layer=authored.composition_mut().layers.iter_mut().find(|l|l.id==owner.layer).unwrap();
 let ot=layer.object_transform.as_mut().unwrap();ot.position=[96.,72.,0.];ot.rotation=[10.,-18.,0.];ot.scale=[0.5;3];authored.validate().unwrap();
 let book=wf::read(&authored).unwrap();let w=book.workflows.iter().find(|w|w.id=="live-motion").unwrap();
 let branch=|doc:&af::document::Document,n:&str,p:&str,sec:i64| wf::evaluate_image_branch_gpu_cancelable(doc,w,n,p,t(sec),&||false).unwrap().readback_image().unwrap().pixels;
 let color:Vec<_>=(0..3).map(|i|branch(&authored,"precomp","Image",i)).collect();let normal:Vec<_>=(0..3).map(|i|branch(&authored,"maps","Normal",i)).collect();let rough:Vec<_>=(0..3).map(|i|branch(&authored,"maps","Roughness",i)).collect();
 for frames in [&color,&normal,&rough]{assert_ne!(frames[0],frames[1]);assert_ne!(frames[1],frames[2]);}
 assert_eq!(color[0],branch(&authored,"precomp","Image",0));assert_eq!(normal[1],branch(&authored,"maps","Normal",1));
 let draw=|doc:&af::document::Document,sec:i64|af::render::at_time_gpu_preview_cancelable(doc,t(sec),1,&||false).unwrap().readback_image().unwrap();
 let frames:Vec<_>=(0..3).map(|i|draw(&authored,i)).collect();for img in &frames{assert!(img.pixels.iter().filter(|p|p[3]>0.5).count()>100);}
 let changed=|a:&af::render::Image,b:&af::render::Image|a.pixels.iter().zip(&b.pixels).filter(|(x,y)|x[..3].iter().zip(&y[..3]).any(|(x,y)|(x-y).abs()>0.01)).count();
 let count=[changed(&frames[0],&frames[1]),changed(&frames[1],&frames[2])];assert!(count.iter().all(|n|*n>100),"{count:?}");
 for i in [2,0,1,2,0]{assert_eq!(frames[i as usize].pixels,draw(&authored,i).pixels);}
 let dir=std::path::PathBuf::from(std::env::var_os("AF_ANIMATED_TEXTURE_PROOF").unwrap());std::fs::create_dir_all(&dir).unwrap();
 for (i,img) in frames.iter().enumerate(){std::fs::write(dir.join(format!("frame{i}.png")),af::render::png_bytes(img).unwrap()).unwrap();}
 let path=dir.join("live-motion.afp");af::storage::SaveTarget::new(path.clone()).unwrap().save(&authored,af::storage::Fault::None).unwrap();let reopened=af::storage::open(&path).unwrap();assert_eq!(authored,reopened);
 for i in [1,2,0]{assert_eq!(draw(&reopened,i).pixels,frames[i as usize].pixels);}
 assert!(reopened.assets.iter().all(|a|a.path.is_none()),"no file bake");
 let mut changed_doc=reopened.clone();changed_doc.compositions.iter_mut().find(|c|c.id=="texture-motion").unwrap().layers[1].tracks[0].keys[1].value=json!(0.8);
 let mut undo=Session::new(reopened.clone()).unwrap();undo.apply(undo.revision(),&[Command::ReplaceDocument{document:changed_doc}]).unwrap();assert_ne!(draw(undo.document(),1).pixels,frames[1].pixels);undo.undo(undo.revision()).unwrap();assert_eq!(draw(undo.document(),1).pixels,frames[1].pixels);undo.redo(undo.revision()).unwrap();assert_ne!(draw(undo.document(),1).pixels,frames[1].pixels);
 let end=branch(&authored,"precomp","Image",3);assert!(end.iter().all(|p|p[3]==0.));
 println!("Animated source RGB, Normal, Roughness and actual native 3D pixels change across 3 frames, changed pixels {count:?}; exact backward seek/reopen/undo/redo; source-end transparent");
}
