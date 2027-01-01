use aetherflow_headless as af;
use af::{document::{Document,Time},editor,geometry::{self,Geometry},modeling_nodes::{self as m,Settings},primitives,stone_modifiers::{self as st,Source,Stack,Step},workflows as wf};
fn t()->Time{Time::new(0,1).unwrap()}
fn step(width:f64,segments:u8,bypass:bool)->Step{Step::EdgeBevel{id:"edge".into(),width,segments,profile:None,bypass}}
fn recipe(base:&str,width:f64,segments:u8)->Geometry{Geometry::StoneModifiers(Stack{source:Source::Cube{source:base.into()},steps:vec![step(width,segments,false)]})}
fn length(p:[f64;3])->f64{p.iter().map(|x|x*x).sum::<f64>().sqrt()}
fn dot(a:[f64;3],b:[f64;3])->f64{a.into_iter().zip(b).map(|(a,b)|a*b).sum()}
fn sub(a:[f64;3],b:[f64;3])->[f64;3]{std::array::from_fn(|i|a[i]-b[i])}
fn cross(a:[f64;3],b:[f64;3])->[f64;3]{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
#[test]
fn exact_radius_welded_corner_and_edge_resolution_with_legacy_shape(){
    let(d,l)=af::starter::default_cube().unwrap();let base=d.composition().layers.iter().find(|x|x.id==l).unwrap().source.as_deref().unwrap();
    let raw=geometry::evaluate(&d,&recipe(base,8.,1),t()).unwrap();assert_eq!(raw.mesh.1.len(),96);
    let encoded=serde_json::to_string(&step(8.,1,false)).unwrap();assert!(!encoded.contains("segments"));
    let old:Step=serde_json::from_str(r#"{"kind":"edgeBevel","id":"edge","width":8}"#).unwrap();assert_eq!(old,step(8.,1,false));
    for n in [2u8,3,6,12]{
        let g=geometry::evaluate(&d,&recipe(base,8.,n),t()).unwrap();let(nv,nf)=(g.mesh.0.len(),g.mesh.1.len());
        assert_eq!(nv,8*usize::from(n+1)*usize::from(n+2)/2);assert_eq!(nf,12+24*usize::from(n)+8*usize::from(n).pow(2));
        let half=[102.4;3];let radius=8.;let mut edges=std::collections::BTreeMap::<(usize,usize),(u32,i32)>::new();
        for(i,f)in g.mesh.1.iter().enumerate(){
            let [a,b,c]=f.map(|i|g.mesh.0[i].map(f64::from));let face_n=cross(sub(b,a),sub(c,a));assert!(length(face_n)>1e-6);
            for (&j,normal) in f.iter().zip(g.normals[i]){
                assert!((length(normal)-1.).abs()<1e-10);assert!(dot(face_n,normal)>0.);
                let p=g.mesh.0[j].map(f64::from);let q=std::array::from_fn(|k|(p[k].abs()-(half[k]-radius)).max(0.));
                assert!((length(q)-radius).abs()<1e-5,"p={p:?}, q={q:?}");assert!(p.iter().all(|v|v.abs()<=102.40001));
            }
            assert!(g.uvs[i].unwrap().iter().flatten().all(|x|x.is_finite()));
            for(a,b)in[(f[0],f[1]),(f[1],f[2]),(f[2],f[0])]{let e=edges.entry((a.min(b),a.max(b))).or_default();e.0+=1;e.1+=if a<b{1}else{-1};}
        }
        assert!(edges.values().all(|&(n,s)|n==2&&s==0));
        assert_eq!(nv as i64-edges.len() as i64+nf as i64,2);
        assert_eq!(g.mesh,geometry::evaluate(&d,&recipe(base,8.,n),t()).unwrap().mesh);
    }
    assert!(geometry::evaluate(&d,&recipe(base,101.,12),t()).is_err());
    assert!(geometry::evaluate(&d,&recipe(base,4.,13),t()).is_err());
    let stack=Stack{source:Source::Cube{source:base.into()},steps:vec![Step::chip(),step(8.,4,false)]};assert!(stack.validate().is_err());
    let (small,mut graph,_,out,_)=build_graph(false);
    graph.nodes.iter_mut().find(|n|n.primitive_source.is_some()).unwrap().primitive_source.as_mut().unwrap().dimensions=[8.,9.,10.];
    let e=wf::build_preview(&small,&graph,&out).unwrap_err();assert!(e.contains("consume a cube face"),"{e}");

    assert_eq!(geometry::evaluate(&d,&recipe(base,8.,1),t()).unwrap().mesh,raw.mesh);
}
fn build_graph(object:bool)->(Document,wf::Workflow,String,String,Option<String>){
    let(mut d,layer)=af::starter::default_cube().unwrap();let c=d.composition().id.clone();let mut w=wf::new_workflow("bevel-native","Edge bevel proof");
    let mut src=wf::new_node(&w,if object{"object_layer"}else{"primitive_source"});
    if object{wf::bind(&d,&mut src,&c).unwrap();wf::bind_object_layer(&d,&mut src,Some(&layer)).unwrap();}
    else{src.primitive_source.as_mut().unwrap().dimensions=[170.,220.,280.];}
    let input=src.id.clone();w.nodes.push(src);
    let mut b=wf::new_node(&w,"edge_bevel");let bevel=b.id.clone();b.modeling=Some(Settings::StoneModifier{step:step(8.,3,false)});w.nodes.push(b);
    let sink=wf::new_node(&w,"geometry_output");let out=sink.id.clone();w.nodes.push(sink);
    wf::connect_in_document(&d,&mut w,&bevel,0,Some(wf::Link{node:input,port:"Geometry".into()})).unwrap();
    wf::connect_in_document(&d,&mut w,&out,0,Some(wf::Link{node:bevel.clone(),port:"Geometry".into()})).unwrap();
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();(d,w,bevel,out,object.then_some(layer))
}
fn mesh_for(d:&Document,c:&str,l:&str)->std::sync::Arc<af::media::MeshGeometry>{
    let layer=d.compositions.iter().find(|x|x.id==c).unwrap().layers.iter().find(|x|x.id==l).unwrap();
    let asset=d.assets.iter().find(|a|Some(&a.id)==layer.source.as_ref()).unwrap();
    primitives::source_geometry_at(d,asset,t()).unwrap()
}
#[test]
fn actual_preview_live_output_and_existing_object_graph_update_undo_reopen(){
    for object in [false,true]{
        let(d,mut w,b,out,layer)=build_graph(object);assert!(d.required_features.iter().any(|f|f==st::SEGMENTED_BEVEL_FEATURE));
        let before=d.clone();let (preview,c)=wf::build_preview(&d,&w,&out).unwrap();
        let pl=preview.compositions.iter().find(|x|x.id==c).unwrap().layers.iter().find(|x|x.scene_3d&&x.source.is_some()).unwrap();
        assert_eq!(mesh_for(&preview,&c,&pl.id).1.len(),156);
        let (live,c,l)=if let Some(l)=layer{(m::apply_object_layer_geometry(&d,&w.id,&out).unwrap(),d.composition().id.clone(),l)}
        else{let(live,_)=af::live_geometry_output::create(&d,&w.id,&out).unwrap();let o=af::live_geometry_output::owner(&live,&w.id,&out).unwrap();(live,o.composition,o.layer)};
        let old=mesh_for(&live,&c,&l);assert_eq!(old.1.len(),156);
        if !object{for (axis,expected) in [170.,220.,280.].into_iter().enumerate(){
            let lo=old.0.iter().map(|p|f64::from(p[axis])).fold(f64::INFINITY,f64::min);
            let hi=old.0.iter().map(|p|f64::from(p[axis])).fold(f64::NEG_INFINITY,f64::max);
            assert!((hi-lo-expected).abs()<1e-4,"dimension {axis}: {}",hi-lo);
        }}
        let mut changed=live.clone();let n=w.nodes.iter_mut().find(|n|n.id==b).unwrap();n.modeling=Some(Settings::StoneModifier{step:step(12.,6,false)});
        wf::store(&mut changed,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();changed.validate().unwrap();
        let new=mesh_for(&changed,&c,&l);assert_eq!(new.1.len(),444);assert_ne!(old,new);
        assert_eq!(Document::parse(&changed.serialize().unwrap()).unwrap(),changed);
        let mut s=af::session::Session::new(live.clone()).unwrap();s.apply(s.revision(),&[af::session::Command::ReplaceDocument{document:changed.clone()}]).unwrap();s.undo(s.revision()).unwrap();assert_eq!(s.document(),&live);s.redo(s.revision()).unwrap();assert_eq!(s.document(),&changed);
        assert_eq!(d,before);
        let mut stripped=changed.clone();stripped.required_features.retain(|f|f!=st::SEGMENTED_BEVEL_FEATURE);assert!(stripped.validate().is_err());
    }
}
#[test]
#[ignore="Native GPU lease only"]
fn actual_gpu_segmented_vs_legacy_and_muted_restore_pixels(){
    let(mut d,mut w,b,out,_)=build_graph(false);
    w.nodes.iter_mut().find(|n|n.id==b).unwrap().modeling=Some(Settings::StoneModifier{step:step(24.,8,false)});
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
    let(d,_)=af::live_geometry_output::create(&d,&w.id,&out).unwrap();let mut d=d;
    d.composition_mut().width=320;d.composition_mut().height=240; // native camera defaults; actual authored output remains
    // Hide only unrelated starter mesh; source is graph-owned. Fit the
    // generated result using native composition viewer transform.
    let owner=af::live_geometry_output::owner(&d,&w.id,&out).unwrap();
    for l in &mut d.composition_mut().layers{if l.id!=owner.layer{l.visible=false;}}
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner.layer).unwrap();l.object_transform.as_mut().unwrap().position=[160.,120.,0.];l.object_transform.as_mut().unwrap().rotation=[20.,25.,10.];
    let render=|d:&Document|af::render::at_time_gpu_cancelable(d,t(),&||false).unwrap().readback_image().unwrap();
    let rounded=render(&d);assert!(rounded.pixels.iter().any(|p|p[3]>0.5));
    w.nodes.iter_mut().find(|n|n.id==b).unwrap().modeling=Some(Settings::StoneModifier{step:step(24.,1,false)});
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let legacy=render(&d);assert_ne!(rounded.pixels,legacy.pixels);
    w.nodes.iter_mut().find(|n|n.id==b).unwrap().modeling=Some(Settings::StoneModifier{step:step(24.,8,false)});
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w]}).unwrap();assert_eq!(render(&d).pixels,rounded.pixels);
    if let Some(dir)=std::env::var_os("AFS_BEVEL_PROOF_DIR"){
        let dir=std::path::PathBuf::from(dir);std::fs::create_dir_all(&dir).unwrap();
        for(name,image)in[("one-segment",&legacy),("eight-segment",&rounded)]{
            let png=af::export::image_bytes(image,af::export::ImageFormat::Png8,None).unwrap();std::fs::write(dir.join(format!("{name}.png")),png).unwrap();
        }
        std::fs::write(dir.join("segmented-cube.afp"),d.serialize().unwrap()).unwrap();
    }
}
