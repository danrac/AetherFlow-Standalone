use aetherflow_headless::{document::{Document,Layer,Time},editor,mograph::{self,Field,FieldBlend,Node,Source,Wire},mograph3d,modifiers::{self,Modifier},parenting3d as mat,primitives,session::{Command,Session}};
#[cfg(not(baseline))]
use mograph::FieldLayerSettings;
fn t()->Time{Time::new(0,1).unwrap()}
fn field(id:&str,x:f64,span:f64)->Modifier{
    let mut f=Modifier::new("field",id.into());f.node=Some(Node::Field(Field::Spherical));
    f.values.insert("extent".into(),span);f.values.insert("x".into(),x);f
}
fn stack(blend:FieldBlend)->Modifier{
    let mut f=Modifier::new("field-stack","combined".into());f.node=Some(Node::FieldStack{sources:vec!["first".into(),"second".into()],blend});f
}
fn owner_2d(blend:FieldBlend)->(Document,String){
    let mut d=editor::blank();let id=mograph::create(&mut d,Source::Layer("solid-blue".into())).unwrap();
    editor::feature(&mut d,mograph::UNIFIED_INSTANCE_FEATURE);
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();
    l.modifiers[1].field_id=Some("combined".into());
    l.modifiers[1].copies=4;l.modifiers[1].values.insert("x".into(),5.);
    l.modifiers.extend([field("first",0.,10.),field("second",5.,10.),stack(blend)]);
    d.validate().unwrap();(d,id)
}
fn layer<'a>(d:&'a Document,id:&str)->&'a Layer{d.composition().layers.iter().find(|l|l.id==id).unwrap()}
fn layer_mut<'a>(d:&'a mut Document,id:&str)->&'a mut Layer{d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap()}
fn weight(d:&Document,id:&str)->f64{let l=layer(d,id);mograph::weight_at(l,&l.modifiers[1],t(),[7.5,0.,0.]).unwrap()}
fn owner_3d()->(Document,String){
    let mut base=editor::blank();base.composition_mut().width=160;base.composition_mut().height=120;base.composition_mut().layers[0].visible=false;
    let(d,source)=primitives::add(&base,"cube").unwrap();let(d,target)=primitives::add(&d,"cube").unwrap();let(mut d,owner)=mograph3d::create(&d,&source).unwrap();
    editor::feature(&mut d,mograph::UNIFIED_INSTANCE_FEATURE);
    for (id,scale) in [(&source,[0.09;3]),(&target,[0.65;3])]{let l=layer_mut(&mut d,id);l.visible=false;let obj=l.object_transform.as_mut().unwrap();obj.position=[80.,60.,0.];obj.rotation=[0.;3];obj.anchor=[0.;3];obj.scale=scale;}
    let l=layer_mut(&mut d,&owner);
    l.modifiers[1].kind="surface".into();l.modifiers[1].node=Some(Node::Surface{layer:target.clone()});l.modifiers[1].copies=12;l.modifiers[1].field_id=Some("combined".into());
    l.modifiers.extend([field("first",-900.,1.),field("second",80.,1000.),stack(FieldBlend::Multiply)]);
    d.validate().unwrap();(d,owner)
}
/// Same source and same exact native fixture linked independently to frozen
/// R62 and candidate. External output path is private qualification workspace.
#[test]
fn legacy_field_stack_cpu_bytes_and_sample_witness(){
    let out=std::env::var("AF_FIELD_LAYER_WITNESS").unwrap();
    let mut bytes=Vec::new();
    for blend in [FieldBlend::Add,FieldBlend::Multiply,FieldBlend::Min,FieldBlend::Max,FieldBlend::Subtract]{
        let(d,id)=owner_2d(blend);let l=layer(&d,&id);
        let saved=d.serialize().unwrap();assert!(!saved.windows(b"fieldLayers".len()).any(|w|w==b"fieldLayers"));
        bytes.extend(&saved);bytes.push(0);
        for p in 0..40{
            let v=mograph::weight_at(l,&l.modifiers[1],t(),[p as f64/2.,0.,0.]).unwrap();
            bytes.extend(v.to_le_bytes());
        }
        for(m,a) in modifiers::instances_in(Some(&d),l,t(),[0.;2]).unwrap(){
            for x in m{bytes.extend(x.to_le_bytes());}bytes.extend(a.to_le_bytes());
        }
    }
    let(d,id)=owner_3d();
    bytes.extend(d.serialize().unwrap());
    for p in mograph3d::plan(&d,&id,t(),mat::IDENTITY).unwrap().placements{
        for x in p.world{bytes.extend(x.to_le_bytes());}bytes.extend(p.opacity.to_le_bytes());
    }
    std::fs::write(out,bytes).unwrap();
}
#[cfg(not(baseline))]
fn setting(d:&mut Document,id:&str,field:&str,weight:f64,inverted:bool){
    let l=layer_mut(d,id);l.modifiers.last_mut().unwrap().set_field_layer(field.into(),FieldLayerSettings{weight,inverted}).unwrap();
    if l.modifiers.last().unwrap().field_layers.len()>0{editor::feature(d,mograph::FIELD_LAYER_FEATURE);}
}
#[cfg(not(baseline))]
#[test]
fn exact_full_zero_partial_invert_and_disabled_blend_endpoints(){
    for(blend,legacy,partial)in[(FieldBlend::Add,1.,0.5),(FieldBlend::Multiply,0.1875,0.546875),(FieldBlend::Min,0.25,0.625),(FieldBlend::Max,0.75,0.4375),(FieldBlend::Subtract,0.,0.)]{
        let(mut d,id)=owner_2d(blend);let original=d.serialize().unwrap();
        assert_eq!(weight(&d,&id),legacy);
        setting(&mut d,&id,"first",1.,false);setting(&mut d,&id,"second",1.,false);assert_eq!(d.serialize().unwrap(),original);
        setting(&mut d,&id,"first",0.5,false);setting(&mut d,&id,"second",0.5,false);d.validate().unwrap();assert_eq!(weight(&d,&id),partial,"{blend:?}");
        setting(&mut d,&id,"first",0.,true);setting(&mut d,&id,"second",1.,false);assert_eq!(weight(&d,&id),0.75);
        setting(&mut d,&id,"second",0.,true);assert_eq!(weight(&d,&id),1.);
        setting(&mut d,&id,"first",1.,false);assert_eq!(weight(&d,&id),0.25);
        setting(&mut d,&id,"first",1.,true);assert_eq!(weight(&d,&id),0.75);
        setting(&mut d,&id,"second",1.,false);
        layer_mut(&mut d,&id).modifiers.iter_mut().find(|m|m.id=="first").unwrap().enabled=false;
        assert_eq!(weight(&d,&id),0.75);
        // All disabled and/or zero influence is the existing no-mask result.
        setting(&mut d,&id,"second",0.,false);assert_eq!(weight(&d,&id),1.);
    }
}
#[cfg(not(baseline))]
#[test]
fn ordered_influence_uses_stable_leaf_ids_and_inversion(){
    let(mut d,id)=owner_2d(FieldBlend::Subtract);
    setting(&mut d,&id,"first",1.,true);setting(&mut d,&id,"second",0.5,false);
    assert_eq!(weight(&d,&id),0.375);
    let l=layer_mut(&mut d,&id);
    let Some(Node::FieldStack{sources,..})=&mut l.modifiers.last_mut().unwrap().node else{panic!()};sources.swap(0,1);
    assert_eq!(weight(&d,&id),0.);assert!(d.validate().is_ok());
    let l=layer(&d,&id);assert_eq!(l.modifiers.last().unwrap().field_layers["first"].inverted,true);
    assert!(mograph::wires(l).contains(&Wire::Weight("first","combined")));
    assert!(mograph::field_affects(l,&l.modifiers[1],"first"));
}
#[cfg(not(baseline))]
#[test]
fn typed_validation_rejects_orphan_nonstack_invalid_and_unmarked_atomically(){
    let(mut d,id)=owner_2d(FieldBlend::Multiply);let before=d.clone();
    let m=layer_mut(&mut d,&id).modifiers.last_mut().unwrap();
    let saved=m.clone();assert!(m.set_field_layer("unknown".into(),FieldLayerSettings{weight:0.5,inverted:false}).is_err());
    assert!(m.set_field_layer("first".into(),FieldLayerSettings{weight:f64::NAN,inverted:false}).is_err());
    assert!(m.set_field_layer("first".into(),FieldLayerSettings{weight:1.01,inverted:false}).is_err());assert_eq!(*m,saved);
    m.set_field_layer("first".into(),FieldLayerSettings{weight:0.5,inverted:true}).unwrap();
    assert!(d.validate().is_err(),"feature guard");
    editor::feature(&mut d,mograph::FIELD_LAYER_FEATURE);d.validate().unwrap();let good=d.clone();
    let mut bad=good.clone();layer_mut(&mut bad,&id).modifiers.last_mut().unwrap().field_layers.insert("unknown".into(),FieldLayerSettings{weight:0.5,inverted:false});assert!(bad.validate().is_err());
    let mut bad=good.clone();layer_mut(&mut bad,&id).modifiers[1].field_layers.insert("first".into(),FieldLayerSettings{weight:0.5,inverted:false});assert!(bad.validate().is_err());
    let mut bad=good.clone();layer_mut(&mut bad,&id).modifiers.last_mut().unwrap().field_layers.get_mut("first").unwrap().weight=-0.1;assert!(bad.validate().is_err());
    let mut session=Session::new(before.clone()).unwrap();session.apply(session.revision(),&[Command::ReplaceDocument{document:good.clone()}]).unwrap();
    assert_eq!(Document::parse(&session.snapshot().document.serialize().unwrap()).unwrap(),good);
    session.undo(session.revision()).unwrap();assert_eq!(session.snapshot().document,before);session.redo(session.revision()).unwrap();assert_eq!(session.snapshot().document,good);
}
#[cfg(not(baseline))]
#[test]
fn actual_native_2d_and_3d_density_weight_and_inversion_preserve_placements(){
    let(mut d,id)=owner_2d(FieldBlend::Multiply);
    let original=modifiers::instances_in(Some(&d),layer(&d,&id),t(),[0.;2]).unwrap();
    setting(&mut d,&id,"first",0.,false);setting(&mut d,&id,"second",0.,false);
    let all=modifiers::instances_in(Some(&d),layer(&d,&id),t(),[0.;2]).unwrap();
    assert_eq!(original.iter().map(|(m,_)|*m).collect::<Vec<_>>(),all.iter().map(|(m,_)|*m).collect::<Vec<_>>());
    assert!(all.iter().all(|(_,a)|*a==1.));assert!(original.iter().any(|(_,a)|*a<1.));
    let(mut d,id)=owner_3d();let original=mograph3d::plan(&d,&id,t(),mat::IDENTITY).unwrap();
    assert!(original.placements.iter().all(|p|p.opacity==0.));
    let original_world=original.placements.iter().map(|p|p.world).collect::<Vec<_>>();
    setting(&mut d,&id,"first",0.,false);setting(&mut d,&id,"second",0.,false);
    let all=mograph3d::plan(&d,&id,t(),mat::IDENTITY).unwrap();
    assert_eq!(all.placements.len(),12);
    assert_eq!(original_world,all.placements.iter().map(|p|p.world).collect::<Vec<_>>());
    assert!(all.placements.iter().all(|p|p.opacity==1.));
    setting(&mut d,&id,"first",1.,true);setting(&mut d,&id,"second",0.,false);
    let inverted=mograph3d::plan(&d,&id,t(),mat::IDENTITY).unwrap();
    assert!(inverted.placements.iter().all(|p|p.opacity==1.));
}
#[test]
#[ignore="Native GPU lease required"]
fn legacy_native_gpu_output_witness(){
    let(mut d,id)=owner_3d();let f=layer_mut(&mut d,&id).modifiers.iter_mut().find(|m|m.id=="first").unwrap();f.values.insert("x".into(),80.);f.values.insert("extent".into(),1000.);d.validate().unwrap();let im=aetherflow_headless::render::at_time_gpu_cancelable(&d,t(),&||false).unwrap().readback_image().unwrap();
    assert!(im.pixels.iter().filter(|p|p[3]>0.5).count()>10);
    let bytes=im.pixels.iter().flat_map(|p|p.iter().flat_map(|v|v.to_le_bytes())).collect::<Vec<_>>();
    std::fs::write(std::env::var("AF_FIELD_LAYER_GPU_WITNESS").unwrap(),bytes).unwrap();
}
#[cfg(not(baseline))]
#[test]
#[ignore="Native GPU lease required"]
fn actual_native_gpu_zero_bypass_and_invert_visible_placements(){
    let(mut d,id)=owner_3d();
    let gpu=|doc:&Document|aetherflow_headless::render::at_time_gpu_cancelable(doc,t(),&||false).unwrap().readback_image().unwrap();
    let original=gpu(&d);assert!(original.pixels.iter().all(|p|p[3]==0.));
    setting(&mut d,&id,"first",0.,false);setting(&mut d,&id,"second",0.,false);d.validate().unwrap();
    let full=gpu(&d);assert!(full.pixels.iter().filter(|p|p[3]>0.5).count()>10);
    setting(&mut d,&id,"first",1.,true);let inverted=gpu(&d);assert_eq!(inverted.pixels,full.pixels);
    setting(&mut d,&id,"first",0.5,false);let partial=gpu(&d);
    assert_ne!(partial.pixels,original.pixels);assert_ne!(partial.pixels,full.pixels);
    assert!(partial.pixels.iter().all(|p|p.iter().all(|v|v.is_finite())));
}
