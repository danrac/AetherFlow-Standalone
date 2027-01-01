mod native_graph {

    use aetherflow_headless::{self as af,light_graph::*,document::{Document,Time,Track},scene_lights::{self,Kind},workflows as wf};
    use af::workflows::{Book,Link};
    fn nearer(a:[f64;3],b:[f64;3]){for i in 0..3{assert!((a[i]-b[i]).abs()<1e-7,"{a:?} != {b:?}")}}
    fn link(node:&str,port:&str)->Option<Link>{Some(Link{node:node.into(),port:port.into()})}
    #[test]
    fn native_lights_collection_attach_motion_and_source_identity(){
        let mut doc=af::editor::blank();let comp=doc.composition().id.clone();
        let mut w=wf::new_workflow("light-rig","Light rig");
        let mut point=wf::new_node(&w,"light_point");
        let Settings::Source{light}=point.light_graph.as_mut().unwrap()else{unreachable!()};
        light.position=[100.,0.,0.];light.source.intensity=2.;light.source.color=[0.8,0.4,0.2];
        let point_id=point.id.clone();w.nodes.push(point);
        let mut directional=wf::new_node(&w,"light_directional");
        let Settings::Source{light}=directional.light_graph.as_mut().unwrap()else{unreachable!()};light.rotation=[0.,0.,0.];light.source.intensity=3.;
        let directional_id=directional.id.clone();w.nodes.push(directional);
        let mut collection=wf::new_node(&w,"light_collection");collection.inputs[0]=link(&point_id,"Light");collection.inputs[1]=link(&directional_id,"Light");
        let collection_id=collection.id.clone();w.nodes.push(collection);
        let mut motion=wf::new_node(&w,"animation_linear");
        let m=motion.motion.as_mut().unwrap();m.start=0.;m.end=1.;m.from=0.;m.to=90.;
        let motion_id=motion.id.clone();w.nodes.push(motion);
        let mut rig=wf::new_node(&w,"light_collection_transform");
        rig.inputs[0]=link(&collection_id,"Light Collection");
        rig.inputs[5]=link(&motion_id,"Motion"); // Rotation Y
        let rig_id=rig.id.clone();w.nodes.push(rig);
        let mut target=wf::new_node(&w,"composition");wf::bind(&doc,&mut target,&comp).unwrap();let target_id=target.id.clone();w.nodes.push(target);
        wf::store(&mut doc,&Book{version:1,workflows:vec![w.clone()]}).unwrap();
        let mut attached=wf::connect_timeline_input(&doc,&w.id,&target_id,0,&rig_id,"Light Collection").unwrap();
        assert_eq!(attached.compositions.len(),doc.compositions.len());assert_eq!(attached.assets.len(),doc.assets.len());
        let bridges=wf::timeline_bridges(&attached).unwrap();let rows=&bridges.bridges[0].native_lights;assert_eq!(rows.len(),2);let first=rows[0].layer.clone();
        let center=center(&attached,&comp).unwrap();
        let t0=Time::new(0,1).unwrap();let t1=Time::new(1,1).unwrap();
        let a=scene_lights::resolved(&attached,t0).unwrap();let b=scene_lights::resolved(&attached,t1).unwrap();
        nearer(a[0].vector,[center[0]+100.,center[1],0.]);nearer(b[0].vector,[center[0],center[1],-100.]);
        nearer(a[1].vector,[0.,0.,1.]);nearer(b[1].vector,[1.,0.,0.]);assert_eq!(a[0].source,b[0].source);
        let local=attached.composition_mut().layers.iter_mut().find(|l|l.id==first).unwrap();
        local.light.as_mut().unwrap().intensity=4.;
        local.tracks.push(Track{property:"lightIntensity".into(),interpolation:"linear".into(),keys:vec![
            af::document::Key{time:t0,value:serde_json::json!(4.),tangents:None},af::document::Key{time:t1,value:serde_json::json!(5.),tangents:None}
        ]});
        local.tracks.push(Track{property:"objectPositionX".into(),interpolation:"linear".into(),keys:vec![
            af::document::Key{time:t0,value:serde_json::json!(center[0]+100.),tangents:None},
            af::document::Key{time:t1,value:serde_json::json!(center[0]+130.),tangents:None}
        ]});
        af::editor::feature(&mut attached,"animated-3d.v1");attached.validate().unwrap();
        let mut edited=wf::read(&attached).unwrap();let n=edited.workflows[0].nodes.iter_mut().find(|n|n.id==rig_id).unwrap();
        let Settings::Transform{transform}=n.light_graph.as_mut().unwrap()else{unreachable!()};transform.translation=[20.,0.,0.];
        wf::store(&mut attached,&edited).unwrap();
        let rows_after=wf::timeline_bridges(&attached).unwrap();assert_eq!(rows_after.bridges[0].native_lights.iter().map(|r|&r.layer).collect::<Vec<_>>(),rows.iter().map(|r|&r.layer).collect::<Vec<_>>());
        assert_eq!(scene_lights::resolved(&attached,t1).unwrap()[0].source.intensity,5.);
        nearer(scene_lights::resolved(&attached,t1).unwrap()[0].vector,[center[0]+20.,center[1],-130.]);
        let local_native=attached.composition().layers.iter().find(|l|l.id==first).unwrap();
        assert_eq!(local_native.tracks.len(),2,"individual authored property and position track retained");
        let mut muted=wf::read(&attached).unwrap();
        muted.workflows[0].nodes.iter_mut().find(|n|n.id==collection_id).unwrap().muted=true;
        let mut off=attached.clone();wf::store(&mut off,&muted).unwrap();
        assert!(scene_lights::resolved(&off,t1).unwrap().is_empty());
        assert_eq!(wf::timeline_bridges(&off).unwrap().bridges[0].native_lights,rows_after.bridges[0].native_lights,"mute does not destroy identities or authoring");
        muted.workflows[0].nodes.iter_mut().find(|n|n.id==collection_id).unwrap().muted=false;
        wf::store(&mut off,&muted).unwrap();assert_eq!(scene_lights::resolved(&off,t1).unwrap()[0].source.intensity,5.);
        let opened=Document::parse(&attached.serialize().unwrap()).unwrap();assert_eq!(opened,attached);
        let detached=wf::disconnect_timeline_input(&opened,&w.id,&target_id,0).unwrap();
        assert!(scene_lights::resolved(&detached,t0).unwrap().is_empty());
        let reattached=wf::connect_timeline_input(&detached,&w.id,&target_id,0,&rig_id,"Light Collection").unwrap();
        assert_eq!(scene_lights::resolved(&reattached,t1).unwrap()[0].source.intensity,5.,"individual animated source survives disconnect/reconnect without baking group transform");
        nearer(scene_lights::resolved(&reattached,t1).unwrap()[0].vector,[center[0]+20.,center[1],-130.]);
    }
    #[test]
    fn all_five_native_light_types_own_real_layers_cap_and_duplicates(){
        let mut doc=af::editor::blank();let comp=doc.composition().id.clone();
        let mut w=wf::new_workflow("light-types","Five types");
        let mut ids=vec![];let mut authored=vec![];
        for (i,kind) in ["light_directional","light_point","light_spot","light_area","light_ambient"].into_iter().enumerate(){
            let mut node=wf::new_node(&w,kind);
            let Settings::Source{light}=node.light_graph.as_mut().unwrap()else{unreachable!()};
            let s=&mut light.source;s.color=[0.8,0.5,0.2];s.intensity=0.8+i as f64;
            if s.kind!=Kind::Ambient{s.shadows=true;s.bias=0.03;}
            if matches!(s.kind,Kind::Directional|Kind::Point|Kind::Spot){s.softness=3.;s.shadow_samples=4;}
            if matches!(s.kind,Kind::Point|Kind::Spot){s.distance=777.;}
            if s.kind==Kind::Spot{s.cone_angle=45.;s.cone_feather=20.;s.barn_doors.enabled=true;s.barn_doors.left=18.;s.barn_doors.right=12.;s.barn_doors.top=22.;s.barn_doors.bottom=7.;s.barn_doors.feather=2.;}
            if s.kind==Kind::Area{s.area_shape=scene_lights::AreaShape::Disk;s.area_width=132.;s.area_height=175.;}
            authored.push(s.clone());ids.push(node.id.clone());w.nodes.push(node);
        }
        let mut collection=wf::new_node(&w,"light_collection");collection.inputs.resize(5,None);
        for (i,id) in ids.iter().enumerate(){collection.inputs[i]=link(id,"Light");}
        let group=collection.id.clone();w.nodes.push(collection);
        let mut target=wf::new_node(&w,"composition");wf::bind(&doc,&mut target,&comp).unwrap();target.timeline_inputs=vec![None;8];
        let target_id=target.id.clone();w.nodes.push(target);wf::store(&mut doc,&Book{version:1,workflows:vec![w.clone()]}).unwrap();
        doc=wf::connect_timeline_input(&doc,&w.id,&target_id,0,&group,"Light Collection").unwrap();
        let lights=scene_lights::resolved(&doc,Time::new(0,1).unwrap()).unwrap();
        assert_eq!(lights.iter().map(|l|l.source.clone()).collect::<Vec<_>>(),authored);
        let spot=&lights[2];assert!(spot.barn_doors.is_some());
        let area=lights[3].area.unwrap();assert_eq!(area.shape,scene_lights::AreaShape::Disk);assert!((area.u.iter().map(|v|v*v).sum::<f64>().sqrt()-132.).abs()<1e-7);assert!((area.v.iter().map(|v|v*v).sum::<f64>().sqrt()-132.).abs()<1e-7);
        assert!(wf::connect_timeline_input(&doc,&w.id,&target_id,5,&ids[0],"Light").is_err());
        for _ in 0..3{doc=scene_lights::create(&doc,Kind::Point).unwrap().0;}
        assert!(scene_lights::create(&doc,Kind::Point).is_err());
    }


}
mod shared_transform {
    use aetherflow_headless::{self as af,collection_transform::{Transform,rotate},document::ObjectTransform};
    fn near(a:[f64;3],b:[f64;3]){for i in 0..3{assert!((a[i]-b[i]).abs()<1e-8,"{a:?} != {b:?}")}}
    #[test]
    fn collection_pivot_orbits_position_without_changing_member_anchor_or_scale(){
        let local=ObjectTransform{position:[20.,10.,5.],rotation:[23.,40.,-16.],scale:[2.,3.,4.],anchor:[4.,8.,9.]};
        let transform=Transform{pivot:[10.,10.,5.],translation:[2.,3.,7.],rotation:[0.,0.,90.]};
        let world=transform.apply_pose(&local);
        near(world.position,[12.,23.,12.]);near(af::parenting3d::point(transform.matrix(),local.position),world.position);assert_eq!(world.anchor,local.anchor);assert_eq!(world.scale,local.scale);
        for basis in [[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]]{
            near(rotate(basis,world.rotation),transform.apply_vector(rotate(basis,local.rotation)));
        }
        assert_eq!(Transform::default().apply_pose(&local),local);
    }
    #[test]
    fn collection_rotation_composes_exact_direction_and_area_basis_at_gimbal(){
        for angles in [[0.,90.,0.],[0.,-90.,0.],[20.,40.,80.],[12.,89.999,100.]]{
            let local=ObjectTransform{rotation:[0.,0.,0.],..Default::default()};
            let group=Transform{rotation:angles,..Default::default()};
            let world=group.apply_pose(&local);
            for basis in [[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]]{near(rotate(basis,world.rotation),group.apply_vector(basis));}
        }
    }

}

