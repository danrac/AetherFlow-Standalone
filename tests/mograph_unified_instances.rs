use aetherflow_headless::{document::{Document,Time},editor,mograph::{self,Field,FieldBlend,Node,Source,Wire},
    mograph3d,modifiers::{self,Modifier},parenting3d as mat,primitives,session::{Command,Session}};
fn t()->Time{Time::new(0,1).unwrap()}
fn field(id:&str,x:f64,span:f64)->Modifier{
    let mut f=Modifier::new("field",id.into());f.node=Some(Node::Field(Field::Spherical));
    f.values.insert("extent".into(),span);f.values.insert("x".into(),x);f
}
fn stack(ids:&[&str],blend:FieldBlend)->Modifier{
    let mut f=Modifier::new("field-stack","combined".into());f.node=Some(Node::FieldStack{sources:ids.iter().map(|s|(*s).into()).collect(),blend});f
}
#[test]
fn native_field_stack_moves_and_density_preserves_original_ids(){
    let mut d=editor::blank();let id=mograph::create(&mut d,Source::Layer("solid-blue".into())).unwrap();
    let original=d.clone();editor::feature(&mut d,mograph::UNIFIED_INSTANCE_FEATURE);
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();
    let distribution=&mut l.modifiers[1];distribution.copies=4;distribution.values.insert("x".into(),10.);
    let mut op=Modifier::new("transform","move".into());op.values.insert("y".into(),20.);op.field_id=Some("combined".into());
    l.modifiers.extend([op,field("first",0.,20.),field("second",10.,20.),stack(&["first","second"],FieldBlend::Multiply)]);
    d.validate().unwrap();
    let l=d.composition().layers.iter().find(|l|l.id==id).unwrap();
    let matrices=modifiers::instances_in(Some(&d),l,t(),[0.;2]).unwrap();
    let y=matrices.iter().map(|(m,_)|m[5]).collect::<Vec<_>>();
    assert_eq!(y,[10.,10.,0.,0.]);
    assert!(mograph::wires(l).contains(&Wire::Weight("first","combined")));
    assert!(mograph::wires(l).contains(&Wire::Weight("second","combined")));
    assert!(mograph::field_affects(l,&l.modifiers[2],"first"));
    for(blend,expected)in[(FieldBlend::Add,1.),(FieldBlend::Multiply,0.5625),(FieldBlend::Min,0.75),(FieldBlend::Max,0.75),(FieldBlend::Subtract,0.)]{
        let mut variant=d.clone();let l=variant.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();
        l.modifiers[5].node=Some(Node::FieldStack{sources:vec!["first".into(),"second".into()],blend});
        assert_eq!(mograph::weight_at(l,&l.modifiers[2],t(),[5.,0.,0.]).unwrap(),expected);
    }
    let mut next=d.clone();let l=next.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();
    l.modifiers[1].field_id=Some("combined".into());l.modifiers[2].enabled=false;
    l.modifiers[5].node=Some(Node::FieldStack{sources:vec!["first".into(),"second".into()],blend:FieldBlend::Min});
    next.validate().unwrap();
    let l=next.composition().layers.iter().find(|l|l.id==id).unwrap();
    let a=modifiers::instances_in(Some(&next),l,t(),[0.;2]).unwrap();
    assert_eq!(a.len(),4);assert_eq!(a[2].1,0.);assert_eq!(a[3].1,0.);assert_eq!(a,modifiers::instances_in(Some(&next),l,t(),[0.;2]).unwrap());
    let mut bad=next.clone();bad.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().modifiers[5].node=Some(Node::FieldStack{sources:vec!["combined".into()],blend:FieldBlend::Max});assert!(bad.validate().is_err());
    let mut session=Session::new(original.clone()).unwrap();session.apply(session.revision(),&[Command::ReplaceDocument{document:next.clone()}]).unwrap();
    assert_eq!(Document::parse(&session.snapshot().document.serialize().unwrap()).unwrap(),next);session.undo(session.revision()).unwrap();assert_eq!(session.snapshot().document,original);session.redo(session.revision()).unwrap();assert_eq!(session.snapshot().document,next);
}
#[test]
fn native_surface_area_world_placement_and_live_target_undo(){
    let(d,source)=primitives::add(&editor::blank(),"cube").unwrap();let(d,target)=primitives::add(&d,"cube").unwrap();let(mut d,owner)=mograph3d::create(&d,&source).unwrap();
    let target_obj=d.composition_mut().layers.iter_mut().find(|l|l.id==target).unwrap().object_transform.as_mut().unwrap();
    target_obj.position=[500.,300.,20.];target_obj.rotation=[0.;3];target_obj.anchor=[0.;3];target_obj.scale=[2.,1.,0.5];
    editor::feature(&mut d,mograph::UNIFIED_INSTANCE_FEATURE);
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();
    let original_source=mograph::source(l).unwrap().clone();let id=l.modifiers[1].id.clone();
    l.modifiers[1].kind="grid".into();l.modifiers[1].node=Some(Node::Grid{rows:2});let _=l;
    d.validate().unwrap();
    let l=d.composition().layers.iter().find(|l|l.id==owner).unwrap();
    assert_eq!(mograph3d::plan(&d,&owner,t(),mat::IDENTITY).unwrap().placements.len(),6);
    assert_eq!(mograph::source(l),Some(&original_source));let before=d.clone();
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();
    l.modifiers[1].kind="surface".into();l.modifiers[1].node=Some(Node::Surface{layer:target.clone()});l.modifiers[1].copies=64;
    d.validate().unwrap();
    let l=d.composition().layers.iter().find(|l|l.id==owner).unwrap();
    assert_eq!(l.modifiers[1].id,id);assert_eq!(mograph::source(l),Some(&original_source));
    assert!(mograph::wires(l).contains(&Wire::Surface(&target,&id)));
    let batch=mograph3d::plan(&d,&owner,t(),mat::IDENTITY).unwrap();
    assert_eq!(batch.placements.len(),64);
    let centers=batch.placements.iter().map(|p|mat::point(p.world,[0.;3])).collect::<Vec<_>>();
    let target_layer=d.composition().layers.iter().find(|l|l.id==target).unwrap();
    let unit=target_layer.size[0].min(target_layer.size[1])*0.32;
    let mut face_counts=[0;3];
    for p in &centers{
        let q=[(p[0]-500.).abs()/(2.*unit),(p[1]-300.).abs()/unit,(p[2]-20.).abs()/(0.5*unit)];
        assert!(q.iter().all(|v|*v<=1.+1e-10));let axis=q.iter().position(|v|(*v-1.).abs()<1e-10).expect("actual face");
        face_counts[axis]+=1;
    }
    // Rectangular cube areas x:y:z = .5:1:2. Stratified sampling approximates these ratios.
    assert!((face_counts[0] as f64-64./7.).abs()<=3.);
    assert!((face_counts[1] as f64-128./7.).abs()<=3.);
    assert!((face_counts[2] as f64-256./7.).abs()<=3.);
    let repeat=mograph3d::plan(&d,&owner,t(),mat::IDENTITY).unwrap();assert_eq!(repeat.placements.iter().map(|p|mat::point(p.world,[0.;3])).collect::<Vec<_>>(),centers);
    let mut translated=d.clone();translated.composition_mut().layers.iter_mut().find(|l|l.id==target).unwrap().object_transform.as_mut().unwrap().position[0]+=100.;
    let moved=mograph3d::plan(&translated,&owner,t(),mat::IDENTITY).unwrap();
    for(p,q)in centers.iter().zip(moved.placements.iter()){let c=mat::point(q.world,[0.;3]);assert!((c[0]-p[0]-100.).abs()<1e-8);assert!((c[1]-p[1]).abs()<1e-8);}
    let mut invalid=d.clone();invalid.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap().modifiers[1].node=Some(Node::Surface{layer:source});assert!(invalid.validate().is_err());
    let mut session=Session::new(before.clone()).unwrap();session.apply(session.revision(),&[Command::ReplaceDocument{document:d.clone()}]).unwrap();
    assert_eq!(Document::parse(&session.snapshot().document.serialize().unwrap()).unwrap(),d);session.undo(session.revision()).unwrap();assert_eq!(session.snapshot().document,before);
}

