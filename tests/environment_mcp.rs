use aetherflow_headless::{capabilities::{control::{Endpoint,Headless,Output,Request},dispatch::{Grant,Invocation}},creative,editor,lighting,session::{Command,Session}};
use serde_json::{json,Value};
use std::{path::PathBuf,sync::atomic::AtomicBool};
struct Scratch {
    root: PathBuf,
}
impl Scratch {
    fn new() -> Self {
        let root = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("afs-creative-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        Self { root }
    }
    fn resources(&self) -> creative::Resources {
        creative::Resources::new(&self.root, creative::system_fonts()).unwrap()
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}
fn call(host: &mut Headless, request: Request) -> aetherflow_headless::Result<Output> {
    host.call(&request, &AtomicBool::new(false))
}
fn context(host: &mut Headless) -> Value {
    call(host, Request::Context).unwrap().value
}
fn invoke(
    host: &mut Headless,
    ctx: &Value,
    preview: Option<u64>,
    cap: &str,
    args: Value,
) -> aetherflow_headless::Result<Output> {
    call(
        host,
        Request::Invoke {
            invocation: Invocation {
                version: 1,
                session_id: ctx["sessionId"].as_u64().unwrap(),
                expected_revision: ctx["revision"].as_u64().unwrap(),
                capability: cap.into(),
                arguments: args,
            },
            preview,
        },
    )
}

#[test]
fn scoped_native_environment_edit_and_source_permissions(){
    let scratch=Scratch::new();let mut d=editor::blank();let comp=d.composition().id.clone();
    let path=scratch.root.join("hdr.exr");image::DynamicImage::ImageRgb32F(image::Rgb32FImage::from_pixel(16,8,image::Rgb([4.,1.,0.25]))).save_with_format(&path,image::ImageFormat::OpenExr).unwrap();
    d.assets.push(aetherflow_headless::document::ProjectItem{path_geometry:None,primitive:None,shape:None,path:Some(path.to_string_lossy().into_owned()),duration:None,id:"approved-hdr".into(),name:"HDR".into(),kind:"image".into(),size:[16.,8.],color_linear:[1.;4]});
    for feature in ["project-items.v1","media-sources.v1"]{editor::feature(&mut d,feature);}
    let mut s=Session::new(d.clone()).unwrap();
    let settings: aetherflow_headless::creative::scene_controls::RenderSettingsPatch=serde_json::from_value(json!({"environment":{"action":"set","source":"approved-hdr","intensity":2.5,"rotation":90.,"reflections":0.7},"preview":{"environmentReflections":false}})).unwrap();
    let old_light=lighting::light(&d);s.apply(0,&[Command::CreativeRenderSettings{composition:comp.clone(),settings:settings.clone()}]).unwrap();
    let applied=s.document().clone();let mut now=lighting::light(&applied);let e=now.environment.take().unwrap();let mut prior=old_light;prior.environment=None;assert_eq!(now,prior);assert_eq!(e.source,"approved-hdr");assert_eq!([e.intensity,e.rotation,e.reflections],[2.5,90.,0.7]);
    assert!(!applied.composition().render_engine.preview.environment_reflections);assert_eq!(applied.composition().render_engine.final_render,d.composition().render_engine.final_render);assert_eq!(applied.composition().layers,d.composition().layers);assert_eq!(applied.assets,d.assets);
    assert_eq!(aetherflow_headless::document::Document::parse(&applied.serialize().unwrap()).unwrap(),applied);s.undo(1).unwrap();assert_eq!(s.document(),&d);s.redo(2).unwrap();assert_eq!(s.document(),&applied);
    let candidate=Session::new(d.clone()).unwrap();let mut grant=Grant::read_only(&candidate,&[comp.clone()]).unwrap();grant.allow_creative(&candidate,&[comp.clone()],scratch.resources(),false).unwrap();let mut host=Headless::new(candidate,grant).unwrap();let ctx=context(&mut host);
    let edit=|h:&mut Headless,settings:Value|invoke(h,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":{"kind":"renderSettings","settings":settings}}));
    assert_eq!(edit(&mut host,serde_json::to_value(&settings).unwrap()).unwrap_err().code,"PERMISSION_DENIED");
    let candidate=Session::new(d.clone()).unwrap();let mut grant=Grant::read_only(&candidate,&[comp.clone()]).unwrap();grant.allow_creative(&candidate,&[comp.clone()],scratch.resources(),false).unwrap();grant.allow_asset_sources(&candidate,&["approved-hdr".into()]).unwrap();let mut host=Headless::new(candidate,grant).unwrap();let ctx=context(&mut host);let edit=|h:&mut Headless,settings:Value|invoke(h,&ctx,None,"creative.edit",json!({"compositionId":comp,"operation":{"kind":"renderSettings","settings":settings}}));
    let p=edit(&mut host,serde_json::to_value(&settings).unwrap()).unwrap().value["previewId"].as_u64().unwrap();let v=invoke(&mut host,&ctx,Some(p),"composition.inspect",json!({"compositionId":comp,"includeRenderSettings":true})).unwrap().value;assert_eq!(v["renderSettings"]["environment"]["source"],"approved-hdr");assert_eq!(v["renderSettings"]["environment"]["rotation"],90.);
    assert!(edit(&mut host,json!({"environment":{"action":"set","source":"approved-hdr","intensity":101.,"rotation":0.,"reflections":0.}})).is_err());
    let clear: aetherflow_headless::creative::scene_controls::RenderSettingsPatch=serde_json::from_value(json!({"environment":{"action":"clear"}})).unwrap();s.apply(s.revision(),&[Command::CreativeRenderSettings{composition:comp,settings:clear}]).unwrap();assert!(lighting::light(s.document()).environment.is_none());
}

#[test]
#[ignore="exclusive native Metal HDRI diffuse/reflections with real scene-linear EXR"]
fn actual_environment_mcp_hdr_image_native_pixels(){
    use aetherflow_headless as af;
    let scratch=Scratch::new();let mut d=editor::blank();d.composition_mut().width=128;d.composition_mut().height=96;
    let(mut d,id)=af::primitives::add(&d,"sphere").unwrap();let c=d.composition().id.clone();
    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();let tr=l.object_transform.as_mut().unwrap();tr.position=[64.,48.,0.];tr.scale=[0.22;3];
    let path=scratch.root.join("directional.exr");image::DynamicImage::ImageRgb32F(image::Rgb32FImage::from_fn(64,32,|x,_|image::Rgb(if x<32{[5.,0.2,0.1]}else{[0.1,1.,3.]}))).save_with_format(&path,image::ImageFormat::OpenExr).unwrap();
    d.assets.push(af::document::ProjectItem{path_geometry:None,primitive:None,shape:None,path:Some(path.to_string_lossy().into_owned()),duration:None,id:"native-hdr".into(),name:"Directional HDR".into(),kind:"image".into(),size:[64.,32.],color_linear:[1.;4]});for feature in ["project-items.v1","media-sources.v1"]{editor::feature(&mut d,feature);}
    lighting::set(&mut d,&id,lighting::Surface{color:[1.;3],model:lighting::Model::MetallicRoughness,roughness:0.4,..Default::default()},lighting::Light{ambient:0.,intensity:0.,fill:None,..Default::default()}).unwrap();
    let t=af::document::Time::new(0,1).unwrap();let draw=|d:&af::document::Document|{af::gpu_scene::take_used();let im=af::render::at_time_gpu_cancelable(d,t,&||false).unwrap().readback_image().unwrap();assert!(af::gpu_scene::take_used());im};
    let mut s=Session::new(d.clone()).unwrap();let patch=|s:&mut Session,v:Value|{let settings=serde_json::from_value(v).unwrap();s.apply(s.revision(),&[Command::CreativeRenderSettings{composition:c.clone(),settings}]).unwrap();};
    let env=|rotation:f64|json!({"action":"set","source":"native-hdr","intensity":1.0,"rotation":rotation,"reflections":1.0});
    patch(&mut s,json!({"environment":env(0.),"finalRender":{"directLights":false,"directShadows":false,"environmentDiffuse":true,"environmentReflections":false}}));let diffuse=draw(s.document());
    patch(&mut s,json!({"environment":env(180.)}));let rotated=draw(s.document());assert_ne!(diffuse.pixels,rotated.pixels);
    patch(&mut s,json!({"finalRender":{"environmentDiffuse":false,"environmentReflections":false}}));let dark=draw(s.document());assert!(diffuse.pixels.iter().zip(&dark.pixels).filter(|(a,b)|a[0]+a[2]>b[0]+b[2]+0.05).count()>20);
    patch(&mut s,json!({"finalRender":{"environmentReflections":true}}));let reflection=draw(s.document());assert!(reflection.pixels.iter().zip(&dark.pixels).filter(|(a,b)|a[0]+a[2]>b[0]+b[2]+0.005).count()>20);
    patch(&mut s,json!({"environment":env(0.)}));let reflected_rotated=draw(s.document());assert_ne!(reflection.pixels,reflected_rotated.pixels);
    patch(&mut s,json!({"environment":{"action":"clear"}}));assert_eq!(draw(s.document()).pixels,dark.pixels);
}
