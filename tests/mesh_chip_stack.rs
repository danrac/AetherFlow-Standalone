use aetherflow_headless as af;
use af::{document::{Document,Time},geometry::{self,Geometry},modeling_nodes as mn,quad_model::{Face,CapTransform},stone_modifiers::Step,workflows as wf,session::{Session,Command}};
fn t()->Time{Time::new(0,1).unwrap()}
fn layer<'a>(d:&'a Document,id:&str)->&'a af::document::Layer{d.composition().layers.iter().find(|l|l.id==id).unwrap()}
fn node<'a>(w:&'a mut wf::Workflow,id:&str)->&'a mut wf::Node{w.nodes.iter_mut().find(|n|n.id==id).unwrap()}
fn add(w:&mut wf::Workflow,k:&str)->String{let n=wf::new_node(w,k);let id=n.id.clone();w.nodes.push(n);id}
fn edge(d:&Document,w:&mut wf::Workflow,to:&str,i:usize,from:&str,port:&str)->Result<(),String>{wf::connect_in_document(d,w,to,i,Some(wf::Link{node:from.into(),port:port.into()}))}
fn read(d:&Document)->wf::Workflow{wf::read(d).unwrap().workflows[0].clone()}
fn store(d:&mut Document,w:&wf::Workflow)->Result<(),String>{wf::store(d,&wf::Book{version:1,workflows:vec![w.clone()]})?;d.validate().map_err(|e|e.to_string())}
fn geom(d:&Document,id:&str)->std::sync::Arc<geometry::Evaluated>{let a=d.assets.iter().find(|a|a.id==id).unwrap();geometry::evaluate(d,geometry::recipe(a).unwrap(),t()).unwrap()}
fn source(d:&Document,id:&str)->String{layer(d,id).source.clone().unwrap()}
fn step(n:&mut wf::Node,count:u8,depth:f64){
 let Some(mn::Settings::StoneModifier{step:Step::FractureChip{count:c,depth:d,..}})=&mut n.modeling else{panic!()};*c=count;*d=depth;
}
fn fixture()->(Document,wf::Workflow,String,String,String,String){
 let(mut d,cube)=af::starter::default_cube().unwrap();let mut w=wf::new_workflow("mesh-chip","Real ordered Mesh Fracture");
 let mut n=wf::new_node(&w,"object_layer");wf::bind(&d,&mut n,&d.composition().id).unwrap();wf::bind_object_layer(&d,&mut n,Some(&cube)).unwrap();let source=n.id.clone();w.nodes.push(n);
 let ext=add(&mut w,"extrude_face");node(&mut w,&ext).modeling=Some(mn::Settings::ExtrudeFace{amount:48.,faces:Some(vec![Face::Top])});mn::enable_independent_caps(node(&mut w,&ext)).unwrap();mn::set_cap_transform(node(&mut w,&ext),CapTransform{face:Face::Top,distance:120.56727695465088,scale:0.6848307251930237,roll:0.}).unwrap();
 let smooth=add(&mut w,"smooth_subdivision");node(&mut w,&smooth).modeling=Some(mn::Settings::SmoothSubdivision{levels:2,smoothing:1.,crease:0.});
 let out=add(&mut w,"geometry_output");edge(&d,&mut w,&ext,0,&source,"Geometry").unwrap();edge(&d,&mut w,&smooth,0,&ext,"Geometry").unwrap();edge(&d,&mut w,&out,0,&smooth,"Geometry").unwrap();store(&mut d,&w).unwrap();d=mn::apply_object_layer_geometry(&d,&w.id,&out).unwrap();let w=read(&d);
 (d,w,cube,ext,smooth,out)
}
#[test]
fn actual_tapered_extrude_smooth_chip_preserves_same_layer_uv_lineage_and_bypass(){
 let(mut d,mut w,cube,_,smooth,out)=fixture();let asset=source(&d,&cube);let before=geom(&d,&asset);
 let chip=add(&mut w,"fracture_chip");edge(&d,&mut w,&chip,0,&smooth,"Geometry").unwrap();edge(&d,&mut w,&out,0,&chip,"Geometry").unwrap();
 store(&mut d,&w).unwrap();let after=geom(&d,&asset);assert_eq!(source(&d,&cube),asset);assert_ne!(before.mesh,after.mesh);assert_eq!(after.lineage.len(),after.mesh.1.len());
 assert!(after.lineage.iter().any(|l|l.generated.as_ref().is_some_and(|x|x.0==chip)));assert!(after.lineage.iter().any(|l|l.generated.as_ref().is_some_and(|x|x.0!=chip)||l.generated.is_none()));
 println!("Actual Extrude→Smooth {} → Chip {} triangles, exact original native layer and new cut IDs",before.mesh.1.len(),after.mesh.1.len());
 let snapshot=d.clone();node(&mut w,&chip).muted=true;store(&mut d,&w).unwrap();assert_eq!(geom(&d,&asset).mesh,before.mesh);
 node(&mut w,&chip).muted=false;store(&mut d,&w).unwrap();assert_eq!(geom(&d,&asset).mesh,after.mesh);
 let mut snapshot_enrolled=snapshot.clone();af::editor::feature(&mut snapshot_enrolled,af::workflows::MANUAL_MUTE_FEATURE);assert_eq!(d,snapshot_enrolled);assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
 let mut s=Session::new(d.clone()).unwrap();let before_edit=d.clone();step(node(&mut w,&chip),1,6.);store(&mut d,&w).unwrap();assert_ne!(geom(&d,&asset).mesh,after.mesh);
 s.apply(s.revision(),&[Command::ReplaceDocument{document:d.clone()}]).unwrap();s.undo(s.revision()).unwrap();assert_eq!(s.document(),&before_edit);s.redo(s.revision()).unwrap();assert_eq!(s.document(),&d);
}
#[test]
fn chip_then_actual_catmull_clark_smooth_and_direct_instance(){
 let(mut d,mut w,cube,ext,smooth,out)=fixture();let asset=source(&d,&cube);
 let chip=add(&mut w,"fracture_chip");step(node(&mut w,&chip),1,5.);edge(&d,&mut w,&chip,0,&ext,"Geometry").unwrap();edge(&d,&mut w,&out,0,&chip,"Geometry").unwrap();store(&mut d,&w).unwrap();
 let cut=geom(&d,&asset);node(&mut w,&smooth).modeling=Some(mn::Settings::SmoothSubdivision{levels:1,smoothing:1.,crease:0.});edge(&d,&mut w,&smooth,0,&chip,"Geometry").unwrap();edge(&d,&mut w,&out,0,&smooth,"Geometry").unwrap();store(&mut d,&w).unwrap();let refined=geom(&d,&asset);
 assert!(refined.mesh.1.len()>cut.mesh.1.len());assert!(refined.lineage.iter().any(|l|l.generated.as_ref().is_some_and(|x|x.0==chip)));assert_eq!(source(&d,&cube),asset);
 println!("Actual Extrude→Chip {} → Smooth {} triangles, inherited cap ancestry",cut.mesh.1.len(),refined.mesh.1.len());
 let instance=add(&mut w,"instance_source");edge(&d,&mut w,&instance,0,&smooth,"Geometry").unwrap();store(&mut d,&w).unwrap();let mut w=read(&d);let owner=node(&mut w,&instance).object_layer.clone().unwrap();
 assert_eq!(af::mograph3d::plan(&d,&owner,t(),af::parenting3d::IDENTITY).unwrap().source_item,asset);assert!(af::mograph_geometry::override_item(&d,&owner).is_none());assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
}
#[test]
fn actual_user_recovered_animated_cube_tapered_extrude_smooth_twist_then_chip(){
 let Some(path)=std::env::var_os("CHIP_RECOVERY")else{panic!("Exact disposable recovery required")};
 let p=std::path::PathBuf::from(path);let bytes=std::fs::read(&p).unwrap();let mut d=af::storage::open(&p).unwrap();let mut w=read(&d);
 let out=w.nodes.iter().find(|n|n.kind=="geometry_output").unwrap().id.clone();
 let end=node(&mut w,&out).inputs[0].as_ref().unwrap().node.clone();let cube=w.nodes.iter().find(|n|n.object_geometry).unwrap().object_layer.clone().unwrap();
 let before=d.clone();let chip=add(&mut w,"fracture_chip");edge(&d,&mut w,&chip,0,&end,"Geometry").unwrap();edge(&d,&mut w,&out,0,&chip,"Geometry").unwrap();
 store(&mut d,&w).unwrap();if !mn::object_geometry_applied(&d,&w.id,&out){d=mn::apply_object_layer_geometry(&d,&w.id,&out).unwrap();}let asset=source(&d,&cube);let g=geom(&d,&asset);
 assert!(g.lineage.iter().any(|l|l.generated.as_ref().is_some_and(|x|x.0==chip)));assert_eq!(layer(&d,&cube).object_transform,layer(&before,&cube).object_transform);assert_eq!(layer(&d,&cube).animation_nodes,layer(&before,&cube).animation_nodes);
 assert_eq!(std::fs::read(&p).unwrap(),bytes);assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
 println!("Actual copied R65 user Extrude→Smooth→Twist→Chip materialized {} triangles, source recovery unchanged",g.mesh.1.len());
 if let Some(out)=std::env::var_os("CHIP_PROOF"){let out=std::path::PathBuf::from(out);let bytes=af::storage::project_bytes(&d,&out).unwrap();af::storage::atomic_write_new(&out,&bytes).unwrap();assert_eq!(af::storage::open(&out).unwrap(),d);}
}
#[test]
#[ignore="Exclusive Metal lease, user must close R65"]
fn actual_render_chip_after_smooth_changes_native_pixels_and_exact_restore(){
 let(mut d,mut w,cube,_,smooth,out)=fixture();let asset=source(&d,&cube);
 let gpu=|d:&Document|af::render::at_time_gpu_cancelable(d,t(),&||false).unwrap().readback_image().unwrap();
 let baseline=gpu(&d);let chip=add(&mut w,"fracture_chip");edge(&d,&mut w,&chip,0,&smooth,"Geometry").unwrap();edge(&d,&mut w,&out,0,&chip,"Geometry").unwrap();store(&mut d,&w).unwrap();let cut=gpu(&d);assert_ne!(cut.pixels,baseline.pixels);node(&mut w,&chip).muted=true;store(&mut d,&w).unwrap();assert_eq!(gpu(&d).pixels,baseline.pixels);assert_eq!(source(&d,&cube),asset);
}
#[test]
fn real_extrude_segmented_bevel_smooth_then_chip_same_native_asset(){
 let(mut d,mut w,cube,ext,smooth,out)=fixture();let asset=source(&d,&cube);
 node(&mut w,&ext).modeling=Some(mn::Settings::ExtrudeFace{amount:40.,faces:Some(vec![Face::Top])});
 let bev=add(&mut w,"edge_bevel");node(&mut w,&bev).modeling=Some(mn::Settings::StoneModifier{step:Step::EdgeBevel{id:bev.clone(),width:4.,segments:4,profile:None,bypass:false}});
 node(&mut w,&smooth).modeling=Some(mn::Settings::SmoothSubdivision{levels:1,smoothing:1.,crease:0.});edge(&d,&mut w,&bev,0,&ext,"Geometry").unwrap();edge(&d,&mut w,&smooth,0,&bev,"Geometry").unwrap();store(&mut d,&w).unwrap();
 let base=geom(&d,&asset);let chip=add(&mut w,"fracture_chip");step(node(&mut w,&chip),1,5.);edge(&d,&mut w,&chip,0,&smooth,"Geometry").unwrap();edge(&d,&mut w,&out,0,&chip,"Geometry").unwrap();store(&mut d,&w).unwrap();
 let g=geom(&d,&asset);assert_ne!(g.mesh,base.mesh);assert!(g.lineage.iter().any(|l|l.generated.as_ref().is_some_and(|x|x.0==bev)));assert!(g.lineage.iter().any(|l|l.generated.as_ref().is_some_and(|x|x.0==chip)));assert_eq!(source(&d,&cube),asset);
 println!("Native Extrude→segmented Bevel→Smooth {} → Chip {} triangles",base.mesh.1.len(),g.mesh.1.len());
 let original=d.clone();let mut bad=w.clone();step(node(&mut bad,&chip),1,200.);assert!(store(&mut d,&bad).is_err());assert_eq!(d,original);
}

