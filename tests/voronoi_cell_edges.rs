use aetherflow_headless as af;
use af::{document::{Effect,Time},render::{Image,ImageRole},gpu_effects};
use std::{collections::{BTreeMap,BTreeSet},path::Path};
const ID:&str="com.aetherflow.builtin.voronoi-noise";
fn run(root:&Path,mode:Option<f64>,scale:f64,jitter:f64,seed:f64,width:f64,feather:f64,warp:f64)->Image{
 af::plugin_api::configure_external_effects(root,BTreeSet::from([ID.to_owned()])).unwrap();
 let mut params:BTreeMap<String,f64>=BTreeMap::from([("scale".into(),scale),("speed".into(),0.),("jitter".into(),jitter),("seed".into(),seed)]);if let Some(m)=mode{params.extend([("mode".into(),m),("edge_width".into(),width),("edge_feather".into(),feather),("edge_warp".into(),warp)])}
 let e:Effect=serde_json::from_value(serde_json::json!({"kind":ID,"enabled":true,"amount":1.,"params":params})).unwrap();let mut img=Image{role:ImageRole::Color,width:192,height:128,time:Time::new(0,1).unwrap(),pixels:vec![[0.2,0.25,0.3,1.];192*128]};let report=gpu_effects::apply_effect(&mut img,&e,false,32,&||false).unwrap();assert_eq!(report.effect_passes,1);assert!(report.completion_waited);println!("mode {mode:?}: routes {:?}, {} GPU passes, {} bytes read back",report.routes,report.effect_passes,report.readback_bytes);assert!(img.pixels.iter().all(|q|q[3]==1.&&q[..3].iter().all(|v|v.is_finite()&&*v>=0.&&*v<=1.)));img
}

#[test]
#[ignore = "requires a real native GPU; explicitly invoked for qualification"]
fn native_voronoi_edge_distance_legacy_oracle_and_controls(){
let root=Path::new(env!("CARGO_MANIFEST_DIR"));let old=root.join("tests/fixtures/voronoi_pre_edge");let isolated=std::env::temp_dir().join(format!("afs-voronoi-cell-edge-{}",std::process::id()));let package=isolated.join("external-builtin-voronoi");std::fs::create_dir_all(&package).unwrap();for file in ["aetherflow-effect.json","voronoi.wgsl"]{std::fs::copy(root.join("examples/plugins/external-builtin-voronoi").join(file),package.join(file)).unwrap();}let old=old.as_path();let new=isolated.as_path();let base=run(old,None,24.,0.84,123.,1.,2.,0.);let legacy=run(new,Some(0.),24.,0.84,123.,1.,2.,0.);assert_eq!(base.pixels,legacy.pixels,"mode0 preserves actual legacy exact pixel values");println!("Mode 0 exact against original GPU effect (24,576 pixels)");
 let grid=run(new,Some(1.),32.,0.,12.,1.,2.,0.);let mut worst=0f32;for y in 0..128{for x in 0..192{let fx=(x%32) as f32;let fy=(y%32) as f32;let dist=fx.min(32.-fx).min(fy.min(32.-fy));let a=((dist-1.)/2.).clamp(0.,1.);let ex=a*a*(3.-2.*a);let s=grid.pixels[y*192+x][0];worst=worst.max((s-ex).abs());}}assert!(worst<=1e-5,"regular analytic cell-edge oracle {worst}");println!("Exact analytic regular-grid edge distance oracle max delta {worst}");
 let thin=run(new,Some(1.),46.,1.,4921.,0.8,2.2,10.);let wide=run(new,Some(1.),46.,1.,4921.,2.1,2.2,10.);let distinct=run(new,Some(1.),37.,0.95,6827.,1.2,1.8,14.);let straight=run(new,Some(1.),46.,1.,4921.,0.8,2.2,0.);assert_ne!(thin.pixels,straight.pixels);assert_ne!(thin.pixels,distinct.pixels);assert!(wide.pixels.iter().zip(&thin.pixels).all(|(w,t)|w[0]<=t[0]+0.00001));assert!(wide.pixels.iter().zip(&thin.pixels).filter(|(w,t)|w[0]+0.05<t[0]).count()>30);println!("Actual native GPU jittered edge mask, width/seed/warp independent, alpha exact.");std::fs::remove_dir_all(isolated).unwrap();}

#[test]
fn canonical_edge_mode_schema_validates_and_refuses_invalid_values(){
    let mut effect=af::effects::default_effect(ID);
    assert_eq!(effect.params.get("mode"),Some(&0.));
    for (name,value) in [("mode",1.),("edge_width",1.),("edge_feather",2.),("edge_warp",18.),("cell_bevel",4.),("cell_levels",5.),("edge_raggedness",4.)]{effect.params.insert(name.into(),value);}
    assert!(af::effects::valid(&effect));
    effect.params.insert("mode".into(),2.);assert!(af::effects::valid(&effect));
    for (name,value) in [("mode",0.5),("mode",3.),("cell_levels",2.5),("cell_levels",0.),("cell_levels",17.),("cell_bevel",0.),("cell_bevel",41.),("edge_raggedness",7.),("edge_raggedness",-0.1),("edge_width",0.),("edge_feather",f64::NAN),("edge_warp",100.)]{let mut invalid=effect.clone();invalid.params.insert(name.into(),value);assert!(!af::effects::valid(&invalid),"{name}");}
}

