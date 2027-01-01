use aetherflow_headless::{
 document::{Document, Key, Layer, LayerTiming, Time, Track}, editor, evaluate, modifiers,
 mograph::{self,Source}, parenting, shape_contents,
 session::{Command,Session},
};
use serde_json::json;
fn t(n:i64,d:i64)->Time{Time::new(n,d).unwrap()}
fn track(p:&str,a:serde_json::Value,b:serde_json::Value)->Track{Track{property:p.into(),interpolation:"linear".into(),keys:vec![Key{time:t(0,1),value:a,tangents:None},Key{time:t(1,1),value:b,tangents:None}]}}
fn layer<'a>(d:&'a Document,id:&str)->&'a Layer{d.composition().layers.iter().find(|l|l.id==id).unwrap()}
fn mut_layer<'a>(d:&'a mut Document,id:&str)->&'a mut Layer{d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap()}
fn close(a:[f64;6],b:[f64;6]){for (i,(a,b))in a.into_iter().zip(b).enumerate(){assert!((a-b).abs()<1e-8,"affine component {i}: {a} != {b}")}}
fn fixture(animated:bool)->(Document,String,String){
 let mut d=editor::blank();{let c=d.composition_mut();c.width=220;c.height=160;c.layers.clear();c.layer_order.clear();}
 let (mut d,_,src)=shape_contents::create_item_layer_at(&d,true,[20.,16.],[18.,22.]).unwrap();
 {let l=mut_layer(&mut d,&src);l.visible=false;l.position=[20.,16.];l.transform.anchor=[3.,4.];l.opacity=0.8;
 if animated{l.tracks=vec![track("positionX",json!(20.),json!(40.)),track("positionY",json!(16.),json!(36.)),track("scale",json!([1.,1.]),json!([2.,1.5])),track("rotation",json!(0.),json!(90.)),track("opacity",json!(0.8),json!(0.4))];}}
 editor::feature(&mut d,"transform-2d.v1");editor::feature(&mut d,"linear-tracks.v1");
 // Native separated position channels require their existing feature flag.
 if animated{editor::feature(&mut d,"separate-dimensions.v1");}
 let owner=mograph::create(&mut d,Source::Layer(src.clone())).unwrap();
 mut_layer(&mut d,&owner).modifiers[1].values.insert("x".into(),45.);
 d.validate().unwrap();(d,src,owner)
}
fn copies<'a>(d:&'a Document,owner:&str)->Vec<&'a Layer>{let c=d.composition();let start=c.layer_order.iter().position(|id|id==owner).unwrap();c.layer_order[start..].iter().map(|id|layer(d,id)).collect()}
#[test]
fn animated_shape_live_affines_separated_axes_and_opacity(){
 let (d,src,owner)=fixture(true);
 assert!(mograph::inherits_source_animation(layer(&d,&owner)));
 let original=d.serialize().unwrap();assert!(layer(&d,&owner).tracks.is_empty(),"must not clone keys");
 for time in [t(0,1),t(1,2),t(1,1)]{
  let out=modifiers::expand(&d,time).unwrap();let source=parenting::world(&d,layer(&d,&src),time).unwrap();
  for (i,l) in copies(&out,&owner).iter().enumerate(){let mut expected=source;expected[4]+=45.*i as f64;close(parenting::world(&out,l,time).unwrap(),expected);assert!(l.visible);assert!((evaluate::layer_values(l,time).unwrap().1-evaluate::layer_values(layer(&d,&src),time).unwrap().1).abs()<1e-8);}
 }
 assert_eq!(d.serialize().unwrap(),original);
 // Source key edit propagates without changing the authored controller.
 let mut changed=d.clone();let track=mut_layer(&mut changed,&src).tracks.iter_mut().find(|t|t.property=="positionX").unwrap();track.keys[1].value=json!(68.);
 assert_eq!(layer(&changed,&owner),layer(&d,&owner));let out=modifiers::expand(&changed,t(1,1)).unwrap();close(parenting::world(&out,copies(&out,&owner)[0],t(1,1)).unwrap(),parenting::world(&changed,layer(&changed,&src),t(1,1)).unwrap());
}
#[test]
fn independent_controller_motion_and_array_transform(){
 let (mut d,src,owner)=fixture(true);let pos=layer(&d,&owner).position;let l=mut_layer(&mut d,&owner);l.tracks.push(track("position",json!(pos),json!([pos[0]+10.,pos[1]+15.])));l.tracks.push(track("rotation",json!(0.),json!(30.)));l.tracks.push(track("scale",json!([1.,1.]),json!([1.2,0.8])));l.modifiers[1].values.insert("rotation".into(),20.);
 d.validate().unwrap();let time=t(1,2);let original=layer(&d,&src).clone();let ctrl=parenting::world(&d,layer(&d,&owner),time).unwrap();
 let base=[1.,0.,0.,1.,17.,12.];let dynamic=parenting::world(&d,&original,time).unwrap();
 let expected_first=parenting::multiply(parenting::multiply(ctrl,parenting::inverse(base).unwrap()),dynamic);
 let out=modifiers::expand(&d,time).unwrap();close(parenting::world(&out,copies(&out,&owner)[0],time).unwrap(),expected_first);
 let pivot=parenting::point(ctrl,evaluate::transform(layer(&d,&owner),time).unwrap().anchor);let matrices=modifiers::instances_in(Some(&d),layer(&d,&owner),time,pivot).unwrap();
 for (i,l) in copies(&out,&owner).iter().enumerate(){close(parenting::world(&out,l,time).unwrap(),parenting::multiply(matrices[i].0,expected_first));}assert_eq!(layer(&d,&src),&original);
}
#[test]
fn toggle_legacy_and_source_timing_undo_roundtrip(){
 let (mut d,src,owner)=fixture(false);let legacy=mograph::set_source_animation(&d,&owner,false).unwrap();
 let a=modifiers::expand(&d,t(0,1)).unwrap();let b=modifiers::expand(&legacy,t(0,1)).unwrap();
 for (x,y) in copies(&a,&owner).iter().zip(copies(&b,&owner)){close(parenting::world(&a,x,t(0,1)).unwrap(),parenting::world(&b,y,t(0,1)).unwrap());}
 // Legacy project has no field or new requirement and parses unchanged.
 let mut old=legacy.clone();old.required_features.retain(|f|f!=mograph::SOURCE_ANIMATION_FEATURE);
 let bytes=old.serialize().unwrap();assert!(!String::from_utf8_lossy(&bytes).contains("sourceAnimationOrigin"));assert_eq!(Document::parse(&bytes).unwrap(),old);
 let mut s=Session::new(old.clone()).unwrap();let enabled=mograph::set_source_animation(&old,&owner,true).unwrap();s.apply(s.revision(),&[Command::ReplaceDocument{document:enabled.clone()}]).unwrap();s.undo(s.revision()).unwrap();assert_eq!(s.snapshot().document,old);s.redo(s.revision()).unwrap();assert_eq!(s.snapshot().document,enabled);assert_eq!(Document::parse(&enabled.serialize().unwrap()).unwrap(),enabled);
 // Source eye switch intentionally does not hide instances. Source and
 // controller timing ranges remain respected and independently editable.
 editor::feature(&mut d,"layer-timing.v1");mut_layer(&mut d,&src).timing=Some(LayerTiming{start:t(0,1),in_point:t(1,4),out_point:t(3,4)});
 for (time,visible) in [(t(0,1),false),(t(1,2),true),(t(1,1),false)]{let e=modifiers::expand(&d,time).unwrap();assert_eq!(evaluate::layer_enabled(copies(&e,&owner)[0],time),visible);}
 let mut invalid=d.clone();mut_layer(&mut invalid,&owner).modifiers[0].node=Some(mograph::Node::Input(Source::Layer("missing-source".into())));assert!(invalid.validate().is_err());assert!(mograph::set_source_animation(&invalid,&owner,true).is_err());
}
#[test]
fn source_expressions_and_static_position_edits_remain_live(){
 let (mut d,src,owner)=fixture(false);editor::feature(&mut d,"scalar-expressions.v1");
 let expression=|s:&str|aetherflow_headless::expressions::Expression{version:1,enabled:true,source:s.into()};
 let source=mut_layer(&mut d,&src);source.expressions.insert("positionX".into(),expression("value + 24 * time"));source.expressions.insert("rotation".into(),expression("time * 60"));source.expressions.insert("opacity".into(),expression("value * 0.5"));
 source.position[1]+=9.;d.validate().unwrap();
 let time=t(1,2);let e=modifiers::expand(&d,time).unwrap();let first=copies(&e,&owner)[0];close(parenting::world(&e,first,time).unwrap(),parenting::world(&d,layer(&d,&src),time).unwrap());assert!((evaluate::layer_values(first,time).unwrap().1-0.4).abs()<1e-9);
}
#[test]
#[ignore="requires native GPU; explicitly qualify only after authorized build"]
fn actual_animated_shape_render_matches_independent_manual_copies(){
 let (d,src,owner)=fixture(true);let mut oracle=d.clone();oracle.composition_mut().layers.retain(|l|l.id!=owner);oracle.composition_mut().layer_order.retain(|id|id!=&owner);mut_layer(&mut oracle,&src).visible=true;
 for i in 1..3{let mut l=layer(&oracle,&src).clone();l.id=format!("independent-{i}");l.position[0]+=45.*i as f64;for key in l.tracks.iter_mut().find(|t|t.property=="positionX").unwrap().keys.iter_mut(){key.value=json!(key.value.as_f64().unwrap()+45.*i as f64)}let id=l.id.clone();oracle.composition_mut().layers.push(l);oracle.composition_mut().layer_order.push(id)}
 let gpu=|d:&Document,time|aetherflow_headless::render::at_time_gpu_cancelable(d,time,&||false).unwrap().readback_image().unwrap();
 for time in [t(0,1),t(1,2),t(1,1)]{let a=gpu(&d,time);let b=gpu(&oracle,time);assert!(a.pixels.iter().any(|p|p[3]>0.1));for (p,q) in a.pixels.iter().zip(&b.pixels){for i in 0..4{assert!((p[i]-q[i]).abs()<=0.005);}}}
}
#[test]
fn existing_spatial_array_source_position_remains_live(){
 use aetherflow_headless::{mograph3d,primitives,parenting3d};
 let (mut d,src)=primitives::add(&editor::blank(),"cube").unwrap();let initial=layer(&d,&src).object_transform.as_ref().unwrap().position;
 {let l=mut_layer(&mut d,&src);l.visible=false;l.tracks.push(track("objectPositionX",json!(initial[0]),json!(initial[0]+30.)));l.tracks.push(track("objectRotationZ",json!(0.),json!(60.)));l.tracks.push(track("objectScaleX",json!(1.),json!(1.5)));l.tracks.push(track("opacity",json!(1.),json!(0.5)));}
 editor::feature(&mut d,"animated-3d.v1");editor::feature(&mut d,"linear-tracks.v1");
 let (d,owner)=mograph3d::create(&d,&src).unwrap();
 let a=mograph3d::plan(&d,&owner,t(0,1),parenting3d::IDENTITY).unwrap();let b=mograph3d::plan(&d,&owner,t(1,1),parenting3d::IDENTITY).unwrap();
 assert_eq!(a.placements.len(),b.placements.len());for (u,v) in a.placements.iter().zip(&b.placements){assert!((v.rows[0][3]-u.rows[0][3]-30.).abs()<1e-5);}
 assert!(!mograph::inherits_source_animation(layer(&d,&owner)),"legacy 3D mesh motion path remains independent of new 2D opt-in");
 let source=evaluate::object_transform(b.source_layer,t(1,1)).unwrap().unwrap();assert_eq!(source.rotation[2],60.);assert_eq!(source.scale[0],1.5);assert_eq!(evaluate::layer_values(b.source_layer,t(1,1)).unwrap().1,0.5);
}

