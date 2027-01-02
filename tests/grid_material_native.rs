//! Review 92: the exact shipped Grid package, host-scope admission and real
//! native GPU probes. The two GPU tests require exclusive GPU qualification.
use aetherflow_headless as af;
use af::{creative::workflow::{self,Edit},document::{Document,Time},editor,effects,session::{Command,Session},workflows as wf};
use serde_json::{json,Value};
const ID:&str=effects::GRID_ID;
fn init(){let path=std::path::PathBuf::from(std::env::var_os("AF_TEST_STOCK_EFFECTS").expect("fresh exact Grid stock fixture"));af::plugin_api::configure_external_effects(path,[ID.to_owned()].into_iter().collect()).unwrap();}
fn edit(v:Value)->Edit{serde_json::from_value(v).unwrap()}
fn settings()->Value{json!({"mask_output":1,"vertical_lines":1,"horizontal_lines":1,"vertical_width":2,"horizontal_width":5,"vertical_softness":1,"horizontal_softness":2,"columns":7,"rows":9,"alpha_randomness":0.62,"width_randomness":0.45,"edge_distortion":3,"noise_cells":8,"noise_octaves":3,"seed":17})}
fn graph()->Edit{edit(json!({"workflowId":"grid-proof","createName":"Native grid pavement","resolution":[160,120],"actions":[
 {"action":"addNode","nodeKind":"primitive_source","nodeId":"cube","position":[0,0]},
 {"action":"configure","nodeId":"cube","primitive":{"kind":"cube","dimensions":[96,96,16],"segments":32,"color":[0.25,0.25,0.25]}},
 {"action":"addNode","nodeKind":format!("effect:{ID}"),"nodeId":"grid","position":[0,100]},
 {"action":"configure","nodeId":"grid","effectParameters":settings()},
 {"action":"addNode","nodeKind":"texture_maps","nodeId":"maps","position":[200,100]},
 {"action":"configure","nodeId":"maps","textureMaps":{"normalStrength":2.0,"roughness":0.7,"variation":0.2,"height":0.3,"metallic":0,"occlusion":0.4,"invert":false}},
 {"action":"connect","fromNode":"grid","fromPort":"Image","toNode":"maps","toInput":"Image"},
 {"action":"addNode","nodeKind":"material","nodeId":"paving","position":[420,100]},
 {"action":"configure","nodeId":"paving","material":{"color":[0.35,0.35,0.35],"metallic":0,"roughness":0.4,"projection":"uv","projectionScale":[2,3],"displacement":0}},
 {"action":"connect","fromNode":"grid","fromPort":"Image","toNode":"paving","toInput":"Roughness"},
 {"action":"connect","fromNode":"maps","fromPort":"Normal","toNode":"paving","toInput":"Normal"},
 {"action":"connect","fromNode":"maps","fromPort":"Height","toNode":"paving","toInput":"Height"},
 {"action":"addNode","nodeKind":"set_material","nodeId":"set","position":[650,0]},
 {"action":"connect","fromNode":"cube","fromPort":"Geometry","toNode":"set","toInput":"Geometry"},
 {"action":"connect","fromNode":"paving","fromPort":"Material","toNode":"set","toInput":"Material"},
 {"action":"addNode","nodeKind":"geometry_output","nodeId":"out","position":[850,0]},
 {"action":"connect","fromNode":"set","fromPort":"Geometry","toNode":"out","toInput":"Geometry"},{"action":"createOutput","nodeId":"out"}
]}))}
fn fixture()->Document{let mut d=editor::blank();d.composition_mut().width=320;d.composition_mut().height=240;af::precision::set(&mut d,32).unwrap();d}
fn create(d:Document)->Session{let comp=d.composition().id.clone();let e=graph();workflow::check_scope(&d,&comp,&e,&|_|false).unwrap();let mut s=Session::new(d).unwrap();s.apply(s.revision(),&[Command::CreativeWorkflowEdit{composition:comp,edit:Box::new(e)}]).unwrap();s}
#[test]fn grid_manifest_feature_and_numeric_authoring_refuse_invalid_roles_atomically(){
 init();let d=fixture();let m=af::plugin_api::shipped_gpu_effect_manifest(ID).unwrap();assert_eq!(m.parameters.len(),34);let legacy=effects::new_effect(ID);assert!(effects::valid(&legacy));assert!(!effects::grid_uses_new_controls(&legacy));assert!(!effects::grid_opaque_mask(&legacy));let mut s=create(d.clone());let doc=s.document().clone();let comp=doc.composition().id.clone();let owner=af::live_geometry_output::owner(&doc,"grid-proof","out").unwrap();let surface=af::lighting::surface(&doc,&owner.layer).unwrap();assert!(surface.maps.workflow.contains_key("Normal"));assert!(surface.maps.workflow.contains_key("Roughness"));assert!(surface.maps.workflow.contains_key("Height"));assert_eq!(surface.mapping.scale,[2.,3.]);assert!(doc.required_features.iter().any(|f|f==effects::GRID_MATERIAL_FEATURE));assert_eq!(Document::parse(&doc.serialize().unwrap()).unwrap(),doc);
 let mut missing=doc.clone();missing.required_features.retain(|f|f!=effects::GRID_MATERIAL_FEATURE);assert!(missing.validate().is_err());
 for action in [json!({"action":"configure","nodeId":"grid","effectParameters":{"columns":2.3}}),json!({"action":"configure","nodeId":"grid","effectParameters":{"noise_octaves":7}}),json!({"action":"configure","nodeId":"grid","effectParameters":{"mask_output":0}}),json!({"action":"connect","fromNode":"grid","fromPort":"Image","toNode":"paving","toInput":"Normal"})]{let rev=s.revision();let e=edit(json!({"workflowId":"grid-proof","actions":[action]}));assert!(s.apply(rev,&[Command::CreativeWorkflowEdit{composition:comp.clone(),edit:Box::new(e)}]).is_err());assert_eq!(s.revision(),rev);assert_eq!(s.document(),&doc);}
 let e=edit(json!({"workflowId":"grid-proof","actions":[{"action":"configure","nodeId":"grid","effectParameters":{"seed":18,"horizontal_lines":0}}]}));s.apply(s.revision(),&[Command::CreativeWorkflowEdit{composition:comp.clone(),edit:Box::new(e)}]).unwrap();assert_eq!(af::live_geometry_output::owner(s.document(),"grid-proof","out"),Some(owner));s.undo(s.revision()).unwrap();assert_eq!(s.document(),&doc);s.undo(s.revision()).unwrap();assert_eq!(s.document(),&d);
 let catalog=workflow::catalog();let grid=catalog.as_array().unwrap().iter().find(|n|n["kind"]==format!("effect:{ID}")).unwrap();assert_eq!(grid["effectScope"],"image-and-certified-opaque-mask-material");assert_eq!(grid["stockEnabled"],true);
}
#[test]#[ignore="exclusive native GPU; run on fresh exact stock fixture"]
fn grid_mask_gpu_pixels_seed_axes_periods_and_legacy_omission(){
 init();let d=fixture();let mut w=wf::new_workflow("grid-mask-image","Grid mask");w.width=160;w.height=120;w.frames=24;let mut n=wf::new_node(&w,&format!("effect:{ID}"));for(k,v)in settings().as_object().unwrap(){n.effect.as_mut().unwrap().params.insert(k.clone(),v.as_f64().unwrap());}let nid=n.id.clone();w.nodes.push(n);let t=Time::new(0,1).unwrap();let draw=|w:&wf::Workflow|wf::evaluate_image_branch_gpu_cancelable(&d,w,&nid,"Image",t,&||false).unwrap().readback_image().unwrap();let set=|w:&mut wf::Workflow,k:&str,v:f64|{w.nodes[0].effect.as_mut().unwrap().params.insert(k.into(),v);};let base=draw(&w);assert!(base.pixels.iter().all(|p|p[0]==p[1]&&p[1]==p[2]&&p[3]==1.));assert_eq!(draw(&w).pixels,base.pixels);assert!(base.pixels.iter().any(|p|p[0]>0.25));assert!(base.pixels.iter().any(|p|p[0]==0.));
 for k in ["anchor_x","anchor_y"]{let mut x=w.clone();set(&mut x,k,1.);let b=draw(&x);assert!(base.pixels.iter().zip(b.pixels).all(|(a,b)|(a[0]-b[0]).abs()<0.0005),"full-period {k}");}
 let mut x=w.clone();set(&mut x,"seed",18.);assert!(draw(&x).pixels.iter().zip(&base.pixels).filter(|(a,b)|(a[0]-b[0]).abs()>0.02).count()>1000);
 let mut x=w.clone();set(&mut x,"horizontal_lines",0.);set(&mut x,"edge_distortion",0.);let v=draw(&x);for y in 0..120{for i in 0..160{assert_eq!(v.pixels[i],v.pixels[y*160+i]);}}set(&mut x,"vertical_lines",0.);set(&mut x,"horizontal_lines",1.);let h=draw(&x);for y in 0..120{for i in 0..160{assert_eq!(h.pixels[y*160],h.pixels[y*160+i]);}}set(&mut x,"horizontal_lines",0.);assert!(draw(&x).pixels.iter().all(|p|*p==[0.,0.,0.,1.]));set(&mut x,"invert",1.);assert!(draw(&x).pixels.iter().all(|p|*p==[1.;4]));
 let mut legacy=fixture();{let c=legacy.composition_mut();c.width=160;c.height=120;let l=&mut c.layers[0];l.kind="solid".into();l.source=None;l.size=[160.,120.];l.position=[0.,0.];l.transform=Default::default();l.tracks.clear();l.color_linear=[0.2,0.3,0.4,1.];l.effects=vec![effects::new_effect(ID)];}editor::feature(&mut legacy,"image-effects.v1");editor::feature(&mut legacy,"color-effects.v1");let old=legacy.clone();let manifest=af::plugin_api::shipped_gpu_effect_manifest(ID).unwrap();for k in manifest.parameters.iter().skip(16){legacy.composition_mut().layers[0].effects[0].params.remove(&k.id);}let render=|d:&Document|af::render::at_time_gpu_cancelable(d,t,&||false).unwrap().readback_image().unwrap();assert_eq!(render(&old).pixels,render(&legacy).pixels);
}
#[test]#[ignore="exclusive native GPU; material/Texture Maps on actual 3D object"]
fn grid_mask_drives_native_material_and_undo_reopen(){
 init();let mut s=create(fixture());let before=s.document().clone();let comp=before.composition().id.clone();let owner=af::live_geometry_output::owner(&before,"grid-proof","out").unwrap();let t=Time::new(0,1).unwrap();let draw=|d:&Document|{af::gpu_scene::take_used();let im=af::render::at_time_gpu_preview_cancelable(d,t,1,&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());im};let a=draw(&before);let e=edit(json!({"workflowId":"grid-proof","actions":[{"action":"configure","nodeId":"grid","effectParameters":{"seed":18,"horizontal_lines":0,"vertical_width":5}}]}));s.apply(s.revision(),&[Command::CreativeWorkflowEdit{composition:comp,edit:Box::new(e)}]).unwrap();let after=s.document().clone();assert_eq!(af::live_geometry_output::owner(&after,"grid-proof","out"),Some(owner.clone()));assert_eq!(af::lighting::surface(&after,&owner.layer).unwrap().mapping.scale,[2.,3.]);let b=draw(&after);assert!(a.pixels.iter().zip(&b.pixels).filter(|(a,b)|(0..3).any(|i|(a[i]-b[i]).abs()>0.005)).count()>100);assert_eq!(draw(&Document::parse(&after.serialize().unwrap()).unwrap()).pixels,b.pixels);s.undo(s.revision()).unwrap();assert_eq!(draw(s.document()).pixels,a.pixels);
}