#[test]
#[ignore="Native GPU lease required"]
fn native_gpu_surface_and_field_stack_mask_actual_render(){
    use aetherflow_headless::render;
    let mut base=editor::blank();
    base.composition_mut().width=320;base.composition_mut().height=240;
    base.composition_mut().layers[0].visible=false;
    let(d,source)=primitives::add(&base,"cube").unwrap();let(d,target)=primitives::add(&d,"cube").unwrap();
    let(mut d,owner)=mograph3d::create(&d,&source).unwrap();
    editor::feature(&mut d,mograph::UNIFIED_INSTANCE_FEATURE);
    for (id,scale) in [(&source,[0.06;3]),(&target,[0.65;3])]{
        let l=d.composition_mut().layers.iter_mut().find(|l|&l.id==id).unwrap();
        l.visible=false;let obj=l.object_transform.as_mut().unwrap();
        obj.position=[160.,120.,0.];obj.rotation=[0.;3];obj.anchor=[0.;3];obj.scale=scale;
    }
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();
    l.modifiers[1].kind="surface".into();l.modifiers[1].node=Some(Node::Surface{layer:target.clone()});l.modifiers[1].copies=24;
    d.validate().unwrap();let original=d.clone();
    let gpu=|doc:&Document|{render::at_time_gpu_cancelable(doc,t(),&||false).unwrap().readback_image().unwrap()};
    let before=gpu(&d);let full_count=before.pixels.iter().filter(|p|p[3]>0.5).count();assert!(full_count>30);
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();l.modifiers[1].field_id=Some("combined".into());
    l.modifiers.extend([field("first",-900.,1.),field("second",900.,1.),stack(&["first","second"],FieldBlend::Multiply)]);
    d.validate().unwrap();let masked=gpu(&d);let mask_count=masked.pixels.iter().filter(|p|p[3]>0.5).count();
    assert_eq!(mask_count,0);
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();
    l.modifiers.iter_mut().find(|m|m.id=="combined").unwrap().enabled=false;
    d.validate().unwrap();let restored=gpu(&d);assert_eq!(restored.pixels,before.pixels);
    assert_eq!(d.composition().layers.len(),original.composition().layers.len());
    eprintln!("native surface mask visible pixels {full_count} -> {mask_count} -> {full_count}");
}

