use aetherflow_headless as af;
use af::{document::{Document,Time},editor,primitive_workflow::{self as pw,Kind},workflows as wf,session::{Session,Command}};
fn fixture()->(Document,wf::Workflow,String){
    let mut d=editor::blank();let mut w=wf::new_workflow("native-primitive","3D Primitive Test");
    let n=wf::new_node(&w,"primitive_source");let id=n.item.clone().unwrap();w.nodes.push(n);
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();d.validate().unwrap();
    (d,w,id)
}
fn extent(d:&Document,id:&str)->[f64;3]{
    let item=d.assets.iter().find(|a|a.id==id).unwrap();
    let mesh=af::primitives::source_geometry_at(d,item,Time::new(0,1).unwrap()).unwrap();
    let mut lo=[f64::INFINITY;3];let mut hi=[f64::NEG_INFINITY;3];for v in &mesh.0{for j in 0..3{lo[j]=lo[j].min(v[j]as f64);hi[j]=hi[j].max(v[j]as f64);}}
    let radius=(0..3).map(|j|(hi[j]-lo[j])*0.5).fold(0.,f64::max);
    let scale=af::primitives::source_scale(item);
    std::array::from_fn(|j|(hi[j]-lo[j])*320.*0.32/radius*scale[j])
}
#[test]
fn actual_native_three_kind_specs_one_asset_stable_dimensions_and_reopen(){
    let (mut d,mut w,id)=fixture();let count=d.assets.len();let original=d.clone();let layers=d.composition().layers.clone();
    assert_eq!(wf::outputs(&w.nodes[0]),vec!["Layer","Geometry"]);
    assert_eq!(d.assets.last().unwrap().primitive.as_ref().unwrap().kind,"cube");assert_eq!(extent(&d,&id),[200.;3]);
    for (kind,segments,dims) in [(Kind::Sphere,15,[96.,124.,222.]),(Kind::Cylinder,31,[125.,76.,223.]),(Kind::Cube,32,[100.,60.,120.])]{ 
        let spec=w.nodes[0].primitive_source.as_mut().unwrap();spec.kind=kind;spec.segments=segments;spec.dimensions=dims;spec.color=[0.2,0.4,0.6];
        let book=wf::Book{version:1,workflows:vec![w.clone()]};wf::store(&mut d,&book).unwrap();d.validate().unwrap();
        assert_eq!(d.assets.len(),count);assert_eq!(d.composition().layers,layers);
        assert_eq!(d.assets.iter().find(|a|a.id==id).unwrap().primitive.as_ref().unwrap().segments,segments);
        for (a,b) in extent(&d,&id).iter().zip(dims){assert!((a-b).abs()<1e-8);}
        let bytes=d.serialize().unwrap();assert_eq!(Document::parse(&bytes).unwrap(),d);
        let before=d.clone();wf::store(&mut d,&book).unwrap();assert_eq!(d,before);
    }
    let mut s=Session::new(original.clone()).unwrap();s.apply(s.revision(),&[Command::ReplaceDocument{document:d.clone()}]).unwrap();s.undo(s.revision()).unwrap();assert_eq!(s.document(),&original);s.redo(s.revision()).unwrap();assert_eq!(s.document(),&d);
}
#[test]
fn real_geometry_and_layer_outputs_use_actual_native_asset_and_color(){
    let(d,mut w,id)=fixture();let authored=d.clone();
    for (kind,port) in [("geometry_output","Geometry"),("image_output","Layer")]{
        let mut q=w.clone();let mut out=wf::new_node(&q,kind);out.inputs[0]=Some(wf::Link{node:q.nodes[0].id.clone(),port:port.into()});let output=out.id.clone();q.nodes.push(out);
        let(built,_)=wf::build_preview(&d,&q,&output).unwrap();built.validate().unwrap();
        let native=built.composition().layers.iter().find(|l|l.source.as_deref()==Some(id.as_str())).expect("real native mesh layer");
        assert!(native.scene_3d&&native.object_transform.is_some());assert_eq!(built.assets.len(),d.assets.len());
        assert_eq!(af::lighting::surface(&built,&native.id).unwrap().color,w.nodes[0].primitive_source.as_ref().unwrap().color);
        assert_eq!(extent(&built,&id),[200.;3]);
    }
    // Native cube source through actual existing Modeling evaluator to output,
    // without editing or baking the source's primitive asset.
    let mut smooth=wf::new_node(&w,"smooth_subdivision");smooth.inputs[0]=Some(wf::Link{node:w.nodes[0].id.clone(),port:"Geometry".into()});let sid=smooth.id.clone();w.nodes.push(smooth);
    let mut out=wf::new_node(&w,"geometry_output");out.inputs[0]=Some(wf::Link{node:sid,port:"Geometry".into()});let oid=out.id.clone();w.nodes.push(out);
    let (built,_)=wf::build_preview(&d,&w,&oid).unwrap();built.validate().unwrap();
    assert!(built.assets.iter().any(|a|matches!(a.primitive.as_ref().and_then(|p|p.geometry.as_ref()),Some(af::geometry::Geometry::Cube{source,..}) if source==&id)));
    assert_eq!(d,authored);
}
#[test]
fn duplicate_rebinding_cache_tampering_and_owner_delete_are_safe(){
    let(d,mut w,id)=fixture();let mut other=w.clone();other.id="copy".into();
    let mut changed=d.clone();assert!(wf::store(&mut changed,&wf::Book{version:1,workflows:vec![w.clone(),other]}).is_err());assert_eq!(changed,d);
    assert!(wf::bind(&d,&mut w.nodes[0],"unrelated").is_err());
    let mut stale=d.clone();stale.assets.iter_mut().find(|a|a.id==id).unwrap().primitive.as_mut().unwrap().segments=31;assert!(stale.validate().is_err());
    let item=d.assets.iter().find(|a|a.id==id).unwrap();assert!(af::primitives::edit_source(&d,&id,"changed".into(),item.primitive.clone().unwrap()).is_err());
    let mut deleted=d.clone();w.nodes.clear();wf::store(&mut deleted,&wf::Book{version:1,workflows:vec![w]}).unwrap();deleted.validate().unwrap();
    assert!(pw::owner(&deleted,&id).is_none());assert!(deleted.assets.iter().any(|a|a.id==id),"detach, never destructively delete the native source");
}
