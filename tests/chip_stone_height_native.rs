use aetherflow_headless as af;
use af::{document::{Document,Time},editor,geometry::{self,Geometry},stone_modifiers::{Stack,Step,Source},lighting,creative,session::{Session,Command}};
fn at()->Time{Time::new(0,1).unwrap()}
fn fixture()->(Document,String){
 let(mut d,shape,_)=af::shape_contents::create_item_layer_at(&editor::blank(),false,[0.,0.],[300.,145.]).unwrap();
 let path=d.assets.iter_mut().find(|a|a.id==shape).unwrap().path_geometry.as_mut().unwrap();
 path.points=[[4.,4.],[292.,2.],[298.,138.],[2.,143.]].into_iter().flat_map(|p|[p;3]).collect();path.points[1]=[0.,15.];path.points[2]=[10.,1.];d.validate().unwrap();
 d.composition_mut().width=480;d.composition_mut().height=320;d.composition_mut().layers.clear();d.composition_mut().layer_order.clear();
 let g=Geometry::StoneModifiers(Stack{source:Source::Profile{shape,depth:45.},steps:vec![Step::FractureChip{id:"chip".into(),seed:17,count:2,depth:5.,scale:1.,irregularity:0.6,front_only:true,focus:None,bypass:false},Step::EdgeBevel{id:"bevel".into(),width:3.,segments:1,profile:None,bypass:false}]});
 let(mut d,id)=geometry::add_recipe(&d,g).unwrap();let l=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();let p=l.object_transform.as_mut().unwrap();p.position=[240.,155.,0.];p.rotation=[0.,0.,0.];
 lighting::set(&mut d,&id,lighting::Surface{model:lighting::Model::MetallicRoughness,color:[0.32;3],roughness:0.85,smooth:true,..Default::default()},lighting::Light{ambient:0.05,intensity:1.,direction:[0.2,-0.8,0.4],..Default::default()}).unwrap();
 (d,id)
}
fn edit(d:&Document,op:serde_json::Value)->Document{
 let op=serde_json::from_value::<creative::Operation>(op).unwrap();let root=std::env::temp_dir().canonicalize().unwrap();let res=creative::Resources::new(&root,Default::default()).unwrap();let mut s=Session::new(d.clone()).unwrap();let cmds=creative::commands(d,&d.composition().id,op,&res).unwrap();s.apply(s.revision(),&cmds).unwrap();s.document().clone()
}
fn configure_stock(){
 let root=std::path::PathBuf::from(std::env::var_os("AF_STONE_HEIGHT_STOCK").expect("exact native shipped package fixture"));
 af::plugin_api::configure_external_effects(&root,std::collections::BTreeSet::from(["com.aetherflow.builtin.voronoi-noise".into()])).unwrap();
}
fn graph(d:&Document,id:&str,amount:f64)->Document{
 let mut next=edit(d,serde_json::json!({"kind":"proceduralHeight","layer":id,"settings":{"pattern":{"kind":"voronoi","scale":26,"seed":19,"evolution":0.,"jitter":0.8},"resolution":[128,128],"displacement":amount,"direction":"closedSurfaceNormal"}}));
 let mut book=af::workflows::read(&next).unwrap();let n=book.workflows.iter_mut().flat_map(|w|w.nodes.iter_mut()).find(|n|n.id.starts_with("height-node-")).unwrap();let mut effect=af::effects::default_effect("com.aetherflow.builtin.voronoi-noise");let p=&mut effect.params;for(k,v)in [("scale",26.),("speed",0.),("seed",19.),("jitter",0.8),("mode",1.),("edge_width",2.),("edge_feather",3.),("edge_warp",1.)]{p.insert(k.into(),v);};assert!(af::effects::valid(&effect));n.effect=Some(effect);af::workflows::store(&mut next,&book).unwrap();next.validate().unwrap();next
}
#[test]
fn chip_cap_native_authored_height_subdivision_marker_undo_reopen_and_amount_limit(){
 configure_stock();let(d,id)=fixture();let l=d.composition().layers.iter().find(|l|l.id==id).unwrap();let limit=lighting::closed_relief_limit(&d,l).unwrap();assert!(limit>0.01);
 let relief=graph(&d,&id,limit*0.08);assert_eq!(relief.assets,d.assets);assert!(relief.required_features.iter().any(|f|f=="chip-stone-front-cap-height.v1"));
 let mut updated=relief.clone();let mut s=lighting::surface(&updated,&id).unwrap();s.maps.chip_cap_subdivisions=Some(3);lighting::set(&mut updated,&id,s,lighting::light(&relief)).unwrap();assert_eq!(lighting::surface(&updated,&id).unwrap().maps.chip_cap_subdivisions,Some(3));
 let reopened=Document::parse(&updated.serialize().unwrap()).unwrap();assert_eq!(reopened,updated);
 let mut undo=Session::new(relief.clone()).unwrap();undo.apply(0,&[Command::ReplaceDocument{document:updated.clone()}]).unwrap();undo.undo(1).unwrap();assert_eq!(undo.document(),&relief);
 let mut bad=updated.clone();bad.required_features.retain(|f|f!="chip-stone-front-cap-height.v1");assert!(bad.validate().is_err());
}
#[test]
#[ignore="actual native GPU exclusive; no user application"]
fn actual_chip_height_voronoi_graph_native_render_true_shape_and_shadow(){
 configure_stock();let(d,id)=fixture();let l=d.composition().layers.iter().find(|l|l.id==id).unwrap();let limit=lighting::closed_relief_limit(&d,l).unwrap();
 let d=edit(&d,serde_json::json!({"kind":"light","lightKind":"directional"}));
 let lid=d.composition().layers.iter().find(|l|l.light.is_some()).unwrap().id.clone();
 let mut d=edit(&d,serde_json::json!({"kind":"lightSettings","layer":lid,"settings":{"intensity":1.2,"color":[1,1,1],"shadows":true,"softness":0.}}));
 d.composition_mut().layers.iter_mut().find(|l|l.id==lid).unwrap().object_transform.as_mut().unwrap().rotation=[84.,0.,0.];
 let mut relief=graph(&d,&id,limit*0.15);let mut s=lighting::surface(&relief,&id).unwrap();s.maps.chip_cap_subdivisions=Some(3);lighting::set(&mut relief,&id,s,lighting::light(&d)).unwrap();
 let draw=|d:&Document|{af::gpu_scene::take_used();let p=af::profile_capture::begin();let im=af::render::at_time_gpu_preview_cancelable(d,at(),1,&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());(im,p.finish_report())};
 let (flat,_)=draw(&d);let(active,report)=draw(&relief);assert_ne!(flat.pixels,active.pixels);assert!(report.counters.iter().any(|c|c.label=="3D chip stone planar height cap refined faces"&&c.sum>0));assert!(report.counters.iter().any(|c|c.label=="3D closed relief authored faces"&&c.sum>=18432&&c.sum%18432==0));
 let mut unshadowed=relief.clone();unshadowed.composition_mut().layers.iter_mut().find(|l|l.id==lid).unwrap().light.as_mut().unwrap().shadows=false;
 let (no_shadow,_)=draw(&unshadowed);let mut flat_unshadowed=d.clone();flat_unshadowed.composition_mut().layers.iter_mut().find(|l|l.id==lid).unwrap().light.as_mut().unwrap().shadows=false;let (flat_no_shadow,_)=draw(&flat_unshadowed);
 let delta=active.pixels.iter().zip(&no_shadow.pixels).zip(flat.pixels.iter().zip(&flat_no_shadow.pixels)).filter(|((a,b),(c,d))|a[3]>0.9&&b[3]>0.9&&c[3]>0.9&&d[3]>0.9&&(a[0]-b[0]).abs()>0.002&&(c[0]-d[0]).abs()<0.0005).count();assert!(delta>0,"actual relief must reach cast shader not only shading");
 let mut opposite=relief.clone();opposite.composition_mut().layers.iter_mut().find(|l|l.id==lid).unwrap().object_transform.as_mut().unwrap().rotation=[-84.,0.,0.];let(reversed,_)=draw(&opposite);assert_ne!(active.pixels,reversed.pixels);
 assert_eq!(active.pixels,draw(&relief).0.pixels);assert_eq!(relief.assets,d.assets);
 eprintln!("Actual Voronoi native chip-cap Height 18432 triangles, {delta} cast-shadow-difference pixels, opposite lighting changes, repeat exact.");
}
