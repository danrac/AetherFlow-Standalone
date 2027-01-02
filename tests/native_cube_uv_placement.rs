use aetherflow_headless as af;
use af::{document::{Document,Layer,Time,ProjectItem},session::{Session,Command},quad_model::{Face,FACES},uv_placement::{self,Placement},workflows as wf};
use serde_json::json;
fn t()->Time{Time::new(0,1).unwrap()}
fn layer<'a>(doc:&'a Document,id:&str)->&'a Layer{doc.composition().layers.iter().find(|l|l.id==id).unwrap()}
fn flip(face:Face)->Placement{Placement{scale:[-1.,1.],..Placement::identity(face)}}
fn fixture()->(Document,String){
 let mut d=af::editor::blank();let c=d.composition_mut();c.width=240;c.height=160;c.layers.clear();c.layer_order.clear();
 let(mut d,id)=af::primitives::add(&d,"cube").unwrap();let l=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();let o=l.object_transform.as_mut().unwrap();o.position=[120.,80.,0.];o.scale=[0.6;3];o.rotation=[0.;3];d.validate().unwrap();(d,id)
}
#[test]
fn native_cube_uv_two_triangles_per_face_roundtrip_undo_and_delete(){
 let(d,id)=fixture();let comp=d.composition().id.clone();let raw=uv_placement::chart(&d,layer(&d,&id)).unwrap();assert_eq!(raw.len(),12);
 let mut s=Session::new(d.clone()).unwrap();let p=Placement{face:Face::Front,scale:[-0.5,0.5],offset:[0.25,-0.25],rotation_degrees:90.};
 s.apply(s.revision(),&[Command::SetCubeUvPlacement{composition:comp.clone(),layer:id.clone(),placements:vec![p.clone()]}]).unwrap();
 let after=s.document().clone();let uv=uv_placement::chart(&after,layer(&after,&id)).unwrap();let n=FACES.iter().position(|f|*f==Face::Front).unwrap()*2;
 for i in 0..12{if i==n||i==n+1{assert_eq!(uv[i],raw[i].map(|c|c.map(|v|p.transform(v))));assert_ne!(uv[i],raw[i]);}else{assert_eq!(uv[i],raw[i]);}}
 assert_eq!(d.assets,after.assets);assert_eq!(layer(&d,&id),layer(&after,&id));assert_eq!(Document::parse(&after.serialize().unwrap()).unwrap(),after);
 assert!(uv_placement::assign(&after,&comp,&id,vec![flip(Face::Left),flip(Face::Left)]).is_err());
 let mut bad=flip(Face::Right);bad.scale[0]=0.;assert!(uv_placement::assign(&after,&comp,&id,vec![bad]).is_err());
 s.undo(s.revision()).unwrap();assert_eq!(s.document(),&d);s.redo(s.revision()).unwrap();assert_eq!(s.document(),&after);
 s.apply(s.revision(),&[Command::RemoveLayer{layer:id.clone()}]).unwrap();assert!(uv_placement::placements(s.document(),&id).is_empty());s.undo(s.revision()).unwrap();assert_eq!(s.document(),&after);
}
#[test]
fn actual_mcp_cube_uv_placement_authoring_and_scope(){
 use af::{capabilities::dispatch::Grant,mcp::Server};
 let(d,id)=fixture();let comp=d.composition().id.clone();let s=Session::new(d).unwrap();let mut grant=Grant::read_only(&s,&[comp.clone()]).unwrap();let root=std::env::temp_dir().canonicalize().unwrap();grant.allow_creative(&s,&[comp.clone()],af::creative::Resources::new(&root,Default::default()).unwrap(),false).unwrap();let mut server=Server::with_grant(s,grant,"native uv").unwrap();
 let rpc=|server:&mut Server,method:&str,params:serde_json::Value|server.handle(&serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":method,"params":params})).unwrap()).unwrap()["result"].clone();
 rpc(&mut server,"initialize",json!({"protocolVersion":"2025-11-25","clientInfo":{"name":"native uv","version":"1"},"capabilities":{}}));assert!(server.handle(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
 let ctx=rpc(&mut server,"tools/call",json!({"name":"aetherflow.session","arguments":{}}));let sid=ctx["structuredContent"]["sessionId"].as_u64().unwrap();
 let schema=rpc(&mut server,"tools/call",json!({"name":"creative.operations","arguments":{"sessionId":sid,"expectedRevision":0,"arguments":{"kinds":["cubeUvPlacement"]}}}));assert!(schema.to_string().contains("cubeUvPlacement"));
 let send=|server:&mut Server,layer:&str|rpc(server,"tools/call",json!({"name":"creative.edit","arguments":{"sessionId":sid,"expectedRevision":0,"arguments":{"compositionId":comp,"operation":{"kind":"cubeUvPlacement","layer":layer,"placements":[flip(Face::Front)]}}}}));
 let wrong=send(&mut server,"other-comp-cube");assert_eq!(wrong["isError"],true);
 let actual=send(&mut server,&id);assert_ne!(actual["isError"],true,"{actual}");
}
fn textured(dir:&std::path::Path)->(Document,String,String){
 let(d,id)=fixture();let mut d=d;let comp=d.composition().id.clone();
 for (name,mask) in [("base-fixture",false),("mask-fixture",true)]{
  let path=dir.join(format!("{name}.png"));
  let im=af::render::Image{role:af::render::ImageRole::Color,width:32,height:32,time:t(),pixels:(0..1024).map(|i|if mask{if i%32<16{[1.;4]}else{[0.,0.,0.,1.]}}else if i%32<16{[0.35,0.02,0.02,1.]}else{[0.02,0.02,0.35,1.]}).collect()};
  std::fs::write(&path,af::export::image_bytes(&im,af::export::ImageFormat::Png8,None).unwrap()).unwrap();
  d.assets.push(ProjectItem{id:name.into(),name:name.into(),kind:"image".into(),size:[32.;2],color_linear:[1.;4],path:Some(path.to_str().unwrap().into()),duration:None,path_geometry:None,shape:None,primitive:None});
 }
 for f in ["project-items.v1","media-sources.v1","primitive-textures.v1"]{af::editor::feature(&mut d,f);}
 let mut w=wf::new_workflow("local-cube-uv","Actual color and emission chart");w.width=32;w.height=32;
 let mut owner=wf::new_node(&w,"object_layer");wf::bind(&d,&mut owner,&comp).unwrap();wf::bind_object_layer(&d,&mut owner,Some(&id)).unwrap();let oid=owner.id.clone();w.nodes.push(owner);
 let mut base=wf::new_node(&w,"project_source");wf::bind(&d,&mut base,"base-fixture").unwrap();let bid=base.id.clone();w.nodes.push(base);
 let mut mask=wf::new_node(&w,"project_source");wf::bind(&d,&mut mask,"mask-fixture").unwrap();let eid=mask.id.clone();w.nodes.push(mask);
 let mut material=wf::new_node(&w,"material");let s=material.material.as_mut().unwrap();s.enabled=true;s.model=af::lighting::Model::MetallicRoughness;s.color=[1.;3];s.emission=2.;s.roughness=0.5;s.metallic=0.;let mid=material.id.clone();w.nodes.push(material);
 let set=wf::new_node(&w,"set_material");let sid=set.id.clone();w.nodes.push(set);let out=wf::new_node(&w,"geometry_output");let outid=out.id.clone();w.nodes.push(out);
 for (to,i,from,port) in [(&mid,0,&bid,"Layer"),(&mid,8,&eid,"Layer"),(&sid,0,&oid,"Geometry"),(&sid,1,&mid,"Material"),(&outid,0,&sid,"Geometry")]{wf::connect_in_document(&d,&mut w,to,i,Some(wf::Link{node:from.clone(),port:port.into()})).unwrap();}
 wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();d=af::geometry_material::apply_direct(&d,&w.id,&outid).unwrap();d.validate().unwrap();(d,id,mid)
}
#[test]
#[ignore="exclusive actual native GPU UV chart with mapped emission"]
fn native_cube_independent_front_flip_albedo_and_emission_same_chart(){
 let dir=std::env::temp_dir().join(format!("cube-uv-gpu-{}",std::process::id()));std::fs::create_dir_all(&dir).unwrap();
 let(d,id,mid)=textured(&dir);let comp=d.composition().id.clone();let changed=uv_placement::assign(&d,&comp,&id,vec![flip(Face::Front)]).unwrap();
 assert_eq!(af::lighting::surface(&d,&id),af::lighting::surface(&changed,&id),"whole Material unchanged");
 let draw=|d:&Document|af::render::at_time_gpu_preview_cancelable(d,t(),1,&||false).unwrap().readback_image().unwrap();
 let a=draw(&d);let b=draw(&changed);assert!(a.pixels.iter().zip(&b.pixels).filter(|(a,b)|a[..3].iter().zip(&b[..3]).any(|(x,y)|(x-y).abs()>0.01)).count()>100);
 assert!(a.pixels.iter().zip(&b.pixels).all(|(a,b)|a[3]==b[3]),"UV placement must not change geometry");
 let halves=|im:&af::render::Image|{let mut sum=[0.;2];for(i,p)in im.pixels.iter().enumerate(){if p[3]>0.5{sum[usize::from(i%im.width as usize>=im.width as usize/2)]+=p[0]+p[1]+p[2];}}sum};
 let x=halves(&a);let y=halves(&b);assert!((x[0]-x[1])*(y[0]-y[1])<0.,"actual emission moves across mirrored front island: {x:?} {y:?}");
 for a in [&d,&changed]{let mut other=a.clone();other.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap().rotation[1]=180.;let img=draw(&other);if a==&d{std::fs::write(dir.join("back.raw"),img.pixels.iter().flat_map(|p|p.iter().flat_map(|v|v.to_le_bytes())).collect::<Vec<_>>()).unwrap();}else{assert_eq!(std::fs::read(dir.join("back.raw")).unwrap(),img.pixels.iter().flat_map(|p|p.iter().flat_map(|v|v.to_le_bytes())).collect::<Vec<_>>(),"unselected opposite face exact");}}
 let mut neutral=changed.clone();let mut book=wf::read(&neutral).unwrap();book.workflows[0].nodes.iter_mut().find(|n|n.id==mid).unwrap().material.as_mut().unwrap().emission=0.;wf::store(&mut neutral,&book).unwrap();assert_ne!(draw(&neutral).pixels,b.pixels,"native mapped emission contributes independently");
 assert_eq!(draw(&Document::parse(&changed.serialize().unwrap()).unwrap()).pixels,b.pixels);
 for (n,img) in [("front-original",&a),("front-flipped",&b)]{std::fs::write(dir.join(format!("{n}.png")),af::render::png_bytes(img).unwrap()).unwrap();}
}

// Focused independent numeric roles. Native source files are RGB8 raw data;
// only one role is present per case so a color change cannot masquerade as
// a normal or roughness change. No artist asset is used.
fn raw_map(d:&mut Document,dir:&std::path::Path,id:&str,normal:bool){
    let path=dir.join(format!("{id}.png"));
    image::RgbImage::from_fn(32,32,|x,_|image::Rgb(if normal{
        // Tangent Y +/- tilt, no tangent X component: flipping U shifts
        // the source sample while the expected Y world direction remains.
        if x<16{[128,221,215]}else{[128,34,215]}
    }else{if x<16{[20;3]}else{[230;3]}})).save(&path).unwrap();
    d.assets.push(ProjectItem{id:id.into(),name:id.into(),kind:"image".into(),size:[32.;2],color_linear:[1.;4],path:Some(path.to_str().unwrap().into()),duration:None,path_geometry:None,shape:None,primitive:None});
    af::editor::feature(d,"project-items.v1");af::editor::feature(d,"media-sources.v1");
}
fn draw_native(d:&Document)->af::render::Image{
    af::gpu_scene::take_used();
    let im=af::render::at_time_gpu_cancelable(d,t(),&||false).unwrap().readback_image().unwrap();
    assert!(af::gpu_scene::take_used(),"actual native scene raster required");im
}
fn rgb_changed(a:&af::render::Image,b:&af::render::Image,threshold:f32)->usize{
    assert_eq!([a.width,a.height],[b.width,b.height]);assert!(a.pixels.iter().zip(&b.pixels).all(|(a,b)|a[3]==b[3]),"geometry coverage must remain exact");
    a.pixels.iter().zip(&b.pixels).filter(|(a,b)|(0..3).any(|c|(a[c]-b[c]).abs()>threshold)).count()
}
fn side_mean(im:&af::render::Image)->[f64;2]{
    // Interior same-size symmetric windows avoid silhouette/edges.
    let mut out=[0.;2];let mut count=[0.;2];
    let mid=im.width as i32/2;let ymid=im.height as i32/2;
    for y in ymid-24..ymid+24 {for dx in 8..32 {for k in 0..2 {
        let x=mid+if k==0{-dx}else{dx};let p=im.pixels[(y as u32*im.width+x as u32)as usize];assert!(p[3]>0.99);
        out[k]+=(p[0]+p[1]+p[2])as f64/3.;count[k]+=1.;
    }}}
    [out[0]/count[0],out[1]/count[1]]
}
#[test]
#[ignore="exclusive actual native Metal isolated independent Normal and Roughness face UV"]
fn actual_cube_face_uv_independent_numeric_roles_and_neutral_controls(){
    let dir=std::env::temp_dir().join(format!("cube-uv-numeric-{}",std::process::id()));std::fs::create_dir(&dir).unwrap();
    for normal in [true,false] {
        let(mut d,id)=fixture();let comp=d.composition().id.clone();
        let role=if normal{"normal-raw"}else{"roughness-raw"};raw_map(&mut d,&dir,role,normal);
        let mut s=af::lighting::Surface{enabled:true,model:af::lighting::Model::MetallicRoughness,color:[0.35;3],metallic:if normal{0.}else{0.6},roughness:0.55,..Default::default()};
        if normal{s.maps.normal=Some(role.into());}else{s.maps.roughness=Some(role.into());}
        let light=af::lighting::Light{ambient:0.03,intensity:0.9,direction:if normal{[0.,-0.65,0.76]}else{[0.,0.,1.]},fill:None,..Default::default()};
        af::lighting::set(&mut d,&id,s.clone(),light.clone()).unwrap();
        let changed=uv_placement::assign(&d,&comp,&id,vec![flip(Face::Front)]).unwrap();
        assert_eq!(af::lighting::surface(&d,&id),af::lighting::surface(&changed,&id));
        let a=draw_native(&d);let b=draw_native(&changed);let differ=rgb_changed(&a,&b,0.005);
        let x=side_mean(&a);let y=side_mean(&b);
        eprintln!("actual native {role} face flip changed={differ} before={x:?} after={y:?}");
        assert!(differ>100,"independent numeric map must produce visible face change");
        assert!((x[0]-x[1])*(y[0]-y[1])<0.,"numeric response must move between sides");
        // No role map: changing UV alone must not alter a scalar material.
        let mut neutral=d.clone();if normal{s.maps.normal=None;}else{s.maps.roughness=None;}
        af::lighting::set(&mut neutral,&id,s,light).unwrap();
        let neutral_changed=uv_placement::assign(&neutral,&comp,&id,vec![flip(Face::Front)]).unwrap();
        assert_eq!(draw_native(&neutral).pixels,draw_native(&neutral_changed).pixels);
        // The opposite unselected face retains exact actual rendered numbers.
        let back=|d:&Document|{let mut d=d.clone();d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap().rotation[1]=180.;draw_native(&d)};
        assert_eq!(back(&d).pixels,back(&changed).pixels);
        assert_eq!(draw_native(&Document::parse(&changed.serialize().unwrap()).unwrap()).pixels,b.pixels);
    }
}
#[test]
#[ignore="exclusive actual native off-camera secondary color and emission face UV"]
fn actual_cube_face_uv_offcamera_reflection_resolves_independent_face(){
    let dir=std::env::temp_dir().join(format!("cube-uv-reflection-{}",std::process::id()));std::fs::create_dir(&dir).unwrap();
    let(mut d,id,mid)=textured(&dir);let c=d.composition_mut();c.width=256;c.height=144;
    let tr=c.layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap();
    // Same established native off-camera fixture, thin cube instead of an
    // open plane. Only one of its two broad +/-Z local faces can face mirror.
    tr.position=[305.,72.,200.];tr.rotation=[0.,90.,0.];tr.scale=[0.42,0.35,0.04];
    let(mut d,receiver)=af::primitives::add(&d,"cube").unwrap();
    let tr=d.composition_mut().layers.iter_mut().find(|l|l.id==receiver).unwrap().object_transform.as_mut().unwrap();
    tr.position=[128.,72.,0.];tr.rotation=[0.;3];tr.scale=[3.,3.,0.01];
    let light=af::lighting::Light{ambient:0.,intensity:0.,fill:None,..Default::default()};
    af::lighting::set(&mut d,&receiver,af::lighting::Surface{color:[0.9;3],model:af::lighting::Model::MetallicRoughness,metallic:1.,roughness:0.04,..Default::default()},light).unwrap();
    af::editor::feature(&mut d,"render-engine-properties.v1");
    let p=&mut d.composition_mut().render_engine.final_render;p.environment_diffuse=false;p.environment_reflections=false;p.direct_lights=false;p.direct_shadows=false;p.scene_reflections=false;p.diffuse_bounce=false;p.mapped_secondary=true;
    af::editor::feature(&mut d,af::scene_render_settings::MAPPED_SECONDARY_FEATURE);
    let comp=d.composition().id.clone();d.validate().unwrap();
    let off=draw_native(&d);d.composition_mut().render_engine.final_render.scene_reflections=true;
    let base=draw_native(&d);assert!(rgb_changed(&off,&base,0.005)>20,"actual offscreen emitter must reflect");
    let mut visible=Vec::new();
    for face in [Face::Front,Face::Back]{
        let changed=uv_placement::assign(&d,&comp,&id,vec![flip(face)]).unwrap();
        let im=draw_native(&changed);let count=rgb_changed(&base,&im,0.005);
        let mut direct=changed.clone();direct.composition_mut().render_engine.final_render.scene_reflections=false;
        assert_eq!(draw_native(&direct).pixels,off.pixels,"target must be absent from direct camera raster");
        eprintln!("actual off-camera secondary {face:?} flip changed {count}");
        if count>20{
            assert_eq!(draw_native(&Document::parse(&changed.serialize().unwrap()).unwrap()).pixels,im.pixels);
            visible.push((face,changed,im));
        }else{assert_eq!(im.pixels,base.pixels,"unseen opposite broad face must be exact");}
    }
    assert_eq!(visible.len(),1,"exactly one broad local face is seen by the mirror");
    let(face,mut changed,im)=visible.pop().unwrap();
    // That face's receiver change is actually due to mapped color/emission:
    // extinguish only the original native Emission Mask strength.
    let mut book=wf::read(&changed).unwrap();book.workflows[0].nodes.iter_mut().find(|n|n.id==mid).unwrap().material.as_mut().unwrap().emission=0.;
    wf::store(&mut changed,&book).unwrap();assert!(rgb_changed(&im,&draw_native(&changed),0.005)>20);
    eprintln!("actual reflected mapped emitter face {face:?} proved; unselected counterpart exact");
}

#[test]
fn roughness_only_native_cpu_decoded_map_and_chart_are_nonuniform(){
    let dir=std::env::temp_dir().join(format!("cube-uv-data-cpu-{}",std::process::id()));std::fs::create_dir(&dir).unwrap();
    let(mut d,id)=fixture();let comp=d.composition().id.clone();raw_map(&mut d,&dir,"rough-cpu",false);
    let mut s=af::lighting::Surface{enabled:true,model:af::lighting::Model::MetallicRoughness,..Default::default()};s.maps.roughness=Some("rough-cpu".into());
    af::lighting::set(&mut d,&id,s,Default::default()).unwrap();
    let changed=uv_placement::assign(&d,&comp,&id,vec![flip(Face::Front)]).unwrap();
    let a=af::mesh_texture::load_maps(&d,layer(&d,&id),t()).unwrap().unwrap();let b=af::mesh_texture::load_maps(&changed,layer(&changed,&id),t()).unwrap().unwrap();
    assert!(a.sample_numeric_lod([0.25,0.5],0.)[0]<0.15);
    assert!(a.sample_numeric_lod([0.75,0.5],0.)[0]>0.8);
    assert_eq!(a.pixels,b.pixels,"actual numeric image unchanged");
    let front=FACES.iter().position(|f|*f==Face::Front).unwrap()*2;
    for i in 0..a.uvs.len(){if (front..front+2).contains(&i){assert_ne!(a.uvs[i],b.uvs[i]);}else{assert_eq!(a.uvs[i],b.uvs[i]);}}
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore="exclusive actual native Metal legacy base + normal + roughness comparator"]
fn actual_cube_uv_numeric_base_normal_legacy_comparator(){
    let out=std::path::PathBuf::from(std::env::var_os("AF_UV_COMPARATOR_OUT").expect("explicit isolated comparator output path"));std::fs::create_dir(&out).unwrap();
    let(mut d,id)=fixture();let comp=d.composition().id.clone();
    raw_map(&mut d,&out,"rough-comparator",false);raw_map(&mut d,&out,"normal-comparator",true);
    let path=out.join("constant-white.png");image::RgbImage::from_pixel(32,32,image::Rgb([255;3])).save(&path).unwrap();
    d.assets.push(ProjectItem{id:"base-comparator".into(),name:"Constant opaque white".into(),kind:"image".into(),size:[32.;2],color_linear:[1.;4],path:Some(path.to_str().unwrap().into()),duration:None,path_geometry:None,shape:None,primitive:None});
    let mut s=af::lighting::Surface{enabled:true,model:af::lighting::Model::MetallicRoughness,color:[0.35;3],metallic:0.6,roughness:0.55,texture:Some("base-comparator".into()),..Default::default()};s.maps.roughness=Some("rough-comparator".into());
    let light=af::lighting::Light{ambient:0.03,intensity:0.9,direction:[0.,0.,1.],fill:None,..Default::default()};
    af::lighting::set(&mut d,&id,s.clone(),light.clone()).unwrap();
    let dump=|name:&str,im:&af::render::Image|{let bytes=im.pixels.iter().flat_map(|p|p.iter().flat_map(|v|v.to_le_bytes())).collect::<Vec<_>>();std::fs::write(out.join(format!("{name}.raw")),bytes).unwrap();};
    let original=draw_native(&d);let flipped=uv_placement::assign(&d,&comp,&id,vec![flip(Face::Front)]).unwrap();let flipped_image=draw_native(&flipped);
    assert!(rgb_changed(&original,&flipped_image,0.005)>100,"actual Roughness with base fallback must respond independently");
    dump("base-rough-original",&original);dump("base-rough-flipped",&flipped_image);
    // Add a Normal role; the existing chart carrier remains intact.
    s.maps.normal=Some("normal-comparator".into());af::lighting::set(&mut d,&id,s,light).unwrap();let mapped=draw_native(&d);
    let flipped=uv_placement::assign(&d,&comp,&id,vec![flip(Face::Front)]).unwrap();let flipped_image=draw_native(&flipped);
    assert!(rgb_changed(&mapped,&flipped_image,0.005)>100);
    dump("base-normal-rough-original",&mapped);dump("base-normal-rough-flipped",&flipped_image);
}