#[test]
fn native_radial_world_axes_partial_arc_and_stable_ids(){
    use mograph::RadialAxis;
    let(mut d,source)=primitives::add(&editor::blank(),"cube").unwrap();
    d.composition_mut().layers.iter_mut().find(|l|l.id==source).unwrap().object_transform.as_mut().unwrap().position=[300.,300.,20.];
    let(mut d,owner)=mograph3d::create(&d,&source).unwrap();let legacy=d.clone();
    editor::feature(&mut d,mograph::RADIAL_INSTANCE_FEATURE);editor::feature(&mut d,mograph::UNIFIED_INSTANCE_FEATURE);
    let set=|d:&mut Document,axis,orient,arc,offset,radius,copies|{
        let m=&mut d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap().modifiers[1];m.kind="radial".into();m.node=Some(Node::Radial{axis,orient});m.copies=copies;
        for(key,value)in[("radialRadius",radius),("radialArc",arc),("radialOffset",offset)]{m.values.insert(key.into(),value);}
    };
    set(&mut d,RadialAxis::Z,true,360.,0.,100.,4);d.validate().unwrap();
    let batch=mograph3d::plan(&d,&owner,t(),mat::IDENTITY).unwrap();let ids=batch.placements.iter().map(|p|p.identity.clone()).collect::<Vec<_>>();
    for (p,expected) in batch.placements.iter().zip([[400.,300.,20.],[300.,400.,20.],[200.,300.,20.],[300.,200.,20.]]){
        let q=mat::point(p.world,[0.;3]);assert!(q.iter().zip(expected).all(|(a,b)|(a-b).abs()<1e-8),"{q:?} vs {expected:?}");
        let x=mat::point(p.world,[1.,0.,0.]);assert!((x[0]-q[0]-(q[0]-300.)/100.).abs()<1e-8);assert!((x[1]-q[1]-(q[1]-300.)/100.).abs()<1e-8);
    }
    set(&mut d,RadialAxis::X,false,180.,0.,50.,4);d.validate().unwrap();
    let batch=mograph3d::plan(&d,&owner,t(),mat::IDENTITY).unwrap();assert_eq!(batch.placements.iter().map(|p|p.identity.clone()).collect::<Vec<_>>(),ids);
    let first=mat::point(batch.placements[0].world,[0.;3]);let last=mat::point(batch.placements[3].world,[0.;3]);assert!((first[1]-350.).abs()<1e-8);assert!((last[1]-250.).abs()<1e-8);assert!((last[2]-20.).abs()<1e-8);
    let m=d.composition().layers.iter().find(|l|l.id==owner).unwrap();assert!(mograph::wires(m).iter().any(|x|matches!(x,Wire::Output(_))));
    let mut expanded=d.clone();set(&mut expanded,RadialAxis::Y,false,180.,30.,75.,5);expanded.validate().unwrap();
    let b=mograph3d::plan(&expanded,&owner,t(),mat::IDENTITY).unwrap();assert_eq!(b.placements.iter().take(4).map(|p|p.identity.clone()).collect::<Vec<_>>(),ids);
    let mut single=d.clone();set(&mut single,RadialAxis::Z,false,360.,90.,50.,1);single.validate().unwrap();
    let b=mograph3d::plan(&single,&owner,t(),mat::IDENTITY).unwrap();assert_eq!(b.placements.len(),1);
    let q=mat::point(b.placements[0].world,[0.;3]);assert!(q.iter().zip([300.,350.,20.]).all(|(a,b)|(a-b).abs()<1e-8),"{q:?}");
    let mut bad=d.clone();bad.required_features.retain(|v|v!=mograph::RADIAL_INSTANCE_FEATURE);assert!(bad.validate().is_err());
    assert_eq!(d.composition().layers.iter().find(|l|l.id==source),legacy.composition().layers.iter().find(|l|l.id==source));
    assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
    let mut session=Session::new(legacy.clone()).unwrap();session.apply(session.revision(),&[Command::ReplaceDocument{document:d.clone()}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.document(),&legacy);session.redo(session.revision()).unwrap();assert_eq!(session.document(),&d);
}

#[test]
#[ignore="Native GPU lease required"]
fn native_gpu_radial_actual_placements_and_legacy_restore(){
    use aetherflow_headless::{render,gpu_scene};
    use mograph::RadialAxis;
    let mut d=editor::blank();d.composition_mut().width=320;d.composition_mut().height=240;d.composition_mut().layers[0].visible=false;
    let(mut d,source)=primitives::add(&d,"cube").unwrap();
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==source).unwrap();l.visible=false;
    let obj=l.object_transform.as_mut().unwrap();obj.position=[160.,120.,0.];obj.scale=[0.17,0.05,0.05];obj.rotation=[0.;3];
    let(mut d,owner)=mograph3d::create(&d,&source).unwrap();let saved=d.clone();
    let gpu=|d:&Document|{
        gpu_scene::take_used();let im=render::at_time_gpu_cancelable(d,t(),&||false).unwrap().readback_image().unwrap();
        assert!(gpu_scene::take_used(),"native GPU path");im
    };
    let legacy=gpu(&d);editor::feature(&mut d,mograph::RADIAL_INSTANCE_FEATURE);editor::feature(&mut d,mograph::UNIFIED_INSTANCE_FEATURE);
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();let m=&mut l.modifiers[1];
    m.kind="radial".into();m.node=Some(Node::Radial{axis:RadialAxis::Z,orient:true});m.copies=4;
    m.values.insert("radialRadius".into(),65.);m.values.insert("radialArc".into(),360.);m.values.insert("radialOffset".into(),0.);
    d.validate().unwrap();
    let radial=gpu(&d);let count=radial.pixels.iter().filter(|p|p[3]>0.5).count();assert!(count>50);
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();l.modifiers[1].copies=1;
    let single=gpu(&d);let one=single.pixels.iter().filter(|p|p[3]>0.5).count();assert!(one>0&&count>one*2);
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();l.modifiers[1].copies=4;l.modifiers[1].node=Some(Node::Radial{axis:RadialAxis::Z,orient:false});
    let fixed=gpu(&d);assert_ne!(radial.pixels,fixed.pixels);
    let restored=gpu(&saved);assert_eq!(restored.pixels,legacy.pixels);
    eprintln!("actual radial native visible pixels four {count}, one {one}; Follow Angle differs, legacy raw exact");
}
#[test]
fn native_2d_radial_uses_same_arc_and_source_identity(){
    use mograph::RadialAxis;
    let mut d=editor::blank();let owner=mograph::create(&mut d,Source::Layer("solid-blue".into())).unwrap();
    let before=d.clone();
    editor::feature(&mut d,mograph::RADIAL_INSTANCE_FEATURE);editor::feature(&mut d,mograph::UNIFIED_INSTANCE_FEATURE);
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();let m=&mut l.modifiers[1];
    m.kind="radial".into();m.node=Some(Node::Radial{axis:RadialAxis::Z,orient:true});m.copies=4;
    m.values.insert("radialRadius".into(),50.);m.values.insert("radialArc".into(),360.);m.values.insert("radialOffset".into(),0.);
    d.validate().unwrap();let l=d.composition().layers.iter().find(|l|l.id==owner).unwrap();
    let placements=modifiers::instances_in(Some(&d),l,t(),[100.,100.]).unwrap();
    assert_eq!(placements.len(),4);
    for ((m,_),q) in placements.iter().zip([[150.,100.],[100.,150.],[50.,100.],[100.,50.]]){
        let p=aetherflow_headless::parenting::point(*m,[100.,100.]);assert!(p.iter().zip(q).all(|(a,b)|(a-b).abs()<1e-8));
    }
    let expanded=modifiers::expand(&d,t()).unwrap();
    assert_eq!(expanded.composition().layers.len(),5,"actual four render copies plus original native artwork");
    let original=d.clone();let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();l.modifiers[1].node=Some(Node::Radial{axis:RadialAxis::X,orient:true});assert!(d.validate().is_err());
    let mut session=Session::new(before.clone()).unwrap();session.apply(session.revision(),&[Command::ReplaceDocument{document:original.clone()}]).unwrap();assert_eq!(Document::parse(&original.serialize().unwrap()).unwrap(),original);session.undo(session.revision()).unwrap();assert_eq!(session.document(),&before);
}
#[test]
fn native_2d_radial_cpu_actual_render_and_count(){
    use aetherflow_headless::render;use mograph::RadialAxis;
    let mut d=editor::blank();d.composition_mut().width=320;d.composition_mut().height=240;
    let l=&mut d.composition_mut().layers[0];l.visible=false;l.size=[12.,12.];l.position=[160.,120.];l.transform.anchor=[6.,6.];
    let owner=mograph::create(&mut d,Source::Layer("solid-blue".into())).unwrap();
    editor::feature(&mut d,mograph::RADIAL_INSTANCE_FEATURE);editor::feature(&mut d,mograph::UNIFIED_INSTANCE_FEATURE);
    let m=&mut d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap().modifiers[1];m.kind="radial".into();m.node=Some(Node::Radial{axis:RadialAxis::Z,orient:true});m.copies=4;m.values.insert("radialRadius".into(),50.);
    d.validate().unwrap();let four=render::at_time(&d,t()).unwrap();let count=four.pixels.iter().filter(|p|p[3]>0.5).count();
    d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap().modifiers[1].copies=1;
    let one=render::at_time(&d,t()).unwrap().pixels.iter().filter(|p|p[3]>0.5).count();
    assert!(one>0&&count==4*one,"four {count}, one {one}");eprintln!("actual native 2D radial four={count}, one={one}");
}
