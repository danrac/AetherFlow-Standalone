use aetherflow_headless::{
    curve3d::{self as cv, CurvePreset}, document::{Document, Time}, editor,
    geometry::{self, Geometry, Evaluated}, modeling_nodes, session::{Command,Session},
    storage, workflows as wf,
};
fn t(n:i64)->Time{Time::new(n,1).unwrap()}
fn fixture()->(Document,String,String){
    let (mut d,layer)=cv::create_preset(&editor::blank(),CurvePreset::Circle).unwrap();
    let source=d.composition().layers.iter().find(|l|l.id==layer).unwrap().source.clone().unwrap();
    let mut c=CurvePreset::Circle.curve();
    // Deliberately off-center, asymmetric closed cubic; no recentering.
    for k in &mut c.knots{k.anchor[0]+=37.;k.anchor[1]-=23.;}
    c.knots[0].anchor[0]+=8.;
    cv::store(&mut d,&source,c).unwrap();d.validate().unwrap();
    (d,source,layer)
}
fn graph(doc:&Document,source:&str,kind:&str)->(wf::Workflow,String,String){
    let mut w=wf::new_workflow("native-live-profile","Native live Curve3D Profile");
    w.width=doc.composition().width;w.height=doc.composition().height;
    let mut guide=wf::new_node(&w,"curve_guide");wf::bind(doc,&mut guide,source).unwrap();
    let id=guide.id.clone();assert_eq!(wf::outputs(&guide),vec!["Curve3D","Profile"]);w.nodes.push(guide);
    let op=wf::new_node(&w,kind);let opid=op.id.clone();w.nodes.push(op);
    let sink=wf::new_node(&w,"geometry_output");let out=sink.id.clone();w.nodes.push(sink);
    wf::connect_in_document(doc,&mut w,&opid,0,Some(wf::Link{node:id,port:"Profile".into()})).unwrap();
    wf::connect_in_document(doc,&mut w,&out,0,Some(wf::Link{node:opid.clone(),port:"Geometry".into()})).unwrap();
    (w,out,opid)
}
fn native_recipe(doc:&Document)->Geometry{
    let layer=doc.composition().layers.iter().find(|l|l.scene_3d&&l.source.as_ref().is_some_and(|id|doc.assets.iter().any(|a|&a.id==id&&geometry::recipe(a).is_some()))).unwrap();
    geometry::recipe(doc.assets.iter().find(|a|Some(&a.id)==layer.source.as_ref()).unwrap()).unwrap().clone()
}
fn volume(e:&Evaluated)->f64{
    let (v,f)=e.mesh.as_ref();let mut edges=std::collections::BTreeMap::new();let mut volume=0.;
    for &[a,b,c] in f{
        for(u,v)in[(a,b),(b,c),(c,a)]{edges.entry((u.min(v),u.max(v))).or_insert([0,0])[usize::from(u<v)]+=1;}
        let [[x,y,z],[a,b,c],[u,v,w]]=[a,b,c].map(|i|v[i].map(f64::from));
        volume+=(x*(b*w-c*v)-y*(a*w-c*u)+z*(a*v-b*u))/6.;
    }
    assert!(edges.values().all(|e|*e==[1,1]),"actual closed manifold mesh");
    assert!(e.uvs.iter().all(Option::is_some));assert!(volume>0.);volume
}
#[test]
fn actual_curve_link_extrude_and_bevel_source_edits_undo_reopen(){
    for kind in ["profile_extrude","bevel_profile"]{
        let (d,source,guide_layer)=fixture();let curve=cv::items(&d).unwrap().remove(&source).unwrap();
        let (w,out,_)=graph(&d,&source,kind);
        assert!(modeling_nodes::object_geometry_readiness(&d,&w,&out).is_err());
        let (built,_)=wf::build(&d,&w,&out).unwrap();
        assert!(built.required_features.iter().any(|f|f==cv::PROFILE_FEATURE));
        // The authored source remains a native curve, never an extra Shape.
        assert_eq!(built.assets.iter().filter(|a|a.kind=="shape").count(),d.assets.iter().filter(|a|a.kind=="shape").count());
        assert_eq!(cv::items(&built).unwrap().get(&source).unwrap(),&curve);
        assert!(built.compositions.iter().flat_map(|c|&c.layers).any(|l|l.id==guide_layer&&l.source.as_deref()==Some(&source)));
        let g=native_recipe(&built);
        match &g{Geometry::Shape(p)=>assert_eq!(p.shape,source),Geometry::Solid(s)=>assert_eq!(s.shape,source),_=>panic!("Expected native Profile recipe")}
        let a=geometry::evaluate(&built,&g,t(0)).unwrap();let v=volume(&a);
        assert_eq!(a.center,[0.,0.]);
        let bounds=|e:&Evaluated,axis:usize|{e.mesh.0.iter().map(|p|p[axis]).fold((f32::INFINITY,f32::NEG_INFINITY),|(a,b),v|(a.min(v),b.max(v)))};
        let (x0,x1)=bounds(&a,0);let (y0,y1)=bounds(&a,1);
        assert!(x0< -120.&&x1>200.,"curve origin not recentered: {x0},{x1}");
        assert!(y0< -130.&&y1>180.,"native Y-up origin: {y0},{y1}");
        let repeat=geometry::evaluate(&built,&g,t(0)).unwrap();assert!(std::sync::Arc::ptr_eq(&a,&repeat));
        let mut changed=curve.clone();changed.knots[0].anchor[0]+=15.;changed.knots[0].outgoing[1]+=5.;
        let y=changed.knots[1].anchor[1];changed.knots[1].edit(1,y,t(0),true).unwrap();
        changed.knots[1].edit(1,y+10.,t(1),true).unwrap();
        let mut edited=built.clone();cv::store(&mut edited,&source,changed.clone()).unwrap();
        let mut session=Session::new(built.clone()).unwrap();let rev=session.revision();
        session.apply(rev,&[Command::ReplaceDocument{document:edited}]).unwrap();
        let now=session.document();assert_eq!(native_recipe(now),g);
        let b=geometry::evaluate(now,&g,t(0)).unwrap();let vb=volume(&b);
        assert_ne!(v,vb);assert_ne!(a.mesh.0,b.mesh.0);
        let later=geometry::evaluate(now,&g,t(1)).unwrap();assert_ne!(later.mesh.0,b.mesh.0);volume(&later);
        let repeat=geometry::evaluate(now,&g,t(1)).unwrap();assert_eq!(repeat.mesh.0,later.mesh.0);
        let reopened=storage::parse_project(&now.serialize().unwrap()).unwrap();
        assert_eq!(wf::read(&reopened).unwrap().workflows[0],w);
        assert_eq!(cv::items(&reopened).unwrap().get(&source).unwrap(),&changed);
        let r=geometry::evaluate(&reopened,&native_recipe(&reopened),t(1)).unwrap();assert_eq!(r.mesh.0,later.mesh.0);assert_eq!(r.mesh.1,later.mesh.1);
        session.undo(session.revision()).unwrap();assert_eq!(session.document(),&built);
        let undo=geometry::evaluate(session.document(),&g,t(0)).unwrap();assert_eq!(undo.mesh.0,a.mesh.0);assert_eq!(undo.mesh.1,a.mesh.1);
        session.redo(session.revision()).unwrap();assert_eq!(native_recipe(session.document()),g);
    }
}
#[test]
fn open_spatial_and_crossed_contours_refuse_without_losing_wire(){
    let (mut d,source,_)=fixture();let c=cv::items(&d).unwrap().remove(&source).unwrap();
    let (w,out,_)=graph(&d,&source,"profile_extrude");
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
    for invalid in 0..4{
        let mut bad=c.clone();match invalid{
            0=>bad.closed=false,
            1=>bad.knots[0].incoming[2]=12.,
            2=>{bad.knots[0].edit(2,0.,t(0),true).unwrap();bad.knots[0].edit(2,12.,t(1),true).unwrap();},
            _=>{bad.knots.swap(1,2);for k in &mut bad.knots{k.incoming=[0.;3];k.outgoing=[0.;3];}},
        }
        let mut changed=d.clone();cv::store(&mut changed,&source,bad.clone()).unwrap();
        assert!(cv::profile_at(&changed,&source,t(0)).is_err());
        assert!(wf::build(&changed,&w,&out).is_err());
        // Existing graph remains authored and persists, even if unready.
        let reopened=storage::parse_project(&changed.serialize().unwrap()).unwrap();
        assert_eq!(wf::read(&reopened).unwrap().workflows[0],w);
        let mut unconnected=w.clone();let target=unconnected.nodes.iter().find(|n|n.kind=="profile_extrude").unwrap().id.clone();
        let link=unconnected.nodes.iter().find(|n|n.id==target).unwrap().inputs[0].clone();
        wf::connect_in_document(&changed,&mut unconnected,&target,0,None).unwrap();
        assert!(wf::connect_in_document(&changed,&mut unconnected,&target,0,link).is_err());
    }
    let (built,_)=wf::build(&d,&w,&out).unwrap();
    let mut changed=built.clone();let mut bad=c;bad.closed=false;cv::store(&mut changed,&source,bad).unwrap();
    let mut s=Session::new(built.clone()).unwrap();let rev=s.revision();
    // A materialized output may not be silently destroyed by invalidating its source.
    assert!(s.apply(rev,&[Command::ReplaceDocument{document:changed}]).is_err());assert_eq!(s.document(),&built);
}

