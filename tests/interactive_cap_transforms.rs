use aetherflow_headless as af;
use af::{document::{Document,Time},geometry::{self,Geometry},modeling_nodes as mn,quad_model::{self as q,CapTransform,Face,Operation,Step},live_geometry_output as live,workflows as wf};
fn t()->Time{Time::new(0,1).unwrap()}
fn cap(face:Face,distance:f64,scale:f64,roll:f64)->Step{Step{id:format!("step-{face:?}"),op:Operation::ExtrudeCaps{caps:vec![CapTransform{face,distance,scale,roll}]}}}
#[test]
fn direct_native_independent_cap_geometry_and_admission(){
    let legacy=q::evaluate(100.,&[Step{id:"same".into(),op:Operation::Extrude{faces:vec![Face::Top,Face::Front],amount:22.}}]).unwrap();
    let same=q::evaluate(100.,&[Step{id:"same".into(),op:Operation::ExtrudeCaps{caps:vec![CapTransform::identity(Face::Top,22.),CapTransform::identity(Face::Front,22.)]}}]).unwrap();
    assert_eq!(legacy.mesh,same.mesh);assert_eq!(legacy.normals,same.normals);assert_eq!(legacy.uvs,same.uvs);assert_eq!(legacy.lineage,same.lineage);
    let steps=[Step{id:"caps".into(),op:Operation::ExtrudeCaps{caps:vec![CapTransform{face:Face::Top,distance:15.,scale:0.65,roll:25.},CapTransform{face:Face::Front,distance:32.,scale:0.8,roll:-12.},CapTransform{face:Face::Right,distance:10.,scale:0.9,roll:0.}]}}];
    let g=q::evaluate(100.,&steps).unwrap();assert_eq!(g.mesh.1.len(),36);
    for (f,axis,extent) in [(Face::Top,1,65.),(Face::Front,2,82.),(Face::Right,0,60.)]{
        for(t,l)in g.mesh.1.iter().zip(&g.lineage).filter(|(_,l)|l.root==f&&l.generated.is_none()){for i in t{assert!((g.mesh.0[*i][axis] as f64-extent).abs()<1e-5);}}
    }
    assert!(q::evaluate(100.,&[cap(Face::Front,20.,1.,10.)]).is_ok());
    assert!(q::evaluate(100.,&[cap(Face::Front,20.,1.2,0.)]).is_ok());
    assert!(q::evaluate(100.,&[cap(Face::Front,20.,0.8,60.)]).is_err());
    assert!(q::evaluate(100.,&[cap(Face::Front,20.,0.7,20.),Step{id:"smooth".into(),op:Operation::Smooth{levels:1,smoothing:1.,crease:0.}}]).is_ok());
    assert!(q::evaluate(100.,&[cap(Face::Front,20.,0.7,20.),Step{id:"bevel".into(),op:Operation::Bevel{width:1.}}]).is_ok());
    assert!(q::evaluate(100.,&[cap(Face::Front,20.,0.7,20.),Step{id:"bevel".into(),op:Operation::Bevel{width:100.}}]).is_err());
    let mut count=0;
    for face in q::FACES{for angle in [-45.,-30.,-15.,0.,15.,30.,45.]{
        for scale in [0.1,0.4,0.65]{
            let result=q::evaluate(100.,&[cap(face,15.,scale,angle)]);assert!(result.is_ok(),"{face:?} {scale} {angle}: {:?}",result.err());count+=1;
        }
    }}
    eprintln!("Native bounded cap proof {count} square root cases, 3 independently transformed caps");
}
#[test]
fn live_selected_cap_values_preserved_one_native_output_and_wire(){
    let(mut d,_)=af::starter::default_cube().unwrap();let mut w=wf::new_workflow("interactive-caps","Interactive native caps");
    let n=wf::new_node(&w,"primitive_source");let src=n.id.clone();w.nodes.push(n);
    let mut n=wf::new_node(&w,"select_faces");n.modeling=Some(mn::Settings::FaceSelection{faces:q::FACES[0..=1].to_vec()});let sel=n.id.clone();w.nodes.push(n);
    let n=wf::new_node(&w,"extrude_face");let edit=n.id.clone();w.nodes.push(n);
    let n=wf::new_node(&w,"geometry_output");let out=n.id.clone();w.nodes.push(n);
    for(to,from,index,port)in [(&sel,&src,0,"Geometry"),(&edit,&src,0,"Geometry"),(&out,&edit,0,"Geometry"),(&edit,&sel,1,"Face Selection")]{wf::connect_in_document(&d,&mut w,to,index,Some(wf::Link{node:from.clone(),port:port.into()})).unwrap();}
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let(mut d,b)=live::create(&d,&w.id,&out).unwrap();
    let baseline=d.clone();let n=w.nodes.iter_mut().find(|n|n.id==edit).unwrap();mn::enable_independent_caps(n).unwrap();
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
    let exact=|d:&Document|{let a=d.assets.iter().find(|a|a.id==b.asset).unwrap();geometry::recipe(a).unwrap().clone()};
    assert_eq!(exact(&d),exact(&baseline));
    let n=w.nodes.iter_mut().find(|n|n.id==edit).unwrap();
    mn::set_cap_transform(n,CapTransform{face:Face::Back,distance:15.,scale:0.65,roll:25.}).unwrap();
    mn::set_cap_transform(n,CapTransform{face:Face::Front,distance:32.,scale:0.8,roll:-12.}).unwrap();
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();d.validate().unwrap();
    let g=exact(&d);let Geometry::Cube{steps,..}=g else{panic!()};assert!(matches!(&steps[0].op,Operation::ExtrudeCaps{caps}if caps.len()==2&&caps[0].distance==15.&&caps[1].roll==-12.));
    assert_eq!(live::owner(&d,&w.id,&out),Some(b));
    wf::connect_in_document(&d,&mut w,&edit,1,None).unwrap();
    let n=w.nodes.iter().find(|n|n.id==edit).unwrap();assert_eq!(mn::active_extrusion_faces(&w,n).unwrap(),vec![Face::Top]);assert_eq!(mn::cap_transform(n,Face::Back).unwrap().roll,25.);
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
}

