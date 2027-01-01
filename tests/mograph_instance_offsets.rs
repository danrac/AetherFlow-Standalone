use aetherflow_headless::{curve3d as cv,document::{Document,Time},editor,mograph::{self,Node,SurfaceMode,SurfacePlacement},
    mograph3d,modifiers::{self,Modifier,InstanceTransformSpace,INSTANCE_TRANSFORM_FEATURE},parenting3d as mat,primitives,session::{Command,Session}};
fn t()->Time{Time::new(0,1).unwrap()}
fn norm(v:[f64;3])->[f64;3]{let n=cv::dot(v,v).sqrt();v.map(|x|x/n)}
fn close(a:[f64;3],b:[f64;3]){for i in 0..3{assert!((a[i]-b[i]).abs()<1e-8,"{a:?} != {b:?}");}}
fn owner<'a>(d:&'a Document,id:&str)->&'a aetherflow_headless::document::Layer{d.composition().layers.iter().find(|l|l.id==id).unwrap()}
fn modifier<'a>(d:&'a mut Document,id:&str)->&'a mut Modifier{&mut d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().modifiers[1]}
fn set(m:&mut Modifier,mode:SurfaceMode,align:bool,faces:Option<Vec<u8>>){m.surface_placement=Some(SurfacePlacement{mode,align_normal:align,faces});}
fn fixture()->(Document,String,String,String){
    let mut d=editor::blank();d.composition_mut().width=320;d.composition_mut().height=240;d.composition_mut().layers[0].visible=false;
    let(d,source)=primitives::add(&d,"cube").unwrap();let(d,target)=primitives::add(&d,"cube").unwrap();
    let(mut d,id)=mograph3d::create(&d,&source).unwrap();
    editor::feature(&mut d,mograph::UNIFIED_INSTANCE_FEATURE);
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==source).unwrap();l.visible=false;
    let o=l.object_transform.as_mut().unwrap();o.scale=[0.16,0.035,0.035];o.rotation=[0.;3];
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==target).unwrap();l.visible=false;
    let o=l.object_transform.as_mut().unwrap();o.position=[160.,120.,0.];o.rotation=[27.,32.,14.];o.scale=[0.70,0.46,0.24];o.anchor=[5.,-3.,2.];
    let m=modifier(&mut d,&id);m.kind="surface".into();m.node=Some(Node::Surface{layer:target.clone()});m.copies=48;m.seed=13;
    d.validate().unwrap();(d,id,source,target)
}
fn transform_fixture()->(Document,String,String,String){
    let(mut d,id,source,target)=fixture();
    editor::feature(&mut d,mograph::SURFACE_PLACEMENT_FEATURE);
    editor::feature(&mut d,INSTANCE_TRANSFORM_FEATURE);
    set(modifier(&mut d,&id),SurfaceMode::FaceCenters,true,None);
    let m=Modifier::new("transform","offset".into());
    d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().modifiers.push(m);
    d.validate().unwrap();(d,id,source,target)
}
fn offset<'a>(d:&'a mut Document,id:&str)->&'a mut Modifier{&mut d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().modifiers[2]}
fn frames(d:&Document,id:&str)->Vec<(modifiers::Matrix3,f64)>{modifiers::instances3_in(Some(d),owner(d,id),t(),[0.;3]).unwrap()}
fn col(m:modifiers::Matrix3,j:usize)->[f64;3]{[m[0][j],m[1][j],m[2][j]]}
fn length(v:[f64;3])->f64{cv::dot(v,v).sqrt()}
#[test]
fn local_roll_translation_and_axis_scale_on_sloped_surface_keep_frame_and_identity(){
    let(mut d,id,source,_)=transform_fixture();
    let pristine=frames(&d,&id);
    offset(&mut d,&id).instance_transform_space=Some(InstanceTransformSpace::Local);
    assert_eq!(frames(&d,&id),pristine); // zero/unit is exact
    let before=d.clone();
    let m=offset(&mut d,&id);m.values.extend([("rotation".into(),90.),("z".into(),8.),("scaleX".into(),2.),("scaleY".into(),0.6),("scaleZ".into(),1.25)]);
    d.validate().unwrap();let got=frames(&d,&id);
    for ((a,_),(b,_)) in pristine.iter().zip(&got){
        close(col(*b,0),cv::mul(col(*a,1),2.));
        close(col(*b,1),cv::mul(col(*a,0),-0.6));
        close(col(*b,2),cv::mul(col(*a,2),1.25));
        close(col(*b,3),cv::add(col(*a,3),cv::mul(col(*a,2),8.)));
        assert!(cv::dot(col(*b,0),col(*b,1)).abs()<1e-9);
    }
    let local_batch=mograph3d::plan(&d,&id,t(),mat::IDENTITY).unwrap();
    assert_eq!(local_batch.placements.len(),6);assert_eq!(owner(&d,&source),owner(&before,&source));
    // World mode keeps translation and rotation world-aligned, while scaling remains local.
    let local=d.clone();offset(&mut d,&id).instance_transform_space=None;
    let world=frames(&d,&id);assert_ne!(world,got);
    for((a,_),(b,_))in pristine.iter().zip(&world){
        close(col(*b,3),cv::add(col(*a,3),[0.,0.,8.]));
        assert!((length(col(*b,0))-2.).abs()<1e-8);assert!((length(col(*b,1))-0.6).abs()<1e-8);
        assert!(cv::dot(col(*b,0),col(*b,1)).abs()<1e-8);
    }
    let mut session=Session::new(before.clone()).unwrap();session.apply(session.revision(),&[Command::ReplaceDocument{document:local.clone()}]).unwrap();
    assert_eq!(Document::parse(&session.snapshot().document.serialize().unwrap()).unwrap(),local);
    session.undo(session.revision()).unwrap();assert_eq!(session.snapshot().document,before);
    session.redo(session.revision()).unwrap();assert_eq!(session.snapshot().document,local);
}
#[test]
fn seeded_random_axis_roll_and_scale_keep_masked_candidates_and_validate_bounds(){
    let(mut d,id,_,_)=transform_fixture();let pristine=frames(&d,&id);
    let m=offset(&mut d,&id);m.kind="randomize".into();m.node=Some(Node::Randomize);
    m.instance_transform_space=Some(InstanceTransformSpace::Local);m.seed=199;
    m.values.extend([("rotation".into(),40.),("z".into(),5.),("randomScaleX".into(),0.4),("randomScaleY".into(),0.3),("randomScaleZ".into(),0.2)]);
    d.validate().unwrap();let got=frames(&d,&id);assert_eq!(got,frames(&d,&id));assert_ne!(got,pristine);
    for ((a,_),(b,_)) in pristine.iter().zip(&got){
        let n=col(*a,2);close(norm(col(*b,2)),n);
        let moved=cv::sub(col(*b,3),col(*a,3));assert!(length(moved)<=5.+1e-9);close(moved,cv::mul(n,cv::dot(moved,n)));
        for(j,v)in [0.4,0.3,0.2].into_iter().enumerate(){let len=length(col(*b,j));assert!(len>=1.-v-1e-9&&len<=1.+v+1e-9);}
        assert!(cv::dot(col(*b,0),col(*b,1)).abs()<1e-8);
    }
    let original=mograph3d::plan(&d,&id,t(),mat::IDENTITY).unwrap().placements;
    set(modifier(&mut d,&id),SurfaceMode::FaceCenters,true,Some(vec![1,5]));
    let masked=mograph3d::plan(&d,&id,t(),mat::IDENTITY).unwrap();
    for(i,(a,b))in original.iter().zip(&masked.placements).enumerate(){assert_eq!(a.identity,b.identity);assert_eq!(a.world,b.world);assert_eq!(b.opacity,if [1,5].contains(&i){1.}else{0.});}
    // Independent X/Y tilt is intentionally relative to current normal, not a lost alignment.
    offset(&mut d,&id).values.extend([("rotationX".into(),17.),("rotationY".into(),23.)]);let tilted=frames(&d,&id);assert_ne!(tilted,got);
    assert!(tilted.iter().all(|(a,_)|cv::dot(col(*a,0),col(*a,1)).abs()<1e-8));
    offset(&mut d,&id).values.insert("randomScaleX".into(),1.);assert!(d.validate().is_err());
    offset(&mut d,&id).values.insert("randomScaleX".into(),0.4);d.validate().unwrap();
    d.required_features.retain(|f|f!=INSTANCE_TRANSFORM_FEATURE);assert!(d.validate().is_err());
}
#[test]
#[ignore="Native GPU lease required"]
fn native_gpu_local_offsets_and_seeded_scale_seed_changes_restore(){
    use aetherflow_headless::render;
    let(mut d,id,_,_)=transform_fixture();
    let gpu=|d:&Document|render::at_time_gpu_cancelable(d,t(),&||false).unwrap().readback_image().unwrap();
    let baseline=gpu(&d);offset(&mut d,&id).instance_transform_space=Some(InstanceTransformSpace::Local);
    assert_eq!(baseline.pixels,gpu(&d).pixels);
    offset(&mut d,&id).values.extend([("rotation".into(),70.),("z".into(),12.),("scaleX".into(),1.45),("scaleY".into(),0.8),("scaleZ".into(),1.2)]);
    let local=gpu(&d);assert_ne!(local.pixels,baseline.pixels);
    offset(&mut d,&id).instance_transform_space=None;let world=gpu(&d);assert_ne!(world.pixels,local.pixels);
    offset(&mut d,&id).instance_transform_space=Some(InstanceTransformSpace::Local);assert_eq!(gpu(&d).pixels,local.pixels);
    let m=offset(&mut d,&id);*m=Modifier::new("randomize","offset".into());m.node=Some(Node::Randomize);m.instance_transform_space=Some(InstanceTransformSpace::Local);
    m.values.extend([("rotation".into(),65.),("z".into(),7.),("randomScaleX".into(),0.4),("randomScaleY".into(),0.3),("randomScaleZ".into(),0.2)]);
    d.validate().unwrap();let random=gpu(&d);assert_ne!(random.pixels,baseline.pixels);
    offset(&mut d,&id).seed=25;let alternate=gpu(&d);assert_ne!(alternate.pixels,random.pixels);
    offset(&mut d,&id).seed=1;assert_eq!(gpu(&d).pixels,random.pixels);
    if let Some(dir)=std::env::var_os("AFS_INSTANCE_OFFSET_PROOF_DIR"){
        let dir=std::path::PathBuf::from(dir);std::fs::create_dir_all(&dir).unwrap();
        for(name,image)in[("aligned-baseline",&baseline),("local-offset",&local),("world-offset",&world),("local-seeded-random",&random),("local-alternate-seed",&alternate)]{
            let png=aetherflow_headless::export::image_bytes(image,aetherflow_headless::export::ImageFormat::Png8,None).unwrap();
            std::fs::write(dir.join(format!("{name}.png")),png).unwrap();
        }
        std::fs::write(dir.join("local-randomize.afp"),d.serialize().unwrap()).unwrap();
    }
}
