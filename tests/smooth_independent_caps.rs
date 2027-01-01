use aetherflow_headless as af;
use af::{document::{Document,Time},geometry::Geometry,modeling_nodes as mn,quad_model::{self as q,CapTransform,Face,Operation,Step},workflows as wf};
fn step(caps:Vec<CapTransform>)->Step{Step{id:"extrude".into(),op:Operation::ExtrudeCaps{caps}}}
fn smooth(levels:u8,smoothing:f64,crease:f64)->Step{Step{id:"smooth".into(),op:Operation::Smooth{levels,smoothing,crease}}}
fn cap(face:Face,distance:f64,scale:f64,roll:f64)->CapTransform{CapTransform{face,distance,scale,roll}}
#[test]
fn actual_moderate_smoothed_caps_and_legacy_parity(){
    let legacy=q::evaluate(100.,&[Step{id:"extrude".into(),op:Operation::Extrude{faces:vec![Face::Top,Face::Left],amount:20.}},smooth(2,1.,0.)]).unwrap();
    let id=q::evaluate(100.,&[step(vec![cap(Face::Top,20.,1.,0.),cap(Face::Left,20.,1.,0.)]),smooth(2,1.,0.)]).unwrap();
    assert_eq!(legacy.mesh,id.mesh);assert_eq!(legacy.uvs,id.uvs);assert_eq!(legacy.normals,id.normals);assert_eq!(legacy.lineage,id.lineage);
    let user=vec![cap(Face::Top,96.73854064941406,0.7090341001749039,0.),cap(Face::Left,113.74275207519531,1.,0.)];
    let plain=q::evaluate(100.,&[step(user.clone())]).unwrap();
    let edited=q::evaluate(100.,&[step(user),smooth(2,1.,0.)]).unwrap();
    assert_eq!(edited.mesh.1.len(),plain.mesh.1.len()*16);
    let mut admitted=0;
    for face in q::FACES{for angle in [-30.,-15.,0.,15.,30.]{
        for scale in [0.45,0.65]{
            let out=q::evaluate(100.,&[step(vec![cap(face,25.,scale,angle)]),smooth(2,0.8,0.1)]);
            assert!(out.is_ok(),"{face:?} {angle} {scale}: {:?}",out.err());admitted+=1;
        }
    }}
    let multi=q::evaluate(100.,&[step(vec![cap(Face::Top,40.,0.65,20.),cap(Face::Left,60.,0.65,-20.),cap(Face::Front,30.,0.8,0.)]),smooth(3,1.,0.)]).unwrap();
    assert_eq!(multi.mesh.1.len(),36*64);
    eprintln!("Actual native smooth admitted {admitted} moderate cases + 3 rotated/tapered caps level3 + user's exact two-cap level2 values");
    // The exact spatial broadphase now completes the existing shell certificate.
    let rolled=step(vec![cap(Face::Top,25.,1.,20.)]);
    let raw=q::evaluate(100.,&[rolled.clone()]).unwrap();
    let native=q::evaluate(100.,&[rolled.clone(),smooth(2,1.,0.)]).unwrap();
    let repeat=q::evaluate(100.,&[rolled,smooth(2,1.,0.)]).unwrap();
    assert_eq!(raw.mesh.1.len(),20);
    assert_eq!(native.mesh.1.len(),raw.mesh.1.len()*16);
    assert!(native.mesh.0.iter().flatten().all(|x|x.is_finite()));
    assert_eq!(native.mesh,repeat.mesh);assert_eq!(native.normals,repeat.normals);assert_eq!(native.uvs,repeat.uvs);assert_eq!(native.lineage,repeat.lineage);

    // R67 now certifies this exact previously unsupported signed-dihedral bevel.
    let rotated=step(vec![cap(Face::Top,25.,0.65,20.)]);
    let native=q::evaluate(100.,&[rotated.clone(),Step{id:"bevel".into(),op:Operation::Bevel{width:1.}}]).unwrap();
    let refined=q::evaluate(100.,&[rotated.clone(),Step{id:"bevel".into(),op:Operation::Bevel{width:1.}},smooth(2,1.,0.)]).unwrap();
    assert!(refined.mesh.1.len()>native.mesh.1.len());
    assert!(refined.mesh.0.iter().flatten().all(|x|x.is_finite()));
    assert!(q::evaluate(100.,&[rotated,Step{id:"bevel".into(),op:Operation::Bevel{width:100.}},smooth(2,1.,0.)]).is_err());
    eprintln!("R67 exact old rotated tapered fixture: {} beveled triangles, {} refined triangles; unsafe width refusal retained",native.mesh.1.len(),refined.mesh.1.len());
    assert!(q::evaluate(100.,&[step(vec![cap(Face::Top,25.,0.65,20.)]),smooth(6,1.,0.)]).is_err());
}
#[test]
fn actual_recovery_graph_smooth_native_output(){
    let Some(path)=std::env::var_os("SMOOTH_CAP_RECOVERY") else{return};
    let d=af::storage::open(std::path::Path::new(&path)).unwrap();
    let before=d.serialize().unwrap();
    let b=wf::read(&d).unwrap();
    let (w,n)=b.workflows.iter().find_map(|w|w.nodes.iter().find(|n|n.kind=="smooth_subdivision"&&n.inputs[0].is_some()).map(|n|(w,n))).unwrap();
    assert!(matches!(n.modeling,Some(mn::Settings::SmoothSubdivision{levels:2,smoothing:1.,crease:0.})));
    let mut graph=w.clone();let sink=wf::new_node(&graph,"geometry_output");let output_id=sink.id.clone();graph.nodes.push(sink);
    wf::connect_in_document(&d,&mut graph,&output_id,0,Some(wf::Link{node:n.id.clone(),port:"Geometry".into()})).unwrap();
    let (built,comp)=wf::build_preview(&d,&graph,&output_id).unwrap();
    let c=built.compositions.iter().find(|c|c.id==comp).unwrap();
    let l=c.layers.iter().find(|l|l.scene_3d&&l.object_transform.is_some()).unwrap();
    let a=built.assets.iter().find(|a|l.source.as_ref()==Some(&a.id)).unwrap();
    let g=af::geometry::recipe(a).unwrap();
    let output=af::geometry::evaluate(&built,g,Time::new(0,1).unwrap()).unwrap();
    let Geometry::Cube{steps,..}=g else{panic!("not actual cube recipe")};
    assert!(steps.iter().any(|s|matches!(&s.op,Operation::ExtrudeCaps{caps} if caps.iter().any(|c|c.face==Face::Top&&c.scale==0.7090341001749039))));
    
    assert!(output.mesh.1.len()>100);
    assert_eq!(d.serialize().unwrap(),before);
    eprintln!("Recoverer's real saved graph evaluated to {} native triangles without modifying source",output.mesh.1.len());
}