#[test]
fn actual_user_recovered_animated_bend_chip_existing_controller_preserves_owner(){
 let p=std::path::PathBuf::from(std::env::var_os("CHIP_RECOVERY_INSTANCE").expect("Exact copied recovery required"));
 let bytes=std::fs::read(&p).unwrap();let mut d=af::storage::open(&p).unwrap();let before=d.clone();let mut w=read(&d);
 let instance=w.nodes.iter().find(|n|n.mode=="nativeInstance").unwrap().id.clone();
 let owner=node(&mut w,&instance).object_layer.clone().unwrap();
 let end=node(&mut w,&instance).inputs[0].as_ref().unwrap().node.clone();let cube=w.nodes.iter().find(|n|n.object_geometry).unwrap().object_layer.clone().unwrap();
 let old_plan=af::mograph3d::plan(&d,&owner,t(),af::parenting3d::IDENTITY).unwrap();let old_asset=old_plan.source_item.to_owned();let old_geo=geom(&d,&old_asset);
 let chip=add(&mut w,"fracture_chip");edge(&d,&mut w,&chip,0,&end,"Geometry").unwrap();edge(&d,&mut w,&instance,0,&chip,"Geometry").unwrap();store(&mut d,&w).unwrap();
 let current=af::mograph3d::plan(&d,&owner,t(),af::parenting3d::IDENTITY).unwrap();let g=geom(&d,&current.source_item);
 assert_eq!(current.source_item,old_asset);assert_ne!(g.mesh,old_geo.mesh);assert!(g.lineage.iter().any(|l|l.generated.as_ref().is_some_and(|x|x.0==chip)));
 assert_eq!(d.composition().layers.len(),before.composition().layers.len());assert_eq!(layer(&d,&cube).object_transform,layer(&before,&cube).object_transform);assert_eq!(layer(&d,&cube).animation_nodes,layer(&before,&cube).animation_nodes);
 assert_eq!(layer(&d,&owner).object_transform,layer(&before,&owner).object_transform);assert_eq!(std::fs::read(&p).unwrap(),bytes);assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
 println!("Actual copied R65 user Extrude→Smooth→Bend→Chip→Instance {} triangles, same exact source asset and controller",g.mesh.1.len());
}

