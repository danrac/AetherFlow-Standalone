use aetherflow_headless as af;
use af::{document::{Document,Time},editor,geometry::{self,Geometry,Evaluated},stone_modifiers::{self as st,Source,Stack,Step,GroovePath,GrooveKnot},workflows as wf,session::{Command,Session},procedural_geometry::Region};
fn t()->Time{Time::new(0,1).unwrap()}
fn fixture()->(Document,String,Stack){
    let(mut d,shape,_)=af::shape_contents::create_item_layer_at(&editor::blank(),false,[0.,0.],[300.,145.]).unwrap();
    let path=d.assets.iter_mut().find(|a|a.id==shape).unwrap().path_geometry.as_mut().unwrap();
    path.points=[[4.,4.],[292.,2.],[298.,138.],[2.,143.]].into_iter().flat_map(|p|[p;3]).collect();
    path.points[1]=[0.,15.];path.points[2]=[10.,1.];
    d.validate().unwrap();
    let s=Stack{source:Source::Profile{shape:shape.clone(),depth:45.},steps:vec![
        Step::FractureChip{id:"chip".into(),seed:17,count:2,depth:5.,scale:1.,irregularity:0.6,front_only:true,focus:None,bypass:false},
        Step::EdgeBevel{id:"bevel".into(),width:3.,segments:1,profile:None,bypass:false}]};
    (d,shape,s)
}
fn groove(planar_cap:bool,width:f64,depth:f64)->Step{
    Step::FissureGroove{id:"groove".into(),paths:vec![GroovePath{knots:vec![
        GrooveKnot::new([-0.62,-0.35],width,depth*0.7),
        GrooveKnot::new([-0.21,-0.05],width*1.07,depth),
        GrooveKnot::new([0.10,-0.22],width*0.92,depth*0.9),
        GrooveKnot::new([0.55,0.31],width*0.95,depth*0.55)
    ]},GroovePath{knots:vec![
        GrooveKnot::new([0.10,-0.22],width*0.85,depth*0.9),
        GrooveKnot::new([0.16,0.05],width*0.8,depth*0.7),
        GrooveKnot::new([0.34,0.4],width*0.75,depth*0.4)
    ]}],seed:31,irregularity:0.5,profile:1.1,planar_cap,bypass:false}
}
fn closed(e:&Evaluated)->f64{
    let(v,f)=e.mesh.as_ref();let mut edges=std::collections::BTreeMap::new();let mut volume=0.;
    for(i,&[a,b,c])in f.iter().enumerate(){
        for(u,v)in[(a,b),(b,c),(c,a)]{edges.entry((u.min(v),u.max(v))).or_insert([0,0])[usize::from(u<v)]+=1;}
        let[[x,y,z],[a,b,c],[u,v,w]]=[a,b,c].map(|i|v[i].map(f64::from));
        let n=[(b-y)*(w-z)-(c-z)*(v-y),(c-z)*(u-x)-(a-x)*(w-z),(a-x)*(v-y)-(b-y)*(u-x)];
        assert!(n.iter().map(|q|q*q).sum::<f64>()>1e-18);
        if e.regions[i]==Region::Front{assert!(n[2]>0.);assert!(n[0].hypot(n[1])<=3.*n[2]+1e-10);}
        volume+=(x*(b*w-c*v)-y*(a*w-c*u)+z*(a*v-b*u))/6.;
        assert!(e.uvs[i].is_some_and(|uv|uv.iter().flatten().all(|v|v.is_finite())));
        assert!(e.normals[i].iter().all(|n|(n.iter().map(|v|v*v).sum::<f64>()-1.).abs()<1e-6));
    }
    assert!(edges.values().all(|e|*e==[1,1]));assert_eq!(v.len() as i64-edges.len() as i64+f.len() as i64,2);assert!(volume>0.);volume
}
#[test]
fn planar_fissure_actual_curved_chip_bevel_branch_geometry_save_reopen_undo(){
    let(d,shape,mut s)=fixture();let before=st::evaluate(&d,&s,t()).unwrap();
    s.steps.push(groove(true,28.,5.));
    let recipe=Geometry::StoneModifiers(s.clone());
    let actual=st::evaluate(&d,&s,t()).unwrap();
    let v0=closed(&before);let v1=closed(&actual);
    let front=before.mesh.0.iter().map(|p|p[2]).fold(f32::NEG_INFINITY,f32::max);
    let depth=actual.mesh.1.iter().zip(&actual.regions).filter(|(_,r)|**r==Region::Front).flat_map(|(f,_)|f.iter().map(|i|front-actual.mesh.0[*i][2])).fold(0.,f32::max);
    println!("before {} faces, volume {v0}; after {} faces, volume {v1}, incision {depth}",before.mesh.1.len(),actual.mesh.1.len());
    assert!(v0>v1&&v1>v0*0.93);assert!(depth>2.&&depth<=5.001);assert!(actual.mesh.1.len()>before.mesh.1.len()&&actual.mesh.1.len()<=8192);
    // Every original noncap vertex persists exactly, including the shared perimeter.
    let side=before.mesh.1.iter().zip(&before.regions).filter(|(_,r)|**r!=Region::Front).flat_map(|(f,_)|f.iter().map(|i|before.mesh.0[*i])).collect::<Vec<_>>();
    assert!(side.iter().all(|p|actual.mesh.0.contains(p)));
    assert!(std::sync::Arc::ptr_eq(&actual,&st::evaluate(&d,&s,t()).unwrap()));
    let (built,layer)=geometry::add_recipe(&d,recipe.clone()).unwrap();
    assert!(built.required_features.iter().any(|f|f==st::PLANAR_FISSURE_FEATURE));
    let asset=built.composition().layers.iter().find(|l|l.id==layer).unwrap().source.clone().unwrap();
    let(linked,wid)=af::modeling_nodes::attach_source_graph(&built,&asset).unwrap();
    let book=wf::read(&linked).unwrap();let w=book.workflows.iter().find(|w|w.id==wid).unwrap();
    assert!(w.nodes.iter().any(|n|matches!(&n.modeling, Some(af::modeling_nodes::Settings::StoneModifier{step}) if step.planar_fissure())));
    assert_eq!(d.assets.iter().find(|a|a.id==shape),linked.assets.iter().find(|a|a.id==shape));
    let mut changed=linked.clone();changed.assets.iter_mut().find(|a|a.id==shape).unwrap().path_geometry.as_mut().unwrap().points[2]=[16.,-2.];
    let mut session=Session::new(linked.clone()).unwrap();
    session.apply(0,&[Command::ReplaceDocument{document:changed}]).unwrap();
    let after=geometry::evaluate(session.document(),&recipe,t()).unwrap();closed(&after);assert_ne!(after.mesh,actual.mesh);
    let reopened=Document::parse(&session.document().serialize().unwrap()).unwrap();assert_eq!(geometry::evaluate(&reopened,&recipe,t()).unwrap().mesh,after.mesh);
    session.undo(session.revision()).unwrap();assert_eq!(session.document(),&linked);
    let mut missing=linked.clone();missing.required_features.retain(|f|f!=st::PLANAR_FISSURE_FEATURE);assert!(missing.validate().is_err());
}
#[test]
fn planar_fissure_refuses_unsafe_and_preserves_legacy_mode(){
    let(d,_,mut s)=fixture();
    s.steps.push(groove(false,28.,5.));let old=st::evaluate(&d,&s,t()).err().unwrap();assert!(old.message.contains("f32 radial facet"));
    let mut shallow=s.clone();shallow.steps[2]=groove(true,28.,5.);
    let out=st::evaluate(&d,&shallow,t()).unwrap();closed(&out);
    shallow.steps[2]=groove(true,28.,30.);assert!(st::evaluate(&d,&shallow,t()).err().unwrap().message.contains("40%"));
    shallow.steps[2]=groove(true,2.,15.);assert!(st::evaluate(&d,&shallow,t()).is_err());
    shallow.steps[2]=groove(true,28.,5.);shallow.steps.swap(1,2);assert!(st::evaluate(&d,&shallow,t()).err().unwrap().message.contains("post-groove bevel"));
    let serialized=serde_json::to_value(&s.steps[2]).unwrap();assert!(serialized.get("planarCap").is_none());
    let old:Step=serde_json::from_value(serialized).unwrap();assert!(!old.planar_fissure());
}