#[test]
#[ignore = "requires native GPU; verifies authored schema vs actual reduced preview"]
fn edge_mode_minimum_authored_controls_survive_quarter_preview() {
    use af::{document::Time,editor,node_graph::{self,Graph},effects,render};
    let root=Path::new(env!("CARGO_MANIFEST_DIR"));let isolated=std::env::temp_dir().join(format!("afs-voronoi-edge-preview-{}",std::process::id()));let package=isolated.join("external-builtin-voronoi");std::fs::create_dir_all(&package).unwrap();
    for file in ["aetherflow-effect.json","voronoi.wgsl"] {std::fs::copy(root.join("examples/plugins/external-builtin-voronoi").join(file),package.join(file)).unwrap();}
    af::plugin_api::configure_external_effects(&isolated,BTreeSet::from([ID.to_owned()])).unwrap();
    let mut doc=editor::blank();{
        let c=doc.composition_mut();c.width=17;c.height=11;let l=&mut c.layers[0];l.source=None;l.position=[0.,0.];l.size=[17.,11.];l.color_linear=[0.,0.,0.,1.];l.tracks.clear();
    }
    let mut graph=Graph::default();let mut source=node_graph::new_node(&graph,"source");source.layer=Some(doc.composition().layers[0].id.clone());let source_id=source.id.clone();graph.nodes.push(source);
    let mut n=node_graph::new_node(&graph,"effect");n.source=Some(source_id);let mut effect=effects::default_effect(ID);effect.amount=1.;
    for (k,v) in [("mode",1.),("scale",2.),("speed",0.),("jitter",0.),("edge_width",0.1),("edge_feather",0.1),("edge_warp",0.)]{effect.params.insert(k.into(),v);}
    assert!(effects::valid(&effect));let mut invalid=effect.clone();invalid.params.insert("scale".into(),1.);assert!(!effects::valid(&invalid));invalid=effect.clone();invalid.params.insert("__afs_voronoi_preview_scale".into(),0.25);assert!(!effects::valid(&invalid));
    n.effect=Some(effect);let id=n.id.clone();graph.nodes.push(n);let mut out=node_graph::new_node(&graph,"output");out.source=Some(id);graph.nodes.push(out);graph.enabled=true;node_graph::store(&mut doc,&graph);doc.validate().unwrap();let saved=doc.serialize().unwrap();
    let target=render::RenderTarget::for_composition(doc.composition(),4).unwrap();let s=target.pixel_control_scale();
    let image=render::at_time_gpu_preview_cancelable(&doc,Time::new(0,1).unwrap(),4,&||false).unwrap().readback_image().unwrap();
    assert_eq!((image.width,image.height),(5,3));
    for y in 0..3 {for x in 0..5 {let f=|v:f64|{let n=(v/(2.*s)).fract();n.min(1.-n)*2.*s};let d=f(x as f64).min(f(y as f64));let a=((d-0.1*s)/(0.1*s)).clamp(0.,1.);let expected=(a*a*(3.-2.*a)) as f32;let p=image.pixels[y*5+x];assert!((p[0]-expected).abs()<2e-5,"{x},{y}: {} != {expected}",p[0]);assert_eq!(p[3],1.);}}
    assert_eq!(doc.serialize().unwrap(),saved);std::fs::remove_dir_all(isolated).unwrap();
}

#[test]
#[ignore = "requires real native GPU; explicitly invoked for qualification"]
fn native_voronoi_cell_fill_plateaus_and_prior_edge_exact() {
 let root=Path::new(env!("CARGO_MANIFEST_DIR"));let prior=root.join("tests/fixtures/voronoi_review53_edges");let isolated=std::env::temp_dir().join(format!("afs-cell-fill-{}",std::process::id()));let package=isolated.join("external-builtin-voronoi");std::fs::create_dir_all(&package).unwrap();
 for file in ["aetherflow-effect.json","voronoi.wgsl"]{std::fs::copy(root.join("examples/plugins/external-builtin-voronoi").join(file),package.join(file)).unwrap();}
 let old=run(&prior,Some(1.),46.,1.,4921.,0.8,2.2,10.);let new=run(&isolated,Some(1.),46.,1.,4921.,0.8,2.2,10.);assert_eq!(old.pixels,new.pixels);
 fn fill(root:&Path,seed:f64)->Image{af::plugin_api::configure_external_effects(root,BTreeSet::from([ID.to_owned()])).unwrap();let e:Effect=serde_json::from_value(serde_json::json!({"kind":ID,"enabled":true,"amount":1.,"params":{"scale":32.,"speed":0.,"jitter":0.,"seed":seed,"mode":2.,"cell_levels":5.,"cell_bevel":4.}})).unwrap();let mut img=Image{role:ImageRole::Color,width:192,height:128,time:Time::new(0,1).unwrap(),pixels:vec![[0.;4];192*128]};for p in &mut img.pixels{p[3]=1.;}gpu_effects::apply_effect(&mut img,&e,false,32,&||false).unwrap();img}
 let a=fill(&isolated,23.);assert_eq!(a.pixels,fill(&isolated,23.).pixels);assert_ne!(a.pixels,fill(&isolated,27.).pixels);
 let mut levels=BTreeSet::new();for cy in 0..4 {for cx in 0..6 {let v=a.pixels[(cy*32+16)*192+cx*32+16][0];assert!((v*4.).fract().abs()<1e-6);levels.insert((v*4.)as u32);for y in 8..24 {for x in 8..24 {assert_eq!(a.pixels[(cy*32+y)*192+cx*32+x][0],v);}}}}
 assert!(levels.len()>=3);assert!(a.pixels.iter().all(|p|p[3]==1.&&p[0]>=0.&&p[0]<=1.));std::fs::remove_dir_all(isolated).unwrap();
}