#[test]
fn graph_owned_nonuniform_cube_keeps_source_scale_and_stable_live_output(){
 let(mut d,_)=af::starter::default_cube().unwrap();let mut w=wf::new_workflow("graph-chip-scale","Native graph Cube");
 let mut n=wf::new_node(&w,"primitive_source");let raw=n.item.clone().unwrap();let input=n.id.clone();n.primitive_source.as_mut().unwrap().dimensions=[140.,200.,100.];w.nodes.push(n);
 let ext=add(&mut w,"extrude_face");let chip=add(&mut w,"fracture_chip");step(node(&mut w,&chip),1,4.);let out=add(&mut w,"geometry_output");
 edge(&d,&mut w,&ext,0,&input,"Geometry").unwrap();edge(&d,&mut w,&chip,0,&ext,"Geometry").unwrap();edge(&d,&mut w,&out,0,&chip,"Geometry").unwrap();
 store(&mut d,&w).unwrap();let before=d.clone();let raw_scale=af::primitives::source_scale(d.assets.iter().find(|a|a.id==raw).unwrap());assert_ne!(raw_scale,[1.;3]);
 let(preview,_)=wf::build_preview(&d,&w,&out).unwrap();let model=preview.assets.iter().find(|a|matches!(geometry::recipe(a),Some(Geometry::MeshModifiers(_)))).unwrap();assert_eq!(af::primitives::source_scale(model),raw_scale);assert_eq!(d,before);
 let(mut live,b)=af::live_geometry_output::create(&d,&w.id,&out).unwrap();let base=geom(&live,&b.asset);assert_eq!(af::primitives::source_scale(live.assets.iter().find(|a|a.id==b.asset).unwrap()),raw_scale);
 step(node(&mut w,&chip),1,6.);store(&mut live,&w).unwrap();assert_ne!(geom(&live,&b.asset).mesh,base.mesh);assert_eq!(source(&live,&b.layer),b.asset);assert_eq!(live.assets.iter().find(|a|a.id==raw),before.assets.iter().find(|a|a.id==raw));assert_eq!(Document::parse(&live.serialize().unwrap()).unwrap(),live);
}

