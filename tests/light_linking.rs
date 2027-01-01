use aetherflow_headless::{document::{Document,Time},editor,gpu_scene,lighting,light_linking as ll,primitives,render,scene_lights::{self,Kind},session::{Command,Session},storage,workflows as wf};
fn clean(w:u32,h:u32)->Document{
    let mut d=editor::blank();let c=d.composition_mut();c.layers.clear();c.layer_order.clear();c.width=w;c.height=h;d
}
fn group(d:&mut Document,name:&str,lights:&[String],receivers:&[String]){
    let mut b=wf::read(d).unwrap();let mut w=wf::new_workflow(name,name);
    let mut n=wf::new_node(&w,"light_link");n.name=name.into();
    n.light_link=Some(ll::Settings{composition:Some(d.composition().id.clone()),lights:lights.to_vec(),receivers:receivers.to_vec()});
    w.nodes.push(n);b.workflows.push(w);wf::store(d,&b).unwrap();d.validate().unwrap();
}
fn dark()->lighting::Light{lighting::Light{ambient:0.,intensity:0.,fill:None,..Default::default()}}
fn mesh(d:&mut Document,id:&str,p:[f64;3],s:[f64;3],color:[f64;3]){
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();
    let t=l.object_transform.as_mut().unwrap();t.position=p;t.rotation=[0.;3];t.scale=s;
    lighting::set(d,id,lighting::Surface{enabled:true,color,specular:0.,..Default::default()},dark()).unwrap();
}
fn draw(d:&Document)->render::Image{
    gpu_scene::take_used();let f=render::at_time_gpu_cancelable(d,Time::new(0,1).unwrap(),&||false).unwrap();assert!(gpu_scene::take_used());f.readback_image().unwrap()
}
fn proof(d:&Document,im:&render::Image,name:&str){
    if let Some(root)=std::env::var_os("AF_LIGHT_LINK_PROOFS"){
        let root=std::path::PathBuf::from(root);std::fs::create_dir_all(&root).unwrap();
        let file=root.join(format!("{name}.afp"));storage::SaveTarget::new(file.clone()).unwrap().save(d,storage::Fault::None).unwrap();
        let reopened=storage::open(&file).unwrap();assert_eq!(&reopened,d);assert_eq!(draw(&reopened).pixels,im.pixels);
        std::fs::write(root.join(format!("{name}.png")),render::png_bytes(im).unwrap()).unwrap();
    }
}
#[test]
fn light_link_provider_stable_layer_identity_delete_undo_reopen_and_invalid_refs(){
    let (d,receiver)=primitives::add(&clean(320,160),"cube").unwrap();
    let (mut d,light)=scene_lights::create(&d,Kind::Spot).unwrap();
    let base=d.clone();group(&mut d,"link-one",&[light.clone()],&[receiver.clone()]);
    let authored=d.clone();assert!(ll::membership(&d,&receiver).is_some());
    let mut bad=d.clone();let mut b=wf::read(&bad).unwrap();let n=b.workflows.last_mut().unwrap().nodes.first_mut().unwrap();
    n.light_link.as_mut().unwrap().lights=vec!["foreign-light".into()];assert!(wf::store(&mut bad,&b).is_err());
    let mut session=Session::new(d).unwrap();session.apply(0,&[Command::RemoveLayer{layer:light.clone()}]).unwrap();
    let group=ll::membership(session.document(),&receiver).unwrap();assert_eq!(group["lightIds"].as_array().unwrap().len(),0);
    session.undo(session.revision()).unwrap();assert_eq!(*session.document(),authored);
    // Deletion followed by creation in the SAME atomic command batch may
    // reuse the old layer ID. It must never inherit the removed light link.
    session.apply(session.revision(),&[Command::RemoveLayer{layer:light.clone()},Command::AddSceneLight{kind:Kind::Point}]).unwrap();
    assert_eq!(ll::membership(session.document(),&receiver).unwrap()["lightIds"],serde_json::json!([]));
    session.undo(session.revision()).unwrap();assert_eq!(*session.document(),authored);
    let (copy,cmds)=editor::duplicate(session.document(),&receiver).unwrap();session.apply(session.revision(),&cmds).unwrap();
    assert!(ll::membership(session.document(),&copy).is_none());assert!(ll::membership(session.document(),&receiver).is_some());
    let mut d=session.document().clone();let mut b=wf::read(&d).unwrap();let mut other=wf::new_node(b.workflows.last().unwrap(),"light_link");
    other.light_link=Some(ll::Settings{composition:Some(d.composition().id.clone()),lights:vec![],receivers:vec![receiver.clone()]});
    b.workflows.last_mut().unwrap().nodes.push(other);assert!(wf::store(&mut d,&b).is_err());
    assert_eq!(storage::parse_project(&authored.serialize().unwrap()).unwrap(),authored);
    assert!(ll::membership(&base,&receiver).is_none());
}
#[test]
#[ignore="actual native shared instances, independent direct/ambient membership and light identity"]
fn light_link_native_masks_ambient_exact_unassigned_and_stable_slots(){
    let (mut d,a)=primitives::add(&clean(320,160),"cube").unwrap();
    mesh(&mut d,&a,[55.,80.,0.],[0.38,0.38,0.01],[0.65;3]);
    let mut session=Session::new(d).unwrap();
    let (b,cmds)=editor::duplicate(session.document(),&a).unwrap();session.apply(0,&cmds).unwrap();
    let (c,cmds)=editor::duplicate(session.document(),&a).unwrap();session.apply(session.revision(),&cmds).unwrap();d=session.document().clone();
    for (id,x) in [(&b,160.),(&c,265.)]{mesh(&mut d,id,[x,80.,0.],[0.38,0.38,0.01],[0.65;3]);}
    let source=|id:&str|d.composition().layers.iter().find(|l|l.id==id).unwrap().source.clone();
    assert_eq!(source(&a),source(&b));assert_eq!(source(&a),source(&c));
    let (mut d,r)=scene_lights::create(&d,Kind::Directional).unwrap();let (next,g)=scene_lights::create(&d,Kind::Ambient).unwrap();d=next;let (next,u)=scene_lights::create(&d,Kind::Directional).unwrap();d=next;
    for (id,color) in [(&r,[1.,0.,0.]),(&g,[0.,1.,0.]),(&u,[0.,0.,1.])]{let l=d.composition_mut().layers.iter_mut().find(|l|&l.id==id).unwrap();l.light.as_mut().unwrap().color=color;}
    let baseline=draw(&d);proof(&d,&baseline,"All scene lights");
    let mut all=d.clone();group(&mut all,"all",&[r.clone(),g.clone(),u.clone()],&[a.clone()]);
    assert_eq!(draw(&all).pixels,baseline.pixels,"all selected must match unlinked exactly");
    group(&mut d,"red-only",&[r.clone()],&[a.clone()]);
    group(&mut d,"ambient-only",&[g.clone()],&[b.clone()]);
    let linked=draw(&d);proof(&d,&linked,"Independent shared mesh receivers");
    let at=|im:&render::Image,x:usize|im.pixels[80*320+x];
    let (ar,bg,cm)=(at(&linked,55),at(&linked,160),at(&linked,265));
    println!("red-linked {ar:?}, ambient-linked {bg:?}, unlinked {cm:?}");
    assert!(ar[0]>0.1&&ar[1]<1e-7&&ar[2]<1e-7);assert!(bg[1]>0.1&&bg[0]<1e-7&&bg[2]<1e-7);
    assert!(cm[..3].iter().all(|v|*v>0.1));
    assert_eq!(cm,at(&baseline,265));
    // Exercise simultaneous barn-door, cone, and light-link SH0 tables.
    let mut shuttered=d.clone();let l=shuttered.composition_mut().layers.iter_mut().find(|l|l.id==r).unwrap();
    l.object_transform.as_mut().unwrap().position=[55.,80.,100.];let spot=l.light.as_mut().unwrap();spot.kind=Kind::Spot;spot.distance=100.;spot.cone_angle=90.;
    spot.barn_doors=scene_lights::BarnDoors{enabled:true,right:10.,..Default::default()};
    editor::feature(&mut shuttered,"spotlight.v1");editor::feature(&mut shuttered,scene_lights::BARN_DOORS_FEATURE);
    let with_doors=draw(&shuttered);assert_eq!(at(&with_doors,160),bg,"linked Ambient table remains correctly addressed with barn doors");
    // Integrated packet witness: simultaneous light-link Ambient/Spot/barn
    // tables plus a camera-depth-only holdout in front of one linked surface.
    // Holdout must not become a caster or change any unrelated receiver.
    let (mut matte,cut)=primitives::add(&shuttered,"cube").unwrap();
    let t=matte.composition_mut().layers.iter_mut().find(|l|l.id==cut).unwrap().object_transform.as_mut().unwrap();
    t.position=[160.,80.,35.];t.scale=[0.14;3];t.rotation=[0.,0.,12.];
    use aetherflow_headless::text3d::materials;
    matte=materials::set(&matte,"joined-holdout",Some(materials::Material{name:"Linked scene Holdout".into(),surface:lighting::Surface{model:lighting::Model::Holdout,..Default::default()},graph:None})).unwrap();
    matte=materials::assign(&matte,&[cut.clone()],None,"joined-holdout").unwrap();
    let punched=draw(&matte);assert_eq!(at(&punched,160),[0.;4]);assert_eq!(at(&punched,55),at(&with_doors,55));assert_eq!(at(&punched,265),at(&with_doors,265));
    proof(&matte,&punched,"Light linking barn doors and Holdout");
    matte.composition_mut().layers.iter_mut().find(|l|l.id==cut).unwrap().object_transform.as_mut().unwrap().position[2]=-100.;
    assert!(draw(&matte).pixels==with_doors.pixels,"far Holdout must not affect any linked illumination or depth");
    let mut reordered=d.clone();reordered.composition_mut().layers.reverse();
    assert_eq!(draw(&reordered).pixels,linked.pixels);
    let mut hidden=d.clone();hidden.composition_mut().layers.iter_mut().find(|l|l.id==r).unwrap().visible=false;
    let hide=draw(&hidden);assert_eq!(at(&hide,55),[0.,0.,0.,1.]);assert_eq!(at(&hide,160),bg);
    let mut session=Session::new(d.clone()).unwrap();session.apply(0,&[Command::RemoveLayer{layer:r}]).unwrap();
    assert_eq!(at(&draw(session.document()),55),[0.,0.,0.,1.]);session.undo(session.revision()).unwrap();assert_eq!(draw(session.document()).pixels,linked.pixels);
}
#[test]
#[ignore="actual off-camera reflected hit own receiver group, not the viewer's group"]
fn light_link_secondary_hit_independent_from_mirror(){
    let (d,mirror)=primitives::add(&clean(256,144),"cube").unwrap();let (mut d,target)=primitives::add(&d,"cube").unwrap();
    mesh(&mut d,&mirror,[128.,72.,0.],[3.,3.,0.01],[0.9;3]);
    mesh(&mut d,&target,[245.,72.,200.],[0.25;3],[0.82,0.04,0.02]);
    lighting::set(&mut d,&mirror,lighting::Surface{enabled:true,color:[0.9;3],model:lighting::Model::MetallicRoughness,metallic:1.,roughness:0.04,..Default::default()},dark()).unwrap();
    let (mut d,spot)=scene_lights::create(&d,Kind::Spot).unwrap();
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==spot).unwrap();let t=l.object_transform.as_mut().unwrap();t.position=[245.,72.,100.];t.rotation=[0.,180.,0.];l.light.as_mut().unwrap().distance=100.;
    editor::feature(&mut d,"render-engine-properties.v1");let q=&mut d.composition_mut().render_engine.final_render;q.scene_reflections=true;q.environment_reflections=false;
    let lit=draw(&d);let red=|im:&render::Image|im.pixels.iter().filter(|p|p[0]-p[1]>0.07).count();assert!(red(&lit)>50);
    let mut receiver_only=d.clone();group(&mut receiver_only,"mirror-no-direct",&[],&[mirror.clone()]);
    let reflected=draw(&receiver_only);assert_eq!(reflected.pixels,lit.pixels,"mirror link does not change actual hit's light membership");proof(&receiver_only,&reflected,"Mirror independently linked");
    group(&mut d,"target-no-direct",&[],&[target.clone()]);let blocked=draw(&d);assert_eq!(red(&blocked),0);proof(&d,&blocked,"Off-camera mesh independently unlit");
}
#[test]
#[ignore="real shadow geometry remains active even when caster excludes receiving light"]
fn light_link_excluded_caster_still_blocks_included_receiver(){
    let (mut d,receiver)=primitives::add(&clean(256,144),"cube").unwrap();let (next,blocker)=primitives::add(&d,"cube").unwrap();d=next;
    mesh(&mut d,&receiver,[128.,72.,0.],[3.,3.,0.01],[0.6;3]);
    mesh(&mut d,&blocker,[165.,72.,65.],[0.32;3],[0.6;3]);
    let (mut d,spot)=scene_lights::create(&d,Kind::Spot).unwrap();
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==spot).unwrap();let t=l.object_transform.as_mut().unwrap();t.position=[190.,72.,140.];t.rotation=[0.,25.,0.];let s=l.light.as_mut().unwrap();s.cone_angle=95.;s.distance=140.;s.shadows=true;
    group(&mut d,"caster-not-lit",&[],&[blocker]);group(&mut d,"receiver-spot",&[spot.clone()],&[receiver]);
    let blocked=draw(&d);proof(&d,&blocked,"Unlit caster still casts");
    d.composition_mut().layers.iter_mut().find(|l|l.id==spot).unwrap().light.as_mut().unwrap().shadows=false;
    let open=draw(&d);proof(&d,&open,"Same scene shadow disabled");
    let n=blocked.pixels.iter().zip(&open.pixels).filter(|(a,b)|a[3]==b[3]&&b[0]>a[0]+0.05).count();
    println!("unchanged receiver alpha, shadow changed {n} pixels");assert!(n>20);
}

