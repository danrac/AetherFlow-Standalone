// Regression covers the actual Review55 Default Cube and native 3D caster,
// CPU render and selection-cage routes, not merely an abstract delay array.
use super::*;
use crate::{document::{Key,Track,LayerTiming},mograph::Field};
fn t(n:i64,d:i64)->Time{Time::new(n,d).unwrap()}
fn l<'a>(d:&'a Document,id:&str)->&'a Layer{d.composition().layers.iter().find(|l|l.id==id).unwrap()}
fn lm<'a>(d:&'a mut Document,id:&str)->&'a mut Layer{d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap()}
fn track(property:&str,a:f64,b:f64)->Track{Track{property:property.into(),interpolation:"linear".into(),keys:vec![Key{time:t(0,1),value:serde_json::json!(a),tangents:None},Key{time:t(2,1),value:serde_json::json!(b),tangents:None}]}}
fn field(id:&str,kind:Field,x:f64,extent:f64)->Modifier{
    let mut m=Modifier::new("field",id.into());m.node=Some(Node::Field(kind));
    m.values.insert("extent".into(),extent);m.values.insert("x".into(),x);m
}
fn fixture()->(Document,String,String){
    let (mut d,source)=crate::starter::default_cube().unwrap();
    let src=lm(&mut d,&source);let x=src.object_transform.as_ref().unwrap().position[0];
    src.tracks.extend([track("objectScaleX",0.25,1.25),track("objectScaleY",0.35,0.95),track("objectScaleZ",0.4,1.1),track("objectPositionX",x-50.,x+50.),track("objectRotationZ",-20.,20.)]);
    // Keep original source hidden: the generator only links the source asset.
    src.visible=false;
    let (mut d,owner)=create(&d,&source).unwrap();
    let l=lm(&mut d,&owner);l.object_transform.as_mut().unwrap().position=[20.,-15.,10.];
    let a=&mut l.modifiers[1];a.copies=5;a.values.insert("x".into(),160.);a.values.insert("delay".into(),0.25);
    let mut rand=Modifier::new("randomize","test-randomize".into());rand.node=Some(Node::Randomize);rand.field_id=Some("noise-field".into());
    rand.values.insert("x".into(),18.);rand.values.insert("rotation".into(),10.);rand.values.insert("delay".into(),0.125);
    let mut transform=Modifier::new("transform","test-transform".into());transform.field_id=Some("sphere-field".into());
    transform.values.insert("y".into(),30.);transform.values.insert("scale".into(),1.15);transform.values.insert("delay".into(),0.125);
    // Animated field remains independently sampled by the effect stage.
    let mut sphere=field("sphere-field",Field::Spherical,300.,420.);sphere.tracks.push(track("x",250.,350.));
    l.modifiers.extend([rand,transform,field("noise-field",Field::Noise,0.,80.),sphere]);
    d.validate().unwrap();(d,source,owner)
}
fn near(a:[f64;3],b:[f64;3]){for k in 0..3{assert!((a[k]-b[k]).abs()<1e-8,"point differs {a:?} {b:?}");}}
fn sample_time(i:usize)->Time{t(4-i as i64,2)}
#[cfg_attr(test,test)]
pub(super) fn native_default_cube_scale_cascade_exact_vertices_and_cages(){
    let (d,source,owner)=fixture();let before=d.clone();let time=t(2,1);
    let b=plan(&d,&owner,time,mat::IDENTITY).unwrap();assert_eq!(b.placements.len(),5);
    let actual=crate::scene3d::diagnostic_mograph3d_casters(&d,&[l(&d,&owner)],time).unwrap();assert_eq!(actual.len(),60,"actual native mesh caster faces");
    let mut visible=d.clone();lm(&mut visible,&source).visible=true;
    let stage=modifiers::instances3_in(Some(&d),l(&d,&owner),time,[0.;3]).unwrap();
    let controller=curve::world(&d,l(&d,&owner),time).unwrap();
    let (cages,lines,_)=crate::scene3d::selection_geometry(&d,l(&d,&owner),time).unwrap();
    assert_eq!((cages.len(),lines.len()),(40,60));
    let mut widths=vec![];
    for (i,p) in b.placements.iter().enumerate(){
        assert_eq!(p.source_delay,Some(i as f64*0.5));
        let sample=sample_time(i);let object=crate::evaluate::object_transform(l(&d,&source),sample).unwrap().unwrap();
        let group=mat::multiply(controller,mat::translation(object.position));
        let m=stage[i].0;let expected=mat::multiply(group,std::array::from_fn(|k|m[k/4][k%4]));
        assert_eq!(p.world,expected,"controller and source position compose once");
        let oracle=crate::scene3d::diagnostic_mograph3d_casters(&visible,&[l(&visible,&source)],sample).unwrap();
        assert_eq!(oracle.len(),12);
        for (a,b) in actual[i*12..(i+1)*12].iter().zip(&oracle){
            for (&a,b) in a.iter().zip(b){near(a,mat::point(p.world,curve::sub(*b,object.position)));}
        }
        let (points,_,_)=crate::scene3d::base_selection_geometry(&visible,l(&visible,&source),sample).unwrap();
        for (a,b) in cages[i*8..(i+1)*8].iter().zip(points){near(*a,mat::point(p.world,curve::sub(b,object.position)));}
        let lo=cages[i*8..(i+1)*8].iter().map(|x|x[0]).fold(f64::INFINITY,f64::min);
        let hi=cages[i*8..(i+1)*8].iter().map(|x|x[0]).fold(f64::NEG_INFINITY,f64::max);
        widths.push(hi-lo);
    }
    assert!(widths.windows(2).all(|w|w[0]>w[1]),"visible progressive scale widths {widths:?}");
    assert_eq!(d,before,"live source keys/controller unchanged");
    eprintln!("actual 3D cascaded widths {widths:?}, 60 faces and 40 cage points matched independent sampled native source geometry");
}
#[cfg_attr(test,test)]
pub(super) fn no_delay_legacy_shuffled_and_stage_clock_independent(){
    let (mut d,source,owner)=fixture();let time=t(2,1);
    let base=modifiers::instances3_in(Some(&d),l(&d,&owner),time,[0.;3]).unwrap();
    let with=modifiers::instances3_with_source_delay(Some(&d),l(&d,&owner),time,[0.;3]).unwrap();
    assert_eq!(base,with.iter().map(|(m,a,_)|(*m,*a)).collect::<Vec<_>>());
    {let m=&mut lm(&mut d,&owner).modifiers;m[1].shuffle=true;m[1].seed=81;m[3].per_instance=false;}
    let mut rank=(0u32..5).collect::<Vec<_>>();rank.sort_by(|a,b|modifiers::random(81,*a).total_cmp(&modifiers::random(81,*b)));
    let b=plan(&d,&owner,time,mat::IDENTITY).unwrap();
    for (i,p) in b.placements.iter().enumerate(){
        assert_eq!(p.source_delay,Some(0.25*rank.iter().position(|v|*v==i as u32).unwrap()as f64+0.125*i as f64));
    }
    let own=lm(&mut d,&owner);for m in &mut own.modifiers{if m.values.contains_key("delay"){m.values.insert("delay".into(),0.);}}
    let b=plan(&d,&owner,time,mat::IDENTITY).unwrap();assert!(b.placements.iter().all(|p|p.source_delay.is_none()));
    let group=mat::multiply(curve::world(&d,l(&d,&owner),time).unwrap(),mat::translation(crate::evaluate::object_transform(l(&d,&source),time).unwrap().unwrap().position));
    let legacy=modifiers::instances3_in(Some(&d),l(&d,&owner),time,[0.;3]).unwrap();
    for (p,(m,a)) in b.placements.iter().zip(legacy){assert_eq!(p.world,mat::multiply(group,std::array::from_fn(|k|m[k/4][k%4])));assert_eq!(p.opacity,a);}
}
#[cfg_attr(test,test)]
pub(super) fn trim_pinned_source_clock_and_opacity_expression_native_cpu(){
    let (mut d,source,owner)=fixture();let time=t(2,1);
    editor::feature(&mut d,"layer-timing.v1");
    lm(&mut d,&source).timing=Some(LayerTiming{start:t(0,1),in_point:t(1,2),out_point:t(3,1)});
    d.validate().unwrap();let b=plan(&d,&owner,time,mat::IDENTITY).unwrap();
    assert_eq!(b.placements.iter().map(|p|p.source_delay).collect::<Vec<_>>(),[Some(0.),Some(0.5),Some(1.),Some(1.5)]);
    lm(&mut d,&source).render_time=Some(t(3,2));
    let b=plan(&d,&owner,time,mat::IDENTITY).unwrap();
    assert_eq!(b.placements.iter().map(|p|p.source_delay).collect::<Vec<_>>(),[Some(0.),Some(0.5),Some(1.)]);
    assert!(b.placements[0].identity.ends_with("0")||b.placements[0].identity==mograph::instance_name(l(&d,&owner),0));
    lm(&mut d,&source).render_time=None;lm(&mut d,&source).timing=None;
    // A small independent native CPU rendering fixture avoids a whole HD
    // frame and keeps camera/controller time independent of source delay.
    {let c=d.composition_mut();c.width=320;c.height=180;c.scene_samples=1;let cameras=c.layers.iter().filter(|l|l.camera.is_some()).map(|l|l.id.clone()).collect::<Vec<_>>();c.layers.retain(|l|!cameras.contains(&l.id));c.layer_order.retain(|id|!cameras.contains(id));}
    let src=lm(&mut d,&source);src.object_transform.as_mut().unwrap().position=[40.,90.,15.];
    src.tracks.retain(|t|t.property!="objectPositionX");
    for track in &mut src.tracks{if track.property.starts_with("objectScale"){for key in &mut track.keys{let n=key.value.as_f64().unwrap()*0.20;key.value=serde_json::json!(n);}}}
    src.expressions.insert("opacity".into(),crate::expressions::Expression{version:1,enabled:true,source:"0.2+time*0.3".into()});
    editor::feature(&mut d,"scalar-expressions.v1");
    let own=lm(&mut d,&owner);own.object_transform.as_mut().unwrap().position=[0.;3];own.opacity=0.8;own.modifiers[1].values.insert("x".into(),45.);
    d.validate().unwrap();
    let actual=crate::scene3d::diagnostic_mograph3d_cpu_alphas(&d,l(&d,&owner),time).unwrap();assert_eq!(actual.len(),5);
    for (i,(id,a)) in actual.iter().enumerate(){let expected=0.8*(0.2+sample_time(i).seconds()*0.3);assert!((*a as f64-expected).abs()<1e-6,"{id} native alpha {a} != {expected}");}
    eprintln!("actual native CPU alpha cascade {:?}",actual.iter().map(|(_,a)|*a).collect::<Vec<_>>());
}

