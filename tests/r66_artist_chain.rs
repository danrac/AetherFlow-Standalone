use aetherflow_headless as af;
use af::{document::{Document,Time},workflows as wf,geometry::{self,Geometry},modeling_nodes as mn,stone_modifiers::Step,mograph::{self,Node,Field,FieldBlend,FieldLayerSettings,SurfaceMode,SurfacePlacement}};
fn t()->Time{Time::new(0,1).unwrap()}
fn node<'a>(w:&'a mut wf::Workflow,id:&str)->&'a mut wf::Node{w.nodes.iter_mut().find(|n|n.id==id).unwrap()}
fn add(w:&mut wf::Workflow,k:&str)->String{let n=wf::new_node(w,k);let id=n.id.clone();w.nodes.push(n);id}
fn edge(d:&Document,w:&mut wf::Workflow,to:&str,i:usize,from:&str,port:&str){wf::connect_in_document(d,w,to,i,Some(wf::Link{node:from.into(),port:port.into()})).unwrap()}
fn store(d:&mut Document,w:&wf::Workflow){wf::store(d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();d.validate().unwrap()}
fn read(d:&Document)->wf::Workflow{wf::read(d).unwrap().workflows[0].clone()}
fn layer<'a>(d:&'a Document,id:&str)->&'a af::document::Layer{d.composition().layers.iter().find(|l|l.id==id).unwrap()}
fn field(id:&str,extent:f64,x:f64)->af::modifiers::Modifier{let mut f=af::modifiers::Modifier::new("field",id.into());f.node=Some(Node::Field(Field::Spherical));f.values.insert("extent".into(),extent);f.values.insert("x".into(),x);f}
fn chain()->(Document,wf::Workflow,String,String,String,String){
 let p=std::path::PathBuf::from(std::env::var_os("MAPPED_MATERIAL_RECOVERY").expect("Exact copied user's mapped R65 recovery"));let bytes=std::fs::read(&p).unwrap();let mut d=af::storage::open(&p).unwrap();let original=d.clone();let mut w=read(&d);
 let source=w.nodes.iter().find(|n|n.object_geometry).unwrap().object_layer.clone().unwrap();let ext=w.nodes.iter().find(|n|n.kind=="extrude_face").unwrap().id.clone();let smooth=w.nodes.iter().find(|n|n.kind=="smooth_subdivision").unwrap().id.clone();let set=w.nodes.iter().find(|n|n.kind=="set_material").unwrap().id.clone();let instance=w.nodes.iter().find(|n|n.mode=="nativeInstance").unwrap().id.clone();let owner=node(&mut w,&instance).object_layer.clone().unwrap();
 // Actual use of native library node factories and typed cable authoring.
 let profile=add(&mut w,"curve_profile_2d");use af::curve_profile_workflow::{Spec,Knot};
 node(&mut w,&profile).curve_profile=Some(Spec{closed:false,knots:vec![Knot{anchor:[100.,0.],incoming:[0.,0.],outgoing:[0.,55.]},Knot{anchor:[0.,100.],incoming:[55.,0.],outgoing:[0.,0.]}]});
 let bevel=add(&mut w,"edge_bevel");let bn=node(&mut w,&bevel);bn.mode="customBevelProfile".into();bn.inputs.resize(2,None);bn.modeling=Some(mn::Settings::StoneModifier{step:Step::EdgeBevel{id:bevel.clone(),width:1.5,segments:2,profile:None,bypass:false}});
 edge(&d,&mut w,&bevel,0,&ext,"Geometry");edge(&d,&mut w,&bevel,1,&profile,"Profile");node(&mut w,&smooth).modeling=Some(mn::Settings::SmoothSubdivision{levels:1,smoothing:1.,crease:0.});edge(&d,&mut w,&smooth,0,&bevel,"Geometry");
 let chip=add(&mut w,"fracture_chip");let Some(mn::Settings::StoneModifier{step:Step::FractureChip{count,depth,..}})=&mut node(&mut w,&chip).modeling else{panic!()};*count=1;*depth=5.;
 edge(&d,&mut w,&chip,0,&smooth,"Geometry");edge(&d,&mut w,&set,0,&chip,"Geometry");edge(&d,&mut w,&instance,0,&set,"Geometry");store(&mut d,&w);
 let asset=af::mograph3d::plan(&d,&owner,t(),af::parenting3d::IDENTITY).unwrap().source_item.to_owned();let recipe=geometry::recipe(d.assets.iter().find(|a|a.id==asset).unwrap()).unwrap();let actual=geometry::evaluate(&d,recipe,t()).unwrap();
 assert!(matches!(recipe,Geometry::MeshModifiers(_)));assert!(actual.lineage.iter().any(|l|l.generated.as_ref().is_some_and(|(id,_)|id==&bevel)));assert!(actual.lineage.iter().any(|l|l.generated.as_ref().is_some_and(|(id,_)|id==&chip)));
 assert_eq!(layer(&d,&source),layer(&original,&source));assert_eq!(layer(&d,&owner),layer(&original,&owner));
 let mat=af::geometry_material::instance_material_ids(&d,&owner).unwrap().0.unwrap();assert_eq!(af::text3d::materials::get(&d,&mat).unwrap().resolved(&d).unwrap().maps.recipes.len(),5);
 println!("Actual recovered taper→2D custom bevel→Smooth→Chip→mapped Set Material→Instance {} triangles",actual.mesh.1.len());
 // Existing controller receives a separate native target Geometry cable.
 let(mut next,target)=af::primitives::add(&d,"cube").unwrap();let p0=layer(&next,&source).object_transform.as_ref().unwrap().position;let target_layer=next.composition_mut().layers.iter_mut().find(|l|l.id==target).unwrap();target_layer.visible=false;let tr=target_layer.object_transform.as_mut().unwrap();tr.position=p0;tr.scale=[0.65;3];
 d=next;let mut target_node=wf::new_node(&w,"object_layer");wf::bind(&d,&mut target_node,&d.composition().id).unwrap();wf::bind_object_layer(&d,&mut target_node,Some(&target)).unwrap();let target_id=target_node.id.clone();w.nodes.push(target_node);
 af::mograph_instance_source::set_target_stage(&d,node(&mut w,&instance),Some("array-1")).unwrap();edge(&d,&mut w,&instance,1,&target_id,"Geometry");store(&mut d,&w);
 {let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();assert!(matches!(&l.modifiers[1].node,Some(Node::Surface{layer})if layer==&target));l.modifiers[1].surface_placement=Some(SurfacePlacement{mode:SurfaceMode::FaceCenters,align_normal:true,faces:None});l.modifiers[1].field_id=Some("r66-combined".into());
 let mut stack=af::modifiers::Modifier::new("field-stack","r66-combined".into());stack.node=Some(Node::FieldStack{sources:vec!["r66-first".into(),"r66-second".into()],blend:FieldBlend::Multiply});stack.set_field_layer("r66-second".into(),FieldLayerSettings{weight:0.5,inverted:true}).unwrap();
 l.modifiers.extend([field("r66-first",10000.,0.),field("r66-second",1.,-10000.),stack]);}
 for f in [mograph::UNIFIED_INSTANCE_FEATURE,mograph::SURFACE_PLACEMENT_FEATURE,mograph::FIELD_LAYER_FEATURE]{af::editor::feature(&mut d,f);}d.validate().unwrap();assert_eq!(af::mograph3d::plan(&d,&owner,t(),af::parenting3d::IDENTITY).unwrap().placements.len(),6);
 let noise=add(&mut w,"effect:voronoi");af::mograph_graph_density::set_target(&d,node(&mut w,&instance),Some("array-1")).unwrap();edge(&d,&mut w,&instance,2,&noise,"Image");store(&mut d,&w);
 assert_eq!(wf::inputs(node(&mut w,&instance)),vec!["Geometry","Target Geometry","Density"]);assert!(layer(&d,&owner).modifiers[1].surface_density_workflow.is_some());assert_eq!(d.composition().layers.len(),original.composition().layers.len()+1);assert_eq!(std::fs::read(&p).unwrap(),bytes);assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
 assert_eq!(af::geometry_material::instance_material_ids(&d,&owner).unwrap().0.as_deref(),Some(mat.as_str()));
 let mut s=af::session::Session::new(original.clone()).unwrap();s.apply(s.revision(),&[af::session::Command::ReplaceDocument{document:d.clone()}]).unwrap();s.undo(s.revision()).unwrap();assert_eq!(s.document(),&original);s.redo(s.revision()).unwrap();assert_eq!(s.document(),&d);
 (d,w,owner,source,instance,asset)
}
#[test]
fn exact_recovered_artist_chain_library_and_typed_actual_geometry_material_instance(){let _=chain();}
#[test]
#[ignore="exclusive native Metal final integrated chain"]
fn actual_integrated_artist_chain_material_density_field_native_render(){
 let effects=std::env::var_os("AFS_STOCK_EFFECTS").unwrap();af::plugin_api::configure_external_effects(std::path::Path::new(&effects),std::collections::BTreeSet::from(["com.aetherflow.builtin.voronoi-noise".into()])).unwrap();
 let(mut d,mut w,owner,source,instance,_)=chain();let center=layer(&d,&source).object_transform.as_ref().unwrap().position;
 d.composition_mut().width=320;d.composition_mut().height=240;let l=d.composition_mut().layers.iter_mut().find(|l|l.id==source).unwrap();l.visible=false;l.object_transform.as_mut().unwrap().scale=[0.13;3];
 let q=&mut d.composition_mut().render_engine.final_render;q.diffuse_bounce=false;q.scene_reflections=false;q.geometry_ao=false;q.mapped_secondary=false;q.direct_shadows=false;af::editor::feature(&mut d,"render-engine-properties.v1");
 d=af::editor_camera::preview_document(&d,&af::editor_camera::Navigation{target:center,yaw:30.,pitch:20.,distance:650.,focal:Some(300.),..Default::default()}).unwrap();
 let draw=|d:&Document|{af::gpu_scene::take_used();let im=af::render::at_time_gpu_cancelable(d,t(),&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());im};
 let before=draw(&d);assert!(before.pixels.iter().any(|p|p[3]>0.8),"actual mapped placed chipped objects visible");
 let original=w.clone();wf::connect_in_document(&d,&mut w,&instance,2,None).unwrap();store(&mut d,&w);let full=draw(&d);
 assert_ne!(before.pixels,full.pixels,"native procedural density changes actual placed mapped object pixels");
 store(&mut d,&original);assert_eq!(draw(&d).pixels,before.pixels);assert!(af::geometry_material::instance_material_ids(&d,&owner).is_some());
}