#[test]
#[ignore="actual native extruded text instances share editable source, independent receiver light linking"]
fn light_link_native_shared_extruded_text_source(){
    use aetherflow_headless::{document::ProjectItem,text,text3d};
    let mut d=clean(640,360);
    d.assets.push(ProjectItem{id:"linked-text".into(),name:"O".into(),kind:"text".into(),size:[100.,100.],color_linear:[1.;4],
        path:Some(format!("{}/examples/text3d/counter.svg",env!("CARGO_MANIFEST_DIR"))),primitive:None,path_geometry:None,shape:None,duration:None});
    for f in ["project-items.v1","media-sources.v1","live-text.v1"]{editor::feature(&mut d,f);}
    d.extensions.insert(text::EXT.into(),serde_json::json!({"linked-text":text::TextSource{content:"O".into(),..Default::default()}}));
    let (a,Command::ReplaceDocument{document})=editor::instance(&d,"linked-text").unwrap()else{panic!()};
    d=text3d::set(&document,&a,Some(text3d::Extrusion::default())).unwrap();mesh(&mut d,&a,[100.,100.,0.],[1.;3],[0.6;3]);
    let mut s=Session::new(d).unwrap();let (b,cmds)=editor::duplicate(s.document(),&a).unwrap();s.apply(0,&cmds).unwrap();d=s.document().clone();
    mesh(&mut d,&b,[420.,100.,0.],[1.;3],[0.6;3]);
    let l=d.composition().layers.iter().find(|l|l.id==a).unwrap();let r=d.composition().layers.iter().find(|l|l.id==b).unwrap();
    assert_eq!(l.source,r.source);assert!(l.extrusion.is_some()&&r.extrusion.is_some());
    let (mut d,red)=scene_lights::create(&d,Kind::Directional).unwrap();let (next,blue)=scene_lights::create(&d,Kind::Directional).unwrap();d=next;
    d.composition_mut().layers.iter_mut().find(|l|l.id==red).unwrap().light.as_mut().unwrap().color=[1.,0.,0.];
    d.composition_mut().layers.iter_mut().find(|l|l.id==blue).unwrap().light.as_mut().unwrap().color=[0.,0.,1.];
    group(&mut d,"left-text",&[red],&[a]);group(&mut d,"right-text",&[blue],&[b]);
    let image=draw(&d);proof(&d,&image,"Shared extruded text receivers");
    let mut n=[0,0];
    for (i,p) in image.pixels.iter().enumerate(){let x=i%640;if p[3]>0.9&&x<320&&p[0]>0.2&&p[2]<1e-6{n[0]+=1;}if p[3]>0.9&&x>320&&p[2]>0.2&&p[0]<1e-6{n[1]+=1;}}
    println!("red/blue text face counts {n:?}");assert!(n[0]>100&&n[1]>100);
}

