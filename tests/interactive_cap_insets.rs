use aetherflow_headless as af;
use af::{document::Document,geometry::{self,Geometry},modeling_nodes as mn,quad_model::{self as q,Face,CapInset,Operation,Step},live_geometry_output as live,workflows as wf};
#[test]
fn actual_independent_native_inset_preserves_cap_lineage_and_legacy(){
    let (faces,amount)=(vec![Face::Top,Face::Front],0.2);
    let old=q::evaluate(100.,&[Step{id:"inset".into(),op:Operation::Inset{faces:faces.clone(),amount}}]).unwrap();
    let same=q::evaluate(100.,&[Step{id:"inset".into(),op:Operation::InsetCaps{caps:faces.iter().map(|&face|CapInset{face,amount}).collect()}}]).unwrap();
    assert_eq!(old.mesh,same.mesh);assert_eq!(old.uvs,same.uvs);assert_eq!(old.normals,same.normals);assert_eq!(old.lineage,same.lineage);
    let g=q::evaluate(100.,&[Step{id:"inset".into(),op:Operation::InsetCaps{caps:vec![CapInset{face:Face::Top,amount:0.4},CapInset{face:Face::Front,amount:0.3}]}}]).unwrap();
    assert_eq!(g.mesh.1.len(),28);
    for (face,axis,ex) in [(Face::Top,1,30.),(Face::Front,2,35.)]{
        for(t,l)in g.mesh.1.iter().zip(&g.lineage).filter(|(_,l)|l.root==face&&l.generated.is_none()){for i in t{let p=g.mesh.0[*i];assert!((p[axis].abs()as f64-50.).abs()<1e-5);for j in 0..3{if j!=axis{assert!((p[j].abs()as f64-ex).abs()<1e-5)}}}}
    }
    for face in q::FACES{for amount in [0.001,0.15,0.4,0.7,0.9]{assert!(q::evaluate(100.,&[Step{id:"single".into(),op:Operation::InsetCaps{caps:vec![CapInset{face,amount}]}}]).is_ok());}}
    for amount in [0.,1.,f64::NAN]{assert!(q::evaluate(100.,&[Step{id:"invalid".into(),op:Operation::InsetCaps{caps:vec![CapInset{face:Face::Top,amount}]}}]).is_err());}
}
#[test]
fn actual_independent_native_inset_owner_and_wire_preserve_amounts(){
    let(mut d,_)=af::starter::default_cube().unwrap();let mut w=wf::new_workflow("inset-caps","Native cap insets");
    let n=wf::new_node(&w,"primitive_source");let src=n.id.clone();w.nodes.push(n);
    let mut n=wf::new_node(&w,"select_faces");n.modeling=Some(mn::Settings::FaceSelection{faces:vec![Face::Back,Face::Front]});let sel=n.id.clone();w.nodes.push(n);
    let n=wf::new_node(&w,"inset_face");let edit=n.id.clone();w.nodes.push(n);
    let n=wf::new_node(&w,"geometry_output");let out=n.id.clone();w.nodes.push(n);
    for(to,from,index,port)in [(&sel,&src,0,"Geometry"),(&edit,&src,0,"Geometry"),(&out,&edit,0,"Geometry"),(&edit,&sel,1,"Face Selection")]{wf::connect_in_document(&d,&mut w,to,index,Some(wf::Link{node:from.clone(),port:port.into()})).unwrap();}
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let(mut d,b)=live::create(&d,&w.id,&out).unwrap();
    let baseline=d.clone();let recipe=|d:&Document|geometry::recipe(d.assets.iter().find(|a|a.id==b.asset).unwrap()).unwrap().clone();
    let n=w.nodes.iter_mut().find(|n|n.id==edit).unwrap();mn::enable_independent_insets(n).unwrap();
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();assert_eq!(recipe(&d),recipe(&baseline));
    let n=w.nodes.iter_mut().find(|n|n.id==edit).unwrap();mn::set_cap_inset(n,CapInset{face:Face::Front,amount:0.45}).unwrap();mn::set_cap_inset(n,CapInset{face:Face::Back,amount:0.1}).unwrap();
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();d.validate().unwrap();
    let Geometry::Cube{steps,..}=recipe(&d)else{panic!()};assert!(matches!(&steps[0].op,Operation::InsetCaps{caps} if caps.len()==2&&caps[0].amount==0.1&&caps[1].amount==0.45));assert_eq!(live::owner(&d,&w.id,&out),Some(b));
    wf::connect_in_document(&d,&mut w,&edit,1,None).unwrap();let n=w.nodes.iter().find(|n|n.id==edit).unwrap();assert_eq!(mn::active_extrusion_faces(&w,n).unwrap(),vec![Face::Top]);assert_eq!(mn::cap_inset(n,Face::Front).unwrap().amount,0.45);
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w]}).unwrap();assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
}

