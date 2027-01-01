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
#[test]
fn actual_three_curve_layout_shared_fill_extrude_bevel_and_stone(){
    for kind in ["fill_profile","profile_extrude","bevel_profile","stone"]{
        let (mut d,ids)=fixture();
        // Ordinary bevel remains the stricter existing solver; the exact
        // custom curved outline requires the certified Stone convex path.
        if kind=="bevel_profile"{
            let (invalid,out,_,_)=graph(&d,&ids,kind);wf::store(&mut d,&wf::Book{version:1,workflows:vec![invalid.clone()]}).unwrap();
            assert!(af::live_geometry_output::create(&d,&invalid.id,&out).err().unwrap().contains("member 1"));
            for (i,id) in ids.iter().enumerate(){
                let mut curve=CurvePreset::Circle.curve();
                for k in &mut curve.knots{for axis in 0..2 {let scale=0.56-i as f64*0.03;k.anchor[axis]*=scale;k.incoming[axis]*=scale;k.outgoing[axis]*=scale;}}
                cv::store(&mut d,id,curve).unwrap();
            }
        }
        if kind=="stone"{
            let (invalid,out,_,_)=graph(&d,&ids,kind);wf::store(&mut d,&wf::Book{version:1,workflows:vec![invalid.clone()]}).unwrap();
            assert!(af::live_geometry_output::create(&d,&invalid.id,&out).err().unwrap().contains("member 3"));
            // Independently author a third certified curved outline (the
            // prior HOLLOW accepted handle edit), never omit the failed member.
            let points=[[4.,4.],[292.,2.],[298.,138.],[2.,143.]];
            let point=|p:[f64;2]|[p[0]-150.,p[1]-72.5,0.];
            let knots=points.into_iter().enumerate().map(|(i,p)|{
                let mut q=cv::Knot::new((i+1)as u32,point(p));
                if i==0{q.incoming=cv::sub(point([0.,15.]),q.anchor);q.outgoing=cv::sub(point([16.,-2.]),q.anchor);}
                q
            }).collect();
            cv::store(&mut d,&ids[2],cv::Curve{closed:true,knots,up:[0.,0.,1.]}).unwrap();
        }
        let originals=cv::items(&d).unwrap();
        let (w,out,_,_)=graph(&d,&ids,kind);wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
        assert!(d.required_features.iter().any(|f|f==pc::FEATURE));
        let (built,owner)=af::live_geometry_output::create(&d,&w.id,&out).unwrap();
        assert_eq!(built.compositions.len(),d.compositions.len());assert_eq!(built.assets.len(),d.assets.len()+1);
        assert_eq!(cv::items(&built).unwrap(),originals);
        let r=recipe(&built,&owner.asset);assert_eq!(r.members.iter().map(|m|m.source.clone()).collect::<Vec<_>>(),ids);
        let g=Geometry::ProfileCollection(r.clone());let e=geometry::evaluate(&built,&g,t()).unwrap();topology(&e,kind!="fill_profile",3);
        assert!(std::sync::Arc::ptr_eq(&e,&geometry::evaluate(&built,&g,t()).unwrap()));
        let mut vbase=0;let mut fbase=0;let mut individual=0;
        for m in &r.members{
            let a=geometry::evaluate(&built,&r.member_recipe(m).unwrap(),t()).unwrap();
            for (j,p) in a.mesh.0.iter().enumerate(){
                assert_eq!(e.mesh.0[vbase+j],[(f64::from(p[0])-a.center[0]+m.offset[0])as f32,(f64::from(p[1])-a.center[1]+m.offset[1])as f32,p[2]]);
            }
            assert_eq!(&e.uvs[fbase..fbase+a.mesh.1.len()],a.uvs.as_slice());
            assert_eq!(&e.normals[fbase..fbase+a.mesh.1.len()],a.normals.as_slice());
            vbase+=a.mesh.0.len();fbase+=a.mesh.1.len();individual+=a.mesh.1.len();
        }
        assert_eq!(individual,e.mesh.1.len());
        println!("{kind}: {} vertices {} triangles; components3, owner {}",e.mesh.0.len(),individual,owner.layer);
        let reopened=Document::parse(&built.serialize().unwrap()).unwrap();assert_eq!(recipe(&reopened,&owner.asset),r);assert_eq!(af::live_geometry_output::owner(&reopened,&w.id,&out),Some(owner.clone()));
        assert_eq!(af::live_geometry_output::create(&reopened,&w.id,&out).unwrap().0,reopened);
    }
}
#[test]
fn collection_live_graph_placement_edits_and_original_curve_invalidate_only_changed(){
    let(mut d,ids)=fixture();let(w,out,collection,operation)=graph(&d,&ids,"profile_extrude");
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
    let(built,owner)=af::live_geometry_output::create(&d,&w.id,&out).unwrap();
    let base=recipe(&built,&owner.asset);let first=geometry::evaluate(&built,&Geometry::ProfileCollection(base.clone()),t()).unwrap();
    let unaffected=geometry::evaluate(&built,&base.member_recipe(&base.members[1]).unwrap(),t()).unwrap();
    let mut changed=built.clone();let mut curve=cv::items(&changed).unwrap().remove(&ids[0]).unwrap();curve.knots[0].outgoing[0]+=3.;cv::store(&mut changed,&ids[0],curve).unwrap();
    let mut session=Session::new(built.clone()).unwrap();session.apply(0,&[Command::ReplaceDocument{document:changed}]).unwrap();
    let next=geometry::evaluate(session.document(),&Geometry::ProfileCollection(base.clone()),t()).unwrap();assert_ne!(next.mesh,first.mesh);topology(&next,true,3);
    assert!(std::sync::Arc::ptr_eq(&unaffected,&geometry::evaluate(session.document(),&base.member_recipe(&base.members[1]).unwrap(),t()).unwrap()));
    let mut edited=session.document().clone();let mut book=wf::read(&edited).unwrap();let w=&mut book.workflows[0];
    let Some(Settings::ProfileCollection{offsets})=&mut w.nodes.iter_mut().find(|n|n.id==collection).unwrap().modeling else{panic!()};offsets[2][1]+=35.;
    let Some(Settings::ProfileExtrude{depth,..})=&mut w.nodes.iter_mut().find(|n|n.id==operation).unwrap().modeling else{panic!()};*depth=35.;
    wf::store(&mut edited,&book).unwrap();session.apply(session.revision(),&[Command::ReplaceDocument{document:edited}]).unwrap();
    let latest=recipe(session.document(),&owner.asset);assert_eq!(latest.members[2].offset,[0.,215.]);assert!(matches!(latest.operation,Operation::Extrude{depth:35.,..}));
    assert_eq!(af::live_geometry_output::owner(session.document(),&book.workflows[0].id,&out),Some(owner.clone()));
    let reopened=Document::parse(&session.document().serialize().unwrap()).unwrap();assert_eq!(recipe(&reopened,&owner.asset),latest);
    session.undo(session.revision()).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.document(),&built);
    // Invalid overlap graph edit and invalid source input must refuse, keeping authored/live owner intact.
    let mut bad=built.clone();let mut b=wf::read(&bad).unwrap();let Some(Settings::ProfileCollection{offsets})=&mut b.workflows[0].nodes.iter_mut().find(|n|n.id==collection).unwrap().modeling else{panic!()};offsets[1]=offsets[0];
    assert!(wf::store(&mut bad,&b).unwrap_err().contains("overlaps"));
    let mut bad=built.clone();let mut c=cv::items(&bad).unwrap().remove(&ids[0]).unwrap();c.closed=false;cv::store(&mut bad,&ids[0],c).unwrap();assert!(session.apply(session.revision(),&[Command::ReplaceDocument{document:bad}]).is_err());assert_eq!(session.document(),&built);
}
#[test]
fn collection_rejects_unsupported_socket_duplicate_missing_version_and_invalid_member(){
    let(mut d,ids)=fixture();let(mut w,out,collection,_)=graph(&d,&ids[..2],"profile_extrude");
    let n=wf::new_node(&w,"sweep_profile");let sweep=n.id.clone();w.nodes.push(n);
    assert!(wf::connect_in_document(&d,&mut w,&sweep,0,Some(wf::Link{node:collection.clone(),port:"Profile Collection".into()})).is_err());
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
    let(built,owner)=af::live_geometry_output::create(&d,&w.id,&out).unwrap();
    let mut absent=built.clone();absent.required_features.retain(|f|f!=pc::FEATURE);assert!(absent.validate().err().unwrap().message.contains("profile-collection.v1"));
    let mut duplicate=recipe(&built,&owner.asset);duplicate.members[1].source=duplicate.members[0].source.clone();assert!(geometry::evaluate(&built,&Geometry::ProfileCollection(duplicate),t()).is_err());
    let mut unsupported=recipe(&built,&owner.asset);unsupported.operation=Operation::Stone{depth:45.,steps:vec![af::stone_modifiers::Step::deform()]};
    assert!(geometry::evaluate(&built,&Geometry::ProfileCollection(unsupported),t()).err().unwrap().message.contains("independent branches"));
}
