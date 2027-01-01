use aetherflow_headless as af;
use af::{document::{Document,Time,ProjectItem},workflows as wf,geometry_material as gm,session::{Session,Command}};
fn t()->Time{Time::new(0,1).unwrap()}
fn n<'a>(w:&'a mut wf::Workflow,id:&str)->&'a mut wf::Node{w.nodes.iter_mut().find(|n|n.id==id).unwrap()}
fn add(w:&mut wf::Workflow,k:&str)->String{let v=wf::new_node(w,k);let id=v.id.clone();w.nodes.push(v);id}
fn edge(d:&Document,w:&mut wf::Workflow,to:&str,i:usize,from:&str,port:&str){wf::connect_in_document(d,w,to,i,Some(wf::Link{node:from.into(),port:port.into()})).unwrap()}
fn store(d:&mut Document,w:&wf::Workflow)->Result<(),String>{wf::store(d,&wf::Book{version:1,workflows:vec![w.clone()]})?;d.validate().map_err(|e|e.to_string())}
fn layer<'a>(d:&'a Document,id:&str)->&'a af::document::Layer{d.composition().layers.iter().find(|l|l.id==id).unwrap()}
fn lm<'a>(d:&'a mut Document,id:&str)->&'a mut af::document::Layer{d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap()}
fn item(d:&mut Document,id:&str,path:&std::path::Path){
 d.assets.push(ProjectItem{id:id.into(),name:id.into(),kind:"image".into(),size:[96.,96.],color_linear:[1.;4],path:Some(path.to_str().unwrap().into()),duration:None,path_geometry:None,shape:None,primitive:None});
}
fn maps(d:&mut Document){
 let path=std::env::temp_dir().join(format!("r67-relief-native-{}",std::process::id()));std::fs::create_dir_all(&path).unwrap();
 for (id,which) in [("relief-base",0),("relief-neutral",1),("relief-three",2),("relief-asym",3)]{
  let f=path.join(format!("{id}.png"));let im=image::ImageBuffer::<image::Rgb<u16>,_>::from_fn(96,96,|x,y|{
   let v=match which{0=>45000,1=>32768,2=>if x<32{16384}else if x<64{32768}else{49151},_=>if (18..42).contains(&x)&&(36..66).contains(&y){49151}else{32768}};image::Rgb([v;3])});
  im.save(&f).unwrap();item(d,id,&f);
 }
 for f in ["media-sources.v1","project-items.v1","render-engine-properties.v1"]{af::editor::feature(d,f);}
}
fn fixture()->(Document,wf::Workflow,String,String,String,String,String,String){
 let(mut d,source)=af::starter::default_cube().unwrap();{let c=d.composition_mut();c.width=384;c.height=256;}
 let raw=lm(&mut d,&source);raw.visible=false;let p=raw.object_transform.as_mut().unwrap();p.position=[135.,128.,0.];p.rotation=[0.;3];p.scale=[0.45;3];
 maps(&mut d);let mut w=wf::new_workflow("r67-instance-relief","Independent native Cube relief");w.width=96;w.height=96;
 let mut node=wf::new_node(&w,"object_layer");wf::bind(&d,&mut node,&d.composition().id).unwrap();wf::bind_object_layer(&d,&mut node,Some(&source)).unwrap();let raw=node.id.clone();w.nodes.push(node);
 let mut asset=|id:&str|{let mut n=wf::new_node(&w,"project_source");wf::bind(&d,&mut n,id).unwrap();let out=n.id.clone();w.nodes.push(n);out};
 let base=asset("relief-base");let neutral=asset("relief-neutral");let three=asset("relief-three");let asym=asset("relief-asym");
 let mat=add(&mut w,"material");let s=n(&mut w,&mat).material.as_mut().unwrap();s.mapping.projection=af::mesh_texture::Projection::Triplanar;s.maps.displacement_direction=af::lighting::DisplacementDirection::ClosedSurfaceNormal;s.maps.displacement=4./(layer(&d,&source).size[0].min(layer(&d,&source).size[1])*0.32);s.smooth=false;
 edge(&d,&mut w,&mat,0,&base,"Image");edge(&d,&mut w,&mat,5,&neutral,"Image");
 let set=add(&mut w,"set_material");edge(&d,&mut w,&set,0,&raw,"Geometry");edge(&d,&mut w,&set,1,&mat,"Material");
 let instance=add(&mut w,"instance_source");edge(&d,&mut w,&instance,0,&set,"Geometry");
 let original=layer(&d,&source).clone();store(&mut d,&w).unwrap();let book=wf::read(&d).unwrap();let w=book.workflows[0].clone();let owner=w.nodes.iter().find(|n|n.id==instance).unwrap().object_layer.clone().unwrap();
 let l=lm(&mut d,&owner);l.modifiers[1].copies=2;l.modifiers[1].values.insert("x".into(),115.);
 assert_eq!(layer(&d,&source),&original);assert!(d.required_features.iter().any(|f|f==gm::INSTANCE_RELIEF_FEATURE));
 let q=&mut d.composition_mut().render_engine.final_render;q.diffuse_bounce=false;q.scene_reflections=false;q.geometry_ao=false;q.direct_shadows=false;q.mapped_secondary=false;
 d.validate().unwrap();
 if let Some(path)=std::env::var_os("AF_RELIEF_UI_FIXTURE"){let path=std::path::PathBuf::from(path);if !path.exists(){af::storage::atomic_write_new(&path,&d.serialize().unwrap()).unwrap();assert_eq!(af::storage::open(&path).unwrap(),d);}}
 (d,w,owner,source,mat,neutral,three,asym)
}
fn camera(d:&Document)->Document{af::editor_camera::preview_document(d,&af::editor_camera::Navigation{target:[192.,128.,0.],yaw:22.,pitch:18.,distance:430.,focal:Some(480.),..Default::default()}).unwrap()}
fn draw(d:&Document)->af::render::Image{af::render::at_time(d,t()).unwrap()}
fn gpu(d:&Document,time:Time)->af::render::Image{af::gpu_scene::take_used();let im=af::render::at_time_gpu_cancelable(d,time,&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());im}
fn set_amount(w:&mut wf::Workflow,mat:&str,v:f64){n(w,mat).material.as_mut().unwrap().maps.displacement=v;}
fn gain(d:&Document,source:&str)->f64{4./(layer(d,source).size[0].min(layer(d,source).size[1])*0.32)}
#[test]
fn raw_cube_authoring_save_reopen_undo_and_explicit_processed_refusal(){
 let(d,w,owner,source,mat,_,_,_)=fixture();let raw=layer(&d,&source).clone();let mut bad=d.clone();bad.required_features.retain(|f|f!=gm::INSTANCE_RELIEF_FEATURE);assert!(bad.validate().is_err());
 let mut stale=d.clone();let mut w2=w.clone();let set=w.nodes.iter().find(|n|n.kind=="set_material").unwrap().id.clone();let src=w.nodes.iter().find(|n|n.object_geometry).unwrap().id.clone();let smooth=add(&mut w2,"smooth_subdivision");edge(&d,&mut w2,&smooth,0,&src,"Geometry");edge(&d,&mut w2,&set,0,&smooth,"Geometry");let err=store(&mut stale,&w2).unwrap_err();assert!(err.contains("unmodified native Cube"),"{err}");assert_eq!(stale,d);
 let mut no=d.clone();let mut w2=w.clone();set_amount(&mut w2,&mat,0.);store(&mut no,&w2).unwrap();assert_eq!(layer(&no,&source),&raw);assert_eq!(layer(&no,&owner),layer(&d,&owner));
 let mut s=Session::new(no.clone()).unwrap();s.apply(s.revision(),&[Command::ReplaceDocument{document:d.clone()}]).unwrap();s.undo(s.revision()).unwrap();assert_eq!(s.document(),&no);s.redo(s.revision()).unwrap();assert_eq!(s.document(),&d);assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
 let mut excess=d.clone();lm(&mut excess,&owner).modifiers[1].copies=17;let err=af::render::at_time(&excess,t()).unwrap_err();assert_eq!(err.code,"LIMIT_EXCEEDED");assert!(err.message.contains("at most 16"),"{}",err.message);
}
#[cfg(afs_mograph3d_delay_diagnostic)]
fn casters(d:&Document,owner:&str)->Vec<af::scene_lights::Occluder>{af::mograph3d::instance_relief_cpu_casters(d,owner,t()).unwrap()}
#[test]
#[cfg(afs_mograph3d_delay_diagnostic)]
fn actual_plateau_signed_native_casters_and_object_local_pose(){
 use af::parenting3d as m;
 let(mut d,mut w,owner,source,mat,neutral,three,asym)=fixture();let flat=casters(&d,&owner);assert_eq!(flat.len(),6144);
 edge(&d,&mut w,&mat,5,&three,"Image");store(&mut d,&w).unwrap();let raised=casters(&d,&owner);assert_eq!(raised.len(),flat.len());
 let plan=af::mograph3d::plan(&d,&owner,t(),m::IDENTITY).unwrap();let inv:Vec<_>=plan.placements.iter().map(|p|m::inverse(p.world).unwrap()).collect();
 let mut levels=[0;3];let expected=[-1.,0.,1.];
 // On an interior positive-Z source face, source-local X selects exact
 // left/middle/right plateaus. Actual world-caster position displacement
 // is measured relative to the same refined neutral geometry.
 for (i,(a,b)) in flat.iter().zip(&raised).enumerate(){for(k,p)in a.iter().enumerate(){
  let local=m::point(inv[i/(flat.len()/2)],*p);let q=m::point(inv[i/(flat.len()/2)],b[k]);
  let half=layer(&d,&source).size[0].min(layer(&d,&source).size[1])*0.32*0.45;
  if (local[2]-half).abs()>0.01||local[1].abs()>half*0.50||local[0].abs()>half*0.7{continue;}
  let x=local[0]/half;let j=if x < -0.42{0}else if x.abs()<0.2{1}else if x>0.42{2}else{continue};
  assert!((q[2]-local[2]-expected[j]).abs()<0.03,"plateau {j}, local {local:?}, raised {q:?}");levels[j]+=1;
 }}
 assert!(levels.iter().all(|v|*v>20),"actual signed plateau vertices {levels:?}");
 let saved=raised.clone();n(&mut w,&mat).material.as_mut().unwrap().color=[0.1,0.7,0.4];store(&mut d,&w).unwrap();assert_eq!(casters(&d,&owner),saved,"base color must not move actual native caster geometry");
 edge(&d,&mut w,&mat,5,&asym,"Image");store(&mut d,&w).unwrap();let geometry=casters(&d,&owner);
 let old=af::mograph3d::plan(&d,&owner,t(),m::IDENTITY).unwrap();let old_inv:Vec<_>=old.placements.iter().map(|p|m::inverse(p.world).unwrap()).collect();
 let ctl=lm(&mut d,&owner);ctl.object_transform.as_mut().unwrap().rotation=[0.,0.,31.];ctl.object_transform.as_mut().unwrap().position=[34.,-17.,15.];
 let new=af::mograph3d::plan(&d,&owner,t(),m::IDENTITY).unwrap();let moved=casters(&d,&owner);assert_ne!(moved,geometry);let new_inv:Vec<_>=new.placements.iter().map(|p|m::inverse(p.world).unwrap()).collect();
 for (i,(a,b)) in geometry.iter().zip(&moved).enumerate(){let j=i/(geometry.len()/2);for(k,p)in a.iter().enumerate(){let a=m::point(old_inv[j],*p);let b=m::point(new_inv[j],b[k]);assert!((0..3).all(|axis|(a[axis]-b[axis]).abs()<1e-5));}}
 println!("Native caster relief: signed plateaus {levels:?}, exact world gain4; asymmetric mark remains object-local across translated/rotated placements");
 edge(&d,&mut w,&mat,5,&neutral,"Image");store(&mut d,&w).unwrap();assert_ne!(casters(&d,&owner),moved);assert!(gain(&d,&source)>0.);
}
fn pixel_proof(draw:&impl Fn(&Document)->af::render::Image){
 let(d,mut w,owner,source,mat,_,three,_)=fixture();let mut d=camera(&d);let size=gain(&d,&source);set_amount(&mut w,&mat,0.);store(&mut d,&w).unwrap();
 let bypass=draw(&d);assert!(bypass.pixels.iter().any(|p|p[3]>0.9));
 edge(&d,&mut w,&mat,5,&three,"Image");set_amount(&mut w,&mat,size);store(&mut d,&w).unwrap();let relief=draw(&d);
 assert_ne!(bypass.pixels,relief.pixels);let alpha=relief.pixels.iter().zip(&bypass.pixels).filter(|(a,b)|a[3]!=b[3]).count();assert!(alpha>0,"true relief changes silhouette coverage {alpha}");
 let before=d.clone();n(&mut w,&mat).material.as_mut().unwrap().color=[0.3,0.7,0.1];store(&mut d,&w).unwrap();let recolored=draw(&d);assert_ne!(recolored.pixels,relief.pixels);assert!(recolored.pixels.iter().zip(&relief.pixels).all(|(a,b)|a[3]==b[3]));assert_eq!(layer(&d,&source),layer(&before,&source));assert_eq!(layer(&d,&owner),layer(&before,&owner));
 n(&mut w,&mat).material.as_mut().unwrap().color=[1.;3];set_amount(&mut w,&mat,0.);store(&mut d,&w).unwrap();assert_eq!(draw(&d).pixels,bypass.pixels);
 let map=add(&mut w,"texture_maps");edge(&d,&mut w,&map,0,&three,"Image");edge(&d,&mut w,&mat,1,&map,"Normal");store(&mut d,&w).unwrap();let bump=draw(&d);assert_ne!(bump.pixels,bypass.pixels);assert!(bump.pixels.iter().zip(&bypass.pixels).all(|(a,b)|a[3]==b[3]),"bump-only cannot change actual silhouette");
 println!("Gain4 real native relief altered {alpha} silhouette pixels; base color and bump-only retain physical coverage; exact bypass");
}
#[test]fn real_native_relief_cpu_silhouette_and_bump(){pixel_proof(&draw);}
#[test]#[ignore="Exclusive native Metal"]fn real_native_relief_gpu_silhouette_and_bump(){
 pixel_proof(&|d|gpu(d,t()));
 let(d,mut w,_,_,mat,_,three,_)=fixture();let mut d=camera(&d);edge(&d,&mut w,&mat,5,&three,"Image");store(&mut d,&w).unwrap();
 let preview=|d:&Document|af::render::at_time_gpu_preview_cancelable(d,t(),1,&||false).unwrap().readback_image().unwrap();
 let shaded=preview(&d);let mut layout=d.clone();af::scene_render_settings::request_layout_viewport(&mut layout);let a=preview(&layout);
 assert_eq!(a.width,shaded.width);assert!(a.pixels.iter().zip(&shaded.pixels).all(|(a,b)|a[3]==b[3]),"actual closed relief persists in Layout");
 set_amount(&mut w,&mat,0.);store(&mut d,&w).unwrap();af::scene_render_settings::request_layout_viewport(&mut d);let b=preview(&d);
 assert_ne!(a.pixels,b.pixels,"Layout must retain physical controller Height, not original source");
}
#[test]#[ignore="Exclusive Metal: actual receiver/grazing shadow and animated graph Height"]
fn real_relief_shadow_receiver_and_animated_height_time(){
 let(d,mut w,owner,source,mat,_,three,_)=fixture();let (mut d,wall)=af::primitives::add(&d,"cube").unwrap();
 {let p=lm(&mut d,&wall).object_transform.as_mut().unwrap();p.position=[295.,128.,0.];p.scale=[0.01,2.5,2.5];}
 lm(&mut d,&owner).modifiers[1].copies=1;lm(&mut d,&source).object_transform.as_mut().unwrap().position=[90.,128.,0.];
 {let c=d.composition_mut();c.width=512;c.height=384;for l in &mut c.layers{if l.light.is_some(){l.visible=false;}}}
 af::lighting::set(&mut d,&wall,af::lighting::Surface{enabled:true,color:[0.6;3],model:af::lighting::Model::MetallicRoughness,roughness:0.8,..Default::default()},af::lighting::Light{ambient:0.08,intensity:0.,..Default::default()}).unwrap();
 let(mut d,light)=af::scene_lights::create(&d,af::scene_lights::Kind::Directional).unwrap();let l=lm(&mut d,&light);l.light.as_mut().unwrap().intensity=2.;l.light.as_mut().unwrap().shadows=true;l.object_transform.as_mut().unwrap().rotation=[0.,-90.,0.];
 {let q=&mut d.composition_mut().render_engine.final_render;q.direct_lights=true;q.direct_shadows=true;}
 let mut d=af::editor_camera::preview_document(&d,&af::editor_camera::Navigation{target:[295.,128.,0.],yaw:-62.,pitch:0.,distance:430.,focal:Some(620.),..Default::default()}).unwrap();
 let amount=gain(&d,&source);edge(&d,&mut w,&mat,5,&three,"Image");set_amount(&mut w,&mat,0.);store(&mut d,&w).unwrap();
 let shadow_pair=|d:&Document|{let a=gpu(d,t());let mut off=d.clone();off.composition_mut().render_engine.final_render.direct_shadows=false;let b=gpu(&off,t());(a,b)};
 let (a,offa)=shadow_pair(&d);set_amount(&mut w,&mat,amount);store(&mut d,&w).unwrap();let (b,offb)=shadow_pair(&d);
 // In unchanged unshadowed gray receiver pixels, only real secondary caster
 // silhouette can change the shadow. Do not count direct shaded relief.
 let changed=a.pixels.iter().zip(&b.pixels).zip(offa.pixels.iter().zip(&offb.pixels)).filter(|((a,b),(oa,ob))|{
    (0..4).all(|i|(oa[i]-ob[i]).abs()<1e-6)&&oa[3]>0.99&&(oa[0]-oa[1]).abs()<1e-5&&(oa[1]-oa[2]).abs()<1e-5&&(a[0]-b[0]).abs()>0.003
 }).count();
 let any=a.pixels.iter().zip(&b.pixels).filter(|(a,b)|a!=b).count();
 let first_shadow=a.pixels.iter().zip(&offa.pixels).filter(|(a,b)|a!=b).count();
 let second_shadow=b.pixels.iter().zip(&offb.pixels).filter(|(a,b)|a!=b).count();
 println!("Actual relief grazing receiver {changed}, total scene delta {any}, shadow affected bypass/relief {first_shadow}/{second_shadow}");
 assert!(changed>0,"actual unchanged gray receiver had relief-dependent grazing shadow {changed}");
 set_amount(&mut w,&mat,0.);store(&mut d,&w).unwrap();assert_eq!(gpu(&d,t()).pixels,a.pixels);
 let effects=std::path::PathBuf::from(std::env::var_os("AFS_STOCK_EFFECTS").unwrap());af::plugin_api::configure_external_effects(&effects,std::collections::BTreeSet::from(["com.aetherflow.builtin.voronoi-noise".into()])).unwrap();
 let noise=add(&mut w,"effect:voronoi");let e=n(&mut w,&noise).effect.as_mut().unwrap();e.params.insert("speed".into(),0.7);e.params.insert("scale".into(),45.);e.params.insert("seed".into(),19.);
 edge(&d,&mut w,&mat,5,&noise,"Image");set_amount(&mut w,&mat,amount);store(&mut d,&w).unwrap();
 let time=Time::new(1,2).unwrap();let live=gpu(&d,time);let placements=af::mograph3d::plan(&d,&owner,time,af::parenting3d::IDENTITY).unwrap().placements.iter().map(|p|p.world).collect::<Vec<_>>();
 n(&mut w,&noise).effect.as_mut().unwrap().params.insert("speed".into(),0.);store(&mut d,&w).unwrap();let still=gpu(&d,time);assert_ne!(live.pixels,still.pixels);assert_eq!(af::mograph3d::plan(&d,&owner,time,af::parenting3d::IDENTITY).unwrap().placements.iter().map(|p|p.world).collect::<Vec<_>>(),placements);
 n(&mut w,&noise).effect.as_mut().unwrap().params.insert("speed".into(),0.7);store(&mut d,&w).unwrap();assert_eq!(gpu(&d,time).pixels,live.pixels);
 println!("Native physical Height caster changed {changed} unchanged gray receiver pixels; dynamic graph Height same-pose temporal restore exact");
}
fn field_zero_fixture()->(Document,String){
 let(mut d,mut w,owner,source,mat,_,three,_)=fixture();edge(&d,&mut w,&mat,5,&three,"Image");store(&mut d,&w).unwrap();
 let(mut d,target)=af::primitives::add(&d,"cube").unwrap();
 for (id,scale) in [(&source,[0.11;3]),(&target,[0.58;3])]{let l=lm(&mut d,id);l.visible=false;let o=l.object_transform.as_mut().unwrap();o.position=[192.,128.,0.];o.scale=scale;}
 set_amount(&mut w,&mat,0.005);store(&mut d,&w).unwrap();
 af::editor::feature(&mut d,af::mograph::UNIFIED_INSTANCE_FEATURE);
 let ctl=lm(&mut d,&owner);ctl.modifiers[1].kind="surface".into();ctl.modifiers[1].node=Some(af::mograph::Node::Surface{layer:target});ctl.modifiers[1].copies=8;ctl.modifiers[1].field_id=Some("r67-zero".into());
 let mut field=af::modifiers::Modifier::new("field","r67-zero".into());field.node=Some(af::mograph::Node::Field(af::mograph::Field::Spherical));field.values.insert("extent".into(),1.);field.values.insert("x".into(),-9000.);ctl.modifiers.push(field);
 d.validate().unwrap();let p=af::mograph3d::plan(&d,&owner,t(),af::parenting3d::IDENTITY).unwrap().placements;assert_eq!(p.len(),8);assert!(p.iter().all(|p|p.opacity==0.));
 (camera(&d),owner)
}
fn zero_pixels(draw:&impl Fn(&Document)->af::Result<af::render::Image>){
 let (mut d,owner)=field_zero_fixture();let zero=draw(&d).unwrap();let mut hidden=d.clone();lm(&mut hidden,&owner).visible=false;
 assert_eq!(draw(&hidden).unwrap().pixels,zero.pixels,"exact zero mask matches controller hidden");
 lm(&mut d,&owner).modifiers[1].field_id=None;let visible=draw(&d).unwrap();assert_ne!(visible.pixels,zero.pixels);
 lm(&mut d,&owner).opacity=0.5;assert!(draw(&d).unwrap_err().code=="UNSUPPORTED_MATERIAL","fractional projected placement must still refuse");
 lm(&mut d,&owner).opacity=1.;lm(&mut d,&owner).modifiers[1].field_id=Some("r67-zero".into());assert_eq!(draw(&d).unwrap().pixels,zero.pixels);
 println!("Actual field retained eight exact zero IDs; native render equals controller hidden, disconnect restore visible, fractional refuses");
}
#[test]fn zero_field_native_cpu_exact_and_fractional_refusal(){
 zero_pixels(&|d|af::render::at_time(d,t()));
 #[cfg(afs_mograph3d_delay_diagnostic)]{let(d,owner)=field_zero_fixture();assert!(casters(&d,&owner).is_empty());}
}
#[test]#[ignore="Exclusive Metal"]fn zero_field_native_gpu_exact_and_fractional_refusal(){
 zero_pixels(&|d|{af::gpu_scene::take_used();let im=af::render::at_time_gpu_cancelable(d,t(),&||false)?.readback_image()?;
 if d.composition().layers.iter().any(|l|af::mograph3d::generator(l)&&l.visible&&af::mograph3d::plan(d,&l.id,t(),af::parenting3d::IDENTITY).is_ok_and(|b|b.placements.iter().any(|p|p.opacity==1.))){assert!(af::gpu_scene::take_used());}Ok(im)});
}
