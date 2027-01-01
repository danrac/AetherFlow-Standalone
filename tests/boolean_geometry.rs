use aetherflow_headless as af;
use af::{boolean_geometry::{self as bg,Operation,Operand,Recipe,Settings},document::{Document,Time},editor,geometry::{self,Geometry,Evaluated},primitives,session::{Command,Session},workflows as wf};
fn t()->Time{Time::new(0,1).unwrap()}
fn layer<'a>(d:&'a Document,id:&str)->&'a af::document::Layer{d.composition().layers.iter().find(|l|l.id==id).unwrap()}
fn source(d:&Document,l:&str)->String{layer(d,l).source.clone().unwrap()}
fn asset<'a>(d:&'a Document,id:&str)->&'a af::document::ProjectItem{d.assets.iter().find(|a|a.id==id).unwrap()}
fn fixture()->(Document,String,String,f64){
    let (d,l1)=primitives::add(&editor::blank(),"cube").unwrap();
    let (d,l2)=primitives::add(&d,"cube").unwrap();
    let (a,b)=(source(&d,&l1),source(&d,&l2));
    let u=asset(&d,&a).size[0].min(asset(&d,&a).size[1])*0.32;
    (d,a,b,u)
}
fn recipe(a:&str,b:&str,mode:Operation)->Recipe{
    Recipe{a:Operand::Asset(a.into()),b:Operand::Asset(b.into()),settings:Settings{operation:mode,a:Default::default(),b:Default::default(),..Default::default()},extras:vec![]}
}
fn volume(e:&Evaluated)->f64{
    let(v,f)=e.mesh.as_ref();let mut volume=0.;let mut edges=std::collections::BTreeMap::new();
    for (i,&[a,b,c]) in f.iter().enumerate(){
        for (u,v) in [(a,b),(b,c),(c,a)]{edges.entry((u.min(v),u.max(v))).or_insert([0,0])[usize::from(u<v)]+=1;}
        let[[x,y,z],[a,b,c],[u,v,w]]=[a,b,c].map(|j|v[j].map(f64::from));
        volume+=(x*(b*w-c*v)-y*(a*w-c*u)+z*(a*v-b*u))/6.;
        assert!(e.uvs[i].unwrap().iter().flatten().all(|v|(-1e-8..=1.+1e-8).contains(v)));
        assert!(e.normals[i].iter().all(|n|(n.iter().map(|v|v*v).sum::<f64>()-1.).abs()<1e-7));
    }
    assert!(edges.values().all(|e|*e==[1,1]));assert!(volume>0.);volume
}
fn assert_volume(d:&Document,r:&Recipe,expected:f64)->std::sync::Arc<Evaluated>{
    let e=geometry::evaluate(d,&Geometry::Boolean(r.clone()),t()).unwrap_or_else(|e|panic!("Boolean {:?}: {e}",r.settings));
    let v=volume(&e);assert!((v-expected).abs()/expected<2e-5,"{:?}: actual {v}; expected {expected}",r.settings);e
}
#[test]
fn coplanar_cubes_intersection_union_difference_exact_closed_volumes(){
    let(d,a,b,h)=fixture();let cube=(2.*h).powi(3);
    for (mode,factor) in [(Operation::Union,1.5),(Operation::Difference,0.5),(Operation::Intersection,0.5)]{
        let mut r=recipe(&a,&b,mode);r.settings.b.translation=[h,0.,0.];
        let e=assert_volume(&d,&r,cube*factor);
        assert!(std::sync::Arc::ptr_eq(&e,&geometry::evaluate(&d,&Geometry::Boolean(r),t()).unwrap()));
    }
    for mode in [Operation::Union,Operation::Intersection]{assert_volume(&d,&recipe(&a,&b,mode),cube);}
    assert!(bg::evaluate(&d,&recipe(&a,&b,Operation::Difference),t()).is_err());
}
#[test]
fn containment_disjoint_face_touch_and_nonmanifold_tangency(){
    let(d,a,b,h)=fixture();let cube=(2.*h).powi(3);
    let mut r=recipe(&a,&b,Operation::Difference);r.settings.b.scale=[0.5;3];
    assert_volume(&d,&r,cube*0.875);
    r.settings.operation=Operation::Union;assert_volume(&d,&r,cube);
    r.settings.operation=Operation::Intersection;assert_volume(&d,&r,cube*0.125);
    r.settings.b.scale=[1.;3];r.settings.b.translation=[3.*h,0.,0.];
    assert!(bg::evaluate(&d,&r,t()).is_err());r.settings.operation=Operation::Union;assert_volume(&d,&r,2.*cube);
    r.settings.operation=Operation::Difference;assert_volume(&d,&r,cube);
    r.settings.operation=Operation::Union;r.settings.b.translation=[2.*h,0.,0.];assert_volume(&d,&r,2.*cube);
    r.settings.b.translation=[2.*h,2.*h,0.];assert!(bg::evaluate(&d,&r,t()).is_err(),"edge-touch union cannot certify manifold");
    r.settings.b.translation=[2.*h;3];assert!(bg::evaluate(&d,&r,t()).is_err(),"point-touch union cannot certify manifold");
}
#[test]
fn rotated_convex_cubes_true_csg_not_bounds(){
    let(d,a,b,h)=fixture();let cube=(2.*h).powi(3);let overlap=16.*(2f64.sqrt()-1.)*h.powi(3);
    let mut r=recipe(&a,&b,Operation::Intersection);r.settings.b.rotation=[0.,0.,45.];
    assert_volume(&d,&r,overlap);
    r.settings.operation=Operation::Union;assert_volume(&d,&r,2.*cube-overlap);
    r.settings.operation=Operation::Difference;assert_volume(&d,&r,cube-overlap);
    r.settings.b.rotation=[13.,27.,41.];r.settings.b.translation=[h*0.25,h*0.2,h/6.];
    r.settings.operation=Operation::Intersection;let i=volume(&bg::evaluate(&d,&r,t()).unwrap());
    assert!(i>0.&&i<cube);
    r.settings.operation=Operation::Union;assert_volume(&d,&r,2.*cube-i);
    r.settings.operation=Operation::Difference;assert_volume(&d,&r,cube-i);
}
#[test]
fn profile_operand_and_invalid_nonconvex_dense_sources_refused(){
    let(d,a,b,h)=fixture();let cube=(2.*h).powi(3);
    let(d,shape,_)=af::shape_contents::create_item_layer_at(&d,false,[0.,0.],[h,h]).unwrap();
    let mut r=recipe(&a,&b,Operation::Intersection);
    r.b=Operand::Recipe(Box::new(Geometry::Shape(geometry::Profile::extrusion(shape.clone(),h))));
    // Existing profile extrusion is centered XY, front Z=0, back Z=-h.
    assert_volume(&d,&r,h.powi(3));
    let mut d=d.clone();let path=d.assets.iter_mut().find(|a|a.id==shape).unwrap().path_geometry.as_mut().unwrap();
    path.points=[[0.,0.],[h,0.],[h*0.5,h*0.4],[h,h],[0.,h]].into_iter().flat_map(|p|[p;3]).collect();
    assert!(bg::evaluate(&d,&r,t()).is_err(),"nonconvex closed profile refused, not approximated by hull");
    let path=d.assets.iter_mut().find(|a|a.id==shape).unwrap().path_geometry.as_mut().unwrap();
    path.points=[[0.,0.],[h,h],[h,0.],[0.,h]].into_iter().flat_map(|p|[p;3]).collect();
    assert!(bg::evaluate(&d,&r,t()).is_err(),"self-crossed profile refused before Boolean");
    d.assets.iter_mut().find(|a|a.id==shape).unwrap().path_geometry.as_mut().unwrap().closed=false;
    assert!(bg::evaluate(&d,&r,t()).is_err(),"open profile refused before Boolean");

    let(d,sphere)=primitives::add(&d,"sphere").unwrap();
    r.b=Operand::Asset(source(&d,&sphere));assert!(bg::evaluate(&d,&r,t()).is_err(),"dense sphere refused");
    r.b=Operand::Asset(b.clone());r.settings.b.scale=[0.,1.,1.];assert!(r.validate().is_err());
    assert!(cube>0.);
}
fn graph(d:&Document,a:&str,b:&str,h:f64)->(wf::Workflow,String,String){
    let mut w=wf::new_workflow("boolean-native","Native Boolean");w.width=256;w.height=256;
    let mut a_node=wf::new_node(&w,"project_source");wf::bind(d,&mut a_node,a).unwrap();let aid=a_node.id.clone();w.nodes.push(a_node);
    let mut b_node=wf::new_node(&w,"project_source");wf::bind(d,&mut b_node,b).unwrap();let bid=b_node.id.clone();w.nodes.push(b_node);
    let mut node=wf::new_node(&w,"boolean_geometry");
    let mut settings=Settings::default();settings.b.translation=[h/2.,h/4.,0.];
    node.modeling=Some(af::modeling_nodes::Settings::Boolean{settings});let id=node.id.clone();w.nodes.push(node);
    let sink=wf::new_node(&w,"geometry_output");let out=sink.id.clone();w.nodes.push(sink);
    for(i,producer)in[aid,bid].into_iter().enumerate(){wf::connect_in_document(d,&mut w,&id,i,Some(wf::Link{node:producer,port:"Geometry".into()})).unwrap();}
    wf::connect_in_document(d,&mut w,&out,0,Some(wf::Link{node:id.clone(),port:"Geometry".into()})).unwrap();
    (w,id,out)
}
#[test]
fn real_graph_native_boolean_output_save_undo_and_mograph_mesh(){
    let(d,a,b,h)=fixture();let (w,node,out)=graph(&d,&a,&b,h);
    let (built,_)=wf::build(&d,&w,&out).unwrap();
    assert!(built.required_features.iter().any(|f|f==bg::FEATURE));
    assert_eq!(asset(&built,&a),asset(&d,&a));assert_eq!(asset(&built,&b),asset(&d,&b));
    let layer=built.composition().layers.iter().find(|l|l.source.as_ref().is_some_and(|id|matches!(geometry::recipe(asset(&built,id)),Some(Geometry::Boolean(_))))).unwrap();
    let generated=layer.id.clone();let derived=layer.source.clone().unwrap();
    let g=geometry::recipe(asset(&built,&derived)).unwrap();
    assert!(matches!(g,Geometry::Boolean(r) if r.a==Operand::Asset(a.clone())&&r.b==Operand::Asset(b.clone())));
    let native=primitives::source_geometry_at(&built,asset(&built,&derived),t()).unwrap();assert_eq!(native,geometry::evaluate(&built,g,t()).unwrap().mesh);
    let reopened=Document::parse(&built.serialize().unwrap()).unwrap();
    assert_eq!(reopened,built);assert_eq!(primitives::source_geometry_at(&reopened,asset(&reopened,&derived),t()).unwrap(),native);
    let mut edited=w.clone();let n=edited.nodes.iter_mut().find(|n|n.id==node).unwrap();
    let Some(af::modeling_nodes::Settings::Boolean{settings})=n.modeling.as_mut()else{panic!()};settings.operation=Operation::Difference;
    let (other,_)=wf::build(&d,&edited,&out).unwrap();
    let a_render=af::render::at_time(&built,t()).unwrap();let b_render=af::render::at_time(&other,t()).unwrap();
    assert_ne!(a_render.pixels,b_render.pixels);
    let mut s=Session::new(d.clone()).unwrap();s.apply(0,&[Command::ReplaceDocument{document:built.clone()}]).unwrap();
    s.undo(s.revision()).unwrap();assert_eq!(s.document(),&d);s.redo(s.revision()).unwrap();
    let mut expected=built.clone();expected.active_composition=s.document().active_composition.clone();assert_eq!(s.document(),&expected);
    let (mut graph,ctrl)=af::mograph3d::create(&built,&generated).unwrap();
    graph.composition_mut().layers.iter_mut().find(|l|l.id==generated).unwrap().visible=false;
    let l=graph.composition_mut().layers.iter_mut().find(|l|l.id==ctrl).unwrap();l.modifiers[1].copies=3;l.modifiers[1].values.insert("x".into(),60.);
    let plan=af::mograph3d::plan(&graph,&ctrl,t(),af::parenting3d::IDENTITY).unwrap();
    assert_eq!(plan.source_item,derived);assert_eq!(plan.placements.len(),3);
    assert_eq!(primitives::source_geometry_at(&graph,asset(&graph,&plan.source_item),t()).unwrap(),native);
    assert_eq!(asset(&graph,&a),asset(&d,&a));assert_eq!(asset(&graph,&b),asset(&d,&b));
    let mograph=af::render::at_time(&graph,t()).unwrap();assert_ne!(mograph.pixels,a_render.pixels);assert!(mograph.pixels.iter().any(|p|p[3]>0.5));
}
#[test]
fn deterministic_convex_transform_stress_and_source_edits_invalidate_mesh(){
    let(mut d,a,b,h)=fixture();let cube=(2.*h).powi(3);
    for i in 0..16{
        let mut r=recipe(&a,&b,Operation::Intersection);
        r.settings.b.rotation=[11.+(i*13)as f64,7.+(i*19)as f64,17.+(i*29)as f64];
        r.settings.b.translation=[h*(0.08+(i%4)as f64*0.11),h*(0.06+(i%3)as f64*0.09),h*0.15];
        r.settings.b.scale=[0.65+(i%3)as f64*0.15,0.9,1.1];
        let bvol=cube*r.settings.b.scale.iter().product::<f64>();
        let i=volume(&bg::evaluate(&d,&r,t()).unwrap_or_else(|e|panic!("stress {:?}: {e}",r.settings)));
        r.settings.operation=Operation::Union;assert_volume(&d,&r,cube+bvol-i);
        r.settings.operation=Operation::Difference;assert_volume(&d,&r,cube-i);
    }
    let mut r=recipe(&a,&b,Operation::Union);r.settings.b.translation=[h,0.,0.];
    let original=assert_volume(&d,&r,1.5*cube);
    // Changing actual raw native source scale changes Boolean mesh on next
    // evaluation; no stale primitive or source-identity-only cache shortcut.
    let item=d.assets.iter_mut().find(|a|a.id==b).unwrap();
    item.primitive.as_mut().unwrap().source=Some(af::primitives::SourceSettings{scale:[0.5,1.,1.],..Default::default()});
    let changed=assert_volume(&d,&r,1.25*cube);
    assert_ne!(changed.mesh.0,original.mesh.0);
}