#[test]
#[ignore="exclusive native GPU qualification"]
fn actual_smoothed_caps_render_and_restore(){
    let(mut d,_)=af::starter::default_cube().unwrap();let mut w=wf::new_workflow("smooth-caps-render","Native smooth caps render");
    let n=wf::new_node(&w,"primitive_source");let src=n.id.clone();w.nodes.push(n);
    let mut n=wf::new_node(&w,"extrude_face");n.modeling=Some(mn::Settings::ExtrudeCaps{amount:48.,faces:Some(vec![Face::Top,Face::Left]),caps:vec![cap(Face::Top,96.73854064941406,0.7090341001749039,0.),cap(Face::Left,113.74275207519531,1.,0.)]});
    let ext=n.id.clone();w.nodes.push(n);
    let mut n=wf::new_node(&w,"smooth_subdivision");n.modeling=Some(mn::Settings::SmoothSubdivision{levels:2,smoothing:1.,crease:0.});let smooth_id=n.id.clone();w.nodes.push(n);
    let n=wf::new_node(&w,"geometry_output");let out=n.id.clone();w.nodes.push(n);
    for(to,from)in[(&ext,&src),(&smooth_id,&ext),(&out,&ext)]{wf::connect_in_document(&d,&mut w,to,0,Some(wf::Link{node:from.clone(),port:"Geometry".into()})).unwrap();}
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
    d.composition_mut().width=320;d.composition_mut().height=240;for l in &mut d.composition_mut().layers{l.visible=false;}
    let(mut d,b)=af::live_geometry_output::create(&d,&w.id,&out).unwrap();
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==b.layer).unwrap();l.object_transform.as_mut().unwrap().position=[160.,120.,0.];l.object_transform.as_mut().unwrap().scale=[0.36;3];l.object_transform.as_mut().unwrap().rotation=[22.,35.,0.];
    let baseline=d.clone();
    let gpu=|d:&Document|af::render::at_time_gpu_cancelable(d,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap();
    let base=gpu(&d);wf::connect_in_document(&d,&mut w,&out,0,Some(wf::Link{node:smooth_id,port:"Geometry".into()})).unwrap();
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
    assert_eq!(af::live_geometry_output::owner(&d,&w.id,&out),Some(b));
    let actual=gpu(&Document::parse(&d.serialize().unwrap()).unwrap());let changed=base.pixels.iter().zip(&actual.pixels).filter(|(a,b)|a!=b).count();assert!(changed>0);
    let restored=gpu(&baseline);assert_eq!(restored.pixels,base.pixels);
    if let Some(dir)=std::env::var_os("SMOOTH_CAP_GPU_PROOF"){let dir=std::path::PathBuf::from(dir);for(name,frame)in[("original",&base),("native-smooth",&actual),("restored",&restored)]{std::fs::write(dir.join(format!("{name}.png")),af::render::png_bytes(frame).unwrap()).unwrap();}}
    eprintln!("Native transformed smooth output changed {changed} pixels and restored baseline exactly");
}

