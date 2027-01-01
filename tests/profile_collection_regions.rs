use aetherflow_headless as af;
use af::{curve3d::{self as cv,CurvePreset},document::{Document,Time},geometry::{self,Geometry,Evaluated},modeling_nodes::Settings,profile_collection::{self as pc,Operation},workflows as wf,session::{Command,Session}};
fn t()->Time{Time::new(0,1).unwrap()}
fn fixture()->(Document,Vec<String>){
    let mut d=af::editor::blank();let mut ids=vec![];
    for k in 0..3{
        let (mut next,l)=cv::create_preset(&d,CurvePreset::Circle).unwrap();
        let id=next.composition().layers.iter().find(|x|x.id==l).unwrap().source.clone().unwrap();
        let points=[[4.,4.],[292.,2.],[298.,138.],[2.,143.]];
        let point=|p:[f64;2]|[(p[0]-150.)*(1.-k as f64*0.06),(p[1]-72.5)*(1.-k as f64*0.05),0.];
        let knots=points.into_iter().enumerate().map(|(i,p)|{
            let mut q=cv::Knot::new((i+1)as u32,point(p));
            if i==0{q.incoming=cv::sub(point([0.,15.]),q.anchor);q.outgoing=cv::sub(point([10.+k as f64*2.,1.]),q.anchor);}
            q
        }).collect();
        cv::store(&mut next,&id,cv::Curve{closed:true,knots,up:[0.,0.,1.]}).unwrap();
        next.validate().unwrap();ids.push(id);d=next;
    }
    (d,ids)
}
fn link(d:&Document,w:&mut wf::Workflow,to:&str,i:usize,node:&str,port:&str){
    wf::connect_in_document(d,w,to,i,Some(wf::Link{node:node.into(),port:port.into()})).unwrap();
}
fn graph(d:&Document,ids:&[String],kind:&str)->(wf::Workflow,String,String,String){
    let mut w=wf::new_workflow("native-profiles","Native Collection Layout");w.width=d.composition().width;w.height=d.composition().height;
    let mut guides=vec![];
    for id in ids{let mut n=wf::new_node(&w,"curve_guide");wf::bind(d,&mut n,id).unwrap();guides.push(n.id.clone());w.nodes.push(n);}
    let mut n=wf::new_node(&w,"profile_collection");n.modeling=Some(Settings::ProfileCollection{offsets:[[-180.,0.],[180.,0.],[0.,180.],[0.,-180.]]});let collection=n.id.clone();w.nodes.push(n);
    for (i,id) in guides.iter().enumerate(){link(d,&mut w,&collection,i,id,"Profile");}
    let mut op=wf::new_node(&w,if kind=="stone"{"profile_extrude"}else{kind});
    if kind=="stone"{op.modeling=Some(Settings::ProfileExtrude{depth:45.,animation:None,side_tint:[1.;3]});}
    let operation=op.id.clone();w.nodes.push(op);link(d,&mut w,&operation,0,&collection,"Profile Collection");
    let terminal=if kind=="stone"{
        let mut n=wf::new_node(&w,"fracture_chip");n.modeling=Some(Settings::StoneModifier{step:af::stone_modifiers::Step::FractureChip{id:"chip".into(),seed:17,count:2,depth:5.,scale:1.,irregularity:0.6,front_only:true,focus:None,bypass:false}});
        let chip=n.id.clone();w.nodes.push(n);link(d,&mut w,&chip,0,&operation,"Geometry");
        let mut n=wf::new_node(&w,"edge_bevel");n.modeling=Some(Settings::StoneModifier{step:af::stone_modifiers::Step::EdgeBevel{id:"bevel".into(),width:3.,segments:1,profile:None,bypass:false}});
        let bevel=n.id.clone();w.nodes.push(n);link(d,&mut w,&bevel,0,&chip,"Geometry");bevel
    }else{operation.clone()};
    let n=wf::new_node(&w,"geometry_output");let output=n.id.clone();w.nodes.push(n);link(d,&mut w,&output,0,&terminal,"Geometry");
    (w,output,collection,operation)
}
fn recipe(d:&Document,asset:&str)->pc::Recipe{
    let Geometry::ProfileCollection(r)=geometry::recipe(d.assets.iter().find(|a|a.id==asset).unwrap()).unwrap() else{panic!("Expected actual collection native recipe")};r.clone()
}
fn topology(g:&Evaluated,closed:bool,components:usize){
    let(v,f)=g.mesh.as_ref();
    let mut edges=std::collections::BTreeMap::new();
    let mut adj=vec![Vec::new();v.len()];
    for (i,&[a,b,c]) in f.iter().enumerate(){
        assert!(g.uvs[i].is_some());assert!(g.normals[i].iter().all(|n|(n.iter().map(|x|x*x).sum::<f64>()-1.).abs()<1e-5));
        for(u,v)in[(a,b),(b,c),(c,a)]{edges.entry((u.min(v),u.max(v))).or_insert([0,0])[usize::from(u<v)]+=1;adj[u].push(v);adj[v].push(u);}
    }
    assert!(edges.values().all(|e|if closed{*e==[1,1]}else{e[0]<=1&&e[1]<=1&&e[0]+e[1]>=1}));
    assert_eq!(v.len() as i64-edges.len() as i64+f.len() as i64,(components*if closed{2}else{1}) as i64);
    let mut seen=std::collections::BTreeSet::new();let mut count=0;
    for i in 0..v.len(){if seen.contains(&i){continue}count+=1;let mut pending=vec![i];while let Some(j)=pending.pop(){if seen.insert(j){pending.extend(&adj[j]);}}}
    assert_eq!(count,components);
}