#[test]
#[ignore="exclusive native GPU qualification"]
fn actual_native_inset_cap_render_before_after_restore(){
    let(mut d,_)=af::starter::default_cube().unwrap();let mut w=wf::new_workflow("interactive-render","Interactive native cap render");
    let n=wf::new_node(&w,"primitive_source");let src=n.id.clone();w.nodes.push(n);
    let mut n=wf::new_node(&w,"inset_face");n.modeling=Some(mn::Settings::InsetFace{amount:0.2,faces:Some(vec![Face::Top,Face::Front])});
    let edit=n.id.clone();w.nodes.push(n);let mut n=wf::new_node(&w,"extrude_face");n.modeling=Some(mn::Settings::ExtrudeFace{amount:25.,faces:Some(vec![Face::Top,Face::Front])});let downstream=n.id.clone();w.nodes.push(n);let n=wf::new_node(&w,"geometry_output");let out=n.id.clone();w.nodes.push(n);
    for(to,from)in[(&edit,&src),(&downstream,&edit),(&out,&downstream)]{wf::connect_in_document(&d,&mut w,to,0,Some(wf::Link{node:from.clone(),port:"Geometry".into()})).unwrap();}
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
    d.composition_mut().width=320;d.composition_mut().height=240;for l in &mut d.composition_mut().layers{l.visible=false;}
    let(mut d,b)=live::create(&d,&w.id,&out).unwrap();
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==b.layer).unwrap();l.object_transform.as_mut().unwrap().position=[160.,120.,0.];l.object_transform.as_mut().unwrap().scale=[0.45;3];l.object_transform.as_mut().unwrap().rotation=[22.,35.,0.];
    let original_doc=d.clone();let gpu=|d:&Document|af::render::at_time_gpu_cancelable(d,af::document::Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap();
    let original=gpu(&d);let n=w.nodes.iter_mut().find(|n|n.id==edit).unwrap();mn::set_cap_inset(n,CapInset{face:Face::Top,amount:0.55}).unwrap();mn::set_cap_inset(n,CapInset{face:Face::Front,amount:0.1}).unwrap();
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();assert_eq!(live::owner(&d,&w.id,&out),Some(b));
    let edited=gpu(&Document::parse(&d.serialize().unwrap()).unwrap());let changed=original.pixels.iter().zip(&edited.pixels).filter(|(a,b)|a!=b).count();assert!(changed>0);let restored=gpu(&original_doc);assert_eq!(restored.pixels,original.pixels);
    if let Some(dir)=std::env::var_os("CAP_INSET_PROOF_DIR"){let dir=std::path::PathBuf::from(dir);for(name,frame)in[("original",&original),("independent-caps",&edited),("restored",&restored)]{std::fs::write(dir.join(format!("{name}.png")),af::render::png_bytes(frame).unwrap()).unwrap();}}
    eprintln!("Actual native independent insets with downstream extrusion changed {changed} pixels; exact baseline restore");
}