fn delay_sample(time:Time,delay:f64)->Time{if delay==0.{time}else{t(((time.seconds()-delay).max(0.)*1_000_000.).round()as i64,1_000_000)}}
fn expected_source_copy(d:&Document,src:&str,owner:&str,at:Time,sample:Time,matrix:parenting::Matrix)->[f64;6]{
 let l=layer(d,owner);let ctrl=parenting::world(d,l,at).unwrap();
 let origin=l.modifiers[0].source_animation_origin.unwrap();
 let base=[1.,0.,0.,1.,origin[0],origin[1]];
 let source=parenting::world(d,layer(d,src),sample).unwrap();
 parenting::multiply(matrix,parenting::multiply(parenting::multiply(ctrl,parenting::inverse(base).unwrap()),source))
}
#[test]
fn instance_delay_staggers_live_source_xy_affine_alpha_and_expressions_without_controller_retime(){
 let (mut d,src,owner)=fixture(true);
 let source=mut_layer(&mut d,&src);
 source.tracks.iter_mut().find(|k|k.property=="positionX").unwrap().keys.insert(1,Key{time:t(2,5),value:json!(55.),tangents:None});
 let y=source.tracks.iter_mut().find(|k|k.property=="positionY").unwrap();y.interpolation="hold".into();y.keys.insert(1,Key{time:t(3,5),value:json!(29.),tangents:None});
 source.expressions.insert("positionY".into(),aetherflow_headless::expressions::Expression{version:1,enabled:true,source:"value + time * 5".into()});
 source.expressions.insert("opacity".into(),aetherflow_headless::expressions::Expression{version:1,enabled:true,source:"value * 0.9".into()});
 editor::feature(&mut d,"scalar-expressions.v1");editor::feature(&mut d,"eased-tracks.v1");
 let ctrl=mut_layer(&mut d,&owner);let base=ctrl.position;
 ctrl.tracks.push(track("position",json!(base),json!([base[0]+8.,base[1]+13.])));
 ctrl.tracks.push(track("rotation",json!(0.),json!(25.)));
 ctrl.tracks.push(track("opacity",json!(1.),json!(0.7)));
 ctrl.modifiers[1].values.insert("delay".into(),0.25);
 ctrl.modifiers[1].values.insert("opacity".into(),0.8);
 ctrl.modifiers[1].tracks.push(track("x",json!(45.),json!(55.)));
 d.validate().unwrap();let authored=d.serialize().unwrap();
 for at in [t(0,1),t(1,24),t(1,8),t(1,2),t(17,24),t(3,4),t(1,1)]{
  let out=modifiers::expand(&d,at).unwrap();let ctrl=layer(&d,&owner);
  let world=parenting::world(&d,ctrl,at).unwrap();let pivot=parenting::point(world,evaluate::transform(ctrl,at).unwrap().anchor);
  let placements=modifiers::instances_in(Some(&d),ctrl,at,pivot).unwrap();
  for (i,(copy,(matrix,alpha))) in copies(&out,&owner).iter().zip(placements).enumerate(){
   let sample=delay_sample(at,0.25*i as f64);
   close(parenting::world(&out,copy,at).unwrap(),expected_source_copy(&d,&src,&owner,at,sample,matrix));
   let expected=evaluate::layer_values(ctrl,at).unwrap().1*alpha*evaluate::layer_values(layer(&d,&src),sample).unwrap().1;
   assert!((evaluate::layer_values(copy,at).unwrap().1-expected).abs()<1e-8);
   assert_eq!(copy.tracks.iter().filter(|t|t.property=="positionX"||t.property=="positionY").count(),0);
  }
 }
 assert_eq!(d.serialize().unwrap(),authored);assert!(layer(&d,&owner).tracks.iter().all(|t|t.property!="positionX"&&t.property!="positionY"));
}
#[test]
fn source_delay_clamps_before_zero_and_shifts_trim_independently_of_controller(){
 let (mut d,src,owner)=fixture(true);
 editor::feature(&mut d,"layer-timing.v1");
 mut_layer(&mut d,&src).timing=Some(LayerTiming{start:t(0,1),in_point:t(1,4),out_point:t(3,4)});
 mut_layer(&mut d,&owner).modifiers[1].values.insert("delay".into(),0.25);
 for (at,active) in [(t(1,8),[false,false,false]),(t(3,8),[true,false,false]),(t(5,8),[true,true,false]),(t(1,1),[false,false,true])]{
  let e=modifiers::expand(&d,at).unwrap();let found=copies(&e,&owner).iter().map(|l|evaluate::layer_enabled(l,at)).collect::<Vec<_>>();
  assert_eq!(found,active,"source range must use each delayed clock");
  for (i,copy) in copies(&e,&owner).iter().enumerate(){if active[i]{assert_eq!(evaluate::source_time(copy,at).unwrap(),delay_sample(at,0.25*i as f64));}}
 }
 mut_layer(&mut d,&owner).timing=Some(LayerTiming{start:t(0,1),in_point:t(0,1),out_point:t(7,8)});
 let at=t(1,1);let e=modifiers::expand(&d,at).unwrap();
 assert!(copies(&e,&owner).iter().all(|l|!evaluate::layer_enabled(l,at)),"controller trim stays at comp time");
 // A render-pinned source sample is not allowed to override the delayed
 // source sample again. Controller still uses its own original clock.
 mut_layer(&mut d,&src).timing=None;mut_layer(&mut d,&owner).timing=None;
 mut_layer(&mut d,&src).render_time=Some(t(1,2));
 let e=modifiers::expand(&d,t(3,4)).unwrap();
 let mut oracle=d.clone();mut_layer(&mut oracle,&src).render_time=None;
 let ctrl=layer(&d,&owner);let at=t(3,4);let anchor=parenting::point(parenting::world(&d,ctrl,at).unwrap(),evaluate::transform(ctrl,at).unwrap().anchor);
 let placements=modifiers::instances_in(Some(&d),ctrl,at,anchor).unwrap();
 for (i,(copy,(matrix,_))) in copies(&e,&owner).iter().zip(placements).enumerate(){close(parenting::world(&e,copy,at).unwrap(),expected_source_copy(&oracle,&src,&owner,at,delay_sample(t(1,2),0.25*i as f64),matrix));}
}
#[test]
fn distribution_delay_composes_once_per_level_and_legacy_modifier_results_remain_exact(){
 let (mut d,src,owner)=fixture(true);
 {let ctrl=mut_layer(&mut d,&owner);ctrl.modifiers[1].copies=2;ctrl.modifiers[1].values.insert("delay".into(),0.25);
  let mut second=modifiers::Modifier::new("array","second-array".into());second.copies=2;second.values.insert("x".into(),0.);second.values.insert("y".into(),30.);second.values.insert("delay".into(),0.125);ctrl.modifiers.push(second);}
 d.validate().unwrap();let at=t(3,4);let ctrl=layer(&d,&owner);
 let pivot=parenting::point(parenting::world(&d,ctrl,at).unwrap(),evaluate::transform(ctrl,at).unwrap().anchor);
 let placements=modifiers::instances_in(Some(&d),ctrl,at,pivot).unwrap();let out=modifiers::expand(&d,at).unwrap();
 for (i,(copy,(matrix,_))) in copies(&out,&owner).iter().zip(placements).enumerate(){
  let delay=(i/2)as f64*0.25+(i%2)as f64*0.125;
  close(parenting::world(&out,copy,at).unwrap(),expected_source_copy(&d,&src,&owner,at,delay_sample(at,delay),matrix));
 }
 // Whole-group placement does not add source delay for that node.
 mut_layer(&mut d,&owner).modifiers[2].per_instance=false;
 let out=modifiers::expand(&d,at).unwrap();
 let ctrl=layer(&d,&owner);let placements=modifiers::instances_in(Some(&d),ctrl,at,pivot).unwrap();
 for (i,(copy,(matrix,_))) in copies(&out,&owner).iter().zip(placements).enumerate(){close(parenting::world(&out,copy,at).unwrap(),expected_source_copy(&d,&src,&owner,at,delay_sample(at,(i/2)as f64*0.25),matrix));}
 // Legacy unflagged sources retain preexisting controller-only timing.
 let (mut old,_,owner)=fixture(true);old=mograph::set_source_animation(&old,&owner,false).unwrap();
 old.required_features.retain(|v|v!=mograph::SOURCE_ANIMATION_FEATURE);
 let prior=modifiers::expand(&old,at).unwrap().serialize().unwrap();
 mut_layer(&mut old,&owner).modifiers[1].values.insert("delay".into(),0.8);
 assert_eq!(modifiers::expand(&old,at).unwrap().serialize().unwrap(),prior);
}
#[test]
#[ignore="native GPU proof; wait for explicit GPU lease"]
fn actual_delayed_source_render_matches_independent_sampled_copies(){
 let(mut d,src,owner)=fixture(true);
 mut_layer(&mut d,&owner).modifiers[1].values.insert("delay".into(),0.25);
 d.validate().unwrap();
 let gpu=|d:&Document,time|aetherflow_headless::render::at_time_gpu_cancelable(d,time,&||false).unwrap().readback_image().unwrap();
 for at in [t(0,1),t(1,8),t(1,2),t(3,4),t(1,1)]{
  let mut oracle=d.clone();let source=layer(&d,&src).clone();oracle.composition_mut().layers.clear();oracle.composition_mut().layer_order.clear();
  for i in 0..3{
   let sample=delay_sample(at,0.25*i as f64);let mut copy=source.clone();copy.id=format!("independent-delay-{i}");
   copy.visible=true;let(p,o)=evaluate::layer_values(&source,sample).unwrap();copy.position=[p[0]+45.*i as f64,p[1]];
   copy.transform=evaluate::transform(&source,sample).unwrap();copy.opacity=o;copy.tracks.clear();copy.expressions.clear();copy.animation_nodes.clear();
   oracle.composition_mut().layer_order.push(copy.id.clone());oracle.composition_mut().layers.push(copy);
  }
  oracle.validate().unwrap();let a=gpu(&d,at);let b=gpu(&oracle,at);
  assert!(a.pixels.iter().any(|p|p[3]>0.1));
  for (p,q) in a.pixels.iter().zip(&b.pixels){for i in 0..4{assert!((p[i]-q[i]).abs()<=0.005,"native delayed sample {at:?} {p:?} vs {q:?}");}}
 }
}