#[test]
#[ignore="actual refracted receiver group and non-excluded legitimate indirect bounce"]
fn light_link_refraction_and_gi_hit_membership(){
    // A red panel seen through real closed glass.
    let (d,target)=primitives::add(&clean(256,144),"cube").unwrap();let (mut d,glass)=primitives::add(&d,"cube").unwrap();
    mesh(&mut d,&target,[128.,72.,-60.],[3.,3.,0.01],[0.7,0.01,0.01]);
    mesh(&mut d,&glass,[128.,72.,100.],[0.8,0.85,0.25],[1.;3]);
    lighting::set(&mut d,&glass,lighting::Surface{enabled:true,color:[1.;3],model:lighting::Model::MetallicRoughness,transmission:1.,ior:1.5,roughness:0.04,..Default::default()},dark()).unwrap();
    let (mut d,id)=scene_lights::create(&d,Kind::Spot).unwrap();
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();let t=l.object_transform.as_mut().unwrap();t.position=[128.,72.,0.];t.rotation=[0.;3];l.light.as_mut().unwrap().distance=60.;
    editor::feature(&mut d,"render-engine-properties.v1");let q=&mut d.composition_mut().render_engine.final_render;q.scene_refraction=true;q.background_transmission=false;q.environment_reflections=false;
    let center=|im:&render::Image|im.pixels[72*256+128][0]-im.pixels[72*256+128][1];
    let open=draw(&d);assert!(center(&open)>0.2);
    let mut glass_link=d.clone();group(&mut glass_link,"glass-excludes-direct",&[],&[glass]);assert!((center(&draw(&glass_link))-center(&open)).abs()<1e-6);
    group(&mut d,"target-excludes-direct",&[],&[target]);assert!(center(&draw(&d)).abs()<1e-7);
    // One genuinely lit wall bounces red light to a directly excluded
    // receiver. Excluding the wall instead must eliminate that bounce.
    let (d,receiver)=primitives::add(&clean(128,96),"cube").unwrap();let (mut d,wall)=primitives::add(&d,"cube").unwrap();
    mesh(&mut d,&receiver,[64.,48.,0.],[1.,1.,0.01],[0.8;3]);mesh(&mut d,&wall,[94.,48.,45.],[0.01,1.,0.4],[1.,0.,0.]);
    let (mut d,spot)=scene_lights::create(&d,Kind::Spot).unwrap();let l=d.composition_mut().layers.iter_mut().find(|l|l.id==spot).unwrap();
    let t=l.object_transform.as_mut().unwrap();t.position=[64.,48.,100.];t.rotation=[0.,-90.,0.];let s=l.light.as_mut().unwrap();s.distance=80.;s.cone_angle=170.;s.intensity=2.;
    editor::feature(&mut d,"render-engine-properties.v1");let q=&mut d.composition_mut().render_engine.final_render;q.diffuse_bounce=true;q.transport_samples=16;
    let center=|im:&render::Image|im.pixels[48*128+64];
    let base=draw(&d);assert!(center(&base)[0]>0.005);
    let mut receiver_only=d.clone();group(&mut receiver_only,"receiver-no-direct",&[],&[receiver]);let bounced=draw(&receiver_only);
    assert_eq!(center(&bounced),center(&base),"valid indirect bounce remains on excluded direct receiver");
    group(&mut d,"wall-no-direct",&[],&[wall]);let blocked=draw(&d);
    assert_eq!(center(&blocked),[0.,0.,0.,1.],"excluded actual GI hit cannot leak native scene light");
}