fn add(w:&mut wf::Workflow,kind:&str)->String{let n=wf::new_node(w,kind);let id=n.id.clone();w.nodes.push(n);id}
fn node<'a>(w:&'a mut wf::Workflow,id:&str)->&'a mut wf::Node{w.nodes.iter_mut().find(|n|n.id==id).unwrap()}
fn material(w:&mut wf::Workflow,color:[f64;3])->String{let id=add(w,"material");let m=node(w,&id).material.as_mut().unwrap();m.color=color;m.roughness=0.75;id}
fn set(d:&Document,w:&mut wf::Workflow,geom:&str,m:&str,selection:Option<&str>)->String{
 let id=add(w,"set_material");if selection.is_some(){let n=node(w,&id);n.material_face_selection=true;n.inputs.resize(wf::inputs(n).len(),None);}
 link(d,w,&id,0,geom,"Geometry");link(d,w,&id,1,m,"Material");if let Some(s)=selection{link(d,w,&id,2,s,"Face Selection");}id
}
fn select(d:&Document,w:&mut wf::Workflow,geom:&str,index:usize)->String{
 let id=add(w,"select_profile_regions");node(w,&id).modeling=Some(Settings::ProfileRegions{regions:af::geometry_material::range_profile_regions(index,index).unwrap()});
 link(d,w,&id,0,geom,"Geometry");id
}
fn add_materials(d:&Document,w:&mut wf::Workflow,out:&str)->(String,String){
 let geom=node(w,out).inputs[0].as_ref().unwrap().node.clone();
 let base=material(w,[0.22,0.23,0.26]);let all=set(d,w,&geom,&base,None);
 let front=material(w,[0.82,0.04,0.03]);let f=select(d,w,&geom,0);let front=set(d,w,&all,&front,Some(&f));
 let side=material(w,[0.04,0.78,0.05]);let ss=select(d,w,&geom,2);let side=set(d,w,&front,&side,Some(&ss));
 link(d,w,out,0,&side,"Geometry");(f,ss)
}
fn accepted_stone(d:&mut Document,id:&str){
 let points=[[4.,4.],[292.,2.],[298.,138.],[2.,143.]];
 let point=|p:[f64;2]|[p[0]-150.,p[1]-72.5,0.];
 let knots=points.into_iter().enumerate().map(|(i,p)|{
  let mut q=cv::Knot::new((i+1)as u32,point(p));
  if i==0{q.incoming=cv::sub(point([0.,15.]),q.anchor);q.outgoing=cv::sub(point([16.,-2.]),q.anchor);}
  q
 }).collect();
 cv::store(d,id,cv::Curve{closed:true,knots,up:[0.,0.,1.]}).unwrap();
}
#[test]
fn actual_closed_collection_profile_regions_shared_across_real_independent_members(){
 for kind in ["profile_extrude","bevel_profile","stone"]{
  let(mut d,ids)=fixture();
  if kind=="stone"{accepted_stone(&mut d,&ids[2]);}
  if kind=="bevel_profile"{
   for(i,id)in ids.iter().enumerate(){let mut c=CurvePreset::Circle.curve();
    for k in &mut c.knots{for ax in 0..2{let scale=0.56-i as f64*0.03;k.anchor[ax]*=scale;k.incoming[ax]*=scale;k.outgoing[ax]*=scale;}}
    cv::store(&mut d,id,c).unwrap();
   }
  }
  d.composition_mut().width=960;d.composition_mut().height=540;
  let bg=d.composition_mut().layers.iter_mut().find(|l|l.id=="solid-blue").unwrap();bg.size=[960.,540.];bg.color_linear=[0.035,0.035,0.035,1.];
  let(mut w,out,collection,_)=graph(&d,&ids,kind);let(f,s)=add_materials(&d,&mut w,&out);
  assert_eq!(af::geometry_material::face_selection_count(&d,&w,&f).unwrap(),3);assert_eq!(af::geometry_material::face_selection_count(&d,&w,&s).unwrap(),3);
  let originals=cv::items(&d).unwrap();wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
  let(mut built,b)=af::live_geometry_output::create(&d,&w.id,&out).unwrap();assert_eq!(cv::items(&built).unwrap(),originals);assert_eq!(built.compositions.len(),d.compositions.len());
  let l=built.composition_mut().layers.iter_mut().find(|l|l.id==b.layer).unwrap();let tr=l.object_transform.as_mut().unwrap();tr.position=[480.,315.,0.];tr.rotation=[8.,16.,-3.];tr.scale=[1.12;3];
  let slots=af::face_materials::profile_slots(&built,&b.layer);
  assert_eq!(slots.iter().map(|s|s.region).collect::<Vec<_>>(),vec![af::face_materials::ProfileRegion::Front,af::face_materials::ProfileRegion::Side]);
  let r=recipe(&built,&b.asset);let g=Geometry::ProfileCollection(r.clone());let e=geometry::evaluate(&built,&g,t()).unwrap();topology(&e,true,3);
  let mut start=0;
  for m in &r.members{let part=geometry::evaluate(&built,&r.member_recipe(m).unwrap(),t()).unwrap();let n=part.mesh.1.len();
   assert_eq!(&e.regions[start..start+n],part.regions.as_slice());
   for r in [af::procedural_geometry::Region::Front,af::procedural_geometry::Region::Back,af::procedural_geometry::Region::Side]{assert!(part.regions.contains(&r));}
   start+=n;
  }
  assert_eq!(start,e.mesh.1.len());
  let im=af::render::at_time(&built,t()).unwrap();
  // Separate actual visible windows verify all three components receive the
  // homologous Front red and Side green, not just one aggregate member.
  let windows=[(0,480,180,540),(480,960,180,540),(200,760,0,180)];
  let mut counts=vec![];
  for (x0,x1,y0,y1) in windows{
   let mut red=0;let mut green=0;
   for y in y0..y1{for x in x0..x1{let p=im.pixels[(y*960+x) as usize];if p[0]>p[1]*1.6&&p[0]>p[2]*1.6&&p[0]>0.03{red+=1}if p[1]>p[0]*1.6&&p[1]>p[2]*1.6&&p[1]>0.03{green+=1}}}
   counts.push((red,green));assert!(red>100&&green>20,"{kind} window {x0},{y0}: red {red} green {green}");
  }
  println!("{kind} actual region materials across 3 closed components, {} tris, visible window red/green {counts:?}",e.mesh.1.len());
  let mut changed=built.clone();let mut book=wf::read(&changed).unwrap();let Some(Settings::ProfileCollection{offsets})=&mut node(&mut book.workflows[0],&collection).modeling else{panic!()};offsets[2][1]+=10.;
  wf::store(&mut changed,&book).unwrap();let mut session=Session::new(built.clone()).unwrap();session.apply(0,&[Command::ReplaceDocument{document:changed}]).unwrap();
  let now=session.document();assert_eq!(af::face_materials::profile_slots(now,&b.layer),slots);assert_eq!(af::live_geometry_output::owner(now,&w.id,&out),Some(b.clone()));
  let reopened=Document::parse(&now.serialize().unwrap()).unwrap();assert_eq!(reopened,*now);session.undo(session.revision()).unwrap();assert_eq!(session.document(),&built);
 }
}
#[test]
fn open_fill_collection_not_assigned_profile_semantic_regions(){
 let(mut d,ids)=fixture();let(mut w,out,_,_)=graph(&d,&ids,"fill_profile");let(f,_)=add_materials(&d,&mut w,&out);
 assert!(af::geometry_material::face_selection_count(&d,&w,&f).is_err());
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();assert!(af::live_geometry_output::create(&d,&w.id,&out).is_err());
}

