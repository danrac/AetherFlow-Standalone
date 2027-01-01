use aetherflow_headless::{curve3d as cv,document::{Document,Time,ObjectTransform},editor,mograph::{self,Node,SurfaceMode,SurfacePlacement},
    mograph3d,modifiers::Modifier,parenting3d as mat,primitives,session::{Command,Session}};
fn t()->Time{Time::new(0,1).unwrap()}
const CORNERS:[[f64;3];8]=[[-1.,-1.,-1.],[1.,-1.,-1.],[1.,1.,-1.],[-1.,1.,-1.],[-1.,-1.,1.],[1.,-1.,1.],[1.,1.,1.],[-1.,1.,1.]];
const NORMALS:[[f64;3];6]=[[0.,0.,-1.],[0.,0.,1.],[0.,-1.,0.],[0.,1.,0.],[-1.,0.,0.],[1.,0.,0.]];
fn norm(v:[f64;3])->[f64;3]{let n=cv::dot(v,v).sqrt();v.map(|x|x/n)}
fn close(a:[f64;3],b:[f64;3]){for i in 0..3{assert!((a[i]-b[i]).abs()<1e-8,"{a:?} != {b:?}");}}
/// Independent Euler matrix oracle (explicit closed-form rotation composition).
fn rotate(p:[f64;3],angles:[f64;3])->[f64;3]{
    let [(sx,cx),(sy,cy),(sz,cz)]=angles.map(|a|a.to_radians().sin_cos());
    let r=[[cz*cy,cz*sy*sx-sz*cx,cz*sy*cx+sz*sx],[sz*cy,sz*sy*sx+cz*cx,sz*sy*cx-cz*sx],[-sy,cy*sx,cy*cx]];
    r.map(|row|cv::dot(row,p))
}
fn world(p:[f64;3],o:&ObjectTransform,unit:f64)->[f64;3]{
    let v=rotate(std::array::from_fn(|j|(p[j]*unit-o.anchor[j])*o.scale[j]),o.rotation);
    [o.position[0]+o.anchor[0]+v[0],o.position[1]-o.anchor[1]-v[1],o.position[2]+o.anchor[2]+v[2]]
}
fn direction(p:[f64;3],o:&ObjectTransform)->[f64;3]{let v=rotate(p,o.rotation);[v[0],-v[1],v[2]]}
fn frame_origin(s:&mograph3d::SurfaceSample)->[f64;3]{std::array::from_fn(|i|s.frame[i][3])}
fn column(s:&mograph3d::SurfaceSample,j:usize)->[f64;3]{std::array::from_fn(|i|s.frame[i][j])}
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
#[test]
fn authored_cube_vertices_and_face_centers_world_alignment_and_uv_witness(){
    let(mut d,id,_,target)=fixture();let legacy=d.clone();editor::feature(&mut d,mograph::SURFACE_PLACEMENT_FEATURE);
    let target_l=owner(&d,&target);let o=target_l.object_transform.clone().unwrap();let unit=target_l.size[0].min(target_l.size[1])*0.32;
    let source_count=legacy.composition().layers.len();
    set(modifier(&mut d,&id),SurfaceMode::Vertices,true,None);d.validate().unwrap();
    let samples=mograph3d::surface_samples(Some(&d),&owner(&d,&id).modifiers[1],t()).unwrap();assert_eq!(samples.len(),8);
    for(i,s)in samples.iter().enumerate(){
        assert_eq!(s.sample_index,i as u32);assert!(s.enabled);assert_eq!(s.triangle,None);assert_eq!(s.barycentric,None);
        close(frame_origin(s),world(CORNERS[i],&o,unit));
        // Vertex bisector is equal weighting of three incident root-face
        // normals, NOT any duplicated corner with an arbitrary chart.
        close(column(s,2),direction(norm(CORNERS[i]),&o));close(s.normal.unwrap(),column(s,2));
        close(cv::cross(column(s,0),column(s,1)),column(s,2));
        assert!(cv::dot(column(s,0),column(s,2)).abs()<1e-9);assert!((cv::dot(column(s,0),column(s,0))-1.).abs()<1e-9);
    }
    let batch=mograph3d::plan(&d,&id,t(),mat::IDENTITY).unwrap();assert_eq!(batch.placements.len(),8);
    let old_ids=batch.placements.iter().map(|p|p.identity.clone()).collect::<Vec<_>>();
    modifier(&mut d,&id).copies=3;modifier(&mut d,&id).seed=27;
    assert_eq!(mograph3d::plan(&d,&id,t(),mat::IDENTITY).unwrap().placements.iter().map(|p|p.identity.clone()).collect::<Vec<_>>(),old_ids);
    set(modifier(&mut d,&id),SurfaceMode::FaceCenters,true,None);d.validate().unwrap();
    let faces=mograph3d::surface_samples(Some(&d),&owner(&d,&id).modifiers[1],t()).unwrap();assert_eq!(faces.len(),6);
    for(i,s)in faces.iter().enumerate(){
        assert_eq!(s.sample_index,i as u32);assert_eq!(s.triangle,Some(i*2));assert!(s.enabled);
        close(frame_origin(s),world(NORMALS[i],&o,unit));close(column(s,2),direction(NORMALS[i],&o));
        close(cv::cross(column(s,0),column(s,1)),column(s,2));
        let expected_tangent=if NORMALS[i][0].abs()<0.5{[1.,0.,0.]}else{[0.,1.,0.]};
        close(column(s,0),direction(expected_tangent,&o));
        assert_eq!(s.barycentric.unwrap().into_iter().filter(|v|*v==0.5).count(),2);
    }
    let before_mask=d.clone();let original_batch=mograph3d::plan(&before_mask,&id,t(),mat::IDENTITY).unwrap();
    set(modifier(&mut d,&id),SurfaceMode::FaceCenters,true,Some(vec![1,5]));d.validate().unwrap();
    let masked=mograph3d::plan(&d,&id,t(),mat::IDENTITY).unwrap();
    assert_eq!(masked.placements.len(),6);
    for(i,(a,b))in original_batch.placements.iter().zip(&masked.placements).enumerate(){assert_eq!(a.identity,b.identity);assert_eq!(a.world,b.world);assert_eq!(b.opacity,if [1,5].contains(&i){1.}else{0.});}
    assert_eq!(d.composition().layers.len(),source_count);
    let mut session=Session::new(before_mask.clone()).unwrap();
    session.apply(session.revision(),&[Command::ReplaceDocument{document:d.clone()}]).unwrap();
    assert_eq!(Document::parse(&session.snapshot().document.serialize().unwrap()).unwrap(),d);
    session.undo(session.revision()).unwrap();assert_eq!(session.snapshot().document,before_mask);
    session.redo(session.revision()).unwrap();assert_eq!(session.snapshot().document,d);
}
#[test]
fn area_is_exact_and_alignment_preserves_sampling_and_stable_roll(){
    let(mut d,id,_,target)=fixture();let legacy=mograph3d::surface_samples(Some(&d),&owner(&d,&id).modifiers[1],t()).unwrap();
    editor::feature(&mut d,mograph::SURFACE_PLACEMENT_FEATURE);
    set(modifier(&mut d,&id),SurfaceMode::Area,false,None);
    assert_eq!(legacy,mograph3d::surface_samples(Some(&d),&owner(&d,&id).modifiers[1],t()).unwrap());
    set(modifier(&mut d,&id),SurfaceMode::Area,true,None);
    d.validate().unwrap();let aligned=mograph3d::surface_samples(Some(&d),&owner(&d,&id).modifiers[1],t()).unwrap();
    let o=owner(&d,&target).object_transform.clone().unwrap();
    for (a,b) in legacy.iter().zip(&aligned){
        assert_eq!(a.sample_index,b.sample_index);assert_eq!(a.triangle,b.triangle);assert_eq!(a.barycentric,b.barycentric);
        assert_eq!(frame_origin(a),frame_origin(b));
        let normal=NORMALS[b.triangle.unwrap()/2];
        close(column(b,2),direction(normal,&o));close(cv::cross(column(b,0),column(b,1)),column(b,2));
        assert!((b.barycentric.unwrap().into_iter().sum::<f64>()-1.).abs()<1e-12);
    }
    assert_eq!(aligned,mograph3d::surface_samples(Some(&d),&owner(&d,&id).modifiers[1],Time::new(1,1).unwrap()).unwrap());
    // Translation does not alter world-area allocation or tangent roll.
    let obj=d.composition_mut().layers.iter_mut().find(|l|l.id==target).unwrap().object_transform.as_mut().unwrap();obj.position[0]+=83.;
    let moved=mograph3d::surface_samples(Some(&d),&owner(&d,&id).modifiers[1],t()).unwrap();
    for(a,b)in aligned.iter().zip(&moved){assert_eq!(a.sample_index,b.sample_index);close(column(a,0),column(b,0));close(column(a,2),column(b,2));close(cv::add(frame_origin(a),[83.,0.,0.]),frame_origin(b));}
}
#[test]
fn unsupported_or_ambiguous_topology_and_selection_refuse(){
    let(mut d,id,_,_)=fixture();
    set(modifier(&mut d,&id),SurfaceMode::Vertices,false,None);assert!(d.validate().is_err()); // missing feature
    editor::feature(&mut d,mograph::SURFACE_PLACEMENT_FEATURE);d.validate().unwrap();
    set(modifier(&mut d,&id),SurfaceMode::FaceCenters,false,Some(vec![5,1]));assert!(d.validate().is_err());
    set(modifier(&mut d,&id),SurfaceMode::FaceCenters,false,Some(vec![2,2]));assert!(d.validate().is_err());
    set(modifier(&mut d,&id),SurfaceMode::FaceCenters,false,Some(vec![6]));assert!(d.validate().is_err());
    set(modifier(&mut d,&id),SurfaceMode::Vertices,false,Some(vec![1]));assert!(d.validate().is_err());
    set(modifier(&mut d,&id),SurfaceMode::FaceCenters,false,Some(vec![]));d.validate().unwrap();
    assert!(mograph3d::plan(&d,&id,t(),mat::IDENTITY).unwrap().placements.iter().all(|p|p.opacity==0.));
    // Wrong topology: native sphere remains valid for Area but not certified
    // one-per-authored-face/vertex, because its triangle mesh is not a cage.
    let(mut d,sphere)=primitives::add(&d,"sphere").unwrap();
    modifier(&mut d,&id).node=Some(Node::Surface{layer:sphere});
    assert!(d.validate().is_err());
    set(modifier(&mut d,&id),SurfaceMode::Area,true,None);d.validate().unwrap();
    let wrong=modifier(&mut d,&id);wrong.kind="array".into();wrong.node=None;assert!(d.validate().is_err());
}
#[test]
#[ignore="Native GPU lease required"]
fn native_gpu_sloped_cube_centers_vertices_alignment_selection_and_restore(){
    use aetherflow_headless::render;
    let(mut d,id,_,_)=fixture();editor::feature(&mut d,mograph::SURFACE_PLACEMENT_FEATURE);
    let gpu=|d:&Document|render::at_time_gpu_cancelable(d,t(),&||false).unwrap().readback_image().unwrap();
    let count=|im:&render::Image|im.pixels.iter().filter(|p|p[3]>0.5).count();
    set(modifier(&mut d,&id),SurfaceMode::FaceCenters,false,None);d.validate().unwrap();
    let unaligned=gpu(&d);assert!(count(&unaligned)>30);
    set(modifier(&mut d,&id),SurfaceMode::FaceCenters,true,None);let aligned=gpu(&d);assert_ne!(aligned.pixels,unaligned.pixels);
    set(modifier(&mut d,&id),SurfaceMode::FaceCenters,true,Some(vec![1,5]));let selected=gpu(&d);assert!(count(&selected)<count(&aligned)&&count(&selected)>0);
    set(modifier(&mut d,&id),SurfaceMode::FaceCenters,true,None);assert_eq!(gpu(&d).pixels,aligned.pixels);
    set(modifier(&mut d,&id),SurfaceMode::Vertices,true,None);let vertices=gpu(&d);assert_ne!(vertices.pixels,aligned.pixels);assert!(count(&vertices)>30);
    if let Some(dir)=std::env::var_os("AFS_SURFACE_PROOF_DIR"){
        let dir=std::path::PathBuf::from(dir);std::fs::create_dir_all(&dir).unwrap();
        for(name,image)in[("face-centers-source-orientation",&unaligned),("face-centers-aligned",&aligned),("selected-face-centers",&selected),("vertices-aligned",&vertices)]{
            let png=aetherflow_headless::export::image_bytes(image,aetherflow_headless::export::ImageFormat::Png8,None).unwrap();
            std::fs::write(dir.join(format!("{name}.png")),png).unwrap();
        }
        std::fs::write(dir.join("vertices.afp"),d.serialize().unwrap()).unwrap();
    }
    eprintln!("native sloped cube Face Centers pixels unaligned={} aligned={} selected={} restored={} Vertices={}",count(&unaligned),count(&aligned),count(&selected),count(&aligned),count(&vertices));
}
