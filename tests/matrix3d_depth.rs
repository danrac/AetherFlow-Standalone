use aetherflow_headless::{document::{Document,Time},editor,mograph::{self,Field,FieldBlend,Node,Source},mograph3d,modifiers::{self,Modifier,InstanceTransformSpace},parenting3d as mat,primitives,session::{Command,Session}};
fn t()->Time{Time::new(0,1).unwrap()}
fn make()->(Document,String){
    let(d,src)=primitives::add(&editor::blank(),"cube").unwrap();let(mut d,owner)=mograph3d::create(&d,&src).unwrap();
    let m=&mut d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap().modifiers[1];
    m.kind="grid".into();m.node=Some(Node::Grid{rows:2});m.copies=3;m.values.insert("x".into(),12.);m.values.insert("y".into(),34.);m.values.insert("z".into(),56.);
    d.validate().unwrap();(d,owner)
}
fn depth(d:&mut Document,owner:&str,n:u32){
    let m=&mut d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap().modifiers[1];assert!(mograph::set_grid_depth(m,n));if n>1{editor::feature(d,mograph::MATRIX_3D_FEATURE);}
}
#[test]
fn matrix_3d_xyz_cells_legacy_layer_zero_exact_and_stable_ids(){
    let (old,id)=make();
    let legacy=mograph3d::plan(&old,&id,t(),mat::IDENTITY).unwrap();
    let mut d=old.clone();depth(&mut d,&id,3);d.validate().unwrap();
    let b=mograph3d::plan(&d,&id,t(),mat::IDENTITY).unwrap();assert_eq!(b.placements.len(),18);
    let origin=mat::point(b.placements[0].world,[0.;3]);
    for(i,p)in b.placements.iter().enumerate(){
        let point=mat::point(p.world,[0.;3]);let delta=[point[0]-origin[0],point[1]-origin[1],point[2]-origin[2]];
        assert_eq!(delta,[12.*(i%3) as f64,34.*((i/3)%2) as f64,56.*(i/6) as f64]); 
        if i<6{let q=&legacy.placements[i];assert_eq!(p.identity,q.identity);assert_eq!(p.world,q.world);assert_eq!(p.rows,q.rows);assert_eq!(p.cofactors,q.cofactors);}
    }
    assert_eq!(b.placements.iter().map(|p|&p.identity).collect::<std::collections::BTreeSet<_>>().len(),18);
    let mut wider=d.clone();let l=wider.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();l.modifiers[1].copies=4;wider.validate().unwrap();
    let c=mograph3d::plan(&wider,&id,t(),mat::IDENTITY).unwrap();for z in 0..3{for y in 0..2{for x in 0..3{
        assert_eq!(b.placements[x+3*y+6*z].identity,c.placements[x+4*y+8*z].identity);
    }}}
    let mut s=Session::new(old.clone()).unwrap();s.apply(s.revision(),&[Command::ReplaceDocument{document:d.clone()}]).unwrap();
    assert_eq!(Document::parse(&s.document().serialize().unwrap()).unwrap(),d);s.undo(s.revision()).unwrap();assert_eq!(s.document(),&old);s.redo(s.revision()).unwrap();assert_eq!(s.document(),&d);
}
#[test]
fn matrix_field_density_and_local_random_stable_for_legacy_plane(){
    let(mut d,id)=make();editor::feature(&mut d,mograph::UNIFIED_INSTANCE_FEATURE);editor::feature(&mut d,modifiers::INSTANCE_TRANSFORM_FEATURE);
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();
    let mut f=Modifier::new("field","spherical".into());f.node=Some(Node::Field(Field::Spherical));f.values.insert("extent".into(),250.);
    let mut stack=Modifier::new("field-stack","stack".into());stack.node=Some(Node::FieldStack{sources:vec!["spherical".into()],blend:FieldBlend::Multiply});
    let mut random=Modifier::new("randomize","random".into());random.node=Some(Node::Randomize);random.instance_transform_space=Some(InstanceTransformSpace::Local);random.values.insert("x".into(),3.);random.values.insert("randomScaleZ".into(),0.15);
    l.modifiers[1].field_id=Some("stack".into());l.modifiers.extend([random,f,stack]);d.validate().unwrap();
    let old=d.clone();depth(&mut d,&id,3);d.validate().unwrap();
    let a=mograph3d::plan(&old,&id,t(),mat::IDENTITY).unwrap();let b=mograph3d::plan(&d,&id,t(),mat::IDENTITY).unwrap();
    assert_eq!(a.placements.len(),6);assert_eq!(b.placements.len(),18);
    for(p,q)in a.placements.iter().zip(&b.placements){assert_eq!(p.identity,q.identity);assert_eq!(p.world,q.world);assert_eq!(p.opacity,q.opacity);}
    let mut far=d.clone();let m=&mut far.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().modifiers[1];m.values.insert("z".into(),500.);
    let c=mograph3d::plan(&far,&id,t(),mat::IDENTITY).unwrap();assert!(c.placements[6..].iter().all(|p|p.opacity==0.));assert!(c.placements[..6].iter().any(|p|p.opacity>0.));
}
#[test]
fn depth_guard_default_spacing_and_legacy_2d(){
    let(mut d,id)=make();let m=&mut d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().modifiers[1];m.values.remove("z");assert!(!mograph::set_grid_depth(m,11));assert!(mograph::set_grid_depth(m,2));assert_eq!(m.value("z",t()).unwrap(),100.);assert!(d.validate().is_err());editor::feature(&mut d,mograph::MATRIX_3D_FEATURE);d.validate().unwrap();
    let mut f=editor::blank();let id=mograph::create(&mut f,Source::Layer("solid-blue".into())).unwrap();let m=&mut f.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().modifiers[1];m.kind="grid".into();m.node=Some(Node::Grid{rows:2});m.copies=2;m.values.insert("x".into(),10.);m.values.insert("y".into(),20.);
    f.validate().unwrap();let l=f.composition().layers.iter().find(|l|l.id==id).unwrap();let x=modifiers::instances_in(Some(&f),l,t(),[0.;2]).unwrap();assert_eq!(x.iter().map(|(m,_)|[m[4],m[5]]).collect::<Vec<_>>(),[[0.,0.],[10.,0.],[0.,20.],[10.,20.]]);
    assert!(!String::from_utf8(f.serialize().unwrap()).unwrap().contains("gridDepthLayers"));let mut bad=f.clone();depth(&mut bad,&id,2);assert!(bad.validate().is_err());
}
#[test]
#[ignore="Native Metal exclusive lease; actual Matrix Z depth render"]
fn native_matrix_depth_render_and_depth_one_exact_restore(){
    use aetherflow_headless::render;
    let(mut old,id)=make();old.composition_mut().width=320;old.composition_mut().height=240;
    let source=match mograph::source(old.composition().layers.iter().find(|l|l.id==id).unwrap()).unwrap(){Source::Mesh(id)=>id.clone(),_=>unreachable!()};
    for l in &mut old.composition_mut().layers{
        if l.id==source{l.visible=false;let o=l.object_transform.as_mut().unwrap();o.position=[120.,100.,0.];o.scale=[0.15;3];}
        else if l.id==id{let o=l.object_transform.as_mut().unwrap();o.rotation=[25.,30.,0.];l.modifiers[1].values.insert("x".into(),35.);l.modifiers[1].values.insert("y".into(),35.);l.modifiers[1].values.insert("z".into(),45.);}
        else{l.visible=false;}
    }
    old.validate().unwrap();
    let gpu=|doc:&Document|render::at_time_gpu_cancelable(doc,t(),&||false).unwrap().readback_image().unwrap();
    let original=gpu(&old);let mut expanded=old.clone();depth(&mut expanded,&id,3);expanded.validate().unwrap();let actual=gpu(&expanded);
    let changed=original.pixels.iter().zip(&actual.pixels).filter(|(a,b)|a!=b).count();assert!(changed>0);
    depth(&mut expanded,&id,1);assert_eq!(gpu(&expanded).pixels,original.pixels);
    eprintln!("MATRIX actual native depth render changed {changed} pixels, depth-one exact raw restoration.");
}