/// Cell-value mode retains the existing static opaque-material certificate, not
/// direct Normal permission, and has independent authored range and seed.
#[test]
fn grid_cell_values_native_authoring_and_role_guard() {
    init();
    let mut s=create(fixture());
    let before=s.document().clone();
    let comp=before.composition().id.clone();
    let owner=af::live_geometry_output::owner(&before,"grid-proof","out").unwrap();
    let e=edit(json!({"workflowId":"grid-proof","actions":[{"action":"configure","nodeId":"grid","effectParameters":{
        "mask_output":0,"cell_value_output":1,"cell_min":0.2,"cell_max":0.75,"seed":912,"columns":8,"rows":6
    }}]}));
    s.apply(s.revision(),&[Command::CreativeWorkflowEdit{composition:comp.clone(),edit:Box::new(e)}]).unwrap();
    let after=s.document().clone();
    assert_eq!(af::live_geometry_output::owner(&after,"grid-proof","out"),Some(owner));
    let book=wf::read(&after).unwrap();
    let effect=book.workflows.iter().find(|w|w.id=="grid-proof").unwrap().nodes.iter().find(|n|n.id=="grid").unwrap().effect.as_ref().unwrap();
    assert!(effects::grid_opaque_mask(effect));
    assert!(effects::grid_uses_new_controls(effect));
    assert_eq!(effect.params["mask_output"],0.);
    assert_eq!(effect.params["cell_min"],0.2);
    assert_eq!(effect.params["cell_max"],0.75);
    assert_eq!(Document::parse(&after.serialize().unwrap()).unwrap(),after);
    for action in [
        json!({"action":"configure","nodeId":"grid","effectParameters":{"cell_value_output":0}}),
        json!({"action":"configure","nodeId":"grid","effectParameters":{"cell_value_output":0.5}}),
        json!({"action":"configure","nodeId":"grid","effectParameters":{"cell_min":-0.1}}),
        json!({"action":"configure","nodeId":"grid","effectParameters":{"cell_max":1.1}}),
        json!({"action":"connect","fromNode":"grid","fromPort":"Image","toNode":"paving","toInput":"Normal"})
    ]{
        let rev=s.revision();
        let e=edit(json!({"workflowId":"grid-proof","actions":[action]}));
        assert!(s.apply(rev,&[Command::CreativeWorkflowEdit{composition:comp.clone(),edit:Box::new(e)}]).is_err());
        assert_eq!(s.revision(),rev);assert_eq!(s.document(),&after);
    }
    s.undo(s.revision()).unwrap();assert_eq!(s.document(),&before);
}