#[test]
#[ignore="exclusive native GPU qualification"]
fn actual_native_extrude_cap_render_before_after_restore(){
    let(mut d,_)=af::starter::default_cube().unwrap();let mut w=wf::new_workflow("interactive-render","Interactive native cap render");
    let n=wf::new_node(&w,"primitive_source");let src=n.id.clone();w.nodes.push(n);
    let mut n=wf::new_node(&w,"extrude_face");n.modeling=Some(mn::Settings::ExtrudeFace{amount:32.,faces:Some(vec![Face::Top,Face::Front])});
    let edit=n.id.clone();w.nodes.push(n);let n=wf::new_node(&w,"geometry_output");let out=n.id.clone();w.nodes.push(n);
    for(to,from)in[(&edit,&src),(&out,&edit)]{wf::connect_in_document(&d,&mut w,to,0,Some(wf::Link{node:from.clone(),port:"Geometry".into()})).unwrap();}
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
    d.composition_mut().width=320;d.composition_mut().height=240;for l in &mut d.composition_mut().layers{l.visible=false;}
    let(mut d,b)=live::create(&d,&w.id,&out).unwrap();
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==b.layer).unwrap();l.object_transform.as_mut().unwrap().position=[160.,120.,0.];l.object_transform.as_mut().unwrap().scale=[0.45;3];l.object_transform.as_mut().unwrap().rotation=[22.,35.,0.];
    let original_doc=d.clone();let gpu=|d:&Document|af::render::at_time_gpu_cancelable(d,t(),&||false).unwrap().readback_image().unwrap();
    let original=gpu(&d);let n=w.nodes.iter_mut().find(|n|n.id==edit).unwrap();mn::set_cap_transform(n,CapTransform{face:Face::Top,distance:55.,scale:0.65,roll:25.}).unwrap();mn::set_cap_transform(n,CapTransform{face:Face::Front,distance:25.,scale:0.8,roll:-12.}).unwrap();
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();assert_eq!(live::owner(&d,&w.id,&out),Some(b));
    let edited=gpu(&Document::parse(&d.serialize().unwrap()).unwrap());let changed=original.pixels.iter().zip(&edited.pixels).filter(|(a,b)|a!=b).count();assert!(changed>0);let restored=gpu(&original_doc);assert_eq!(restored.pixels,original.pixels);
    if let Some(dir)=std::env::var_os("CAP_TRANSFORM_PROOF_DIR"){let dir=std::path::PathBuf::from(dir);for(name,frame)in[("original",&original),("independent-caps",&edited),("restored",&restored)]{std::fs::write(dir.join(format!("{name}.png")),af::render::png_bytes(frame).unwrap()).unwrap();}}
    eprintln!("Actual native independent caps changed {changed} pixels; exact baseline restore");
}
