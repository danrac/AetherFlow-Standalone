// Actual native shader graph authoring and exclusive GPU witness.
use aetherflow_headless as af;
use af::{document::{Document,Time},workflows as wf,session::{Session,Command},surface_bump::Settings};
fn fixture()->(Document,String,String,String){
 let(mut d,cube)=af::starter::default_cube().unwrap();af::precision::set(&mut d,32).unwrap();
 let c=d.composition_mut();c.width=320;c.height=240;
 let l=c.layers.iter_mut().find(|l|l.id==cube).unwrap();l.object_transform.as_mut().unwrap().position=[160.,120.,0.];l.object_transform.as_mut().unwrap().scale=[1.1,0.9,0.08];
 let mut d=af::editor_camera::preview_document(&d,&af::editor_camera::Navigation{target:[160.,120.,0.],yaw:0.,pitch:0.,distance:700.,focal:Some(600.),..Default::default()}).unwrap();
 let light=d.composition_mut().layers.iter_mut().find(|l|l.light.is_some()).unwrap();light.object_transform.as_mut().unwrap().rotation=[0.,50.,0.];light.light.as_mut().unwrap().intensity=2.;
 af::editor::feature(&mut d,"render-engine-properties.v1");
 {let q=&mut d.composition_mut().render_engine.final_render;q.diffuse_bounce=false;q.scene_reflections=false;q.geometry_ao=false;q.direct_shadows=false;q.mapped_secondary=false;q.direct_lights=true;}
 let mut w=wf::new_workflow("surface-bump","Live Pitting Bump");w.width=256;w.height=256;
 let mut n=wf::new_node(&w,&format!("effect:{}",af::effects::FRACTAL_NOISE_ID));
 for(k,v)in [("fractal_type",13.),("tile_cells",16.),("seed",17.),("overflow",0.),("opacity",100.)]{n.effect.as_mut().unwrap().params.insert(k.into(),v);}
 let height=n.id.clone();w.nodes.push(n);
 let mut fine=wf::new_node(&w,&format!("effect:{}",af::effects::FRACTAL_NOISE_ID));
 for(k,v)in[("fractal_type",9.),("tile_cells",12.),("seed",62.),("overflow",0.)]{fine.effect.as_mut().unwrap().params.insert(k.into(),v);}
 let fid=fine.id.clone();w.nodes.push(fine);let mut maps=wf::new_node(&w,"texture_maps");maps.maps.as_mut().unwrap().normal_strength=1.2;let nid=maps.id.clone();w.nodes.push(maps);
 let mut obj=wf::new_node(&w,"object_layer");wf::bind(&d,&mut obj,&d.composition().id).unwrap();wf::bind_object_layer(&d,&mut obj,Some(&cube)).unwrap();let oid=obj.id.clone();w.nodes.push(obj);
 let mut material=wf::new_node(&w,"material");let surf=material.material.as_mut().unwrap();surf.enabled=true;surf.model=af::lighting::Model::MetallicRoughness;surf.color=[0.48;3];surf.roughness=0.42;surf.maps.bump=Some(Settings{distance:2.,..Default::default()});
 let mid=material.id.clone();w.nodes.push(material);let set=wf::new_node(&w,"set_material");let sid=set.id.clone();w.nodes.push(set);let out=wf::new_node(&w,"geometry_output");let output=out.id.clone();w.nodes.push(out);
 for(to,i,from,port)in[(&nid,0,&fid,"Image"),(&mid,1,&nid,"Normal"),(&mid,5,&height,"Image"),(&sid,0,&oid,"Geometry"),(&sid,1,&mid,"Material"),(&output,0,&sid,"Geometry")]{wf::connect_in_document(&d,&mut w,to,i,Some(wf::Link{node:from.clone(),port:port.into()})).unwrap();}
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
 d=af::geometry_material::apply_direct(&d,&w.id,&output).unwrap();d.validate().unwrap();
 (d,cube,mid,height)
}
fn edit(d:&Document,mid:&str,b:Option<Settings>)->Document{let mut next=d.clone();let mut book=wf::read(d).unwrap();book.workflows[0].nodes.iter_mut().find(|n|n.id==mid).unwrap().material.as_mut().unwrap().maps.bump=b;wf::store(&mut next,&book).unwrap();next}
#[test]fn residual_uv_metric_removes_realized_affine_slope(){
 let uv=[[0.,0.],[2.,0.],[1.,3.]];let h=uv.map(|q|q[0]*0.18+q[1]*0.11-0.5);let residual=af::surface_bump::uv_gradient(uv,h).unwrap();
 assert!((residual[0]-0.18).abs()<1e-6&&(residual[1]-0.11).abs()<1e-6);
 let basis=[[2.,0.,1.],[0.,3.,0.5]];let geo=[0.,0.,1.];let n=geo;
 assert_eq!(af::surface_bump::perturb(n,geo,basis,[0.,0.],Settings::default().pack()),n);
 assert_ne!(af::surface_bump::perturb(n,geo,basis,residual.map(f64::from),Settings::default().pack()),n);
}
fn combo(d:&Document,mid:&str)->Document{
 let mut next=d.clone();let mut b=wf::read(d).unwrap();let w=&mut b.workflows[0];
 let s=w.nodes.iter_mut().find(|n|n.id==mid).unwrap().material.as_mut().unwrap();s.maps.displacement_direction=af::lighting::DisplacementDirection::ClosedSurfaceNormal;s.maps.displacement=0.025;
 wf::store(&mut next,&b).unwrap();next.validate().unwrap();next
}
#[test]fn native_combo_graph_enrolls_residual_and_roundtrips(){
 let (mut d,cube,mid,_)=fixture();d.composition_mut().layers.iter_mut().find(|l|l.id==cube).unwrap().object_transform.as_mut().unwrap().scale=[0.75;3];if let Some(path)=std::env::var_os("AF_RESIDUAL_BUMP_UI_FIXTURE"){std::fs::write(path,d.serialize().unwrap()).unwrap();}let d=combo(&d,&mid);assert!(d.required_features.iter().any(|f|f==af::surface_bump::RESIDUAL_FEATURE));
 let s=af::lighting::surface(&d,&cube).unwrap();assert!(s.maps.active_bump().is_some()&&s.maps.has_height_displacement());assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
 let mut invalid=d.clone();invalid.required_features.retain(|f|f!=af::surface_bump::RESIDUAL_FEATURE);assert!(invalid.validate().is_err(),"legacy UV role scope must not silently expand");
 let mut sphere=d.clone();let aid=sphere.composition().layers.iter().find(|l|l.id==cube).unwrap().source.clone().unwrap();
 sphere.assets.iter_mut().find(|a|a.id==aid).unwrap().primitive.as_mut().unwrap().kind="sphere".into();assert!(sphere.validate().is_err(),"residual UV closed mapped role only certified actual native Cube");
 let shared=d.composition().layers.iter().find(|l|l.id==cube).unwrap().material.clone().unwrap();
 let(extra,other)=af::primitives::add(&d,"cube").unwrap();
 assert!(af::text3d::materials::assign(&extra,&[other],None,&shared).is_err(),"named UV residual true relief must not be reused on another owner without certification");


 let mut sess=Session::new(d.clone()).unwrap();let off=edit(&d,&mid,Some(Settings{enabled:false,..Default::default()}));assert!(af::lighting::surface(&off,&cube).unwrap().maps.has_height_displacement());sess.apply(sess.revision(),&[Command::ReplaceDocument{document:off}]).unwrap();sess.undo(sess.revision()).unwrap();assert_eq!(sess.document(),&d);
}
#[test]
#[ignore="exclusive GPU actual native geo+normal+bump shadow"]
fn native_closed_true_height_and_residual_shader_bump_independent(){
 let stock=std::path::PathBuf::from(std::env::var_os("AF_FRACTAL_STOCK_EFFECTS").unwrap());af::plugin_api::configure_external_effects(&stock,std::collections::BTreeSet::from([af::effects::FRACTAL_NOISE_ID.to_owned()])).unwrap();
 let(mut d,cube,mid,height)=fixture();let l=d.composition_mut().layers.iter_mut().find(|l|l.id==cube).unwrap();l.object_transform.as_mut().unwrap().scale=[0.75,0.75,0.75];
 let mut b=wf::read(&d).unwrap();let w=&mut b.workflows[0];let e=w.nodes.iter_mut().find(|n|n.id==height).unwrap().effect.as_mut().unwrap();for(k,v)in[("fractal_type",0.),("tile_cells",12.),("contrast",70.)]{e.params.insert(k.into(),v);}wf::store(&mut d,&b).unwrap();
 let d=combo(&d,&mid);let mut base=edit(&d,&mid,None);
 let draw=|d:&Document|{af::gpu_scene::take_used();let i=af::render::at_time_gpu_cancelable(d,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());i};
 let a=draw(&d);let b=draw(&base);
 assert!(a.pixels.iter().zip(&b.pixels).filter(|(a,b)|(0..3).any(|c|(a[c]-b[c]).abs()>0.001)).count()>20);
 assert!(a.pixels.iter().zip(&b.pixels).all(|(a,b)|a[3]==b[3]),"Bump must not move real geometry coverage");
 let zero=edit(&d,&mid,Some(Settings{strength:0.,..Default::default()}));assert_eq!(draw(&zero).pixels,b.pixels);
 let mut book=wf::read(&base).unwrap();book.workflows[0].nodes.iter_mut().find(|n|n.id==mid).unwrap().material.as_mut().unwrap().maps.displacement=0.;wf::store(&mut base,&book).unwrap();assert_ne!(draw(&base).pixels,b.pixels,"actual materialized Height changes geometry/light");
 let (mut with_receiver,receiver)=af::primitives::add(&d,"cube").unwrap();
 let l=with_receiver.composition_mut().layers.iter_mut().find(|l|l.id==receiver).unwrap();l.object_transform.as_mut().unwrap().position=[160.,120.,-145.];l.object_transform.as_mut().unwrap().scale=[2.,2.,0.01];
 with_receiver.composition_mut().render_engine.final_render.direct_shadows=true;
 for l in &mut with_receiver.composition_mut().layers{if let Some(light)=l.light.as_mut(){light.shadows=true;light.softness=0.;}}
 let no=edit(&with_receiver,&mid,None);let shadow_a=draw(&with_receiver);let shadow_b=draw(&no);
 // The actual unchanged shadow/receiver occupies pixels outside the original
 // cube silhouette; Bump only alters shaded cube pixels.
 let count=a.pixels.iter().zip(&shadow_a.pixels).zip(&shadow_b.pixels).filter(|((a,x),y)|a[3]==0.&&x[3]>0.&&x==y).count();
 assert!(count>100,"native unchanged receiver/shadow witness {count}");
 assert_eq!(draw(&Document::parse(&with_receiver.serialize().unwrap()).unwrap()).pixels,shadow_a.pixels);
}