#[test]
#[ignore="exclusive native GPU; real Grid 1.2 shader, periodic cell identities and old line preservation"]
fn grid_cell_values_gpu_range_seed_period_and_line_independence() {
    init();let d=fixture();let mut w=wf::new_workflow("grid-cell-native","Grid cell values");
    w.width=160;w.height=120;w.frames=24;
    let mut n=wf::new_node(&w,&format!("effect:{ID}"));
    for (k,v) in settings().as_object().unwrap(){n.effect.as_mut().unwrap().params.insert(k.clone(),v.as_f64().unwrap());}
    let nid=n.id.clone();w.nodes.push(n);let t=Time::new(0,1).unwrap();
    let draw=|w:&wf::Workflow|wf::evaluate_image_branch_gpu_cancelable(&d,w,&nid,"Image",t,&||false).unwrap().readback_image().unwrap();
    let set=|w:&mut wf::Workflow,k:&str,v:f64|{w.nodes[0].effect.as_mut().unwrap().params.insert(k.into(),v);};
    let lines=draw(&w);
    set(&mut w,"cell_min",0.19);set(&mut w,"cell_max",0.77);
    assert_eq!(draw(&w).pixels,lines.pixels,"line-only ignores new endpoints");
    set(&mut w,"cell_value_output",1.);set(&mut w,"mask_output",0.);
    set(&mut w,"columns",8.);set(&mut w,"rows",6.);set(&mut w,"edge_distortion",0.);
    let base=draw(&w);assert_eq!(draw(&w).pixels,base.pixels);
    let mut values=std::collections::BTreeSet::new();
    for cy in 0..6 {for cx in 0..8 {
        let p=base.pixels[(cy*20)*160+cx*20];
        assert!(p[0]>=0.19-1e-6&&p[0]<=0.77+1e-6&&p[0]==p[1]&&p[1]==p[2]&&p[3]==1.);
        values.insert(p[0].to_bits());
        for y in cy*20..(cy+1)*20 {for x in cx*20..(cx+1)*20 {assert_eq!(base.pixels[y*160+x],p);}}
    }}
    assert!(values.len()>40);
    for k in ["anchor_x","anchor_y"]{for anchor in [-1.,1.] {let mut q=w.clone();set(&mut q,k,anchor);assert_eq!(draw(&q).pixels,base.pixels,"periodic offset {k} {anchor}");}}
    let mut q=w.clone();set(&mut q,"seed",71.);assert!(draw(&q).pixels.iter().zip(&base.pixels).filter(|(a,b)|(a[0]-b[0]).abs()>0.01).count()>10000);
    let mut q=w.clone();for (key,value) in [("horizontal_lines",0.),("vertical_lines",0.),("width_randomness",1.),("alpha_randomness",1.),("vertical_width",15.),("opacity",0.),("cell_min",0.77),("cell_max",0.19)] {set(&mut q,key,value);}
    assert_eq!(draw(&q).pixels,base.pixels,"line settings do not affect filled cell values, crossed endpoints remap identically");
    set(&mut q,"invert",1.);assert!(draw(&q).pixels.iter().zip(&base.pixels).all(|(a,b)|(a[0]+b[0]-0.96).abs()<1e-6));
    set(&mut q,"cell_min",0.41);set(&mut q,"cell_max",0.41);assert!(draw(&q).pixels.iter().all(|p|(p[0]-0.41).abs()<1e-6&&p[3]==1.));
}