#[test]
fn grid_delay_row_major_and_shuffle_preserve_stable_copy_identity(){
 let (mut d,src,owner)=fixture(true);let mut grid=modifiers::Modifier::new("grid","grid-delay".into());
 grid.node=Some(mograph::Node::Grid{rows:2});grid.copies=2;
 grid.values.insert("x".into(),35.);grid.values.insert("y".into(),32.);
 grid.tracks.push(track("delay",json!(0.1),json!(0.2)));
 mut_layer(&mut d,&owner).modifiers[1]=grid;
 d.validate().unwrap();let at=t(3,4);
 let ctrl=layer(&d,&owner);let pivot=parenting::point(parenting::world(&d,ctrl,at).unwrap(),evaluate::transform(ctrl,at).unwrap().anchor);
 let placements=modifiers::instances_in(Some(&d),ctrl,at,pivot).unwrap();
 let delay=ctrl.modifiers[1].value("delay",at).unwrap();
 let out=modifiers::expand(&d,at).unwrap();
 for (i,(copy,(matrix,_))) in copies(&out,&owner).iter().zip(placements.iter()).enumerate(){close(parenting::world(&out,copy,at).unwrap(),expected_source_copy(&d,&src,&owner,at,delay_sample(at,delay*i as f64),*matrix));}
 mut_layer(&mut d,&owner).modifiers[1].shuffle=true;
 let shuffled=modifiers::expand(&d,at).unwrap();assert_eq!(modifiers::expand(&d,at).unwrap(),shuffled);
 let mut ranks=std::collections::BTreeSet::new();
 for (copy,(matrix,_)) in copies(&shuffled,&owner).iter().zip(placements.iter()){
  let actual=parenting::world(&shuffled,copy,at).unwrap();
  let rank=(0..4).find(|rank|actual.into_iter().zip(expected_source_copy(&d,&src,&owner,at,delay_sample(at,delay*(*rank as f64)),*matrix)).all(|(a,b)|(a-b).abs()<1e-8)).expect("one unique local source time per grid copy");
  ranks.insert(rank);
 }
 assert_eq!(ranks.len(),4);
 assert_eq!(copies(&out,&owner).iter().map(|l|l.id.clone()).collect::<Vec<_>>(),copies(&shuffled,&owner).iter().map(|l|l.id.clone()).collect::<Vec<_>>(),"shuffling time does not reorder identities");
}