#[test]
fn r67_real_recovered_tapered_concave_chip_bevel_smooth_same_owner_uv(){
 let(mut d,mut w,cube,ext,smooth,out)=fixture();let asset=source(&d,&cube);
 node(&mut w,&ext).modeling=Some(mn::Settings::ExtrudeCaps{amount:48.,faces:Some(vec![Face::Top,Face::Left]),caps:vec![CapTransform{face:Face::Top,distance:96.73854064941406,scale:0.7090341001749039,roll:0.},CapTransform::identity(Face::Left,113.74275207519531)]});
 let chip=add(&mut w,"fracture_chip");node(&mut w,&chip).modeling=Some(mn::Settings::StoneModifier{step:Step::FractureChip{id:chip.clone(),seed:22,count:1,depth:12.,scale:1.,irregularity:0.6,front_only:true,focus:None,bypass:false}});
 edge(&d,&mut w,&chip,0,&ext,"Geometry").unwrap();edge(&d,&mut w,&out,0,&chip,"Geometry").unwrap();store(&mut d,&w).unwrap();
 let raw=geom(&d,&asset);
 let bevel=add(&mut w,"edge_bevel");node(&mut w,&bevel).modeling=Some(mn::Settings::StoneModifier{step:Step::EdgeBevel{id:bevel.clone(),width:1.5,segments:4,profile:None,bypass:false}});
 edge(&d,&mut w,&bevel,0,&chip,"Geometry").unwrap();edge(&d,&mut w,&out,0,&bevel,"Geometry").unwrap();store(&mut d,&w).unwrap();
 let cut=geom(&d,&asset);assert!(cut.mesh.1.len()>raw.mesh.1.len());assert_eq!(source(&d,&cube),asset);
 for id in [&ext,&chip,&bevel]{assert!(cut.lineage.iter().any(|x|x.generated.as_ref().is_some_and(|y|&y.0==id)));}
 assert!(d.required_features.iter().any(|f|f==af::mesh_modifiers::BEVEL_FEATURE));
 let mut missing=d.clone();missing.required_features.retain(|f|f!=af::mesh_modifiers::BEVEL_FEATURE);assert!(missing.validate().is_err());
 // Native pre-bevel source UV chart witness for every retained original corner.
 let sub=|a:[f64;3],b:[f64;3]|std::array::from_fn::<_,3,_>(|i|a[i]-b[i]);let dot=|a:[f64;3],b:[f64;3]|a.into_iter().zip(b).map(|(a,b)|a*b).sum::<f64>();
 for (i,f) in cut.mesh.1.iter().enumerate(){let line=&cut.lineage[i];if line.generated.as_ref().is_some_and(|q|q.0==bevel){continue;}
  let uv=cut.uvs[i].unwrap();for (j,index) in f.iter().enumerate(){let p=cut.mesh.0[*index].map(f64::from);
   assert!(raw.mesh.1.iter().enumerate().any(|(k,t)|{if raw.lineage[k]!=*line{return false;}
    let[a,b,c]=t.map(|q|raw.mesh.0[q].map(f64::from));let u=sub(b,a);let v=sub(c,a);let q=sub(p,a);
    let(uu,vv,uvv,uq,vq)=(dot(u,u),dot(v,v),dot(u,v),dot(u,q),dot(v,q));let det=uu*vv-uvv*uvv;let x=(uq*vv-vq*uvv)/det;let y=(vq*uu-uq*uvv)/det;
    let err=std::array::from_fn::<_,3,_>(|i|p[i]-(a[i]+u[i]*x+v[i]*y));if x< -1e-5||y< -1e-5||x+y>1.00001||dot(err,err)>1e-6{return false;}
    let orig=raw.uvs[k].unwrap();(0..2).all(|l|(uv[j][l]-(orig[0][l]+(orig[1][l]-orig[0][l])*x+(orig[2][l]-orig[0][l])*y)).abs()<1e-5)
   }),"post-Chip source UV missing {line:?}");
  }
 }
 node(&mut w,&smooth).modeling=Some(mn::Settings::SmoothSubdivision{levels:1,smoothing:0.7,crease:0.2});edge(&d,&mut w,&smooth,0,&bevel,"Geometry").unwrap();edge(&d,&mut w,&out,0,&smooth,"Geometry").unwrap();store(&mut d,&w).unwrap();
 let refined=geom(&d,&asset);assert!(refined.mesh.1.len()>cut.mesh.1.len());assert_eq!(source(&d,&cube),asset);
 assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);let before=d.clone();
 node(&mut w,&smooth).muted=true;store(&mut d,&w).unwrap();assert_eq!(geom(&d,&asset).mesh,cut.mesh);
 node(&mut w,&bevel).muted=true;store(&mut d,&w).unwrap();assert_eq!(geom(&d,&asset).mesh,raw.mesh);
 node(&mut w,&bevel).muted=false;store(&mut d,&w).unwrap();assert_eq!(geom(&d,&asset).mesh,cut.mesh);
 node(&mut w,&smooth).muted=false;store(&mut d,&w).unwrap();assert_eq!(geom(&d,&asset).mesh,refined.mesh);
 let mut s=Session::new(before.clone()).unwrap();let mut changed=d.clone();let Some(mn::Settings::StoneModifier{step:Step::EdgeBevel{segments,..}})=&mut node(&mut w,&bevel).modeling else{panic!()};*segments=2;store(&mut changed,&w).unwrap();
 s.apply(s.revision(),&[Command::ReplaceDocument{document:changed.clone()}]).unwrap();s.undo(s.revision()).unwrap();assert_eq!(s.document(),&before);s.redo(s.revision()).unwrap();assert_eq!(s.document(),&changed);
 println!("Actual recovered tapered concave Extrude→Chip {} → Bevel {} → Smooth {} triangles, same owner and source UV charts",raw.mesh.1.len(),cut.mesh.1.len(),refined.mesh.1.len());
}
#[test]
#[ignore="Exclusive native GPU lease"]
fn actual_gpu_r67_post_chip_bevel_and_smooth_same_owner_restore(){
 let(mut d,mut w,cube,ext,smooth,out)=fixture();let asset=source(&d,&cube);
 node(&mut w,&ext).modeling=Some(mn::Settings::ExtrudeCaps{amount:48.,faces:Some(vec![Face::Top,Face::Left]),caps:vec![CapTransform{face:Face::Top,distance:96.73854064941406,scale:0.7090341001749039,roll:0.},CapTransform::identity(Face::Left,113.74275207519531)]});
 let chip=add(&mut w,"fracture_chip");node(&mut w,&chip).modeling=Some(mn::Settings::StoneModifier{step:Step::FractureChip{id:chip.clone(),seed:22,count:1,depth:12.,scale:1.,irregularity:0.6,front_only:true,focus:None,bypass:false}});
 edge(&d,&mut w,&chip,0,&ext,"Geometry").unwrap();edge(&d,&mut w,&out,0,&chip,"Geometry").unwrap();store(&mut d,&w).unwrap();
 d.composition_mut().width=400;d.composition_mut().height=320;
 let l=d.composition_mut().layers.iter_mut().find(|l|l.id==cube).unwrap();l.object_transform.as_mut().unwrap().scale=[0.65;3];l.object_transform.as_mut().unwrap().rotation=[12.,15.,5.];
 let render=|d:&Document|af::render::at_time_gpu_cancelable(d,t(),&||false).unwrap().readback_image().unwrap();
 let raw=render(&d);assert!(raw.pixels.iter().any(|p|p[3]>0.5));
 let bevel=add(&mut w,"edge_bevel");let step=|segments|mn::Settings::StoneModifier{step:Step::EdgeBevel{id:bevel.clone(),width:1.5,segments,profile:None,bypass:false}};node(&mut w,&bevel).modeling=Some(step(1));
 edge(&d,&mut w,&bevel,0,&chip,"Geometry").unwrap();edge(&d,&mut w,&out,0,&bevel,"Geometry").unwrap();store(&mut d,&w).unwrap();
 let mut previous=render(&d);assert_ne!(raw.pixels,previous.pixels);
 for segments in 2..=5{node(&mut w,&bevel).modeling=Some(step(segments));store(&mut d,&w).unwrap();let image=render(&d);let changed=image.pixels.iter().zip(&previous.pixels).filter(|(a,b)|a!=b).count();assert!(changed>0);println!("Post-Chip segment {segments} changed {changed} actual pixels");previous=image;}
 node(&mut w,&bevel).modeling=Some(step(4));store(&mut d,&w).unwrap();let four=render(&d);
 node(&mut w,&smooth).modeling=Some(mn::Settings::SmoothSubdivision{levels:1,smoothing:0.7,crease:0.2});edge(&d,&mut w,&smooth,0,&bevel,"Geometry").unwrap();edge(&d,&mut w,&out,0,&smooth,"Geometry").unwrap();store(&mut d,&w).unwrap();
 let refined=render(&d);assert_ne!(refined.pixels,four.pixels);assert_eq!(render(&Document::parse(&d.serialize().unwrap()).unwrap()).pixels,refined.pixels);
 node(&mut w,&smooth).muted=true;store(&mut d,&w).unwrap();assert_eq!(render(&d).pixels,four.pixels);
 node(&mut w,&bevel).muted=true;store(&mut d,&w).unwrap();assert_eq!(render(&d).pixels,raw.pixels);
 node(&mut w,&bevel).muted=false;store(&mut d,&w).unwrap();assert_eq!(render(&d).pixels,four.pixels);
 node(&mut w,&smooth).muted=false;store(&mut d,&w).unwrap();assert_eq!(render(&d).pixels,refined.pixels);assert_eq!(source(&d,&cube),asset);
 if let Some(dir)=std::env::var_os("AF_R67_POSTCHIP_PROOF"){let dir=std::path::PathBuf::from(dir);std::fs::create_dir_all(&dir).unwrap();for(name,img)in[("chip",&raw),("bevel4",&four),("smooth",&refined)]{std::fs::write(dir.join(format!("{name}.png")),af::export::image_bytes(img,af::export::ImageFormat::Png8,None).unwrap()).unwrap();}}
}