mod real_native_lighting {
    use aetherflow_headless::{self as af,document::{Document,Time},workflows::{self as wf,Book,Link},light_graph::{self,Settings},scene_lights::{self,Kind}};
    fn connection(node:&str,port:&str)->Option<Link>{Some(Link{node:node.into(),port:port.into()})}
    fn fixture()->(Document,String,String,String,Vec<String>){
        let(mut d,cube)=af::starter::default_cube().unwrap();
        let center=d.composition().layers.iter().find(|l|l.id==cube).unwrap().object_transform.as_ref().unwrap().position;
        d.composition_mut().width=320;d.composition_mut().height=240;
        for l in &mut d.composition_mut().layers{if l.light.is_some(){l.visible=false;}}
        let comp=d.composition().id.clone();let midpoint=light_graph::center(&d,&comp).unwrap();
        let offset=|p:[f64;3]|std::array::from_fn(|i|center[i]-midpoint[i]+p[i]);
        let mut w=wf::new_workflow("actual-native-light-render","Native animated Light rig");
        let mut point=wf::new_node(&w,"light_point");
        let Settings::Source{light}=point.light_graph.as_mut().unwrap()else{unreachable!()};
        light.position=offset([140.,-130.,350.]);light.source.intensity=3.;light.source.distance=700.;light.source.color=[1.,0.4,0.2];
        let point_id=point.id.clone();w.nodes.push(point);
        let mut area=wf::new_node(&w,"light_area");
        let Settings::Source{light}=area.light_graph.as_mut().unwrap()else{unreachable!()};
        light.position=offset([-100.,100.,300.]);light.source.intensity=3.;light.source.color=[0.3,0.7,1.];light.source.area_width=120.;light.source.area_height=90.;light.source.shadows=true;
        let area_id=area.id.clone();w.nodes.push(area);
        let mut collection=wf::new_node(&w,"light_collection");collection.inputs[0]=connection(&point_id,"Light");collection.inputs[1]=connection(&area_id,"Light");
        let bucket=collection.id.clone();w.nodes.push(collection);
        let mut motion=wf::new_node(&w,"animation_linear");let m=motion.motion.as_mut().unwrap();m.start=0.;m.end=1.;m.from=0.;m.to=60.;
        let motion_id=motion.id.clone();w.nodes.push(motion);
        let mut transform=wf::new_node(&w,"light_collection_transform");let Settings::Transform{transform:t}=transform.light_graph.as_mut().unwrap()else{unreachable!()};
        t.pivot=offset([0.;3]);transform.inputs[0]=connection(&bucket,"Light Collection");transform.inputs[5]=connection(&motion_id,"Motion");
        let rig=transform.id.clone();w.nodes.push(transform);
        let mut target=wf::new_node(&w,"composition");wf::bind(&d,&mut target,&comp).unwrap();let target_id=target.id.clone();w.nodes.push(target);
        wf::store(&mut d,&Book{version:1,workflows:vec![w.clone()]}).unwrap();
        d=wf::connect_timeline_input(&d,&w.id,&target_id,0,&rig,"Light Collection").unwrap();
        let ids=wf::timeline_bridges(&d).unwrap().bridges[0].native_lights.iter().map(|r|r.layer.clone()).collect::<Vec<_>>();
        let mut b=wf::read(&d).unwrap();
        let mut link=wf::new_node(&b.workflows[0],"light_link");
        link.light_link=Some(af::light_linking::Settings{composition:Some(comp),lights:ids.clone(),receivers:vec![cube]});
        b.workflows[0].nodes.push(link);wf::store(&mut d,&b).unwrap();d.validate().unwrap();
        (d,w.id,target_id,rig,ids)
    }
    #[test]
    fn individual_native_light_links_survive_group_edit_and_guard_detachment(){
        let(d,w,target,rig,ids)=fixture();let before=d.serialize().unwrap();
        assert!(wf::disconnect_timeline_input(&d,&w,&target,0).is_err(),"do not silently delete linked native lights");
        assert_eq!(d.serialize().unwrap(),before);
        let mut edited=d.clone();let mut b=wf::read(&edited).unwrap();
        let n=b.workflows[0].nodes.iter_mut().find(|n|n.id==rig).unwrap();
        let Settings::Transform{transform}=n.light_graph.as_mut().unwrap()else{unreachable!()};transform.translation=[40.,0.,0.];
        wf::store(&mut edited,&b).unwrap();edited.validate().unwrap();
        assert_eq!(wf::timeline_bridges(&edited).unwrap().bridges[0].native_lights.iter().map(|r|r.layer.clone()).collect::<Vec<_>>(),ids);
        let link=wf::read(&edited).unwrap().workflows[0].nodes.iter().find_map(|n|n.light_link.clone()).unwrap();
        assert_eq!(link.lights,ids);
        let mut session=af::session::Session::new(d.clone()).unwrap();
        session.apply(session.revision(),&[af::session::Command::ReplaceDocument{document:edited.clone()}]).unwrap();
        session.undo(session.revision()).unwrap();assert_eq!(session.document(),&d);
        session.redo(session.revision()).unwrap();assert_eq!(session.document(),&edited);
        assert_eq!(Document::parse(&edited.serialize().unwrap()).unwrap(),edited);
    }
    #[test]
    #[ignore="Exclusive native Metal lease; real animated Light group against individually posed native lights"]
    fn actual_native_light_group_gpu_matches_independent_native_pose_at_each_frame(){
        let(d,w,_target,rig,ids)=fixture();
        let gpu=|doc:&Document,t:Time,label:&str|{
            let start=std::time::Instant::now();
            let image=af::render::at_time_gpu_cancelable(doc,t,&||false).unwrap().readback_image().unwrap();
            if let Some(path)=std::env::var_os("AF_R74_LIGHT_OUTPUT"){
                let path=std::path::PathBuf::from(path);std::fs::create_dir_all(&path).unwrap();
                let raw=image.pixels.iter().flat_map(|p|p.iter().flat_map(|x|x.to_le_bytes())).collect::<Vec<_>>();
                std::fs::write(path.join(format!("{label}.rgba32f")),raw).unwrap();
                std::fs::write(path.join(format!("{label}.png")),af::render::png_bytes(&image).unwrap()).unwrap();
            }
            eprintln!("{label} native {}x{} in {:.2}ms",image.width,image.height,start.elapsed().as_secs_f64()*1000.);
            image.pixels
        };
        let mut previous=None;
        for seconds in [0,1]{
            let t=Time::new(seconds,1).unwrap();
            let poses=ids.iter().map(|id|{
                let l=d.composition().layers.iter().find(|l|&l.id==id).unwrap();
                (id.clone(),light_graph::world_pose(&d,l,t).unwrap().unwrap())
            }).collect::<Vec<_>>();
            let mut manual=d.clone();let mut b=wf::read(&manual).unwrap();
            let node=b.workflows.iter_mut().find(|q|q.id==w).unwrap().nodes.iter_mut().find(|n|n.id==rig).unwrap();
            let Settings::Transform{transform}=node.light_graph.as_mut().unwrap()else{unreachable!()};*transform=Default::default();
            for input in node.inputs.iter_mut().skip(1){*input=None;}
            wf::store(&mut manual,&b).unwrap();
            for(id,pose)in poses{let l=manual.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();l.object_transform=Some(pose);}
            manual.validate().unwrap();
            let graph=gpu(&d,t,&format!("collection-{seconds}"));let actual=gpu(&manual,t,&format!("independent-{seconds}"));
            assert_eq!(graph,actual,"native group emitter placement/direction exactly matches independent real native poses");
            if let Some(before)=previous{assert_ne!(graph,before,"group animation changes actual lit pixels");}
            previous=Some(graph);
        }
        let reopened=Document::parse(&d.serialize().unwrap()).unwrap();
        let t=Time::new(1,1).unwrap();let original=previous.unwrap();
        assert_eq!(gpu(&reopened,t,"reopened-1"),original);
        // Native renderer must honor graph mute and independent Source edits,
        // not only the evaluated test vectors. Compare against manually
        // authored real native Light layers with identical values.
        let mut muted=d.clone();let mut b=wf::read(&muted).unwrap();
        let graph=b.workflows.iter_mut().find(|g|g.id==w).unwrap();
        let collection=graph.nodes.iter().find(|n|n.id==rig).unwrap().inputs[0].as_ref().unwrap().node.clone();
        graph.nodes.iter_mut().find(|n|n.id==collection).unwrap().muted=true;wf::store(&mut muted,&b).unwrap();
        assert_eq!(wf::timeline_bridges(&muted).unwrap().bridges[0].native_lights.iter().map(|r|r.layer.clone()).collect::<Vec<_>>(),ids);
        let mut hidden=d.clone();for l in &mut hidden.composition_mut().layers{if ids.contains(&l.id){l.visible=false;}}
        hidden.validate().unwrap();
        let muted_pixels=gpu(&muted,t,"muted-collection");assert_ne!(muted_pixels,original);assert_eq!(muted_pixels,gpu(&hidden,t,"hidden-independent"));
        let mut edited=d.clone();let mut book=wf::read(&edited).unwrap();
        let point=wf::timeline_bridges(&d).unwrap().bridges[0].native_lights[0].node.clone();
        let node=book.workflows[0].nodes.iter_mut().find(|n|n.id==point).unwrap();
        let Settings::Source{light}=node.light_graph.as_mut().unwrap()else{unreachable!()};light.source.intensity=5.;
        wf::store(&mut edited,&book).unwrap();
        let mut manual=d.clone();manual.composition_mut().layers.iter_mut().find(|l|l.id==ids[0]).unwrap().light.as_mut().unwrap().intensity=5.;manual.validate().unwrap();
        let source_pixels=gpu(&edited,t,"source-edited-graph");assert_ne!(source_pixels,original);assert_eq!(source_pixels,gpu(&manual,t,"source-edited-native"));
    }
}