#[test]
fn export_legacy_and_zero_delay_expansion_parity_fixture(){
 let Some(dir)=std::env::var_os("AF_MOGRAPH_PARITY_OUT")else{return};
 let dir=std::path::PathBuf::from(dir);std::fs::create_dir_all(&dir).unwrap();
 for inherit in [false,true]{
  let(mut d,_,owner)=fixture(true);
  if !inherit{
   d=mograph::set_source_animation(&d,&owner,false).unwrap();
   d.required_features.retain(|v|v!=mograph::SOURCE_ANIMATION_FEATURE);
   // Preserve actual preexisting modifier per-incoming timing with two arrays.
   mut_layer(&mut d,&owner).modifiers[1].values.insert("delay".into(),0.25);
   let mut second=modifiers::Modifier::new("array","second".into());second.copies=2;
   second.tracks.push(track("x",json!(0.),json!(10.)));second.values.insert("delay".into(),0.15);
   mut_layer(&mut d,&owner).modifiers.push(second);
  }
  d.validate().unwrap();
  for (i,at) in [t(0,1),t(1,8),t(1,2),t(3,4),t(1,1)].into_iter().enumerate(){
   std::fs::write(dir.join(format!("inherit-{inherit}-{i}.json")),modifiers::expand(&d,at).unwrap().serialize().unwrap()).unwrap();
  }
 }
}

