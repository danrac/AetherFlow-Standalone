use aetherflow_headless as af;
use af::{creative::workflow::{self,Edit},document::{Document,Time},editor,geometry,session::{Command,Session},workflows as wf};
use serde_json::{json,Value};
fn edit(actions:Vec<Value>,create:bool)->Edit{
 let mut value=json!({"workflowId":"rect-cut-ports","actions":actions});
 if create{value["createName"]=json!("Native multi-cut Boolean");}
 serde_json::from_value(value).unwrap()
}
fn add(id:&str,kind:&str,x:i32)->Value{json!({"action":"addNode","nodeId":id,"nodeKind":kind,"position":[x,0]})}
fn wire(src:&str,dst:&str,port:&str)->Value{json!({"action":"connect","fromNode":src,"fromPort":"Geometry","toNode":dst,"toInput":port})}
fn identity()->Value{json!({"translation":[0.,0.,0.],"scale":[1.,1.,1.],"rotation":[0.,0.,0.]})}
fn box_at(lo:[f64;3],hi:[f64;3])->Value{
 let translation:[f64;3]=std::array::from_fn(|i|(lo[i]+hi[i])*0.5);
 let scale:[f64;3]=std::array::from_fn(|i|(hi[i]-lo[i])/204.8);
 json!({"translation":translation,"scale":scale,"rotation":[0.,0.,0.]})
}
fn configure(id:&str,a:Value,cuts:&[Value])->Value{
 json!({"action":"configure","nodeId":id,"modeling":{"kind":"boolean","settings":{"operation":"difference","a":a,"b":cuts[0],"rectilinear":true,"extraTransforms":cuts[1..]}}})
}
fn apply(s:&mut Session,comp:&str,e:Edit)->af::Result<()>{
 workflow::check_scope(s.document(),comp,&e,&|_|false)?;
 s.apply(s.revision(),&[Command::CreativeWorkflowEdit{composition:comp.into(),edit:Box::new(e)}]).map(|_|())
}
fn inputs(d:&Document,node:&str)->Vec<Option<wf::Link>>{
 let book=wf::read(d).unwrap();book.workflows.iter().find(|w|w.id=="rect-cut-ports").unwrap().nodes.iter().find(|n|n.id==node).unwrap().inputs.clone()
}
fn actual_mesh(d:&Document)->std::sync::Arc<geometry::Evaluated>{
 let owner=af::live_geometry_output::owner(d,"rect-cut-ports","out").unwrap();
 let item=d.assets.iter().find(|a|a.id==owner.asset).unwrap();
 let g=geometry::recipe(item).unwrap();assert!(matches!(g,geometry::Geometry::MeshModifiers(_)));
 geometry::evaluate(d,g,Time::new(0,1).unwrap()).unwrap()
}
#[test]
fn mcp_multi_cut_configure_c_through_h_actual_native_commit_and_safe_shrink(){
 let d=editor::blank();let comp=d.composition().id.clone();let mut s=Session::new(d.clone()).unwrap();
 let cuts:Vec<Value>=(0..14).map(|i|{
  let x=-35.+(i%7)as f64*10.;let y=if i<7{-12.}else{4.};
  box_at([x,y,-3.],[x+4.,y+6.,1.])
 }).collect();
 let slab=box_at([-40.,-20.,-6.],[40.,20.,0.]);
 let ports=["Geometry A","Geometry B","Geometry C","Geometry D","Geometry E","Geometry F","Geometry G","Geometry H"];
 let mut actions=vec![add("cube","primitive_source",0),json!({"action":"configure","nodeId":"cube","primitive":{"kind":"cube","dimensions":[204.8,204.8,204.8],"segments":32,"color":[0.3,0.3,0.3]}}),add("first","boolean_geometry",200),configure("first",slab.clone(),&cuts[..7]),add("second","boolean_geometry",400),configure("second",identity(),&cuts[7..]),add("lip","edge_bevel",600),json!({"action":"configure","nodeId":"lip","modeling":{"kind":"stoneModifier","step":{"kind":"edgeBevel","id":"lip","width":0.3,"segments":3,"bypass":false}}}),add("out","geometry_output",800)];
 for (i,p) in ports.iter().enumerate(){actions.push(wire("cube","first",p));actions.push(wire(if i==0{"first"}else{"cube"},"second",p));}
 actions.extend([wire("second","lip","Geometry"),wire("lip","out","Geometry"),json!({"action":"createOutput","nodeId":"out"})]);
 assert!(actions.len()<=32);
 apply(&mut s,&comp,edit(actions,true)).unwrap();
 let initial=s.document().clone();
 for id in ["first","second"]{let i=inputs(&initial,id);assert_eq!(i.len(),8);assert!(i.iter().all(Option::is_some));}
 let native=actual_mesh(&initial);assert!(native.mesh.1.len()>12);assert!(native.normals.iter().flatten().any(|n|n[2]>0.1&&n[2]<0.99));
 assert_eq!(Document::parse(&initial.serialize().unwrap()).unwrap(),initial);
 let rev=s.revision();
 let err=apply(&mut s,&comp,edit(vec![configure("first",slab.clone(),&cuts[..6])],false)).unwrap_err();
 assert!(err.to_string().contains("Disconnect removed Boolean cutter inputs"));
 assert_eq!(s.revision(),rev);assert_eq!(s.document(),&initial);
 apply(&mut s,&comp,edit(vec![json!({"action":"disconnect","toNode":"first","toInput":"Geometry H"}),configure("first",slab,&cuts[..6])],false)).unwrap();
 let reduced=s.document().clone();assert_eq!(inputs(&reduced,"first"),inputs(&initial,"first")[..7]);
 assert_eq!(inputs(&reduced,"second"),inputs(&initial,"second"));
 assert_eq!(af::live_geometry_output::owner(&reduced,"rect-cut-ports","out"),af::live_geometry_output::owner(&initial,"rect-cut-ports","out"));
 assert_ne!(actual_mesh(&reduced).mesh.1.len(),native.mesh.1.len());
 assert_eq!(Document::parse(&reduced.serialize().unwrap()).unwrap(),reduced);
 s.undo(s.revision()).unwrap();assert_eq!(s.document(),&initial);
 s.redo(s.revision()).unwrap();assert_eq!(s.document(),&reduced);
 s.undo(s.revision()).unwrap();s.undo(s.revision()).unwrap();assert_eq!(s.document(),&d);
}