// Integration-only witness: native Primitive and Light records in the same
// Composition Input are exclusive per socket, independent across sockets.
#[test]
fn native_primitive_and_lights_coexist_on_independent_composition_inputs(){
    use aetherflow_headless::{self as af,workflows as wf,document::{Document,Time}};
    let mut d=af::editor::blank();
    let comp=d.composition().id.clone();
    let mut w=wf::new_workflow("combined-native-owners","Combined native owners");
    let primitive=wf::new_node(&w,"primitive_source");
    let primitive_id=primitive.id.clone();let asset=primitive.item.clone().unwrap();w.nodes.push(primitive);
    let point=wf::new_node(&w,"light_point");let point_id=point.id.clone();w.nodes.push(point);
    let mut lights=wf::new_node(&w,"light_collection");lights.inputs[0]=Some(wf::Link{node:point_id,port:"Light".into()});let light_id=lights.id.clone();w.nodes.push(lights);
    let mut input=wf::new_node(&w,"composition");wf::bind(&d,&mut input,&comp).unwrap();
    input.timeline_inputs=vec![None,None];let input_id=input.id.clone();w.nodes.push(input);
    wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
    let native=wf::connect_timeline_input(&d,&w.id,&input_id,0,&primitive_id,"Geometry").unwrap();
    let primitive_layer=wf::attached_primitive_layer(&native,&w.id,&primitive_id,&comp).unwrap().unwrap();
    let both=wf::connect_timeline_input(&native,&w.id,&input_id,1,&light_id,"Light Collection").unwrap();
    both.validate().unwrap();assert_eq!(both.compositions.len(),d.compositions.len());assert_eq!(both.assets.len(),d.assets.len());
    let record=wf::timeline_bridges(&both).unwrap();assert_eq!(record.bridges.len(),2);
    let primitive_record=record.bridges.iter().find(|r|r.input==0).unwrap();assert_eq!(primitive_record.native_asset.as_deref(),Some(asset.as_str()));assert!(primitive_record.native_lights.is_empty());
    let light_record=record.bridges.iter().find(|r|r.input==1).unwrap();assert!(light_record.native_asset.is_none());assert_eq!(light_record.native_lights.len(),1);
    let light_layer=light_record.native_lights[0].layer.clone();
    let resolved=af::scene_lights::resolved(&both,Time::new(0,1).unwrap()).unwrap();
    assert!(!resolved.is_empty());
    let reopened=Document::parse(&both.serialize().unwrap()).unwrap();assert_eq!(reopened,both);
    assert!(wf::connect_timeline_input(&both,&w.id,&input_id,0,&light_id,"Light Collection").is_err());
    assert!(wf::connect_timeline_input(&both,&w.id,&input_id,1,&primitive_id,"Geometry").is_err());
    let mut malformed=both.clone();let mut mixed=record.clone();let bad=mixed.bridges.iter_mut().find(|r|r.input==0).unwrap();bad.native_lights=light_record.native_lights.clone();
    malformed.extensions.insert(wf::TIMELINE_BRIDGES_EXT.into(),serde_json::to_value(mixed).unwrap());assert!(malformed.validate().is_err());
    let no_light=wf::disconnect_timeline_input(&both,&w.id,&input_id,1).unwrap();
    assert_eq!(wf::attached_primitive_layer(&no_light,&w.id,&primitive_id,&comp).unwrap(),Some(primitive_layer.clone()));
    assert!(no_light.composition().layers.iter().all(|l|l.id!=light_layer));
    let no_primitive=wf::disconnect_timeline_input(&both,&w.id,&input_id,0).unwrap();
    assert_eq!(af::scene_lights::resolved(&no_primitive,Time::new(0,1).unwrap()).unwrap().len(),resolved.len());
    assert_eq!(no_primitive.composition().layers.iter().find(|l|l.id==light_layer),both.composition().layers.iter().find(|l|l.id==light_layer));
    assert!(no_primitive.composition().layers.iter().all(|l|l.id!=primitive_layer));
    assert_eq!(wf::timeline_bridges(&no_primitive).unwrap().bridges[0].native_lights[0].layer,light_layer);
}
