    use aetherflow_headless::{self as af,document::{Document,Time},workflows::{self as wf,Workflow},parenting3d as mat,mograph_collection_transform as group,mograph_spatial_publication::{prepare,correction,FEATURE}};
    use af::{editor,primitives,session::{Session,Command}};
    fn node<'a>(w:&'a mut Workflow,id:&str)->&'a mut wf::Node{w.nodes.iter_mut().find(|n|n.id==id).unwrap()}
    fn add(w:&mut Workflow,k:&str)->String{let n=wf::new_node(w,k);let id=n.id.clone();w.nodes.push(n);id}
    fn edge(d:&Document,w:&mut Workflow,to:&str,i:usize,from:&str,port:&str){wf::connect_in_document(d,w,to,i,Some(wf::Link{node:from.into(),port:port.into()})).unwrap()}
    fn fixture(spatial:bool)->(Document,Vec<String>,String,String,String){
        let(mut d,ids)=if spatial{let(d,a)=primitives::add(&editor::blank(),"cube").unwrap();let(d,b)=primitives::add(&d,"sphere").unwrap();(d,vec![a,b])}
            else{(editor::demo(),vec!["solid-blue".into(),"solid-red".into()])};
        let comp=d.composition().id.clone();
        let mut w=wf::new_workflow("direct-spatial","Direct native group");
        let sources=ids.iter().map(|id|{let mut n=wf::new_node(&w,"object_layer");wf::bind(&d,&mut n,&comp).unwrap();wf::bind_object_layer(&d,&mut n,Some(id)).unwrap();let id=n.id.clone();w.nodes.push(n);id}).collect::<Vec<_>>();
        let kind=if spatial{"geometry_collection"}else{"object_collection"};
        let port=if spatial{"Geometry Collection"}else{"Object Collection"};
        let leaf_port=if spatial{"Geometry"}else{"Layer"};
        let bucket=add(&mut w,kind);
        for(i,id)in sources.iter().enumerate(){edge(&d,&mut w,&bucket,i,id,leaf_port);}
        let g=add(&mut w,if spatial{group::THREE}else{group::TWO});edge(&d,&mut w,&g,0,&bucket,port);
        let settings=node(&mut w,&g).collection_spatial_transform.as_mut().unwrap();
        settings.rigid.pivot=[10.,20.,0.];settings.rigid.rotation=[0.,0.,35.];settings.rigid.translation=[20.,-10.,0.];settings.scale=[1.5,0.75,1.];
        let motion=add(&mut w,"animation_linear");let m=node(&mut w,&motion).motion.as_mut().unwrap();m.start=0.;m.end=1.;m.from=0.;m.to=30.;
        edge(&d,&mut w,&g,1,&motion,"Motion");
        let sink=add(&mut w,"composition");wf::bind(&d,node(&mut w,&sink),&comp).unwrap();
        wf::store(&mut d,&wf::Book{version:1,workflows:vec![w]}).unwrap();d.validate().unwrap();
        (d,ids,bucket,g,sink)
    }
    fn near(a:[f64;3],b:[f64;3]){for i in 0..3{assert!((a[i]-b[i]).abs()<1e-7,"{a:?} != {b:?}")}}
    #[test]
    fn native_2d_and_3d_group_attach_preserve_layers_motion_and_detach(){
        for spatial in [false,true]{
            let(mut d,ids,bucket,g,sink)=fixture(spatial);let port=if spatial{"Geometry Collection"}else{"Object Collection"};
            if spatial{
                let mut book=wf::read(&d).unwrap();let w=&mut book.workflows[0];
                let provider=w.nodes.iter().find(|n|n.object_layer.as_ref()==Some(&ids[0])).unwrap().id.clone();
                let m=add(w,"animation_linear");let v=node(w,&m).motion.as_mut().unwrap();v.start=0.;v.end=1.;v.from=0.;v.to=15.;
                let i=wf::inputs(node(w,&provider)).iter().position(|p|*p=="Position X").unwrap();
                edge(&d,w,&provider,i,&m,"Motion");wf::store(&mut d,&book).unwrap();
                let l=d.composition().layers.iter().find(|l|l.id==ids[0]).unwrap();
                assert_ne!(af::evaluate::object_transform(l,Time{num:0,den:1}).unwrap(),af::evaluate::object_transform(l,Time{num:1,den:1}).unwrap());
            }
            let before=d.serialize().unwrap();let attached=wf::connect_timeline_input(&d,"direct-spatial",&sink,0,&g,port).unwrap();
            let b=wf::timeline_bridges(&attached).unwrap().bridges.remove(0);
            assert_eq!(b.native_spatial_members.iter().map(|m|m.layer.clone()).collect::<Vec<_>>(),ids);
            assert!(b.generated_composition.is_empty());
            assert_eq!(serde_json::to_vec(&d.compositions).unwrap(),serde_json::to_vec(&attached.compositions).unwrap());
            assert_eq!(serde_json::to_vec(&d.assets).unwrap(),serde_json::to_vec(&attached.assets).unwrap());
            for t in [Time{num:0,den:1},Time{num:1,den:2},Time{num:1,den:1}]{
                let w=wf::read(&attached).unwrap().workflows.remove(0);let group=prepare(&attached,&w,&g,port,&d.composition().id,t).unwrap();
                for id in &ids{
                    let l=d.composition().layers.iter().find(|l|&l.id==id).unwrap();
                    assert_eq!(correction(&attached,id,t).unwrap(),group.transform);
                    if spatial{
                        let(p,_,pivot)=af::scene3d::selection_geometry(&d,l,t).unwrap();
                        let(q,_,qpivot)=af::scene3d::selection_geometry(&attached,l,t).unwrap();
                        near(qpivot,mat::point(group.transform,pivot));for(a,b)in p.iter().zip(q){near(b,mat::point(group.transform,*a))}

                    }else{
                        let a=af::parenting::world(&d,l,t).unwrap();let b=af::parenting::world(&attached,l,t).unwrap();
                        let old=af::parenting::point(a,[10.,30.]);let new=af::parenting::point(b,[10.,30.]);near([new[0],new[1],0.],mat::point(group.transform,[old[0],old[1],0.]));
                    }
                }
            }
            let reopened=Document::parse(&attached.serialize().unwrap()).unwrap();assert_eq!(wf::timeline_bridges(&reopened).unwrap(),wf::timeline_bridges(&attached).unwrap());
            let rewire=wf::connect_timeline_input(&attached,"direct-spatial",&sink,0,&bucket,port).unwrap();
            assert_eq!(wf::timeline_bridges(&rewire).unwrap().bridges[0].connection_id,b.connection_id);
            assert_eq!(correction(&rewire,&ids[0],Time{num:1,den:1}).unwrap(),mat::IDENTITY);
            let detached=wf::disconnect_timeline_input(&attached,"direct-spatial",&sink,0).unwrap();
            assert_eq!(serde_json::to_vec(&d.compositions).unwrap(),serde_json::to_vec(&detached.compositions).unwrap());
            assert!(!detached.required_features.iter().any(|f|f==FEATURE));
            let mut session=Session::new(d).unwrap();
            let r=session.apply(0,&[Command::ReplaceDocument{document:attached.clone()}]).unwrap();
            let u=session.undo(r).unwrap();assert_eq!(session.snapshot().document.serialize().unwrap(),before);
            session.redo(u).unwrap();assert_eq!(session.snapshot().document.serialize().unwrap(),attached.serialize().unwrap());
        }
    }
    #[test]
    fn duplicate_or_parented_native_ownership_refused(){
        let(d,ids,_,g,sink)=fixture(false);let attached=wf::connect_timeline_input(&d,"direct-spatial",&sink,0,&g,"Object Collection").unwrap();
        assert!(wf::connect_timeline_input(&attached,"direct-spatial",&sink,1,&g,"Object Collection").is_err());
        assert!(af::parenting::assign(&attached,&ids[0],Some(&ids[1]),Time{num:0,den:1}).is_err());
        assert!(wf::remove_timeline_layer(&attached,&d.composition().id,&ids[1]).is_err());
    }
    #[test]
    #[ignore="actual native GPU fixture, explicit lease"]
    fn native_render_changes_and_disconnect_restores_exact_pixels(){
        for spatial in [false,true]{
            let(d,_,_,g,sink)=fixture(spatial);let port=if spatial{"Geometry Collection"}else{"Object Collection"};
            let attached=wf::connect_timeline_input(&d,"direct-spatial",&sink,0,&g,port).unwrap();
            let detached=wf::disconnect_timeline_input(&attached,"direct-spatial",&sink,0).unwrap();
            let image=|doc:&Document,t:Time|af::render::at_time_gpu_cancelable(doc,t,&||false).unwrap().readback_image().unwrap().pixels;
            let t=Time{num:1,den:2};let a=image(&d,t);let b=image(&attached,t);let c=image(&detached,t);
            assert_eq!(a,c);assert_ne!(a,b);
            let reopened=Document::parse(&attached.serialize().unwrap()).unwrap();assert_eq!(b,image(&reopened,t));
            let t0=Time{num:0,den:1};let t1=Time{num:1,den:1};
            // Actual composed native frames at distinct animation times, not
            // just CPU sampled matrices. Detached baseline remains exact.
            let g0=image(&attached,t0);let g1=image(&attached,t1);assert_ne!(g0,g1);
            assert_eq!(image(&d,t0),image(&detached,t0));assert_eq!(image(&d,t1),image(&detached,t1));
        }
    }
    #[test]
    fn direct_group_and_instance_share_provider_without_double_transform(){
        let(mut d,ids,_,g,sink)=fixture(true);let mut book=wf::read(&d).unwrap();let w=&mut book.workflows[0];
        let source=w.nodes.iter().find(|n|n.object_layer.as_ref()==Some(&ids[0])).unwrap().id.clone();
        let inst=add(w,"instance_source");edge(&d,w,&inst,0,&source,"Geometry");
        af::mograph_collections::expose(node(w,&inst),true).unwrap();
        let i=wf::inputs(node(w,&inst)).iter().position(|p|*p=="Geometry Collection").unwrap();
        edge(&d,w,&inst,i,&g,"Geometry Collection");wf::store(&mut d,&book).unwrap();
        let owner=wf::read(&d).unwrap().workflows[0].nodes.iter().find(|n|n.id==inst).unwrap().object_layer.clone().unwrap();
        let t=Time{num:1,den:2};let draws=|doc:&Document|{
            let l=doc.composition().layers.iter().find(|l|l.id==owner).unwrap();
            af::scene3d::selection_geometry(doc,l,t).unwrap()
        };
        let before=draws(&d);
        let attached=wf::connect_timeline_input(&d,"direct-spatial",&sink,0,&g,"Geometry Collection").unwrap();
        assert_eq!(before,draws(&attached));assert_ne!(correction(&attached,&ids[0],t).unwrap(),mat::IDENTITY);

    }


    #[test]
    fn direct_2d_group_and_instance_share_provider_without_double_transform(){
        let(mut d,ids,_,g,sink)=fixture(false);let mut book=wf::read(&d).unwrap();let w=&mut book.workflows[0];
        let source=w.nodes.iter().find(|n|n.object_layer.as_ref()==Some(&ids[0])).unwrap().id.clone();
        let inst=add(w,"instance_source");af::mograph_instance_2d::set_domain(node(w,&inst),false).unwrap();edge(&d,w,&inst,0,&source,"Layer");
        af::mograph_collections::expose(node(w,&inst),true).unwrap();
        let i=wf::inputs(node(w,&inst)).iter().position(|p|*p=="Object Collection").unwrap();
        edge(&d,w,&inst,i,&g,"Object Collection");wf::store(&mut d,&book).unwrap();
        let owner=wf::read(&d).unwrap().workflows[0].nodes.iter().find(|n|n.id==inst).unwrap().object_layer.clone().unwrap();
        let t=Time{num:1,den:2};let placements=|doc:&Document|{
            let expanded=af::modifiers::expand(doc,t).unwrap();
            expanded.composition().layers.iter().filter(|l|l.id==owner||!doc.composition().layers.iter().any(|x|x.id==l.id)).map(|l|(l.id.clone(),l.color_linear,af::parenting::world(&expanded,l,t).unwrap())).collect::<Vec<_>>()
        };
        let before=placements(&d);let attached=wf::connect_timeline_input(&d,"direct-spatial",&sink,0,&g,"Object Collection").unwrap();
        assert_eq!(before,placements(&attached));assert_ne!(correction(&attached,&ids[0],t).unwrap(),mat::IDENTITY);
    }

    #[test]
    #[ignore="actual native GPU fixture, explicit lease"]
    fn shared_instance_render_does_not_inherit_direct_group_twice(){
        for spatial in [false,true]{
            let(mut d,ids,_,g,sink)=fixture(spatial);let mut book=wf::read(&d).unwrap();let w=&mut book.workflows[0];
            let source=w.nodes.iter().find(|n|n.object_layer.as_ref()==Some(&ids[0])).unwrap().id.clone();
            let inst=add(w,"instance_source");if !spatial{af::mograph_instance_2d::set_domain(node(w,&inst),false).unwrap();}
            let leaf=if spatial{"Geometry"}else{"Layer"};let port=if spatial{"Geometry Collection"}else{"Object Collection"};
            edge(&d,w,&inst,0,&source,leaf);af::mograph_collections::expose(node(w,&inst),true).unwrap();
            let i=wf::inputs(node(w,&inst)).iter().position(|p|*p==port).unwrap();edge(&d,w,&inst,i,&g,port);wf::store(&mut d,&book).unwrap();
            // Hide only the individually authored direct members to isolate
            // the real controller render from the independent publication.
            for l in &mut d.composition_mut().layers{if ids.contains(&l.id){l.visible=false;}}
            d.validate().unwrap();
            let attached=wf::connect_timeline_input(&d,"direct-spatial",&sink,0,&g,port).unwrap();
            let t=Time{num:1,den:2};let image=|doc:&Document|af::render::at_time_gpu_cancelable(doc,t,&||false).unwrap().readback_image().unwrap().pixels;
            let a=image(&d);let b=image(&attached);assert!(a.iter().any(|p|p[3]>0.));assert_eq!(a,b);
        }
    }

    #[test]
    fn native_group_coexists_with_an_ordinary_generated_image_bridge(){
        let(d,ids,_,g,sink)=fixture(false);
        let mut native=wf::connect_timeline_input(&d,"direct-spatial",&sink,0,&g,"Object Collection").unwrap();
        // A separate ordinary image source still uses its existing
        // materialized timeline path without consuming direct group state.
        af::editor::materialize_sources(&mut native).unwrap();
        let mut book=wf::read(&native).unwrap();let w=&mut book.workflows[0];
        let obj=add(w,"project_source");let asset=native.assets[0].id.clone();wf::bind(&native,node(w,&obj),&asset).unwrap();
        wf::store(&mut native,&book).unwrap();
        let both=wf::connect_timeline_input(&native,"direct-spatial",&sink,1,&obj,"Layer").unwrap();
        let ledger=wf::timeline_bridges(&both).unwrap();assert_eq!(ledger.bridges.len(),2);
        assert_eq!(ledger.bridges.iter().find(|b|!b.native_spatial_members.is_empty()).unwrap().native_spatial_members.len(),2);
        assert!(ledger.bridges.iter().any(|b|!b.generated_composition.is_empty()));
        let removed=wf::disconnect_timeline_input(&both,"direct-spatial",&sink,1).unwrap();
        assert!(ids.iter().all(|id|removed.composition().layers.iter().any(|l|&l.id==id)));
        assert!(removed.required_features.iter().any(|f|f==FEATURE));removed.validate().unwrap();
    }

    #[test]
    fn native_primitive_lights_and_existing_spatial_members_coexist_without_ownership_alias() {
        let (mut d,ids,_,group,sink)=fixture(true);
        let comp=d.composition().id.clone();
        let mut book=wf::read(&d).unwrap();
        let w=&mut book.workflows[0];
        let primitive=add(w,"primitive_source");
        let light=add(w,"light_point");
        let bucket=add(w,"light_collection");
        edge(&d,w,&bucket,0,&light,"Light");
        wf::store(&mut d,&book).unwrap();
        let first=wf::connect_timeline_input(&d,"direct-spatial",&sink,0,&group,"Geometry Collection").unwrap();
        let second=wf::connect_timeline_input(&first,"direct-spatial",&sink,1,&primitive,"Geometry").unwrap();
        let all=wf::connect_timeline_input(&second,"direct-spatial",&sink,2,&bucket,"Light Collection").unwrap();
        all.validate().unwrap();
        let ledger=wf::timeline_bridges(&all).unwrap();
        assert_eq!(ledger.bridges.len(),3);
        let spatial=ledger.bridges.iter().find(|b|b.input==0).unwrap();
        let native=ledger.bridges.iter().find(|b|b.input==1).unwrap();
        let light=ledger.bridges.iter().find(|b|b.input==2).unwrap();
        assert_eq!(spatial.native_spatial_members.iter().map(|m|m.layer.clone()).collect::<Vec<_>>(),ids);
        assert!(native.native_asset.is_some()&&native.native_spatial_members.is_empty()&&native.native_lights.is_empty());
        assert_eq!(light.native_lights.len(),1);
        assert!(light.native_asset.is_none()&&light.native_spatial_members.is_empty());
        assert_eq!(all.compositions.len(),d.compositions.len());
        assert_eq!(all.composition().layers.len(),d.composition().layers.len()+2);
        assert_eq!(Document::parse(&all.serialize().unwrap()).unwrap(),all);
        assert!(wf::connect_timeline_input(&all,"direct-spatial",&sink,1,&group,"Geometry Collection").is_err());
        assert!(wf::connect_timeline_input(&all,"direct-spatial",&sink,0,&primitive,"Geometry").is_err());
        let mut malformed=all.clone();let mut wrong=ledger.clone();
        wrong.bridges.iter_mut().find(|b|b.input==1).unwrap().native_spatial_members=spatial.native_spatial_members.clone();
        malformed.extensions.insert(wf::TIMELINE_BRIDGES_EXT.into(),serde_json::to_value(wrong).unwrap());
        assert!(malformed.validate().is_err());
        let detached=wf::disconnect_timeline_input(&all,"direct-spatial",&sink,0).unwrap();
        assert_eq!(detached.composition().layers,all.composition().layers);
        assert_eq!(wf::attached_primitive_layer(&detached,"direct-spatial",&primitive,&comp).unwrap().as_deref(),Some(native.layer_id.as_str()));
        assert_eq!(wf::timeline_bridges(&detached).unwrap().bridges.iter().find(|b|b.input==2).unwrap().native_lights,light.native_lights);
        assert!(ids.iter().all(|id|correction(&detached,id,Time{num:0,den:1}).unwrap()==mat::IDENTITY));
    }
