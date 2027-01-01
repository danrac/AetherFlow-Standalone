use aetherflow_headless as af;
use af::{document::{Document,Time},geometry::{self,Geometry},modeling_nodes as mn,quad_model::{self as q,CapTransform,Face,Operation,Step},workflows as wf,live_geometry_output as live};
fn cap(face:Face,distance:f64,scale:f64,roll:f64)->CapTransform{CapTransform{face,distance,scale,roll}}
fn step(caps:Vec<CapTransform>)->Step{Step{id:"flare".into(),op:Operation::ExtrudeCaps{caps}}}
#[test]
fn native_single_and_opposed_flared_caps_with_roll_and_smooth(){
    let mut count=0;
    for f in q::FACES{for scale in [1.05,1.5,2.,4.]{for roll in [-45.,-15.,0.,15.,45.]{
        let result=q::evaluate(100.,&[step(vec![cap(f,120.,scale,roll)])]);
        let g=result.unwrap_or_else(|e|panic!("{f:?} {scale} {roll}: {e}"));assert_eq!(g.mesh.1.len(),20);
        let pts:Vec<_>=g.mesh.1.iter().zip(&g.lineage).filter(|(_,id)|id.root==f&&id.generated.is_none()).flat_map(|(t,_)|t.iter().map(|i|g.mesh.0[*i])).collect();
        let extent=[0,1,2].map(|axis|pts.iter().map(|p|p[axis]).fold(f32::NEG_INFINITY,f32::max)-pts.iter().map(|p|p[axis]).fold(f32::INFINITY,f32::min));
        let expected=100.*scale*(roll.to_radians().sin().abs()+roll.to_radians().cos().abs());
        assert_eq!(extent.iter().filter(|v|v.abs()<1e-4).count(),1);
        assert!(extent.iter().filter(|v|v.abs()>=1e-4).all(|v|(f64::from(*v)-expected).abs()<1e-3));
        count+=1;
    }}}
    let opposite=step(vec![cap(Face::Top,90.,1.8,25.),cap(Face::Bottom,80.,1.5,-20.)]);
    assert_eq!(q::evaluate(100.,&[opposite.clone()]).unwrap().mesh.1.len(),28);
    let smooth=Step{id:"smooth".into(),op:Operation::Smooth{levels:2,smoothing:1.,crease:0.}};
    assert_eq!(q::evaluate(100.,&[opposite,smooth]).unwrap().mesh.1.len(),28*16);
    eprintln!("Native single flared cap cases {count}, opposite flares and actual Smooth passed");
}
#[test]
fn native_adjacent_flare_admission_and_actual_collision_refusal(){
    for (top,front) in [(cap(Face::Top,125.,1.3,0.),cap(Face::Front,120.,1.4,0.)),(cap(Face::Top,150.,1.25,15.),cap(Face::Front,140.,1.25,-15.))]{
        let g=q::evaluate(100.,&[step(vec![top,front])]).unwrap();assert_eq!(g.mesh.1.len(),28);
    }
    let bad=q::evaluate(100.,&[step(vec![cap(Face::Top,1.,3.,0.),cap(Face::Front,1.,3.,0.)])]).err().expect("adjacent collision must refuse").to_string();
    assert!(bad.contains("Flared cap geometry refused"),"{bad}");
    assert!(bad.contains("intersect or fold"),"{bad}");
    for v in [0.,4.1,f64::NAN]{assert!(q::evaluate(100.,&[step(vec![cap(Face::Top,20.,v,0.)])]).is_err());}
    eprintln!("Adjacent actual valid flares admitted; shallow overlapping flares refused: {bad}");
}
#[test]
fn actual_live_owner_flare_save_reopen_undo_and_invalid_transaction_refusal(){
    let(mut d,_)=af::starter::default_cube().unwrap();let mut w=wf::new_workflow("flared-caps","Flared native caps");
    let n=wf::new_node(&w,"primitive_source");let src=n.id.clone();w.nodes.push(n);
    let mut n=wf::new_node(&w,"extrude_face");n.modeling=Some(mn::Settings::ExtrudeFace{amount:100.,faces:Some(vec![Face::Top,Face::Front])});let ext=n.id.clone();w.nodes.push(n);
    let n=wf::new_node(&w,"geometry_output");let out=n.id.clone();w.nodes.push(n);
    for(to,from)in[(&ext,&src),(&out,&ext)]{wf::connect_in_document(&d,&mut w,to,0,Some(wf::Link{node:from.clone(),port:"Geometry".into()})).unwrap();}
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let(mut d,owner)=live::create(&d,&w.id,&out).unwrap();let before=d.clone();
    assert!(!before.required_features.iter().any(|s|s==q::CAP_FLARE_FEATURE));
    let n=w.nodes.iter_mut().find(|n|n.id==ext).unwrap();mn::set_cap_transform(n,cap(Face::Top,100.,1.65,15.)).unwrap();
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();d.validate().unwrap();
    assert!(d.required_features.iter().any(|s|s==q::CAP_FLARE_FEATURE));assert_eq!(live::owner(&d,&w.id,&out),Some(owner.clone()));
    let a=d.assets.iter().find(|a|a.id==owner.asset).unwrap();let g=geometry::recipe(a).unwrap();let Geometry::Cube{steps,..}=g else{panic!()};
    assert!(matches!(&steps[0].op,Operation::ExtrudeCaps{caps} if caps[0].scale==1.65&&caps[1].scale==1.));
    let actual=geometry::evaluate(&d,g,Time::new(0,1).unwrap()).unwrap();assert_eq!(actual.mesh.1.len(),28);
    assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
    let mut missing=d.clone();missing.required_features.retain(|s|s!=q::CAP_FLARE_FEATURE);assert!(missing.validate().is_err());
    let mut session=af::session::Session::new(before.clone()).unwrap();let r=session.apply(session.revision(),&[af::session::Command::ReplaceDocument{document:d.clone()}]).unwrap();let r=session.undo(r).unwrap();assert_eq!(session.snapshot().document,before);session.redo(r).unwrap();assert_eq!(session.snapshot().document,d);
    let authored=d.clone();let n=w.nodes.iter_mut().find(|n|n.id==ext).unwrap();mn::set_cap_transform(n,cap(Face::Top,1.,3.,0.)).unwrap();mn::set_cap_transform(n,cap(Face::Front,1.,3.,0.)).unwrap();
    assert!(wf::store(&mut d,&wf::Book{version:1,workflows:vec![w]}).is_err());assert_eq!(d,authored);
}
#[test]
fn actual_flared_cap_bevel_uses_existing_local_solver_and_refuses_invalid_corner(){
    for (name,caps) in [
        ("single unrolled",vec![cap(Face::Top,100.,1.3,0.)]),
        ("adjacent",vec![cap(Face::Top,125.,1.3,0.),cap(Face::Front,120.,1.4,0.)]),
        ("opposed rolled",vec![cap(Face::Top,90.,1.8,25.),cap(Face::Bottom,80.,1.5,-20.)])
    ]{
        for op in [Operation::Bevel{width:1.},Operation::SegmentedBevel{width:1.,segments:3,profile:None}]{
            let label=format!("{op:?}");let g=q::evaluate(100.,&[step(caps.clone()),Step{id:"bevel".into(),op}]).unwrap_or_else(|e|panic!("{name} {label}: {e}"));
            assert!(g.mesh.1.len()>100);eprintln!("Actual {name} {label} {} native certified triangles",g.mesh.1.len());
        }
    }
    let invalid=q::evaluate(100.,&[step(vec![cap(Face::Top,100.,1.3,10.)]),Step{id:"bevel".into(),op:Operation::SegmentedBevel{width:1.,segments:3,profile:None}}]);
    assert!(invalid.is_err(),"known degenerate rolled local corner must refuse");
}
#[test]
fn actual_live_flare_to_segmented_bevel_owner_markers_reopen(){
    let mut d=af::editor::blank();let mut w=wf::new_workflow("native-flare-bevel","Flare then Bevel");
    let mut n=wf::new_node(&w,"primitive_source");n.primitive_source.as_mut().unwrap().dimensions=[100.;3];let src=n.id.clone();w.nodes.push(n);
    let mut n=wf::new_node(&w,"extrude_face");n.modeling=Some(mn::Settings::ExtrudeCaps{amount:100.,faces:Some(vec![Face::Top]),caps:vec![cap(Face::Top,100.,1.3,0.)]});let ext=n.id.clone();w.nodes.push(n);
    let mut n=wf::new_node(&w,"edge_bevel");n.modeling=Some(mn::Settings::StoneModifier{step:af::stone_modifiers::Step::EdgeBevel{id:"bevel".into(),width:1.,segments:3,profile:None,bypass:false}});let bevel=n.id.clone();w.nodes.push(n);
    let n=wf::new_node(&w,"geometry_output");let out=n.id.clone();w.nodes.push(n);
    for(to,from)in[(&ext,&src),(&bevel,&ext),(&out,&bevel)]{wf::connect_in_document(&d,&mut w,to,0,Some(wf::Link{node:from.clone(),port:"Geometry".into()})).unwrap();}
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let(d,owner)=live::create(&d,&w.id,&out).unwrap();d.validate().unwrap();
    assert!(d.required_features.iter().any(|s|s==q::CAP_FLARE_FEATURE));assert!(d.required_features.iter().any(|s|s==q::LOCAL_DIHEDRAL_BEVEL_FEATURE));
    let a=d.assets.iter().find(|a|a.id==owner.asset).unwrap();let g=geometry::recipe(a).unwrap();assert!(geometry::evaluate(&d,g,Time::new(0,1).unwrap()).unwrap().mesh.1.len()>100);
    assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
}
