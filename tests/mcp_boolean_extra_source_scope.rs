use aetherflow_headless as af;
use af::{boolean_geometry::{Operand,Operation,Recipe,Settings,Transform},creative::workflow::{self,Edit},document::{Document,Time},geometry,session::Session};
use serde_json::json;
fn layer<'a>(d:&'a Document,id:&str)->&'a af::document::Layer{d.composition().layers.iter().find(|l|l.id==id).unwrap()}
fn transform(lo:[f64;3],hi:[f64;3],size:f64)->Transform{Transform{translation:std::array::from_fn(|i|(lo[i]+hi[i])*0.5),scale:std::array::from_fn(|i|(hi[i]-lo[i])/size),rotation:[0.;3]}}
#[test]
fn actual_native_boolean_extra_source_denied_in_scoped_surface_target(){
 let(d,source)=af::primitives::add(&af::editor::blank(),"cube").unwrap();let src=layer(&d,&source).source.clone().unwrap();let(d,extra_layer)=af::primitives::add(&d,"cube").unwrap();let extra=layer(&d,&extra_layer).source.clone().unwrap();assert_ne!(src,extra);
 let item=d.assets.iter().find(|a|a.id==src).unwrap();let size=item.size[0].min(item.size[1])*0.64;
 let r=Recipe{a:Operand::Asset(src.clone()),b:Operand::Asset(src.clone()),extras:vec![Operand::Asset(extra.clone())],settings:Settings{operation:Operation::Difference,a:transform([-10.,-10.,-4.],[10.,10.,0.],size),b:transform([-7.,-5.,-3.],[-3.,0.,1.],size),rectilinear:true,manifold:false,extra_transforms:vec![transform([3.,0.,-3.],[7.,5.,1.],size)]}};
 let g=geometry::Geometry::Boolean(r);let native=geometry::evaluate(&d,&g,Time::new(0,1).unwrap()).unwrap();assert!(native.mesh.1.len()>12);
 let(d,target)=geometry::add_recipe(&d,g).unwrap();let target_asset=layer(&d,&target).source.clone().unwrap();let(d,owner)=af::mograph3d::create(&d,&source).unwrap();let comp=d.composition().id.clone();let controller_asset=layer(&d,&owner).source.clone();let stage=layer(&d,&owner).modifiers[1].id.clone();
 let e:Edit=serde_json::from_value(json!({"workflowId":"scoped-boolean-surface","createName":"Native Boolean surface target","actions":[{"action":"addNode","nodeId":"controller","nodeKind":"object_layer","position":[0,0]},{"action":"bindLayer","nodeId":"controller","layerId":owner},{"action":"configureInstances","nodeId":"controller","distributionId":stage,"distribution":{"kind":"surface","targetLayerId":target},"copies":16}]})).unwrap();
 let partial=|id:&str|id==src||id==target_asset||controller_asset.as_deref()==Some(id);
 let denied=workflow::check_scope(&d,&comp,&e,&partial).unwrap_err();assert_eq!(denied.code,"PERMISSION_DENIED");let full=|id:&str|partial(id)||id==extra;workflow::check_scope(&d,&comp,&e,&full).unwrap();
 let after=workflow::apply(&d,&comp,&e).unwrap();assert_eq!(layer(&after,&target),layer(&d,&target));assert_eq!(layer(&after,&source),layer(&d,&source));let plan=af::mograph3d::plan(&after,&owner,Time::new(0,1).unwrap(),af::parenting3d::IDENTITY).unwrap();assert_eq!(plan.placements.len(),16);
 let mut s=Session::new(d.clone()).unwrap();s.apply(0,&[af::session::Command::CreativeWorkflowEdit{composition:comp,edit:Box::new(e)}]).unwrap();s.undo(1).unwrap();assert_eq!(s.document(),&d);
}