/// Review56 integration: typed chain owns the inherited source-time cascade.
#[cfg_attr(test,test)]
pub(super) fn explicit_chain_delay_preserves_geometry_and_ignores_detached_stages(){
    use crate::mograph::{self,InstanceChain,InstanceEdge,InstanceTarget};
    let (mut d,_,owner)=fixture();let time=t(2,1);
    let legacy=plan(&d,&owner,time,mat::IDENTITY).unwrap();
    let expected=legacy.placements.iter().map(|p|(p.world,p.source_delay,p.identity.clone(),p.opacity)).collect::<Vec<_>>();
    let mut chain=InstanceChain::legacy(&l(&d,&owner).modifiers).unwrap();
    editor::feature(&mut d,mograph::INSTANCE_CHAIN_FEATURE);
    lm(&mut d,&owner).modifiers[0].instance_chain=Some(chain.clone());
    d.validate().unwrap();
    let migrated=plan(&d,&owner,time,mat::IDENTITY).unwrap();
    assert_eq!(migrated.placements.iter().map(|p|(p.world,p.source_delay,p.identity.clone(),p.opacity)).collect::<Vec<_>>(),expected);
    let field=field_space(&d,&owner,time).unwrap();
    chain.disconnect(&InstanceEdge{from:"test-transform".into(),target:InstanceTarget::Output}).unwrap();
    lm(&mut d,&owner).modifiers[0].instance_chain=Some(chain.clone());
    d.validate().unwrap();assert!(plan(&d,&owner,time,mat::IDENTITY).unwrap().placements.is_empty());
    assert!(!mograph::stage_executes(l(&d,&owner),"test-transform"));
    chain.connect(&l(&d,&owner).modifiers,"test-randomize",InstanceTarget::Output).unwrap();
    lm(&mut d,&owner).modifiers[0].instance_chain=Some(chain.clone());d.validate().unwrap();
    let bypass=plan(&d,&owner,time,mat::IDENTITY).unwrap();
    assert_eq!(bypass.placements.iter().map(|p|p.source_delay).collect::<Vec<_>>(),[Some(0.),Some(0.375),Some(0.75),Some(1.125),Some(1.5)]);
    assert_eq!(field_space(&d,&owner,time).unwrap(),field);
    assert!(!mograph::stage_executes(l(&d,&owner),"test-transform"));
    chain.connect(&l(&d,&owner).modifiers,"test-randomize",InstanceTarget::Stage("test-transform".into())).unwrap();
    chain.connect(&l(&d,&owner).modifiers,"test-transform",InstanceTarget::Output).unwrap();
    lm(&mut d,&owner).modifiers[0].instance_chain=Some(chain);d.validate().unwrap();
    let reconnected=plan(&d,&owner,time,mat::IDENTITY).unwrap();
    assert_eq!(reconnected.placements.iter().map(|p|(p.world,p.source_delay,p.identity.clone(),p.opacity)).collect::<Vec<_>>(),expected);
}
#[cfg(afs_mograph3d_delay_diagnostic)]
pub(super) fn run_all(){
    native_default_cube_scale_cascade_exact_vertices_and_cages();
    no_delay_legacy_shuffled_and_stage_clock_independent();
    trim_pinned_source_clock_and_opacity_expression_native_cpu();
    explicit_chain_delay_preserves_geometry_and_ignores_detached_stages();
    if let Some(path)=std::env::var_os("AETHERFLOW_MOGRAPH_3D_DELAY_FIXTURE"){
        let(d,_,_)=fixture();std::fs::write(&path,serde_json::to_vec_pretty(&d).unwrap()).unwrap();assert_eq!(d,crate::storage::open(std::path::Path::new(&path)).unwrap());
    }
    eprintln!("4/4 actual native 3D MoGraph delay CPU fixtures passed");
}