#[test]
fn linked_source_effect_stack_samples_each_copy_and_preserves_controller_effects() {
    use aetherflow_headless::{effects,plugin_api};
    let (mut d,src,owner)=fixture(true);
    let mut inherited=effects::new_effect("invert");
    inherited.id=Some("shared-identity".into());
    inherited.animation.insert("amount".into(),track("amount",json!(0.),json!(1.)));
    let mut own=effects::new_effect("exposure");
    own.id=Some("shared-identity".into()); // legal across authored layers
    own.animation.insert("amount".into(),track("amount",json!(0.),json!(1.)));
    mut_layer(&mut d,&src).effects.push(inherited.clone());
    mut_layer(&mut d,&owner).effects.push(own.clone());
    mut_layer(&mut d,&owner).modifiers[1].values.insert("delay".into(),0.25);
    editor::feature(&mut d,"effect-identities.v1");
    editor::feature(&mut d,"color-effects.v1");
    editor::feature(&mut d,"image-effects.v1");
    d.validate().unwrap();
    assert!(mograph::linked_2d_source(d.composition(),&src));
    assert!(!mograph::linked_2d_source(d.composition(),&owner));
    assert!(mograph::source_effect_supported(&effects::new_effect(plugin_api::BUILTIN_INVERT_ID)));
    assert!(mograph::source_effect_supported(&effects::new_effect("blur")));
    assert!(!mograph::source_effect_supported(&effects::new_effect("roto_brush")));
    let authored=d.serialize().unwrap();
    let at=t(3,4);
    let out=modifiers::expand(&d,at).unwrap();
    for (i,copy) in copies(&out,&owner).iter().enumerate(){
        assert_eq!(copy.effects.len(),2);
        let mut expected=effects::animated(&inherited,delay_sample(at,0.25*i as f64));
        expected.id=None;
        assert_eq!(copy.effects[0],expected);
        assert_eq!(copy.effects[1],own);
        assert_eq!(copy.effects[0].animation.len(),0);
    }
    assert_eq!(d.serialize().unwrap(),authored);
    // An authored source update remains a single reversible edit and does not
    // change the controller. Unsupported dependency-bearing chains fail closed.
    let mut changed=d.clone();
    mut_layer(&mut changed,&src).effects[0].animation.get_mut("amount").unwrap().keys[1].value=json!(0.5);
    assert_eq!(layer(&changed,&owner),layer(&d,&owner));
    let mut session=Session::new(d.clone()).unwrap();
    session.apply(session.revision(),&[Command::ReplaceDocument{document:changed.clone()}]).unwrap();
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document,d);
    session.redo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document,changed);
    let mut invalid=d.clone();
    mut_layer(&mut invalid,&src).effects.push(effects::new_effect("roto_brush"));
    editor::feature(&mut invalid,"roto-effect.v1");
    assert_eq!(invalid.validate().unwrap_err().code,"UNSUPPORTED_MOGRAPH_SOURCE_EFFECT");
    let mut too_many=d.clone();
    mut_layer(&mut too_many,&owner).effects.extend((0..15).map(|_|effects::new_effect("invert")));
    assert_eq!(too_many.validate().unwrap_err().code,"LIMIT_EXCEEDED");
    let mut disabled=d.clone();
    mut_layer(&mut disabled,&src).effects[0].enabled=false;
    let out=modifiers::expand(&disabled,at).unwrap();
    assert!(copies(&out,&owner).iter().all(|l|!l.effects[0].enabled));
}