fn projected_fixture()->(Document,String,String){
 let(mut d,cube,mid,_)=fixture();
 let root=std::path::PathBuf::from(std::env::var_os("AF_PROJECTED_BUMP_FIXTURE").expect("isolated test media root"));std::fs::create_dir_all(&root).unwrap();
 let png=root.join("projected-base.png");
 // True RGB still with no alpha channel, existing strict triplanar direct
 // still certificate requires opaque decoded source (not merely RGBA claims).
 image::RgbImage::from_pixel(16,16,image::Rgb([220,215,208])).save(&png).unwrap();
 d.assets.push(af::media::import(&png,&root.join("Media"),"actual-project-bump-base".into()).unwrap());
 af::editor::feature(&mut d,"media-sources.v1");af::editor::feature(&mut d,"project-items.v1");
 d.composition_mut().layers.iter_mut().find(|l|l.id==cube).unwrap().object_transform.as_mut().unwrap().scale=[0.75,0.75,0.75];
 let mut book=wf::read(&d).unwrap();let w=&mut book.workflows[0];
 let mut input=wf::new_node(w,"project_source");wf::bind(&d,&mut input,"actual-project-bump-base").unwrap();let image=input.id.clone();w.nodes.push(input);
 wf::connect_in_document(&d,w,&mid,0,Some(wf::Link{node:image,port:"Image".into()})).unwrap();
 w.nodes.iter_mut().find(|n|n.id==mid).unwrap().material.as_mut().unwrap().mapping.projection=af::mesh_texture::Projection::Triplanar;
 wf::store(&mut d,&book).unwrap();
 (d,cube,mid)
}
#[test]
fn projected_bump_typed_live_source_and_legacy_guard(){
 let(d,cube,mid)=projected_fixture();let s=af::lighting::surface(&d,&cube).unwrap();
 assert!(s.mapping.triplanar()&&s.maps.active_bump().is_some()&&s.texture.is_some());
 assert!(d.required_features.iter().any(|f|f==af::surface_bump::TRIPLANAR_FEATURE));
 let mut invalid=d.clone();invalid.required_features.retain(|f|f!=af::surface_bump::TRIPLANAR_FEATURE);assert!(invalid.validate().is_err());
 let c=combo(&d,&mid);assert_eq!(Document::parse(&c.serialize().unwrap()).unwrap(),c);
}
#[test]
#[ignore="exclusive GPU actual projected opaque native relief and independent bump"]
fn projected_actual_base_normal_true_height_and_bump(){
 let stock=std::path::PathBuf::from(std::env::var_os("AF_FRACTAL_STOCK_EFFECTS").unwrap());af::plugin_api::configure_external_effects(&stock,std::collections::BTreeSet::from([af::effects::FRACTAL_NOISE_ID.to_owned()])).unwrap();
 let(d,cube,mid)=projected_fixture();let s=af::lighting::surface(&d,&cube).unwrap();assert!(s.mapping.triplanar()&&s.maps.normal.is_none()&&s.maps.workflow.contains_key("Normal"));
 let draw=|d:&Document|{af::gpu_scene::take_used();let i=af::render::at_time_gpu_cancelable(d,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());i};
 for scene in [d.clone(),combo(&d,&mid)]{
  let baseline=edit(&scene,&mid,None);let a=draw(&scene);let b=draw(&baseline);
  assert!(a.pixels.iter().zip(&b.pixels).filter(|(a,b)|(0..3).any(|k|(a[k]-b[k]).abs()>0.001)).count()>20);
  assert!(a.pixels.iter().zip(&b.pixels).all(|(a,b)|a[3]==b[3]));
  let zero=edit(&scene,&mid,Some(Settings{strength:0.,..Default::default()}));assert_eq!(draw(&zero).pixels,b.pixels);
  assert_eq!(draw(&Document::parse(&scene.serialize().unwrap()).unwrap()).pixels,a.pixels);
 }
}

