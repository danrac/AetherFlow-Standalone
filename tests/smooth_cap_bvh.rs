use aetherflow_headless as af;
use af::{document::Time,modeling_nodes::Settings,quad_model::{CapTransform,Face},stone_modifiers::Step,workflows as wf};
#[test]
fn dense_sequential_caps_custom_bevel_smooth_level_two_native_preview(){
    // Independent native graph reproduction of the moderate two-extrude
    // stack that previously hit the broadphase budget at Smooth Level 2.
    let(mut d,cube)=af::starter::default_cube().unwrap();
    let mut w=wf::new_workflow("dense-cap-proof","Dense native cap proof");
    let mut n=wf::new_node(&w,"object_layer");wf::bind(&d,&mut n,&d.composition().id).unwrap();wf::bind_object_layer(&d,&mut n,Some(&cube)).unwrap();
    let source=n.id.clone();w.nodes.push(n);
    let cap=|face,distance,scale|CapTransform{face,distance,scale,roll:0.};
    let top=cap(Face::Top,107.27539825439453,0.6785311996936798);
    let left=cap(Face::Left,76.98649406433105,1.);
    let mut n=wf::new_node(&w,"extrude_face");n.modeling=Some(Settings::ExtrudeCaps{amount:48.,faces:Some(vec![Face::Top,Face::Left]),caps:vec![top.clone(),left]});
    let first=n.id.clone();w.nodes.push(n);
    let mut n=wf::new_node(&w,"extrude_face");n.modeling=Some(Settings::ExtrudeCaps{amount:48.,faces:Some(vec![Face::Left]),caps:vec![top,cap(Face::Left,110.2482738494873,0.6516153551638126)]});
    let second=n.id.clone();w.nodes.push(n);
    let mut n=wf::new_node(&w,"curve_profile_2d");let mut spec=n.curve_profile.take().unwrap();spec.closed=false;spec.knots.truncate(2);
    spec.knots[0].outgoing=[-9.18371868133545,61.93597782502883];spec.knots[1].incoming=[61.523890622956685,-0.9382431507110596];n.curve_profile=Some(spec);
    let profile=n.id.clone();w.nodes.push(n);
    let mut n=wf::new_node(&w,"edge_bevel");n.mode="customBevelProfile".into();n.inputs.resize(2,None);n.modeling=Some(Settings::StoneModifier{step:Step::EdgeBevel{id:"bevel".into(),width:5.,segments:3,profile:None,bypass:false}});
    let bevel=n.id.clone();w.nodes.push(n);
    let mut n=wf::new_node(&w,"smooth_subdivision");n.modeling=Some(Settings::SmoothSubdivision{levels:1,smoothing:1.,crease:0.});let smooth=n.id.clone();w.nodes.push(n);
    for (to,i,from,port) in[(&first,0,&source,"Geometry"),(&second,0,&first,"Geometry"),(&bevel,0,&second,"Geometry"),(&bevel,1,&profile,"Profile"),(&smooth,0,&bevel,"Geometry")]{
      wf::connect_in_document(&d,&mut w,to,i,Some(wf::Link{node:from.clone(),port:port.into()})).unwrap();
    }
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
    let before=d.serialize().unwrap();let time=Time::new(0,1).unwrap();
    let evaluate=|w:&wf::Workflow|->Result<_,String>{
      let mut preview=w.clone();let n=wf::new_node(&preview,"geometry_output");let sink=n.id.clone();preview.nodes.push(n);
      wf::connect_in_document(&d,&mut preview,&sink,0,Some(wf::Link{node:smooth.clone(),port:"Geometry".into()}))?;
      let (built,comp)=wf::build_preview(&d,&preview,&sink)?;
      let c=built.compositions.iter().find(|c|c.id==comp).ok_or("preview comp missing")?;
      let asset=c.layers.iter().filter_map(|l|l.source.as_ref().and_then(|id|built.assets.iter().find(|a|a.id==*id&&a.kind=="mesh"))).next().ok_or("mesh missing")?;
      af::geometry::evaluate(&built,af::geometry::recipe(asset).ok_or("recipe missing")?,time).map_err(|e|e.to_string())
    };
    let a=evaluate(&w).unwrap();assert_eq!(a.mesh.1.len(),9456);
    let set=|w:&mut wf::Workflow,levels|{w.nodes.iter_mut().find(|n|n.id==smooth).unwrap().modeling=Some(Settings::SmoothSubdivision{levels,smoothing:1.,crease:0.});};
    set(&mut w,2);let b=evaluate(&w).unwrap();assert_eq!(b.mesh.1.len(),37824);assert_eq!(b.mesh.0.len(),18914);
    let c=evaluate(&w).unwrap();assert_eq!(b.mesh,c.mesh);assert_eq!(b.normals,c.normals);assert_eq!(b.uvs,c.uvs);assert_eq!(b.lineage,c.lineage);
    set(&mut w,3);assert!(evaluate(&w).err().unwrap().contains("triangle budget"));
    assert_eq!(d.serialize().unwrap(),before);
}
