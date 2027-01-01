use aetherflow_headless as af;
use af::{document::{Document,Time},editor,mograph::{self,Node},mograph3d,primitives,workflows as wf,parenting3d as mat,session::{Command,Session}};
fn t()->Time{Time::new(0,1).unwrap()}
fn fixture(kind:&str)->(Document,String,String,String,String){
    let mut d=editor::blank();d.composition_mut().width=320;d.composition_mut().height=240;d.composition_mut().layers[0].visible=false;
    let(d,src)=primitives::add(&d,"cube").unwrap();let(d,target)=primitives::add(&d,"cube").unwrap();let(mut d,owner)=mograph3d::create(&d,&src).unwrap();
    for (id,scale) in [(&src,[0.04;3]),(&target,[0.65,0.32,0.23])]{
        let l=d.composition_mut().layers.iter_mut().find(|l|&l.id==id).unwrap();l.visible=false;
        let obj=l.object_transform.as_mut().unwrap();obj.position=[160.,120.,0.];obj.rotation=[0.;3];obj.anchor=[0.;3];obj.scale=scale;
    }
    editor::feature(&mut d,mograph::UNIFIED_INSTANCE_FEATURE);let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();
    l.modifiers[1].kind="surface".into();l.modifiers[1].node=Some(Node::Surface{layer:target.clone()});l.modifiers[1].copies=64;
    d.validate().unwrap();let(d,wid)=af::mograph_workflow::attach_template(&d,&owner).unwrap();let mut book=wf::read(&d).unwrap();let w=book.workflows.iter_mut().find(|w|w.id==wid).unwrap();
    let mut noise=wf::new_node(w,&format!("effect:{kind}"));noise.name="Live density pattern".into();
    let e=noise.effect.as_mut().unwrap();e.params.insert("scale".into(),32.);e.params.insert("speed".into(),0.);e.params.insert("seed".into(),15.);
    let nid=noise.id.clone();w.nodes.push(noise);let obj=w.nodes.iter_mut().find(|n|n.object_mesh_instances).unwrap();let oid=obj.id.clone();
    af::mograph_graph_density::set_target(&d,obj,Some("array-1")).unwrap();let i=wf::inputs(obj).iter().position(|p|*p=="Density").unwrap();
    wf::connect_in_document(&d,w,&oid,i,Some(wf::Link{node:nid.clone(),port:"Image".into()})).unwrap();
    let mut d=d;wf::store(&mut d,&book).unwrap();d.validate().unwrap();(d,owner,wid,nid,target)
}
fn owner<'a>(d:&'a Document,id:&str)->&'a af::document::Layer{d.composition().layers.iter().find(|l|l.id==id).unwrap()}
#[test]
fn actual_graph_wire_sync_disconnect_negative_and_reopen(){
    let(d,id,wid,nid,_)=fixture("voronoi");let r=owner(&d,&id).modifiers[1].surface_density_workflow.as_ref().unwrap();assert_eq!(r,&wf::image_reference(&wid,&nid,"Image"));
    assert_eq!(Document::parse(&d.serialize().unwrap()).unwrap(),d);
    let mut b=wf::read(&d).unwrap();let w=b.workflows.iter_mut().find(|w|w.id==wid).unwrap();let n=w.nodes.iter().find(|n|n.object_mesh_instances).unwrap();let oid=n.id.clone();let i=wf::inputs(n).iter().position(|p|*p=="Density").unwrap();
    let mut invalid=d.clone();let mut bad=b.clone();let q=bad.workflows.iter_mut().find(|w|w.id==wid).unwrap();q.nodes.iter_mut().find(|n|n.id==nid).unwrap().effect.as_mut().unwrap().kind="gradient".into();assert!(wf::store(&mut invalid,&bad).is_err());assert_eq!(invalid,d);
    let mut cycle=b.clone();let w=cycle.workflows.iter_mut().find(|w|w.id==wid).unwrap();
    assert!(wf::connect_in_document(&d,w,&nid,0,Some(wf::Link{node:oid.clone(),port:"Instances".into()})).is_err());
    let mut invalid=d.clone();let l=invalid.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();l.modifiers[1].surface_density_map=Some("unrelated-image".into());assert!(invalid.validate().is_err());
    let mut forged=d.clone();forged.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().modifiers[1].surface_density_workflow=None;assert!(forged.validate().is_err());
    let w=b.workflows.iter_mut().find(|w|w.id==wid).unwrap();wf::connect_in_document(&d,w,&oid,i,None).unwrap();let mut detached=d.clone();wf::store(&mut detached,&b).unwrap();detached.validate().unwrap();assert!(owner(&detached,&id).modifiers[1].surface_density_workflow.is_none());assert_eq!(mograph3d::plan(&detached,&id,t(),mat::IDENTITY).unwrap().placements.len(),64);
    let mut session=Session::new(d.clone()).unwrap();session.apply(session.revision(),&[Command::ReplaceDocument{document:detached}]).unwrap();session.undo(session.revision()).unwrap();assert_eq!(session.snapshot().document,d);
}
fn install(){
    let dir=std::env::temp_dir().join("graph-density-stock");
    for (name,manifest,shader_name,shader) in [
        ("voronoi",include_bytes!("../examples/plugins/external-builtin-voronoi/aetherflow-effect.json").as_slice(),"voronoi.wgsl",include_bytes!("../examples/plugins/external-builtin-voronoi/voronoi.wgsl").as_slice()),
        ("turbulence",include_bytes!("../examples/plugins/external-builtin-turbulence/aetherflow-effect.json").as_slice(),"turbulence_noise.wgsl",include_bytes!("../examples/plugins/external-builtin-turbulence/turbulence_noise.wgsl").as_slice())
    ]{let p=dir.join(name);std::fs::create_dir_all(&p).unwrap();std::fs::write(p.join("aetherflow-effect.json"),manifest).unwrap();std::fs::write(p.join(shader_name),shader).unwrap();}
    af::plugin_api::configure_external_effects(&dir,std::collections::BTreeSet::from(["com.aetherflow.builtin.voronoi-noise".into(),"com.aetherflow.builtin.turbulence-noise".into()])).unwrap();
}
#[test]
#[ignore="Exclusive native GPU"]
fn native_density_exact_stock_graph_uv_and_edit(){
    install();
    for kind in ["voronoi","turbulence_noise"]{
        let(mut d,id,wid,nid,target)=fixture(kind);
        assert!(mograph3d::plan(&d,&id,t(),mat::IDENTITY).is_err(),"cold Inspector must not launch GPU");
        let mut no=d.clone();let mut b=wf::read(&d).unwrap();let w=b.workflows.iter_mut().find(|w|w.id==wid).unwrap();let obj=w.nodes.iter_mut().find(|n|n.object_mesh_instances).unwrap();let i=wf::inputs(obj).iter().position(|p|*p=="Density").unwrap();obj.inputs[i]=None;wf::store(&mut no,&b).unwrap();
        let baseline=mograph3d::plan(&no,&id,t(),mat::IDENTITY).unwrap().placements;
        let samples=mograph3d::surface_samples(Some(&no),&owner(&no,&id).modifiers[1],t()).unwrap();let layer=owner(&no,&target);let asset=no.assets.iter().find(|a|Some(&a.id)==layer.source.as_ref()).unwrap();
        let uvs=af::primitives::texture_coordinates(asset.primitive.as_ref().unwrap()).unwrap();
        let mut original_mask=Vec::new();
        for edit in [false,true]{
            if edit{let mut b=wf::read(&d).unwrap();let w=b.workflows.iter_mut().find(|w|w.id==wid).unwrap();w.nodes.iter_mut().find(|n|n.id==nid).unwrap().effect.as_mut().unwrap().params.insert("seed".into(),19.);wf::store(&mut d,&b).unwrap();assert!(mograph3d::plan(&d,&id,t(),mat::IDENTITY).is_err());}
            let b=wf::read(&d).unwrap();let w=b.workflows.iter().find(|w|w.id==wid).unwrap();
            let mut branch=w.clone();branch.nodes.retain(|n|n.id==nid);
            let reference=wf::evaluate_image_branch_gpu_cancelable(&editor::blank(),&branch,&nid,"Image",t(),&||false).unwrap().readback_image().unwrap();
            let gpu=af::render::at_time_gpu_cancelable(&d,t(),&||false).unwrap().readback_image().unwrap();
            assert!(gpu.pixels.iter().any(|p|p[3]>0.));
            let actual=mograph3d::plan(&d,&id,t(),mat::IDENTITY).unwrap().placements;
            let threshold=|i:u32|{let mut x=(1u32^0x7e5a9b31).wrapping_add(i.wrapping_mul(0x9e3779b9));x=(x^(x>>16)).wrapping_mul(0x85ebca6b);x=(x^(x>>13)).wrapping_mul(0xc2b2ae35);(x^(x>>16)) as f64/u32::MAX as f64};
            for ((s,p),q) in samples.iter().zip(&actual).zip(&baseline){
                let tri=uvs[s.triangle.unwrap()].unwrap();let w=s.barycentric.unwrap();let uv:[f64;2]=std::array::from_fn(|j|(0..3).map(|i|tri[i][j]*w[i]).sum());
                let x=uv[0].clamp(0.,1.)*reference.width as f64-0.5;let y=(1.-uv[1].clamp(0.,1.))*reference.height as f64-0.5;
                let (ix,iy)=(x.floor(),y.floor());let (fx,fy)=(x-ix,y-iy);
                let at=|x:f64,y:f64|reference.pixels[y.clamp(0.,(reference.height-1) as f64)as usize*reference.width as usize+x.clamp(0.,(reference.width-1)as f64)as usize][0].clamp(0.,1.)as f64;
                let v=(at(ix,iy)*(1.-fx)+at(ix+1.,iy)*fx)*(1.-fy)+(at(ix,iy+1.)*(1.-fx)+at(ix+1.,iy+1.)*fx)*fy;
                assert_eq!(p.opacity>0.,v>=1.||v>0.&&threshold(s.sample_index)<v,"{kind} {edit} sample {}",s.sample_index);assert_eq!((&p.identity,p.world),(&q.identity,q.world));
            }
            let mask=actual.iter().map(|p|p.opacity>0.).collect::<Vec<_>>();
            if edit{assert_ne!(mask,original_mask,"parameter edit must change actual surviving IDs");}else{original_mask=mask;}
            eprintln!("{kind} edit={edit}: exact native pattern UV/readback retained {} of 64",actual.iter().filter(|p|p.opacity>0.).count());
        }
    }
}
