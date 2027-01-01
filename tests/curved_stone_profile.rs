use aetherflow_headless as af;
use af::{curve3d as cv,document::{Document,Time},editor,geometry::{self,Geometry,Evaluated},stone_modifiers::{self as st,Source,Stack,Step,GroovePath,GrooveKnot},workflows as wf,session::{Command,Session}};
fn t()->Time{Time::new(0,1).unwrap()}
fn fixture(curved:bool)->(Document,String,String){
    let(mut d,shape,layer)=af::shape_contents::create_item_layer_at(&editor::blank(),false,[0.,0.],[300.,145.]).unwrap();
    let path=d.assets.iter_mut().find(|a|a.id==shape).unwrap().path_geometry.as_mut().unwrap();
    path.points=[[4.,4.],[292.,2.],[298.,138.],[2.,143.]].into_iter().flat_map(|p|[p;3]).collect();
    if curved{path.points[1]=[0.,15.];path.points[2]=[10.,1.];}
    d.validate().unwrap();(d,shape,layer)
}
fn stack(shape:&str)->Stack{
    Stack{source:Source::Profile{shape:shape.into(),depth:45.},steps:vec![
        Step::FractureChip{id:"chip".into(),seed:17,count:2,depth:5.,scale:1.,irregularity:0.6,front_only:true,focus:None,bypass:false},
        Step::EdgeBevel{id:"bevel".into(),width:3.,segments:1,profile:None,bypass:false}
    ]}
}
fn closed(e:&Evaluated)->f64{
    let(v,f)=e.mesh.as_ref();let mut edges=std::collections::BTreeMap::new();let mut volume=0.;
    for(i,&[a,b,c])in f.iter().enumerate(){
        for(u,v)in[(a,b),(b,c),(c,a)]{edges.entry((u.min(v),u.max(v))).or_insert([0,0])[usize::from(u<v)]+=1;}
        let[[x,y,z],[a,b,c],[u,v,w]]=[a,b,c].map(|i|v[i].map(f64::from));
        volume+=(x*(b*w-c*v)-y*(a*w-c*u)+z*(a*v-b*u))/6.;
        assert!(e.uvs[i].is_some_and(|uv|uv.iter().flatten().all(|v|v.is_finite())));
        assert!(e.normals[i].iter().all(|n|(n.iter().map(|v|v*v).sum::<f64>()-1.).abs()<1e-6));
    }
    assert!(edges.values().all(|e|*e==[1,1]));assert!(volume>0.);volume
}
#[test]
fn exact_hollow_curved_probe_chip_then_bevel_live_source_and_reopen(){
    let(d,shape,_)=fixture(true);let recipe=Geometry::StoneModifiers(stack(&shape));
    let base=geometry::evaluate(&d,&Geometry::Shape(geometry::Profile::extrusion(shape.clone(),45.)),t()).unwrap();
    let initial=geometry::evaluate(&d,&recipe,t()).unwrap();assert!(closed(&initial)<closed(&base));
    assert!(initial.mesh.1.len()>12&&initial.mesh.1.len()<=8192);
    assert!(std::sync::Arc::ptr_eq(&initial,&geometry::evaluate(&d,&recipe,t()).unwrap()));
    let (built,layer)=geometry::add_recipe(&d,recipe.clone()).unwrap();assert!(built.required_features.iter().any(|f|f==st::CURVED_PROFILE_FEATURE));
    assert_eq!(built.assets.iter().find(|a|a.id==shape),d.assets.iter().find(|a|a.id==shape));
    let mesh_id=built.composition().layers.iter().find(|l|l.id==layer).unwrap().source.clone().unwrap();
    let (linked,wid)=af::modeling_nodes::attach_source_graph(&built,&mesh_id).unwrap();
    let w=wf::read(&linked).unwrap().workflows.into_iter().find(|w|w.id==wid).unwrap();
    assert!(w.nodes.iter().any(|n|n.item.as_deref()==Some(&shape)&&n.kind=="object"));
    assert!(w.nodes.iter().any(|n|n.kind=="fracture_chip"));assert!(w.nodes.iter().any(|n|n.kind=="edge_bevel"));
    let mut changed=linked.clone();
    changed.assets.iter_mut().find(|a|a.id==shape).unwrap().path_geometry.as_mut().unwrap().points[2]=[16.,-2.];
    let mut session=Session::new(linked.clone()).unwrap();
    session.apply(0,&[Command::ReplaceDocument{document:changed}]).unwrap();
    let after=geometry::evaluate(session.document(),&recipe,t()).unwrap();
    assert_ne!(initial.mesh.0,after.mesh.0);closed(&after);
    assert_eq!(af::modeling_nodes::source_workflow(session.document(),&mesh_id),Some(wid));
    let reopened=Document::parse(&session.document().serialize().unwrap()).unwrap();
    assert_eq!(geometry::evaluate(&reopened,&recipe,t()).unwrap().mesh,after.mesh);
    session.undo(session.revision()).unwrap();assert_eq!(session.document(),&linked);assert_eq!(geometry::evaluate(session.document(),&recipe,t()).unwrap().mesh,initial.mesh);
}
#[test]
fn static_native_curve3d_profile_actual_stone_nodes_keep_original_id(){
    let(d,shape,_)=fixture(true);let old=d.assets.iter().find(|a|a.id==shape).unwrap().path_geometry.as_ref().unwrap().points.clone();
    let(mut d,guide)=cv::create(&d).unwrap();
    let source=d.composition().layers.iter().find(|l|l.id==guide).unwrap().source.clone().unwrap();
    let point=|p:[f64;2]|[p[0]-150.,p[1]-72.5,0.];
    let knots=old.chunks_exact(3).enumerate().map(|(i,p)|{
        let a=point(p[0]);let mut k = cv::Knot::new((i+1)as u32,a);
        k.incoming=cv::sub(point(p[1]),a);k.outgoing=cv::sub(point(p[2]),a);k
    }).collect();
    let curve=cv::Curve{closed:true,knots,up:[0.,0.,1.]};cv::store(&mut d,&source,curve.clone()).unwrap();
    let recipe=Geometry::StoneModifiers(stack(&source));let first=geometry::evaluate(&d,&recipe,t()).unwrap();closed(&first);
    let(built,layer)=geometry::add_recipe(&d,recipe.clone()).unwrap();
    assert!(built.required_features.iter().any(|f|f==cv::PROFILE_FEATURE));
    let mesh_id=built.composition().layers.iter().find(|l|l.id==layer).unwrap().source.clone().unwrap();
    let (linked,wid)=af::modeling_nodes::attach_source_graph(&built,&mesh_id).unwrap();
    let w=wf::read(&linked).unwrap().workflows.into_iter().find(|w|w.id==wid).unwrap();
    assert!(w.nodes.iter().any(|n|n.kind=="curve_guide"&&n.item.as_deref()==Some(&source)));
    assert_eq!(cv::items(&linked).unwrap()[&source],curve);
    assert_eq!(geometry::evaluate(&linked,&recipe,t()).unwrap().mesh,first.mesh);
    let mut bad=linked.clone();let mut c=curve.clone();c.knots[0].outgoing[2]=1.;cv::store(&mut bad,&source,c).unwrap();assert!(geometry::evaluate(&bad,&recipe,t()).is_err());
    let mut animated=linked.clone();let mut c=curve;c.knots[0].edit(0,4.,t(),true).unwrap();cv::store(&mut animated,&source,c).unwrap();assert!(geometry::evaluate(&animated,&recipe,t()).is_err());
}
#[test]
fn invalid_concave_and_reversing_curves_refuse_and_terminal_geometry_order(){
    let(mut d,shape,_)=fixture(true);let recipe=stack(&shape);
    let path=d.assets.iter_mut().find(|a|a.id==shape).unwrap().path_geometry.as_mut().unwrap();
    path.points[2]=[0.,60.];assert!(st::evaluate(&d,&recipe,t()).is_err(),"nonconvex anchor/curve must be refused, not hull replacement");
    let(d,shape,_)=fixture(true);let mut before=stack(&shape);
    let chip_bevel=st::evaluate(&d,&before,t()).unwrap();
    let groove=Step::FissureGroove{id:"groove".into(),paths:vec![GroovePath{knots:vec![GrooveKnot::new([-0.45,-0.3],22.,3.),GrooveKnot::new([0.1,0.15],24.,4.),GrooveKnot::new([0.5,0.4],20.,3.)]}],seed:31,irregularity:0.22,profile:1.1,planar_cap:false,bypass:false};
    let mut fissured=before.clone();fissured.steps.push(groove.clone());
    // The exact curved specimen hits the existing radial f32 guard; do not
    // bypass that certificate or fake the interior groove with a texture.
    assert!(st::evaluate(&d,&fissured,t()).err().unwrap().message.contains("Fissure could invert"));
    // Genuine signed front-plane ledge is separately certified on this same
    // curved chip/bevel result; it preserves local XY and adds real depth/raise.
    before.steps.push(Step::facet());let after=st::evaluate(&d,&before,t()).unwrap();closed(&after);
    assert_ne!(after.mesh.0,chip_bevel.mesh.0);assert!(after.mesh.1.len()>chip_bevel.mesh.1.len());
    assert!(after.mesh.0.iter().any(|p|p[2]>1.));
    assert!(after.mesh.0.iter().any(|p|p[2]< -0.5&&p[2]> -6.));
    assert!(after.mesh.0.iter().any(|p|p[2].abs()<1e-6));
    let wrong=Stack{source:before.source,steps:vec![groove,Step::bevel()]};
    assert!(st::evaluate(&d,&wrong,t()).err().unwrap().to_string().contains("post-groove bevel"));
}
#[test]
fn curved_all_bypassed_returns_exact_original_profile(){
    let(d,shape,_)=fixture(true);let mut s=stack(&shape);
    for step in &mut s.steps{match step{Step::FractureChip{bypass,..}|Step::EdgeBevel{bypass,..}=>*bypass=true,_=>unreachable!()}}
    let native=geometry::evaluate(&d,&Geometry::Shape(geometry::Profile::extrusion(shape,45.)),t()).unwrap();
    let out=st::evaluate(&d,&s,t()).unwrap();assert!(std::sync::Arc::ptr_eq(&native,&out));
}
#[test]
fn legacy_straight_reopens_exact_and_curve_edit_enrolls_one_undo(){
    let(d,shape,_)=fixture(false);
    let recipe=Geometry::StoneModifiers(stack(&shape));
    let(mut old,_)=geometry::add_recipe(&d,recipe.clone()).unwrap();
    old.required_features.retain(|f|f!=st::CURVED_PROFILE_FEATURE);
    old.validate().unwrap();let serialized=old.serialize().unwrap();
    assert_eq!(Document::parse(&serialized).unwrap(),old);
    let original=geometry::evaluate(&old,&recipe,t()).unwrap();
    let mut new=old.clone();let p=new.assets.iter_mut().find(|a|a.id==shape).unwrap().path_geometry.as_mut().unwrap();
    p.points[1]=[0.,15.];p.points[2]=[10.,1.];
    let mut session=Session::new(old.clone()).unwrap();session.apply(0,&[Command::ReplaceDocument{document:new}]).unwrap();
    assert!(session.document().required_features.iter().any(|f|f==st::CURVED_PROFILE_FEATURE));
    assert_ne!(geometry::evaluate(session.document(),&recipe,t()).unwrap().mesh,original.mesh);
    session.undo(session.revision()).unwrap();assert_eq!(session.document(),&old);
    assert_eq!(session.document().serialize().unwrap(),serialized);
}