#[test]
#[ignore="exclusive native GPU; live numeric per-cell values on a 3D Material"]
fn grid_cell_values_native_material_reopen_undo() {
    init();let mut s=create(fixture());let before=s.document().clone();
    let comp=before.composition().id.clone();
    let owner=af::live_geometry_output::owner(&before,"grid-proof","out").unwrap();
    let t=Time::new(0,1).unwrap();
    let draw=|d:&Document|{
        af::gpu_scene::take_used();
        let image=af::render::at_time_gpu_preview_cancelable(d,t,1,&||false).unwrap().readback_image().unwrap();
        assert!(af::gpu_scene::take_used());image
    };
    let baseline=draw(&before);
    let e=edit(json!({"workflowId":"grid-proof","actions":[{"action":"configure","nodeId":"grid","effectParameters":{
        "mask_output":0,"cell_value_output":1,"cell_min":0.1,"cell_max":0.9,"seed":313,"columns":8,"rows":6
    }}]}));
    s.apply(s.revision(),&[Command::CreativeWorkflowEdit{composition:comp.clone(),edit:Box::new(e)}]).unwrap();
    let after=s.document().clone();
    assert_eq!(af::live_geometry_output::owner(&after,"grid-proof","out"),Some(owner));
    let cell=draw(&after);assert!(cell.pixels.iter().zip(&baseline.pixels).filter(|(a,b)|(0..3).any(|i|(a[i]-b[i]).abs()>0.005)).count()>100);
    assert_eq!(draw(&Document::parse(&after.serialize().unwrap()).unwrap()).pixels,cell.pixels);
    s.undo(s.revision()).unwrap();assert_eq!(draw(s.document()).pixels,baseline.pixels);
}
