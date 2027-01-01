use aetherflow_headless as af;
use af::{animation_nodes::{self as anim,Mode,Target},motion_math::{self as math,Dimension,Operator,Settings,Value},document::{Document,Time},workflows as wf};
fn t(s:i64)->Time{Time::new(s,1).unwrap()}
fn add(w:&mut wf::Workflow,kind:&str)->String{let n=wf::new_node(w,kind);let id=n.id.clone();w.nodes.push(n);id}
fn node<'a>(w:&'a mut wf::Workflow,id:&str)->&'a mut wf::Node{w.nodes.iter_mut().find(|n|n.id==id).unwrap()}
fn set(w:&mut wf::Workflow,id:&str,settings:Settings){let m=node(w,id).motion.as_mut().unwrap();m.math_settings=Some(settings);m.mode=Mode::Absolute;}
fn wire(d:&Document,w:&mut wf::Workflow,to:&str,label:&str,from:&str,port:&str){let index=wf::inputs(node(w,to)).iter().position(|p|*p==label).unwrap();wf::connect_in_document(d,w,to,index,Some(wf::Link{node:from.into(),port:port.into()})).unwrap();}
fn signal(w:&wf::Workflow,n:&str,p:&str,time:f64)->Option<Value>{math::expression(w,&wf::Link{node:n.into(),port:p.into()}).unwrap().value(time)}
#[test]
fn all_native_operators_scalar_vector_broadcast_and_zero_divide(){
    let a=Value::Vector([2.,4.,6.]);let b=Value::Scalar(2.);
    for (op,ab,ba) in [(Operator::Add,[4.,6.,8.],[4.,6.,8.]),(Operator::Subtract,[0.,2.,4.],[0.,-2.,-4.]),(Operator::Multiply,[4.,8.,12.],[4.,8.,12.]),(Operator::Divide,[1.,2.,3.],[1.,0.5,1./3.])]{
        assert_eq!(a.binary(op,&b),Some(Value::Vector(ab)));assert_eq!(b.binary(op,&a),Some(Value::Vector(ba)));
        assert!(matches!(b.binary(op,&b),Some(Value::Scalar(_))));
    }
    assert_eq!(a.binary(Operator::Divide,&Value::Vector([0.,2.,1e-14])),Some(Value::Vector([0.,2.,0.])));
    assert_eq!(a.binary(Operator::Multiply,&Value::Vector([3.,5.,7.])),Some(Value::Vector([6.,20.,42.])));
}
#[test]
fn native_graph_vector_math_animated_components_bind_actual_object_without_keys(){
    let(mut d,lid)=af::starter::default_cube().unwrap();let comp=d.composition().id.clone();let mut w=wf::new_workflow("native-motion-math","Native Motion Math");
    let l=add(&mut w,"animation_linear");{let m=node(&mut w,&l).motion.as_mut().unwrap();m.from=2.;m.to=6.;m.start=0.;m.end=2.;m.hold=true;}
    let c=add(&mut w,"motion_value");set(&mut w,&c,Settings::Value{value:3.});
    let v=add(&mut w,"motion_vector");set(&mut w,&v,Settings::Vector{values:[1.,2.,5.]});
    let m=add(&mut w,"motion_math");set(&mut w,&m,Settings::Math{operator:Operator::Multiply,output:Dimension::Vector,a:Value::Vector([1.;3]),b:Value::Scalar(1.)});
    let o=add(&mut w,"object_layer");wf::bind(&d,node(&mut w,&o),&comp).unwrap();wf::bind_object_layer(&d,node(&mut w,&o),Some(&lid)).unwrap();
    wire(&d,&mut w,&v,"Motion X Input",&l,"Motion");wire(&d,&mut w,&v,"Motion Y Input",&c,"Motion");
    wire(&d,&mut w,&m,"Motion A",&v,"Motion Vector");wire(&d,&mut w,&m,"Motion B",&l,"Motion");
    for (axis,port) in [("Position X","Motion X"),("Position Y","Motion Y"),("Position Z","Motion Z")]{wire(&d,&mut w,&o,axis,&m,port);}
    assert_eq!(signal(&w,&m,"Motion Vector",0.),Some(Value::Vector([4.,6.,10.])));
    assert_eq!(signal(&w,&m,"Motion Vector",1.),Some(Value::Vector([16.,12.,20.])));
    assert_eq!(signal(&w,&m,"Motion Z",2.),Some(Value::Scalar(30.)));
    let authored=d.clone();let old_tracks=d.composition().layers.iter().find(|l|l.id==lid).unwrap().tracks.clone();
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();d.validate().unwrap();
    let layer=d.composition().layers.iter().find(|l|l.id==lid).unwrap();assert_eq!(layer.tracks,old_tracks);
    assert_eq!(layer.animation_nodes.len(),3);
    assert_eq!(af::evaluate::object_transform(layer,t(1)).unwrap().unwrap().position,[16.,12.,20.]);
    let saved=Document::parse(&d.serialize().unwrap()).unwrap();
    assert_eq!(saved,d);
    let mut session=af::session::Session::new(authored.clone()).unwrap();
    let r=session.apply(session.revision(),&[af::session::Command::ReplaceDocument{document:d.clone()}]).unwrap();
    let r=session.undo(r).unwrap();assert_eq!(session.snapshot().document,authored);
    session.redo(r).unwrap();assert_eq!(session.snapshot().document,d);
    let layer=saved.composition().layers.iter().find(|l|l.id==lid).unwrap();
    assert_eq!(anim::channel(layer,Target::Position,0,2.,0.,true),36.);
    // Ordered noncommutative operation and muted branch propagation.
    set(&mut w,&m,Settings::Math{operator:Operator::Subtract,output:Dimension::Vector,a:Value::Vector([1.;3]),b:Value::Scalar(1.)});
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
    assert_eq!(signal(&w,&m,"Motion Vector",1.),Some(Value::Vector([0.,-1.,1.])));
    node(&mut w,&l).muted=true;wf::store(&mut d,&wf::Book{version:1,workflows:vec![w]}).unwrap();d.validate().unwrap();
    assert!(d.composition().layers.iter().find(|l|l.id==lid).unwrap().animation_nodes.is_empty());
}
#[test]
fn native_math_graph_scalar_output_and_vector_division_explicit_types(){
    let d=af::editor::blank();let mut w=wf::new_workflow("native-math-scalar","Scalar and Vector");
    let a=add(&mut w,"motion_value");set(&mut w,&a,Settings::Value{value:7.});
    let b=add(&mut w,"motion_value");set(&mut w,&b,Settings::Value{value:2.});
    let m=add(&mut w,"motion_math");set(&mut w,&m,Settings::Math{operator:Operator::Subtract,output:Dimension::Scalar,a:Value::Scalar(0.),b:Value::Scalar(0.)});
    wire(&d,&mut w,&m,"Motion A",&a,"Motion");wire(&d,&mut w,&m,"Motion B",&b,"Motion");assert_eq!(signal(&w,&m,"Motion",0.),Some(Value::Scalar(5.)));
    let v=add(&mut w,"motion_vector");set(&mut w,&v,Settings::Vector{values:[0.,2.,4.]});
    let index=wf::inputs(node(&mut w,&m)).iter().position(|p|*p=="Motion B").unwrap();
    assert!(wf::connect_in_document(&d,&mut w,&m,index,Some(wf::Link{node:v.clone(),port:"Motion Vector".into()})).is_err());
    set(&mut w,&m,Settings::Math{operator:Operator::Divide,output:Dimension::Vector,a:Value::Scalar(7.),b:Value::Vector([1.;3])});
    wire(&d,&mut w,&m,"Motion B",&v,"Motion Vector");assert_eq!(signal(&w,&m,"Motion Vector",0.),Some(Value::Vector([0.,3.5,1.75])));
    let next=add(&mut w,"motion_math");set(&mut w,&next,Settings::Math{operator:Operator::Add,output:Dimension::Vector,a:Value::Vector([1.;3]),b:Value::Scalar(2.)});
    wire(&d,&mut w,&next,"Motion A",&m,"Motion Vector");
    assert_eq!(signal(&w,&next,"Motion Vector",0.),Some(Value::Vector([2.,5.5,3.75])));
    assert_eq!(signal(&w,&next,"Motion Y",0.),Some(Value::Scalar(5.5)));
}
#[test]
fn scoped_mcp_motion_math_actual_native_graph_authoring(){
    let(d,lid)=af::starter::default_cube().unwrap();let comp=d.composition().id.clone();
    let edit:af::creative::workflow::Edit=serde_json::from_value(serde_json::json!({"workflowId":"mcp-math","createName":"Native MCP Math","actions":[
       {"action":"addNode","nodeId":"source","nodeKind":"animation_linear","position":[0,0]},
       {"action":"configureMotion","nodeId":"source","start":0,"end":2,"from":10,"to":30,"hold":true},
       {"action":"addNode","nodeId":"math","nodeKind":"motion_math","position":[100,0]},
       {"action":"configureMotion","nodeId":"math","mode":"absolute","settings":{"kind":"math","operator":"multiply","output":"scalar","a":1,"b":2}},
       {"action":"addNode","nodeId":"object","nodeKind":"object_layer","position":[200,0]},
       {"action":"bindLayer","nodeId":"object","layerId":lid},
       {"action":"connect","fromNode":"source","fromPort":"Motion","toNode":"math","toInput":"Motion A"},
       {"action":"connect","fromNode":"math","fromPort":"Motion","toNode":"object","toInput":"Position X"}]})).unwrap();
    af::creative::workflow::check_scope(&d,&comp,&edit,&|_|true).unwrap();
    let d=af::creative::workflow::apply(&d,&comp,&edit).unwrap();d.validate().unwrap();
    let l=d.composition().layers.iter().find(|l|l.id==lid).unwrap();assert_eq!(af::evaluate::object_transform(l,t(1)).unwrap().unwrap().position[0],40.);
    assert!(af::creative::workflow::catalog().as_array().unwrap().iter().any(|n|n["kind"]=="motion_math"));
    assert!(af::creative::workflow::inspect(&d,&comp,&|_|true).unwrap().to_string().contains("multiply"));
}
#[test]
fn legacy_motion_serialization_has_no_new_fields_and_preserves_values(){
    for k in [anim::Kind::Sine,anim::Kind::Noise,anim::Kind::Linear]{
        let m=anim::Motion::new(k);let bytes=serde_json::to_string(&m).unwrap();
        assert!(!bytes.contains("mathSettings"));assert!(!bytes.contains("expression"));
        let round:anim::Motion=serde_json::from_str(&bytes).unwrap();assert_eq!(round,m);assert_eq!(round.signal(0.5),m.signal(0.5));
    }
}