#[test]
fn linked_source_effects_cpu_reference_matches_independent_copies_with_alpha() {
    use aetherflow_headless::{effects,render};
    let mut d=editor::blank();
    let src="source-fx".to_string();
    {
        let c=d.composition_mut();
        c.width=128;c.height=90;c.layers.clear();c.layer_order.clear();
        let mut source=aetherflow_headless::creative::solid(src.clone(),"Source".into(),[17.,12.],[10.,20.],[0.8,0.2,0.1,0.55],None);
        source.opacity=0.72;
        source.visible=false;
        c.layers.push(source);
        c.layer_order.push(src.clone());
    }
    let owner=mograph::create(&mut d,Source::Layer(src.clone())).unwrap();
    mut_layer(&mut d,&owner).modifiers[1].values.insert("x".into(),30.);
    mut_layer(&mut d,&owner).modifiers[1].values.insert("delay".into(),0.25);
    let at=t(3,4);
    let mut fx=effects::new_effect("invert");
    fx.animation.insert("amount".into(),track("amount",json!(0.),json!(1.)));
    let own=effects::new_effect("grayscale");
    mut_layer(&mut d,&owner).effects.push(own);
    editor::feature(&mut d,"color-effects.v1");
    editor::feature(&mut d,"image-effects.v1");
    editor::feature(&mut d,"linear-tracks.v1");
    // Independent copies have exactly the same native geometry and transform
    // values as the unmodified array; manually resolve and prepend the effect
    // to each ordinary layer. No MoGraph source links exist in this reference.
    let mut manual=modifiers::expand(&d,at).unwrap();
    for (i,id) in manual.composition().layer_order.iter().filter(|id|*id!=&src).cloned().collect::<Vec<_>>().iter().enumerate() {
        mut_layer(&mut manual,id).effects.insert(0,effects::animated(&fx,delay_sample(at,0.25*i as f64)));
    }
    mut_layer(&mut d,&src).effects.push(fx);
    let original=d.serialize().unwrap();
    let mut actual_doc=modifiers::expand(&d,at).unwrap();
    // The public CPU frame renderer correctly refuses migrated GPU package
    // dispatch. Independently evaluate the supported legacy color math and
    // feed the flat colors into the actual CPU raster/compositing route.
    // Native package dispatch/parity is the separate ignored GPU test below.
    for id in actual_doc.composition().layer_order.clone().iter().filter(|id|*id!=&src) {
        let actual_color=evaluate::material(&actual_doc,layer(&actual_doc,id)).1;
        let expected_color=evaluate::material(&manual,layer(&manual,id)).1;
        assert_eq!(actual_color,expected_color);
        assert_eq!(actual_color[3],0.55);
        let actual_layer=mut_layer(&mut actual_doc,id);
        actual_layer.color_linear=actual_color;
        actual_layer.effects.clear();
        let manual_layer=mut_layer(&mut manual,id);
        manual_layer.color_linear=expected_color;
        manual_layer.effects.clear();
    }
    // Hidden authored source is not a visible reference contribution.
    mut_layer(&mut actual_doc,&src).effects.clear();
    let actual=render::at_time(&actual_doc,at).unwrap();
    let expected=render::at_time(&manual,at).unwrap();
    assert_eq!(actual.pixels,expected.pixels);
    assert!(actual.pixels.iter().any(|p|p[3]>0.1));
    assert_eq!(d.serialize().unwrap(),original);
}