#[test]
#[ignore="exclusive native Metal Profile Collection semantic material visual proof"]
fn native_gpu_shared_profile_collection_regions_visible_all_members(){
 let(mut d,ids)=fixture();accepted_stone(&mut d,&ids[2]);
 d.composition_mut().width=960;d.composition_mut().height=540;d.composition_mut().scene_samples=4;af::editor::feature(&mut d,"scene-antialias.v1");
 let bg=d.composition_mut().layers.iter_mut().find(|l|l.id=="solid-blue").unwrap();bg.size=[960.,540.];bg.color_linear=[0.025,0.03,0.045,1.];
 for(i,id)in ids.iter().enumerate(){let label=format!("Stone profile {}",["A","B","C"][i]);d.assets.iter_mut().find(|a|a.id==*id).unwrap().name=label.clone();d.composition_mut().layers.iter_mut().find(|l|l.source.as_ref()==Some(id)).unwrap().name=label;}
 let(mut w,out,_,_)=graph(&d,&ids,"stone");let(f,s)=add_materials(&d,&mut w,&out);
 assert_eq!(af::geometry_material::face_selection_count(&d,&w,&f).unwrap(),3);assert_eq!(af::geometry_material::face_selection_count(&d,&w,&s).unwrap(),3);
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();let(mut built,owner)=af::live_geometry_output::create(&d,&w.id,&out).unwrap();
 let tr=built.composition_mut().layers.iter_mut().find(|l|l.id==owner.layer).unwrap().object_transform.as_mut().unwrap();tr.position=[480.,315.,0.];tr.rotation=[8.,16.,-3.];tr.scale=[1.12;3];
 let root=std::path::PathBuf::from(std::env::var_os("AF_COLLECTION_REGION_PROOFS").expect("diagnostic output directory"));
 af::gpu_scene::take_used();let timer=std::time::Instant::now();let im=af::render::at_time_gpu_cancelable(&built,t(),&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());
 let mut counts=vec![];
 for(x0,x1,y0,y1)in[(0,480,180,540),(480,960,180,540),(200,760,0,180)]{
  let(mut red,mut green)=(0,0);
  for y in y0..y1{for x in x0..x1{let p=im.pixels[(y*960+x)as usize];if p[0]>p[1]*1.6&&p[0]>p[2]*1.6&&p[0]>0.03{red+=1}if p[1]>p[0]*1.6&&p[1]>p[2]*1.6&&p[1]>0.03{green+=1}}}
  counts.push((red,green));assert!(red>100&&green>20);
 }
 println!("Native GPU 960x540 AA4 actual 3-member Profile region material counts {counts:?}, elapsed {:?}",timer.elapsed());
 std::fs::write(root.join("three-stones-profile-region-materials.png"),af::render::png_bytes(&im).unwrap()).unwrap();
 std::fs::write(root.join("three-stones-profile-region-materials.afp"),built.serialize().unwrap()).unwrap();
}
