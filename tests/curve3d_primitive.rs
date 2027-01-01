use aetherflow_headless::{curve3d::{self as cv,Curve},document::{Document,Time},editor,geometry,profile_solid::{Form,Solid},mograph,modifiers,storage,session::{Session,Command},workflows as wf};
fn t()->Time{Time::new(0,1).unwrap()}
fn layer<'a>(d:&'a Document,id:&str)->&'a aetherflow_headless::document::Layer{d.composition().layers.iter().find(|l|l.id==id).unwrap()}
fn source(d:&Document,id:&str)->String{layer(d,id).source.clone().unwrap()}
fn close(a:[f64;3],b:[f64;3]){assert!(a.into_iter().zip(b).all(|(a,b)|(a-b).abs()<1e-8),"{a:?} != {b:?}");}
#[test]
fn native_default_curve_is_centered_editable_and_modeling_consumes_same_guide(){
 let (d,id)=cv::create(&editor::blank()).unwrap();let l=layer(&d,&id);
 assert!(l.scene_3d&&l.spatial_coordinates);assert_eq!(l.kind,"null");
 let c=cv::get(&d,l).unwrap();assert_eq!(c,Curve::default());
 close(l.object_transform.as_ref().unwrap().position,[d.composition().width as f64/2.,d.composition().height as f64/2.,0.]);
 assert!(c.table(cv::world(&d,l,t()).unwrap(),t()).unwrap().frames.len()>3);
 let mut path=modifiers::Modifier::new("path","rail-test".into());path.node=Some(mograph::Node::Path{layer:id.clone(),orient:true,wrap:false});path.copies=4;
 path.values.insert("offset".into(),0.);
 let frames=aetherflow_headless::mograph3d::path_frames(Some(&d),&path,t()).unwrap();
 assert_eq!(frames.len(),4);assert_ne!(frames[0],frames[3]);
 let (d,shape,_)=aetherflow_headless::shape_contents::create_item_layer_at(&d,false,[0.,0.],[8.,4.]).unwrap();
 let solid=Solid{shape,guide:Some(source(&d,&id)),form:Form::Sweep{segments:24,scale:1.},metric_uvs:false,edge_relief:false,linear_levels:None,fine_relief:false};
 let mesh=geometry::evaluate(&d,&geometry::Geometry::Solid(solid),t()).unwrap();assert!(mesh.mesh.0.len()>3&&mesh.mesh.1.len()>3);
 let mut w=wf::new_workflow("curve-creation","Modeling");
 let mut n=wf::new_node(&w,"curve_guide");
 let (mut d,guide)=cv::create_guide_node(&d,&mut n).unwrap();
 assert_eq!(n.item.as_deref(),layer(&d,&guide).source.as_deref());assert!(wf::source_has_port(&n,"Curve3D"));
 assert_eq!(cv::get(&d,layer(&d,&guide)).unwrap(),Curve::default());
 w.nodes.push(n);wf::store(&mut d,&wf::Book{version:1,workflows:vec![w]}).unwrap();d.validate().unwrap();
 assert_eq!(storage::parse_project(&d.serialize().unwrap()).unwrap(),d);
}
#[test]
fn native_convert_bezier_preserves_exact_world_controls_and_original_with_undo_save(){
 let(mut d,sid,id)=aetherflow_headless::shape_contents::create_item_layer_at(&editor::blank(),false,[30.,40.],[200.,150.]).unwrap();
 let points=vec![[10.,40.],[0.,35.],[55.,10.],[115.,60.],[80.,5.],[140.,120.],[190.,125.],[155.,135.],[200.,125.]];
 let a=d.assets.iter_mut().find(|a|a.id==sid).unwrap();a.path_geometry.as_mut().unwrap().closed=false;a.path_geometry.as_mut().unwrap().points=points.clone();
 let l=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();l.position=[210.,190.];l.transform.anchor=[70.,60.];l.transform.scale=[1.4,0.72];l.transform.rotation=31.;d.validate().unwrap();
 let original=d.clone();
 let(d2,rail)=cv::convert_2d_layer(&d,&id,t()).unwrap();let l2=layer(&d2,&rail);
 assert_eq!(layer(&d2,&id),layer(&d,&id));
 assert_eq!(d2.assets.iter().find(|a|a.id==sid),d.assets.iter().find(|a|a.id==sid));
 let c=cv::get(&d2,l2).unwrap();assert!(!c.closed);assert_eq!(c.knots.len(),3);
 let matrix=cv::world(&d2,l2,t()).unwrap();let affine=aetherflow_headless::parenting::world(&d,layer(&d,&id),t()).unwrap();
 for (i,k) in c.knots.iter().enumerate(){
  let local=[k.anchor,cv::add(k.anchor,k.incoming),cv::add(k.anchor,k.outgoing)];
  for (j,p) in local.into_iter().enumerate(){let q=aetherflow_headless::parenting::point(affine,points[3*i+j]);close(aetherflow_headless::parenting3d::point(matrix,p),[q[0],q[1],0.]);}
  assert_eq!(k.incoming,[points[3*i+1][0]-points[3*i][0],points[3*i+1][1]-points[3*i][1],0.]);
 }
 assert!(aetherflow_headless::mograph3d::guide(&d2,d2.composition(),&rail).is_some());
 let root=std::env::temp_dir().join(format!("curve3d-conversion-{}",std::process::id()));std::fs::create_dir_all(&root).unwrap();
 let mut session=Session::new(original.clone()).unwrap();session.apply_grouped_editor(session.revision(),&[Command::ReplaceDocument{document:d2.clone()}],None,true).unwrap();
 let actual=session.document().clone();let folders=aetherflow_headless::project_folders::project_folders(&actual).unwrap();let asset=source(&actual,&rail);
 let folder=folders.memberships.get(&asset).unwrap();assert!(folders.folders.iter().any(|f|&f.id==folder&&f.name=="Assets"));
 let path=root.join("guide.afp");storage::SaveTarget::new(path.clone()).unwrap().save(&actual,storage::Fault::None).unwrap();assert_eq!(storage::open(&path).unwrap(),actual);
 session.undo(session.revision()).unwrap();assert_eq!(session.document(),&original);
 session.redo(session.revision()).unwrap();assert_eq!(session.document(),&actual);std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn sheared_parent_conversion_bakes_only_affine_and_preserves_contour(){
 let(mut d,sid,id)=aetherflow_headless::shape_contents::create_item_layer_at(&editor::blank(),true,[25.,30.],[150.,90.]).unwrap();
 let points=d.assets.iter().find(|a|a.id==sid).unwrap().path_geometry.as_ref().unwrap().points.clone();
 editor::feature(&mut d,"layer-parenting.v1");
 // Native validated parent bind supports an exact affine, including shear.
 d.extensions.insert(aetherflow_headless::parenting::EXT.into(),serde_json::json!({(id.clone()):{"parent":null,"offset":[1.,0.3,0.65,1.,19.,-7.]}}));
 // Resolve the actual feature identifier on R58 in the validation if needed.
 let parent_feature=d.required_features.iter().any(|f|f=="layer-parenting.v1");assert!(parent_feature);
 let baseline=d.clone();d.validate().unwrap();
 let (next,rail)=cv::convert_2d_layer(&d,&id,t()).unwrap();
 let l=layer(&next,&rail);let curve=cv::get(&next,l).unwrap();assert!(curve.closed);assert_eq!(l.object_transform.as_ref().unwrap().scale,[1.;3]);
 let matrix=cv::world(&next,l,t()).unwrap();let affine=aetherflow_headless::parenting::world(&baseline,layer(&baseline,&id),t()).unwrap();
 for (i,k) in curve.knots.iter().enumerate(){for (j,p) in [k.anchor,cv::add(k.anchor,k.incoming),cv::add(k.anchor,k.outgoing)].into_iter().enumerate(){let q=aetherflow_headless::parenting::point(affine,points[i*3+j]);close(aetherflow_headless::parenting3d::point(matrix,p),[q[0],q[1],0.]);}}
 assert_eq!(layer(&next,&id),layer(&baseline,&id));
}


#[test]
fn unsupported_curve_conversion_refuses_without_document_change(){
 let d=editor::blank();let id=d.composition().layers[0].id.clone();let bytes=d.serialize().unwrap();
 assert!(cv::convert_2d_layer(&d,&id,t()).is_err());assert_eq!(d.serialize().unwrap(),bytes);
 let w=wf::new_workflow("invalid-guide","Invalid");let mut node=wf::new_node(&w,"image_output");let before=node.clone();
 assert!(cv::create_guide_node(&d,&mut node).is_err());assert_eq!(node,before);assert_eq!(d.serialize().unwrap(),bytes);
}


#[test]
fn native_circle_counts_closed_wrap_and_sweep_seam(){
 use cv::CurvePreset;
 for count in [3,4,8,16,64]{
   let c=CurvePreset::circle(count).unwrap();assert_eq!(c.knots.len(),count);assert!(c.closed);
   for i in 0..count{let k=&c.knots[i];assert!((cv::dot(k.anchor,k.anchor).sqrt()-160.).abs()<1e-8);assert!(cv::dot(k.anchor,k.outgoing).abs()<1e-7);assert_ne!(k.anchor,c.knots[(i+1)%count].anchor);}
   assert_eq!(CurvePreset::identify(&c),Some(CurvePreset::Circle));
 }
 assert!(CurvePreset::circle(2).is_err());assert!(CurvePreset::circle(65).is_err());
 let (d,id)=cv::create_preset(&editor::blank(),CurvePreset::Circle).unwrap();let c=cv::get(&d,layer(&d,&id)).unwrap();let table=c.table(cv::world(&d,layer(&d,&id),t()).unwrap(),t()).unwrap();
 close(table.sample(0.,true).unwrap().position,table.sample(1.,true).unwrap().position);
 let mut path=modifiers::Modifier::new("path","circle-rail".into());path.node=Some(mograph::Node::Path{layer:id.clone(),orient:true,wrap:false});path.copies=8;path.values.insert("offset".into(),0.);
 let frames=aetherflow_headless::mograph3d::path_frames(Some(&d),&path,t()).unwrap();assert_eq!(frames.len(),8);assert_ne!(frames[0],frames[7]);
 let (d,shape,_)=aetherflow_headless::shape_contents::create_item_layer_at(&d,false,[0.,0.],[8.,4.]).unwrap();
 let solid=Solid{shape,guide:Some(source(&d,&id)),form:Form::Sweep{segments:32,scale:1.},metric_uvs:false,edge_relief:false,linear_levels:None,fine_relief:false};
 let mesh=geometry::evaluate(&d,&geometry::Geometry::Solid(solid),t()).unwrap();let mut edges=std::collections::BTreeMap::new();
 for &[a,b,c] in &mesh.mesh.1{for(u,v)in[(a,b),(b,c),(c,a)]{let e=edges.entry((u.min(v),u.max(v))).or_insert([0,0]);e[usize::from(u<v)]+=1;}}
 assert!(edges.values().all(|e|*e==[1,1]),"closed Sweep seam manifold");
 assert_eq!(storage::parse_project(&d.serialize().unwrap()).unwrap(),d);
}