#[path = "gpu_test_support.rs"]
mod mograph_gpu_effect_support;

#[test]
#[ignore="native GPU exclusive lease and test package enable required"]
fn linked_source_effects_native_gpu_matches_independent_copies_with_alpha_and_blur() {
    use aetherflow_headless::{effects,render};
    let ids=["studio.aetherflow.invert","com.aetherflow.builtin.blur"];
    let registry=mograph_gpu_effect_support::GpuRegistry::new(&ids);
    registry.enable(&ids);
    let (mut d,src,owner)=fixture(false);
    mut_layer(&mut d,&owner).modifiers[1].values.insert("delay".into(),0.25);
    let mut invert=effects::new_effect("invert");
    invert.animation.insert("amount".into(),track("amount",json!(0.),json!(1.)));
    let mut blur=effects::new_effect("blur");
    blur.amount=2.;
    let at=t(3,4);
    editor::feature(&mut d,"color-effects.v1");
    editor::feature(&mut d,"image-effects.v1");
    // Build a reference document using directly placed ordinary source layers,
    // not resolved MoGraph copies. Placement fixture has static source x/y
    // and uniform source-local opacity; no source side effects are present.
    let mut manual=d.clone();
    manual.composition_mut().layers.retain(|l|l.id!=owner);
    manual.composition_mut().layer_order.retain(|id|id!=&owner);
    for i in 0..3{
        let mut independent=layer(&d,&src).clone();
        independent.id=format!("manual-{i}");
        independent.visible=true;
        independent.position[0]+=45.*i as f64;
        independent.effects=vec![effects::animated(&invert,delay_sample(at,0.25*i as f64)),blur.clone()];
        manual.composition_mut().layer_order.push(independent.id.clone());
        manual.composition_mut().layers.push(independent);
    }
    mut_layer(&mut d,&src).effects=vec![invert,blur];
    let before=d.serialize().unwrap();
    let gpu=|d:&Document|render::at_time_gpu_cancelable(d,at,&||false).unwrap().readback_image().unwrap();
    let actual=gpu(&d);
    let expected=gpu(&manual);
    assert!(actual.pixels.iter().any(|p|p[3]>0.1));
    for (p,q) in actual.pixels.iter().zip(&expected.pixels){
        for i in 0..4{assert!((p[i]-q[i]).abs()<=0.005,"{p:?} vs {q:?}");}
    }
    assert_eq!(d.serialize().unwrap(),before);
}