fn disk_area(e:&Evaluated)->f64{
    let (v,f)=e.mesh.as_ref();
    assert!(v.iter().all(|p|p[2]==0.),"no fake extrusion depth");
    assert_eq!(f.len(),v.len()-2);
    let mut area=0.;
    let mut edges=std::collections::BTreeMap::new();
    for (i,&[a,b,c]) in f.iter().enumerate(){
        for(u,v)in[(a,b),(b,c),(c,a)]{edges.entry((u.min(v),u.max(v))).or_insert([0,0])[usize::from(u<v)]+=1;}
        let [[x,y,_],[a,b,_],[u,v,_]]=[a,b,c].map(|i|v[i].map(f64::from));
        let triangle=((a-x)*(v-y)-(b-y)*(u-x))*0.5;
        assert!(triangle>0.);
        area+=triangle;
        assert_eq!(e.regions[i],aetherflow_headless::procedural_geometry::Region::Front);
        assert!(e.normals[i].iter().all(|n|n[0].abs()<1e-12&&n[1].abs()<1e-12&&(n[2]-1.).abs()<1e-12));
        assert!(e.uvs[i].unwrap().iter().flatten().all(|v|(0. ..=1.).contains(v)));
    }
    assert_eq!(v.len() as isize-edges.len()as isize+f.len()as isize,1);
    assert_eq!(edges.values().filter(|n|n[0]+n[1]==1).count(),v.len());
    assert!(edges.values().all(|n|matches!(*n,[1,0]|[0,1]|[1,1])));
    area
}
#[test]
fn actual_fill_is_zero_depth_native_disk_live_guide_source(){
    let (d,source,guide)=fixture();
    let (w,out,_)=graph(&d,&source,"fill_profile");
    let (mut built,_)=wf::build(&d,&w,&out).unwrap();
    assert!(built.required_features.iter().any(|f|f==aetherflow_headless::profile_solid::FILL_FEATURE));
    assert!(built.required_features.iter().any(|f|f==cv::PROFILE_FEATURE));
    let g=native_recipe(&built);
    assert!(matches!(&g,Geometry::Solid(s) if s.shape==source&&matches!(s.form,aetherflow_headless::profile_solid::Form::Fill)));
    let a=geometry::evaluate(&built,&g,t(0)).unwrap();
    let area=disk_area(&a);assert!(area>70_000.&&area<90_000.);
    let layer=built.composition().layers.iter().find(|l|l.scene_3d&&l.id!=guide&&l.source.as_ref().is_some_and(|id|built.assets.iter().any(|a|&a.id==id&&a.kind=="mesh"))).unwrap();
    // The actual scene source resolver reads the generated native vertices.
    // Selection geometry uses a bounding cage, not one handle per triangle.
    let item=built.assets.iter().find(|a|Some(&a.id)==layer.source.as_ref()).unwrap();
    let native=aetherflow_headless::primitives::source_geometry_at(&built,item,t(0)).unwrap();
    assert_eq!(native,a.mesh);
    let (vertices,edges,_)=aetherflow_headless::scene3d::selection_geometry(&built,layer,t(0)).unwrap();
    assert!(!vertices.is_empty()&&!edges.is_empty());
    let mut c=cv::items(&built).unwrap().remove(&source).unwrap();
    c.knots[0].anchor[0]+=20.;c.knots[0].outgoing[1]+=10.;
    cv::store(&mut built,&source,c).unwrap();
    let b=geometry::evaluate(&built,&g,t(0)).unwrap();assert_ne!(disk_area(&b),area);assert_ne!(a.mesh.0,b.mesh.0);
    let reopened=storage::parse_project(&built.serialize().unwrap()).unwrap();
    assert_eq!(geometry::evaluate(&reopened,&native_recipe(&reopened),t(0)).unwrap().mesh,b.mesh);
    // Single simple concave contour is genuinely triangulated; Fill does
    // not borrow the stricter convex Bevel shape rule.
    let mut c=cv::items(&built).unwrap().remove(&source).unwrap();
    c.knots=vec![[0.,0.,0.],[100.,0.,0.],[50.,40.,0.],[100.,100.,0.],[0.,100.,0.]]
        .into_iter().enumerate().map(|(i,p)|cv::Knot::new((i+1)as u32,p)).collect();
    cv::store(&mut built,&source,c).unwrap();
    let c=geometry::evaluate(&built,&g,t(0)).unwrap();assert!((disk_area(&c)-7500.).abs()<1e-4);
}

#[test]
#[ignore="Native GPU visual gate requires exclusive hardware lease"]
fn actual_fill_native_gpu_visible_and_live_guide_changes_frame(){
    let (d,source,_)=fixture();
    let (w,out,_)=graph(&d,&source,"fill_profile");
    let (mut built,_)=wf::build(&d,&w,&out).unwrap();
    let image=|d:&Document|aetherflow_headless::render::at_time_gpu_cancelable(d,t(0),&||false).unwrap().readback_image().unwrap();
    let a=image(&built);
    assert!(a.pixels.iter().filter(|p|p[3]>0.5).count()>1000);
    let mut c=cv::items(&built).unwrap().remove(&source).unwrap();c.knots[0].anchor[0]+=42.;
    cv::store(&mut built,&source,c).unwrap();
    let b=image(&built);
    assert_ne!(a.pixels,b.pixels);
    if let Ok(path)=std::env::var("AF_FILL_GPU_PROOF"){
        std::fs::write(path,aetherflow_headless::render::png_bytes(&b).unwrap()).unwrap();
    }
}
