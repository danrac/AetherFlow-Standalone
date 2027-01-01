use aetherflow_headless::{document::{Document,ProjectItem,Time},editor,mograph::{self,Node},mograph3d,modifiers::Modifier,parenting3d as mat,primitives,session::{Command,Session}};
fn t()->Time{Time::new(0,1).unwrap()}
fn fixture()->(Document,String){
    let(d,src)=primitives::add(&editor::blank(),"cube").unwrap();
    let(d,target)=primitives::add(&d,"cube").unwrap();
    let(mut d,owner)=mograph3d::create(&d,&src).unwrap();
    d.composition_mut().width=320;d.composition_mut().height=240;for l in &mut d.composition_mut().layers{l.visible=l.id==owner}
    for (id,scale) in [(&src,[0.04;3]),(&target,[0.65,0.32,0.23])]{
        let obj=d.composition_mut().layers.iter_mut().find(|l|&l.id==id).unwrap().object_transform.as_mut().unwrap();
        obj.position=[160.,120.,0.];obj.rotation=[0.;3];obj.anchor=[0.;3];obj.scale=scale;
    }
    editor::feature(&mut d,mograph::UNIFIED_INSTANCE_FEATURE);
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();
    l.modifiers[1].kind="surface".into();l.modifiers[1].node=Some(Node::Surface{layer:target});l.modifiers[1].copies=64;
    let mut wiggle=Modifier::new("randomize","randomize".into());wiggle.node=Some(Node::Randomize);wiggle.values.insert("x".into(),2.);l.modifiers.push(wiggle);
    d.validate().unwrap();(d,owner)
}
fn bind(d:&mut Document,owner:&str,path:&std::path::Path){
    editor::feature(d,aetherflow_headless::mograph_density::FEATURE);
    editor::feature(d,"project-items.v1");editor::feature(d,"media-sources.v1");
    d.assets.push(ProjectItem{primitive:None,path_geometry:None,shape:None,path:Some(path.to_string_lossy().into_owned()),duration:None,id:"density-file".into(),name:"Density map".into(),kind:"image".into(),size:[64.,64.],color_linear:[1.;4]});
    d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap().modifiers[1].surface_density_map=Some("density-file".into());
}
fn output(d:&Document,id:&str)->Vec<(String,mat::Matrix,f64)>{
    mograph3d::plan(d,id,t(),mat::IDENTITY).unwrap().placements.into_iter().map(|p|(p.identity,p.world,p.opacity)).collect()
}
fn file(path:&std::path::Path,mode:u8){
    let image=image::GrayImage::from_fn(64,64,|x,y|image::Luma([match mode{0=>0,1=>255,2=>if x<32&&y<32{255}else{0},_=>if x<48&&y<48{255}else{0}}]));
    image.save(path).unwrap();
}
#[test]
fn density_white_black_and_edits_stable_native_ids_undo(){
    let(d,id)=fixture();let before=output(&d,&id);assert_eq!(before.len(),64);
    let mut bound=d.clone();let path=std::env::temp_dir().join("density-live.png");file(&path,1);bind(&mut bound,&id,&path);bound.validate().unwrap();
    assert_eq!(output(&bound,&id),before);
    file(&path,0);let black=output(&bound,&id);assert!(black.iter().all(|p|p.2==0.));for (a,b) in black.iter().zip(&before){assert_eq!((&a.0,a.1),(&b.0,b.1));}
    file(&path,2);let first=output(&bound,&id);assert_eq!(first,output(&bound,&id));file(&path,3);let second=output(&bound,&id);
    let f=first.iter().filter(|p|p.2>0.).count();let s=second.iter().filter(|p|p.2>0.).count();eprintln!("density first {f}, expanded {s} of 64");assert!(f>0&&f<s&&s<64);
    for (a,b) in first.iter().zip(&second){assert_eq!((&a.0,a.1),(&b.0,b.1));assert!(a.2<=b.2);}
    let mut session=Session::new(d.clone()).unwrap();session.apply(session.revision(),&[Command::ReplaceDocument{document:bound.clone()}]).unwrap();
    assert_eq!(Document::parse(&session.snapshot().document.serialize().unwrap()).unwrap(),bound);session.undo(session.revision()).unwrap();assert_eq!(session.snapshot().document,d);
    let mut bad=bound.clone();bad.assets.retain(|a|a.id!="density-file");assert!(bad.validate().is_err());
    std::fs::remove_file(path).unwrap();
}
#[test]
#[ignore="Exclusive native GPU"]
fn density_native_black_white_uv_render(){
    let(d,id)=fixture();let mut bound=d.clone();let path=std::env::temp_dir().join("density-gpu.png");file(&path,1);bind(&mut bound,&id,&path);bound.validate().unwrap();
    let gpu=|d:&Document|aetherflow_headless::render::at_time_gpu_cancelable(d,t(),&||false).unwrap().readback_image().unwrap();
    let original=gpu(&d);let white=gpu(&bound);assert_eq!(white.pixels,original.pixels);
    file(&path,0);let black=gpu(&bound);assert_eq!(black.pixels.iter().filter(|p|p[3]>0.).count(),0);
    file(&path,2);let quarter=gpu(&bound);assert!(quarter.pixels.iter().filter(|p|p[3]>0.).count()>0);assert_ne!(quarter.pixels,white.pixels);
    if let Some(dir)=std::env::var_os("DENSITY_PROOF_DIR"){
        let dir=std::path::PathBuf::from(dir);
        for (name,frame) in [("area-white",&white),("area-black",&black),("area-painted",&quarter)]{
            std::fs::write(dir.join(format!("{name}.png")),aetherflow_headless::render::png_bytes(frame).unwrap()).unwrap();
        }
        std::fs::copy(&path,dir.join("painted-density-input.png")).unwrap();
    }
    std::fs::remove_file(path).unwrap();
}
#[test]
fn actual_native_corner_uv_and_16bit_density(){
    let(mut d,id)=fixture();let l=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();l.modifiers.pop();
    let path=std::env::temp_dir().join("density-uv16.png");image::ImageBuffer::<image::Luma<u16>,Vec<u16>>::from_fn(64,64,|x,y|image::Luma([if x<32&&y<32{65535}else{0}])).save(&path).unwrap();
    bind(&mut d,&id,&path);d.validate().unwrap();
    let l=d.composition().layers.iter().find(|l|l.id==id).unwrap();
    let Some(Node::Surface{layer:target})=&l.modifiers[1].node else{panic!()};
    let target=d.composition().layers.iter().find(|l|l.id==*target).unwrap();
    let unit=target.size[0].min(target.size[1])*0.32;
    let mut examined=0;
    for (_,world,alpha) in output(&d,&id){
        let p=mat::point(world,[0.;3]);let q=[(p[0]-160.)/(0.65*unit),-(p[1]-120.)/(0.32*unit),p[2]/(0.23*unit)];
        let [x,y,z]=q;
        let [u,v]=if (z+1.).abs()<1e-9{[-x,y]}else if(z-1.).abs()<1e-9{[x,y]}else if(y+1.).abs()<1e-9{[x,z]}else if(y-1.).abs()<1e-9{[x,-z]}else if(x+1.).abs()<1e-9{[z,y]}else if(x-1.).abs()<1e-9{[-z,y]}else{panic!("Not on native cube face: {q:?}")};
        // Avoid only the bilinear transition, whose fractional samples are stochastic.
        if u.abs()>0.04&&v.abs()>0.04 {assert_eq!(alpha>0.,u<0.&&v>0.,"native UV {u},{v}");examined+=1;}
    }
    assert!(examined>=55);eprintln!("16-bit top-left corner oracle {examined} of 64");std::fs::remove_file(path).unwrap();
}
#[test]
fn density_rejects_mislabeled_file_and_video_and_missing_feature(){
    let(mut d,id)=fixture();
    let path=std::env::temp_dir().join("density-invalid.png");std::fs::write(&path,b"not a PNG").unwrap();
    bind(&mut d,&id,&path);d.validate().unwrap();
    assert!(mograph3d::plan(&d,&id,t(),mat::IDENTITY).is_err());
    std::fs::write(&path,b"\x89PNG\r\n\x1a\n\x00\x00\x00\x08acTL\x00\x00\x00\x02\x00\x00\x00\x00\x00\x00\x00\x00").unwrap();
    assert!(mograph3d::plan(&d,&id,t(),mat::IDENTITY).err().unwrap().to_string().contains("Animated PNG"));
    let mut wrong=d.clone();wrong.assets.iter_mut().find(|a|a.id=="density-file").unwrap().kind="video".into();assert!(wrong.validate().is_err());
    let mut no_marker=d.clone();no_marker.required_features.retain(|f|f!=aetherflow_headless::mograph_density::FEATURE);assert!(no_marker.validate().is_err());
    std::fs::remove_file(path).unwrap();
}
#[test]
fn density_half_value_uses_raw_numeric_not_display_transfer(){
    let(mut d,id)=fixture();let path=std::env::temp_dir().join("density-half16.png");
    image::ImageBuffer::<image::Luma<u16>,Vec<u16>>::from_pixel(64,64,image::Luma([32768])).save(&path).unwrap();
    bind(&mut d,&id,&path);let out=output(&d,&id);
    // Independent documented stable candidate stream. Raw 0.500008, not sRGB-linear 0.214.
    let threshold=|i:u32|{let mut x=(1u32^0x7e5a9b31).wrapping_add(i.wrapping_mul(0x9e3779b9));x=(x^(x>>16)).wrapping_mul(0x85ebca6b);x=(x^(x>>13)).wrapping_mul(0xc2b2ae35);(x^(x>>16)) as f64/u32::MAX as f64};
    for (i,p) in out.iter().enumerate(){assert_eq!(p.2>0.,threshold(i as u32)<32768./65535.);}
    eprintln!("Numeric 16-bit midpoint retained {} of 64",out.iter().filter(|p|p.2>0.).count());
    std::fs::remove_file(path).unwrap();
}
#[test]
fn combined_face_centers_density_alignment_and_vertex_refusal(){
    use mograph::{SurfaceMode,SurfacePlacement};
    let(mut d,id)=fixture();editor::feature(&mut d,mograph::SURFACE_PLACEMENT_FEATURE);
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();l.modifiers.pop();
    l.modifiers[1].surface_placement=Some(SurfacePlacement{mode:SurfaceMode::FaceCenters,align_normal:true,faces:Some(vec![0,2,5])});
    d.validate().unwrap();let unmasked=output(&d,&id);assert_eq!(unmasked.len(),6);assert_eq!(unmasked.iter().filter(|p|p.2>0.).count(),3);
    let path=std::env::temp_dir().join("density-combined.png");file(&path,1);bind(&mut d,&id,&path);d.validate().unwrap();assert_eq!(output(&d,&id),unmasked);
    // Every authored Cube face's unique center has the same (.5,.5) local
    // texture projection but independent stable sample index. Center painted
    // white, outside black: only the selected authored face IDs survive.
    image::GrayImage::from_fn(64,64,|x,y|image::Luma([if (24..40).contains(&x)&&(24..40).contains(&y){255}else{0}])).save(&path).unwrap();
    assert_eq!(output(&d,&id),unmasked);
    file(&path,0);let black=output(&d,&id);assert!(black.iter().all(|p|p.2==0.));for (a,b) in black.iter().zip(&unmasked){assert_eq!((&a.0,a.1),(&b.0,b.1));}
    file(&path,1);let mut moved=d.clone();
    let l=moved.composition().layers.iter().find(|l|l.id==id).unwrap();let Some(Node::Surface{layer:target})=&l.modifiers[1].node else{panic!()};let target=target.clone();
    moved.composition_mut().layers.iter_mut().find(|l|l.id==target).unwrap().object_transform.as_mut().unwrap().position[0]+=42.;
    for (a,b) in output(&moved,&id).iter().zip(&unmasked){assert_eq!((&a.0,a.2),(&b.0,b.2));let pa=mat::point(a.1,[0.;3]);let pb=mat::point(b.1,[0.;3]);assert!((pa[0]-pb[0]-42.).abs()<1e-9);for j in 1..3{assert!((pa[j]-pb[j]).abs()<1e-9);}}
    let mut vertices=d.clone();let l=vertices.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();l.modifiers[1].surface_placement=Some(SurfacePlacement{mode:SurfaceMode::Vertices,align_normal:true,faces:None});
    assert!(vertices.validate().unwrap_err().to_string().contains("UV seams"));assert!(mograph3d::plan(&vertices,&id,t(),mat::IDENTITY).err().unwrap().to_string().contains("UV seams"));
    vertices.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().modifiers[1].surface_density_map=None;vertices.validate().unwrap();assert_eq!(output(&vertices,&id).len(),8);
    assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);std::fs::remove_file(path).unwrap();
}
#[test]
#[ignore="Exclusive native GPU"]
fn combined_face_center_native_gpu_density(){
    use mograph::{SurfaceMode,SurfacePlacement};
    let(mut d,id)=fixture();editor::feature(&mut d,mograph::SURFACE_PLACEMENT_FEATURE);let l=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();l.modifiers.pop();
    l.modifiers[1].surface_placement=Some(SurfacePlacement{mode:SurfaceMode::FaceCenters,align_normal:true,faces:Some(vec![0,2,5])});
    d.validate().unwrap();
    let gpu=|d:&Document|aetherflow_headless::render::at_time_gpu_cancelable(d,t(),&||false).unwrap().readback_image().unwrap();
    let baseline=gpu(&d);assert!(baseline.pixels.iter().any(|p|p[3]>0.));
    let path=std::env::temp_dir().join("density-face-center-gpu.png");file(&path,1);bind(&mut d,&id,&path);d.validate().unwrap();assert_eq!(gpu(&d).pixels,baseline.pixels);
    file(&path,0);let black=gpu(&d);assert!(black.pixels.iter().all(|p|p[3]==0.));file(&path,1);assert_eq!(gpu(&d).pixels,baseline.pixels);
    if let Some(dir)=std::env::var_os("DENSITY_PROOF_DIR"){
        let dir=std::path::PathBuf::from(dir);
        std::fs::write(dir.join("selected-face-centers-white.png"),aetherflow_headless::render::png_bytes(&baseline).unwrap()).unwrap();
        std::fs::write(dir.join("selected-face-centers-black.png"),aetherflow_headless::render::png_bytes(&black).unwrap()).unwrap();
    }
    std::fs::remove_file(path).unwrap();
}
#[test]
fn combined_map_and_field_stack_remain_independent_density_and_transform(){
    use mograph::{Field,FieldBlend};
    let(mut d,id)=fixture();let l=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();
    l.modifiers[1].field_id=Some("combined".into());
    let mut f=Modifier::new("field","sphere".into());f.node=Some(Node::Field(Field::Spherical));f.values.insert("extent".into(),10000.);f.values.insert("x".into(),160.);f.values.insert("y".into(),120.);
    let mut stack=Modifier::new("field-stack","combined".into());stack.node=Some(Node::FieldStack{sources:vec!["sphere".into()],blend:FieldBlend::Multiply});
    let mut transform=Modifier::new("transform","offset".into());transform.field_id=Some("combined".into());transform.values.insert("z".into(),25.);
    l.modifiers.extend([transform,f,stack]);d.validate().unwrap();
    let before=output(&d,&id);let path=std::env::temp_dir().join("density-field-stack.png");file(&path,1);bind(&mut d,&id,&path);
    d.validate().unwrap();assert_eq!(output(&d,&id),before);
    file(&path,0);let a=output(&d,&id);assert!(a.iter().all(|p|p.2==0.));for(p,q)in a.iter().zip(&before){assert_eq!((&p.0,p.1),(&q.0,q.1));}
    std::fs::remove_file(path).unwrap();
}