#[test]
#[ignore="native homogeneous SSS incident lighting obeys receiver link group"]
fn light_link_subsurface_excludes_native_emitter_without_alpha_change(){
    let (mut d,slab)=primitives::add(&clean(96,96),"cube").unwrap();
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==slab).unwrap();
    let t=l.object_transform.as_mut().unwrap();t.position=[48.,48.,0.];t.scale=[0.25,0.25,20./(0.64*l.size[0])];t.rotation=[0.;3];
    lighting::set(&mut d,&slab,lighting::Surface{subsurface:1.,scatter_radius:[20.,10.,5.],enabled:true,color:[1.;3],specular:0.,..Default::default()},dark()).unwrap();
    let (mut d,light)=scene_lights::create(&d,Kind::Directional).unwrap();
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==light).unwrap();l.object_transform.as_mut().unwrap().rotation=[0.,180.,0.];
    let lit=draw(&d);let c=lit.pixels[48*96+48];assert!(c[0]>0.005&&c[1]>0.005&&c[2]>0.);
    group(&mut d,"medium-no-emitter",&[],&[slab]);let dark=draw(&d);assert_eq!(dark.pixels[48*96+48],[0.,0.,0.,1.]);assert!(dark.pixels.iter().zip(&lit.pixels).all(|(a,b)|a[3]==b[3]));
}