#[test]
fn review56_explicit_wiring_retains_delayed_source_effects_and_disconnects_only_copies() {
    use aetherflow_headless::{effects,mograph::{InstanceChain,InstanceEdge,InstanceTarget}};
    let (mut d,src,owner)=fixture(true);
    let mut inherited=effects::new_effect("invert");
    inherited.animation.insert("amount".into(),track("amount",json!(0.),json!(1.)));
    mut_layer(&mut d,&src).effects.push(inherited);
    mut_layer(&mut d,&owner).modifiers[1].values.insert("delay".into(),0.25);
    editor::feature(&mut d,"color-effects.v1");
    editor::feature(&mut d,"image-effects.v1");
    let at=t(3,4);d.validate().unwrap();
    let legacy=modifiers::expand(&d,at).unwrap();
    let mut chain=InstanceChain::legacy(&layer(&d,&owner).modifiers).unwrap();
    editor::feature(&mut d,mograph::INSTANCE_CHAIN_FEATURE);
    mut_layer(&mut d,&owner).modifiers[0].instance_chain=Some(chain.clone());
    d.validate().unwrap();assert_eq!(modifiers::expand(&d,at).unwrap().composition(),legacy.composition());
    let last=chain.output.clone().unwrap();
    chain.disconnect(&InstanceEdge{from:last.clone(),target:InstanceTarget::Output}).unwrap();
    mut_layer(&mut d,&owner).modifiers[0].instance_chain=Some(chain.clone());
    d.validate().unwrap();
    let absent=modifiers::expand(&d,at).unwrap();assert!(!absent.composition().layers.iter().any(|l|l.id==owner));
    assert_eq!(layer(&absent,&src).effects,layer(&d,&src).effects);
    chain.connect(&layer(&d,&owner).modifiers,&last,InstanceTarget::Output).unwrap();
    mut_layer(&mut d,&owner).modifiers[0].instance_chain=Some(chain);
    d.validate().unwrap();
    assert_eq!(modifiers::expand(&d,at).unwrap().composition(),legacy.composition());
}
