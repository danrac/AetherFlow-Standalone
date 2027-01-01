use aetherflow_headless as af;
use af::{document::{Document,Time},geometry::{self,Geometry},live_geometry_output as live,modeling_nodes::{self as mn,Settings},quad_model::{Face,Operation,FACES},session::{Command,Session},workflows as wf};
fn t()->Time{Time::new(0,1).unwrap()}
fn node<'a>(w:&'a mut wf::Workflow,id:&str)->&'a mut wf::Node{w.nodes.iter_mut().find(|n|n.id==id).unwrap()}
fn add(w:&mut wf::Workflow,kind:&str)->String{let n=wf::new_node(w,kind);let id=n.id.clone();w.nodes.push(n);id}
fn wire(d:&Document,w:&mut wf::Workflow,to:&str,index:usize,from:&str,port:&str){wf::connect_in_document(d,w,to,index,Some(wf::Link{node:from.into(),port:port.into()})).unwrap();}
fn store(d:&mut Document,w:&wf::Workflow){wf::store(d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();d.validate().unwrap();}
fn mesh(d:&Document,b:&live::Owner)->std::sync::Arc<af::media::MeshGeometry>{let a=d.assets.iter().find(|a|a.id==b.asset).unwrap();af::primitives::source_geometry_at(d,a,t()).unwrap()}
fn op(d:&Document,b:&live::Owner)->Operation{let a=d.assets.iter().find(|a|a.id==b.asset).unwrap();let Some(Geometry::Cube{steps,..})=geometry::recipe(a)else{panic!("actual native cube recipe")};steps[0].op.clone()}
fn fixture(kind:&str)->(Document,wf::Workflow,String,String,String,String){
    let(mut d,_)=af::starter::default_cube().unwrap();let mut w=wf::new_workflow("face-override","Face override");
    let src=add(&mut w,"primitive_source");let selection=add(&mut w,"select_faces");let edit=add(&mut w,kind);let out=add(&mut w,"geometry_output");
    assert_eq!(wf::inputs(node(&mut w,&edit)),vec!["Geometry","Face Selection"]);
    node(&mut w,&selection).modeling=Some(Settings::FaceSelection{faces:FACES[0..=1].to_vec()});
    wire(&d,&mut w,&selection,0,&src,"Geometry");wire(&d,&mut w,&edit,0,&src,"Geometry");wire(&d,&mut w,&out,0,&edit,"Geometry");
    store(&mut d,&w);(d,w,src,selection,edit,out)
}
#[test]
fn actual_native_inset_and_extrude_selection_wire_overrides_live_owner_then_restore(){
    for kind in ["extrude_face","inset_face"] {
        let(d,mut w,src,sel,edit,out)=fixture(kind);
        let embedded=node(&mut w,&edit).modeling.clone();
        let(mut d,b)=live::create(&d,&w.id,&out).unwrap();
        let before=d.clone();let base_mesh=mesh(&d,&b);let base_op=op(&d,&b);assert!(matches!(base_op,Operation::Extrude{ref faces,..}|Operation::Inset{ref faces,..}if faces==&vec![Face::Top]));
        let pose=d.composition().layers.iter().find(|l|l.id==b.layer).unwrap().clone();let base_assets=d.assets.len();
        wire(&d,&mut w,&edit,1,&sel,"Face Selection");store(&mut d,&w);
        assert_eq!(live::owner(&d,&w.id,&out),Some(b.clone()));assert_eq!(d.assets.len(),base_assets);assert_eq!(d.composition().layers.iter().find(|l|l.id==b.layer).unwrap(),&pose);
        assert_eq!(node(&mut w,&edit).modeling,embedded);let override_op=op(&d,&b);
        assert!(matches!(override_op,Operation::Extrude{ref faces,..}|Operation::Inset{ref faces,..}if faces==&FACES[0..=1]));
        let altered=mesh(&d,&b);assert_ne!(altered,base_mesh);assert_eq!(altered.1.len(),28);assert_eq!(base_mesh.1.len(),20);
        assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
        let g=geometry::recipe(d.assets.iter().find(|a|a.id==b.asset).unwrap()).unwrap();let evaluated=geometry::evaluate(&d,g,t()).unwrap();for face in FACES{assert!(evaluated.lineage.iter().any(|l|l.root==face));}
        eprintln!("{kind}: built-in 20 tris -> connected range 28 tris, same native owner/asset");
        let mut session=Session::new(before.clone()).unwrap();session.apply(session.revision(),&[Command::ReplaceDocument{document:d.clone()}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.snapshot().document,before);session.redo(session.revision()).unwrap();assert_eq!(session.snapshot().document,d);
        let mut invalid=w.clone();let wrong=add(&mut invalid,"primitive_source");wire(&d,&mut invalid,&sel,0,&wrong,"Geometry");
        let mut untouched=d.clone();assert!(wf::store(&mut untouched,&wf::Book{version:1,workflows:vec![invalid]}).is_err());assert_eq!(untouched,d);
        let mut invalid=w.clone();let profile=add(&mut invalid,"select_profile_regions");assert!(wf::connect_in_document(&d,&mut invalid,&edit,1,Some(wf::Link{node:profile,port:"Face Selection".into()})).is_err());
        wf::connect_in_document(&d,&mut w,&edit,1,None).unwrap();store(&mut d,&w);assert_eq!(mesh(&d,&b),base_mesh);assert_eq!(op(&d,&b),base_op);assert_eq!(node(&mut w,&edit).modeling,embedded);
        // Existing archived one-port embedded documents do not get rewritten.
        node(&mut w,&edit).inputs.truncate(1);store(&mut d,&w);let archived=d.serialize().unwrap();assert_eq!(Document::parse(&archived).unwrap().serialize().unwrap(),archived);assert_eq!(wf::inputs(node(&mut w,&edit)),vec!["Geometry"]);
        mn::expose_face_override(node(&mut w,&edit)).unwrap();store(&mut d,&w);assert_eq!(mesh(&d,&b),base_mesh);
        let mut missing=d.clone();missing.required_features.retain(|f|f!=mn::FACE_OVERRIDE_FEATURE);assert!(missing.validate().is_err());
        // Shared source branch remains the only geometry input, no copy.
        assert_eq!(node(&mut w,&edit).inputs[0].as_ref().unwrap().node,src);
    }
}
#[test]
fn selection_override_respects_existing_applied_object_lineage_and_mute(){
    let(mut d,layer)=af::starter::default_cube().unwrap();let comp=d.composition().id.clone();let mut w=wf::new_workflow("applied-face-override","Applied override");
    let mut n=wf::new_node(&w,"object_layer");wf::bind(&d,&mut n,&comp).unwrap();wf::bind_object_layer(&d,&mut n,Some(&layer)).unwrap();let src=n.id.clone();w.nodes.push(n);
    let sel=add(&mut w,"select_faces");node(&mut w,&sel).modeling=Some(Settings::FaceSelection{faces:FACES[0..=1].to_vec()});
    let inset=add(&mut w,"inset_face");let ext=add(&mut w,"extrude_face");let out=add(&mut w,"geometry_output");
    wire(&d,&mut w,&sel,0,&src,"Geometry");wire(&d,&mut w,&inset,0,&src,"Geometry");wire(&d,&mut w,&ext,0,&inset,"Geometry");wire(&d,&mut w,&ext,1,&sel,"Face Selection");wire(&d,&mut w,&out,0,&ext,"Geometry");store(&mut d,&w);
    let applied=mn::apply_object_layer_geometry(&d,&w.id,&out).unwrap();let source=applied.composition().layers.iter().find(|l|l.id==layer).unwrap().source.as_ref().unwrap();let a=applied.assets.iter().find(|a|&a.id==source).unwrap();
    let Some(Geometry::Cube{steps,..})=geometry::recipe(a)else{panic!()};assert!(matches!(&steps[1].op,Operation::Extrude{faces,..} if faces==&FACES[0..=1]));
    node(&mut w,&ext).muted=true;let mut muted=applied.clone();store(&mut muted,&w);let a=muted.assets.iter().find(|a|&a.id==source).unwrap();let Some(Geometry::Cube{steps,..})=geometry::recipe(a)else{panic!()};assert_eq!(steps.len(),1);
    node(&mut w,&ext).muted=false;store(&mut muted,&w);let a=muted.assets.iter().find(|a|&a.id==source).unwrap();assert_eq!(a.primitive,applied.assets.iter().find(|a|&a.id==source).unwrap().primitive);
}
#[test]
#[ignore="Exclusive native GPU required"]
fn actual_native_face_override_render_before_after_restore(){
    let(mut d,mut w,_,sel,edit,out)=fixture("extrude_face");
    d.composition_mut().width=320;d.composition_mut().height=240;
    for l in &mut d.composition_mut().layers{l.visible=false;}
    let(mut d,b)=live::create(&d,&w.id,&out).unwrap();
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==b.layer).unwrap();
    l.object_transform.as_mut().unwrap().position=[160.,120.,0.];
    l.object_transform.as_mut().unwrap().scale=[0.45;3];
    l.object_transform.as_mut().unwrap().rotation=[22.,35.,0.];
    let gpu=|d:&Document|af::render::at_time_gpu_cancelable(d,t(),&||false).unwrap().readback_image().unwrap();
    let original=gpu(&d);wire(&d,&mut w,&edit,1,&sel,"Face Selection");store(&mut d,&w);
    let selected=gpu(&d);let changed=original.pixels.iter().zip(&selected.pixels).filter(|(a,b)|a!=b).count();
    assert!(changed>0);wf::connect_in_document(&d,&mut w,&edit,1,None).unwrap();store(&mut d,&w);let restored=gpu(&d);assert_eq!(restored.pixels,original.pixels);
    if let Some(dir)=std::env::var_os("FACE_OVERRIDE_PROOF_DIR"){let dir=std::path::PathBuf::from(dir);for(name,frame)in[("embedded",&original),("range-override",&selected),("disconnected",&restored)]{std::fs::write(dir.join(format!("{name}.png")),af::render::png_bytes(frame).unwrap()).unwrap();}}
    eprintln!("Actual native face override changed {changed} pixels; disconnected exact restore");
}