#[test]
fn extreme_native_smooth_candidates_fail_closed_without_flattening(){
    // Very thin caps and extreme depth can drive a refined triangle fan
    // toward collapse. Verify the new path returns either a certified native
    // shell or an explicit error; no silent fallback to an unsmoothed mesh.
    let mut refused=0;let mut admitted=0;
    for (depth,scale,roll) in [(0.1,0.05,45.),(0.1,0.65,45.),(1000.,0.05,45.),(1000.,0.05,-45.),(0.1,0.05,-45.)]{
        for level in [1,2,3]{
            let caps=q::FACES.into_iter().map(|f|cap(f,depth,scale,roll)).collect();
            let prior=q::evaluate(100.,&[step(caps)]).unwrap();
            let caps=q::FACES.into_iter().map(|f|cap(f,depth,scale,roll)).collect();
            match q::evaluate(100.,&[step(caps),smooth(level,1.,0.)]){
                Ok(result)=>{assert_eq!(result.mesh.1.len(),prior.mesh.1.len()*4usize.pow(level as u32));admitted+=1;}
                Err(e)=>{eprintln!("Native extreme refusal depth={depth} scale={scale} roll={roll} level={level}: {e}");refused+=1;}
            }
        }
    }
    assert_eq!(admitted+refused,15);
    eprintln!("Native extreme end-to-end admission {admitted}, refused {refused}");
}

#[test]
#[ignore="exclusive native GPU qualification"]
fn actual_recovery_graph_before_after_render(){
    let Some(path)=std::env::var_os("SMOOTH_CAP_RECOVERY") else{panic!("Recovery copy required")};
    let d=af::storage::open(std::path::Path::new(&path)).unwrap();
    let original=d.serialize().unwrap();let book=wf::read(&d).unwrap();
    let(w,smooth)=book.workflows.iter().find_map(|w|w.nodes.iter().find(|n|n.kind=="smooth_subdivision"&&n.inputs[0].is_some()).map(|n|(w,n))).unwrap();
    let extrude=smooth.inputs[0].as_ref().unwrap().node.clone();
    let render_node=|node:&str|{
        let mut w=w.clone();let sink=wf::new_node(&w,"geometry_output");let out=sink.id.clone();w.nodes.push(sink);
        wf::connect_in_document(&d,&mut w,&out,0,Some(wf::Link{node:node.into(),port:"Geometry".into()})).unwrap();
        let(mut preview,comp)=wf::build_preview(&d,&w,&out).unwrap();
        assert_eq!(preview.composition().id,comp);
        let c=preview.composition_mut();c.width=320;c.height=240;
        let l=c.layers.iter_mut().find(|l|l.scene_3d&&l.object_transform.is_some()).unwrap();
        l.object_transform.as_mut().unwrap().position=[160.,120.,0.];l.object_transform.as_mut().unwrap().scale=[0.36;3];l.object_transform.as_mut().unwrap().rotation=[22.,35.,0.];
        // Motion from recovered graph remains authored in source; fixed native
        // frame and matching inspection transform isolate actual geometry.
        af::render::at_time_gpu_cancelable(&preview,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap()
    };
    let a=render_node(&extrude);let b=render_node(&smooth.id);
    let changed=a.pixels.iter().zip(&b.pixels).filter(|(x,y)|x!=y).count();assert!(changed>0);
    assert_eq!(d.serialize().unwrap(),original);
    if let Some(dir)=std::env::var_os("SMOOTH_CAP_GPU_PROOF"){let dir=std::path::PathBuf::from(dir);for(name,frame)in[("recovered-extrude",&a),("recovered-smooth",&b)]{std::fs::write(dir.join(format!("{name}.png")),af::render::png_bytes(frame).unwrap()).unwrap();}}
    eprintln!("Recovered user real graph native render changed {changed} pixels without touching original source");
}
