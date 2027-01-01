use aetherflow_headless::{deformation::{self,Anchor,Kind,Source,Stack,Step},document::{Document,Time},
    editor,geometry::{self,Geometry},primitives,render,workflows as wf,modeling_nodes::Settings,lighting,session::{Command,Session}};
use std::collections::BTreeMap;
fn time()->Time{Time::new(0,1).unwrap()}
fn fixture_kind(kind:&str)->(Document,String,String){
    let mut d=editor::blank();let c=d.composition_mut();c.width=480;c.height=360;c.layers.clear();c.layer_order.clear();
    let (mut d,layer)=primitives::add(&d,kind).unwrap();
    let id=d.composition().layers.iter().find(|l|l.id==layer).unwrap().source.clone().unwrap();
    d.composition_mut().layers.iter_mut().find(|l|l.id==layer).unwrap().visible=false;(d,id,layer)
}
fn fixture()->(Document,String,String){fixture_kind("cylinder")}
fn bend()->Step{
    let mut s=Step::new(Kind::Bend);s.id="bend-upper-pole".into();s.input_scale=[0.15,1.25,0.15];s.lower=0.;s.upper=110.;s.angle=90.;s.subdivisions=2;s
}
fn stack(id:&str,s:Step)->Stack{Stack{source:Source::Native{source:id.into()},steps:vec![s]}}
fn manifold(g:&geometry::Evaluated){let mut e=BTreeMap::new();for f in &g.mesh.1{for i in 0..3{let a=f[i];let b=f[(i+1)%3];*e.entry((a.min(b),a.max(b))).or_insert(0)+=1;}}assert!(e.values().all(|v|*v==2),"welded closed topology");}
#[test]
fn twist_bend_welded_lower_upper_ranges_normals_cache_reopen(){
    let (d,id,_)=fixture();let original=d.assets.clone();
    let base=primitives::source_geometry(d.assets.iter().find(|a|a.id==id).unwrap()).unwrap();
    for kind in [Kind::Bend,Kind::Twist]{for anchor in [Anchor::Lower,Anchor::Upper]{
        let mut s=bend();s.kind=kind;s.anchor=anchor;let g=Geometry::Deform(stack(&id,s.clone()));
        let a=geometry::evaluate(&d,&g,time()).unwrap();let b=geometry::evaluate(&d,&g,time()).unwrap();assert!(std::sync::Arc::ptr_eq(&a,&b));
        assert!(a.mesh.1.len()>base.1.len());manifold(&a);assert_eq!(a.uvs.len(),a.mesh.1.len());assert_eq!(a.normals.len(),a.mesh.1.len());
        let anchored=|v:&[f32;3]|if anchor==Anchor::Lower{v[1]<0.}else{v[1]>0.};
        for (i,v) in base.0.iter().enumerate().filter(|(_,v)|anchored(v)){
            for axis in 0..3{assert!((a.mesh.0[i][axis]as f64-v[axis]as f64*102.4*s.input_scale[axis]).abs()<2e-5);}
        }
        assert!(a.mesh.0.iter().all(|v|v.iter().all(|x|x.is_finite())));
        assert!(a.normals.iter().flatten().all(|n|(n.iter().map(|v|v*v).sum::<f64>()-1.).abs()<1e-9));
        let (built,object)=geometry::add_recipe(&d,g).unwrap();let reopened=Document::parse(&built.serialize().unwrap()).unwrap();
        let source=reopened.composition().layers.iter().find(|l|l.id==object).unwrap().source.as_ref().unwrap();
        assert_eq!(a.mesh,primitives::source_geometry_at(&reopened,reopened.assets.iter().find(|a|a.id==*source).unwrap(),time()).unwrap());
        let mut bad=reopened.clone();bad.required_features.retain(|f|f!=deformation::FEATURE);assert!(bad.validate().is_err());
    }}
    assert_eq!(d.assets,original);
    let mut zero=bend();zero.angle=0.;let a=deformation::evaluate(&d,&stack(&id,zero.clone()),time()).unwrap();
    zero.position=[17.,-48.,12.];zero.rotation=[29.,74.,-26.];
    let b=deformation::evaluate(&d,&stack(&id,zero),time()).unwrap();
    assert_eq!(a.mesh,b.mesh,"zero-angle locator position/rotation cannot perturb geometry");
    assert_eq!(a.normals,b.normals);assert_eq!(a.uvs,b.uvs);

    let mut bad=bend();bad.input_scale=[3.,1.,1.];assert!(deformation::evaluate(&d,&stack(&id,bad),time()).is_err(),"folded Jacobian rejected");
    let mut bad=bend();bad.subdivisions=0;bad.angle=180.;assert!(deformation::evaluate(&d,&stack(&id,bad),time()).is_err(),"coarse/high-angle refusal");
}
#[test]
fn typed_graph_twist_bend_source_and_editable_stack(){
    let (d,id,_)=fixture();let mut w=wf::new_workflow("twist-bend","Twist and Bend");
    let mut n=wf::new_node(&w,"object");wf::bind(&d,&mut n,&id).unwrap();w.nodes.push(n);
    let mut twist=bend();twist.kind=Kind::Twist;twist.angle=35.;twist.subdivisions=1;
    for (kind,step) in [("twist_geometry",twist.clone()),("bend_geometry",{let mut s=bend();s.input_scale=[1.;3];s.angle=35.;s.subdivisions=1;s})]{
        let mut n=wf::new_node(&w,kind);n.inputs[0]=Some(wf::Link{node:w.nodes.last().unwrap().id.clone(),port:"Geometry".into()});
        n.modeling=Some(Settings::Deform{step});w.nodes.push(n);
    }
    let mut out=wf::new_node(&w,"geometry_output");out.inputs[0]=Some(wf::Link{node:w.nodes.last().unwrap().id.clone(),port:"Geometry".into()});
    let sink=out.id.clone();w.nodes.push(out);
    let (mut built,_)=wf::build(&d,&w,&sink).unwrap();
    let g=built.assets.iter().find_map(geometry::recipe).unwrap();let Geometry::Deform(stack)=g else{panic!()};
    assert_eq!(stack.steps.len(),2);assert_eq!(stack.steps[0].kind,Kind::Twist);assert_eq!(stack.steps[1].kind,Kind::Bend);
    let before=geometry::evaluate(&built,g,time()).unwrap();manifold(&before);
    let mut book=wf::read(&d).unwrap();book.workflows.push(w);wf::store(&mut built,&book).unwrap();
    assert_eq!(Document::parse(&built.serialize().unwrap()).unwrap(),built);
}
#[test]
#[ignore="native GPU raster/secondary actual deformation proof"]
fn native_twist_bend_geometry_render_and_undo(){
    let mut images=Vec::new();
    for (name,primitive,kind,angle) in [("straight-pole","cylinder",Kind::Bend,0.),("bent-pole","cylinder",Kind::Bend,90.),("straight-prism","cube",Kind::Twist,0.),("twisted-prism","cube",Kind::Twist,90.)]{
        let (d,id,_)=fixture_kind(primitive);
        let mut s=bend();s.kind=kind;s.angle=angle;
        let (mut scene,layer)=geometry::add_recipe(&d,Geometry::Deform(stack(&id,s))).unwrap();
        let l=scene.composition_mut().layers.iter_mut().find(|l|l.id==layer).unwrap();let t=l.object_transform.as_mut().unwrap();t.position=[200.,180.,0.];t.scale=[0.9;3];t.rotation=[10.,15.,0.];
        let light=lighting::light(&scene);lighting::set(&mut scene,&layer,lighting::Surface{model:lighting::Model::MetallicRoughness,color:[0.65,0.17,0.03],roughness:0.48,smooth:true,..Default::default()},light).unwrap();
        editor::feature(&mut scene,"render-engine-properties.v1");{let q=&mut scene.composition_mut().render_engine.final_render;q.geometry_ao=true;q.scene_reflections=true;}
        let capture=aetherflow_headless::profile_capture::begin();
        let frame=render::at_time_gpu_cancelable(&scene,time(),&||false).unwrap().readback_image().unwrap();let report=capture.finish_report();
        assert!(frame.pixels.iter().filter(|p|p[3]>0.5).count()>300);
        assert!(report.counters.iter().any(|c|c.label=="3D opaque shadow/AO faces"&&c.sum>0));
        assert!(report.counters.iter().any(|c|c.label=="3D reflection and refraction faces"&&c.sum>0));
        let reopened=Document::parse(&scene.serialize().unwrap()).unwrap();assert_eq!(render::at_time_gpu_cancelable(&reopened,time(),&||false).unwrap().readback_image().unwrap().pixels,frame.pixels);
        let mut session=Session::new(d.clone()).unwrap();let rev=session.apply(session.revision(),&[Command::ReplaceDocument{document:scene.clone()}]).unwrap();let rev=session.undo(rev).unwrap();assert_eq!(session.snapshot().document,d);session.redo(rev).unwrap();assert_eq!(session.snapshot().document,scene);
        if let Some(dir)=std::env::var_os("AF_DEFORMATION_PROOFS"){let dir=std::path::PathBuf::from(dir);std::fs::create_dir_all(&dir).unwrap();std::fs::write(dir.join(format!("{name}.png")),render::png_bytes(&frame).unwrap()).unwrap();std::fs::write(dir.join(format!("{name}.afp")),scene.serialize().unwrap()).unwrap();}
        images.push(frame.pixels);
    }
    assert!(images[0].iter().zip(&images[1]).filter(|(a,b)|a[3]!=b[3]).count()>100);
    assert!(images[2].iter().zip(&images[3]).filter(|(a,b)|a[3]!=b[3]).count()>100);
}