#[test]
#[ignore="exclusive native GPU actual off-camera projected/UV residual reflection"]
fn native_secondary_residual_bump_uses_actual_reflected_geometry(){
 let stock=std::path::PathBuf::from(std::env::var_os("AF_FRACTAL_STOCK_EFFECTS").unwrap());af::plugin_api::configure_external_effects(&stock,std::collections::BTreeSet::from([af::effects::FRACTAL_NOISE_ID.to_owned()])).unwrap();
 for projected in [false,true]{
 let (mut d,target,mid,_)=fixture();let light=d.composition().layers.iter().find(|l|l.light.is_some()).unwrap().id.clone();
 {let c=d.composition_mut();c.width=256;c.height=144;let l=c.layers.iter_mut().find(|l|l.id==target).unwrap();let p=l.object_transform.as_mut().unwrap();p.position=[305.,72.,200.];p.scale=[0.45;3];p.rotation=[0.,90.,0.];}
 // Use the same truly off-camera native target/mirror witness as the
 // qualified prior Bump-only case, no viewport navigation dependency.
 let mut d=af::scene3d::activate_camera(&d,None).unwrap();
 let (mut d,mirror)=af::primitives::add(&d,"cube").unwrap();
 let p=d.composition_mut().layers.iter_mut().find(|l|l.id==mirror).unwrap().object_transform.as_mut().unwrap();p.position=[128.,72.,0.];p.scale=[3.,3.,0.01];
 af::lighting::set(&mut d,&mirror,af::lighting::Surface{model:af::lighting::Model::MetallicRoughness,metallic:1.,color:[0.9;3],roughness:0.04,..Default::default()},af::lighting::Light{ambient:0.01,intensity:0.,fill:None,..Default::default()}).unwrap();
 d.composition_mut().layers.iter_mut().find(|l|l.id==light).unwrap().visible=false;
 let(mut d,lid)=af::scene_lights::create(&d,af::scene_lights::Kind::Point).unwrap();let l=d.composition_mut().layers.iter_mut().find(|l|l.id==lid).unwrap();l.object_transform.as_mut().unwrap().position=[235.,72.,200.];l.light.as_mut().unwrap().intensity=4.;l.light.as_mut().unwrap().distance=100.;
 af::editor::feature(&mut d,af::scene_render_settings::MAPPED_SECONDARY_FEATURE);
 let q=&mut d.composition_mut().render_engine.final_render;q.direct_lights=true;q.direct_shadows=false;q.geometry_ao=false;q.diffuse_bounce=false;q.environment_diffuse=false;q.environment_reflections=false;q.mapped_secondary=true;q.scene_reflections=true;
 if projected{
  let root=std::path::PathBuf::from(std::env::var_os("AF_PROJECTED_BUMP_FIXTURE").unwrap());std::fs::create_dir_all(&root).unwrap();let path=root.join("reflection-projected-base.png");
  image::RgbImage::from_pixel(16,16,image::Rgb([231,211,178])).save(&path).unwrap();
  d.assets.push(af::media::import(&path,&root.join("Media"),"reflection-projected-base".into()).unwrap());af::editor::feature(&mut d,"media-sources.v1");af::editor::feature(&mut d,"project-items.v1");
  let mut book=wf::read(&d).unwrap();let w=&mut book.workflows[0];let mut n=wf::new_node(w,"project_source");wf::bind(&d,&mut n,"reflection-projected-base").unwrap();let iid=n.id.clone();w.nodes.push(n);
  wf::connect_in_document(&d,w,&mid,0,Some(wf::Link{node:iid,port:"Image".into()})).unwrap();w.nodes.iter_mut().find(|n|n.id==mid).unwrap().material.as_mut().unwrap().mapping.projection=af::mesh_texture::Projection::Triplanar;
  wf::store(&mut d,&book).unwrap();
 }
 let mut book=wf::read(&d).unwrap();let s=book.workflows[0].nodes.iter_mut().find(|n|n.id==mid).unwrap().material.as_mut().unwrap();s.maps.displacement_direction=af::lighting::DisplacementDirection::ClosedSurfaceNormal;s.maps.displacement=0.005;wf::store(&mut d,&book).unwrap();
 let off=edit(&d,&mid,None);
 let draw=|d:&Document|{af::gpu_scene::take_used();let im=af::render::at_time_gpu_cancelable(d,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());im};
 let a=draw(&d);let b=draw(&off);let delta=a.pixels.iter().zip(&b.pixels).filter(|(a,b)|(0..3).any(|i|(a[i]-b[i]).abs()>0.001)).count();
 let mut no_a=d.clone();let mut no_b=off.clone();no_a.composition_mut().render_engine.final_render.scene_reflections=false;no_b.composition_mut().render_engine.final_render.scene_reflections=false;
 assert!(draw(&no_a).pixels==draw(&no_b).pixels,"reflected target must not be directly visible");assert!(delta>20,"actual residual reflected bump {delta} pixels, projected={projected}");
 println!("Native reflection-only residual Bump changed {delta} pixels; projected={projected}");
 }
}
