//! Native direct 2D Instance binding uses existing Source::Layer controller.
//! The 3D Instance path remains independent and byte-exact.
use crate::{document::{Document,Time},mograph::{self,Source},workflows::{self as wf,Node,Book,Workflow}};
pub const MODE:&str="nativeInstance2D";
pub const FEATURE:&str="mograph-direct-instance-2d.v1";
type Result<T>=std::result::Result<T,String>;
pub fn is_node(n:&Node)->bool{n.kind=="object"&&n.mode==MODE}
pub fn is_instance(n:&Node)->bool{is_node(n)||crate::mograph_instance_source::is_node(n)}
pub fn set_domain(n:&mut Node,spatial:bool)->Result<()>{
    if !is_instance(n){return Err("Expected native Instance".into())}
    if spatial==!is_node(n){return Ok(())}
    if n.object_layer.is_some()||n.inputs.iter().any(Option::is_some){return Err("Disconnect the source and create a new Instance to change an existing controller domain".into())}
    n.mode=if spatial{crate::mograph_instance_source::MODE}else{MODE}.into();
    n.target_geometry_stage=spatial.then(||"array-1".into());
    n.inputs=vec![None;wf::inputs(n).len()];Ok(())
}
fn source<'a>(doc:&'a Document,w:&Workflow,n:&Node)->Result<Option<(&'a str,&'a str)>>{
    let p=if let Some(link)=n.inputs.first().and_then(Option::as_ref){
        if link.port!="Layer"{return Err("2D Instance requires a native 2D Layer".into())}
        w.nodes.iter().find(|p|p.id==link.node&&!p.muted&&p.kind=="object").ok_or("Connect an existing native 2D Object Layer")?
    }else{
        let Some(p)=crate::mograph_collections::first_provider(w,n,false)?else{return Ok(None)};
        if n.object_layer.is_some(){let(c,_,anchor)=owner(doc,n)?;return Ok(Some((c,anchor)))}
        p
    };
    if p.kind!="object"||p.motion_target_3d!=Some(false)||p.object_instances{return Err("2D Instance requires a native 2D Layer, not Geometry or Instances".into())}
    let c=doc.compositions.iter().find(|c|Some(&c.id)==p.item.as_ref()).ok_or("Missing native 2D source composition")?;
    let l=c.layers.iter().find(|l|Some(&l.id)==p.object_layer.as_ref()).ok_or("Missing native 2D source layer")?;
    mograph::content(doc,c,&Source::Layer(l.id.clone())).map_err(|e|e.to_string())?;
    Ok(Some((&c.id,&l.id)))
}
fn owner<'a>(doc:&'a Document,n:&Node)->Result<(&'a str,&'a str,&'a str)>{
    let c=doc.compositions.iter().find(|c|Some(&c.id)==n.item.as_ref()).ok_or("Missing native 2D controller composition")?;
    let l=c.layers.iter().find(|l|Some(&l.id)==n.object_layer.as_ref()).ok_or("Missing native 2D controller")?;
    let Some(Source::Layer(id))=mograph::source(l)else{return Err("2D Instance must retain its original native Layer anchor".into())};
    mograph::validate(doc,c,l).map_err(|e|e.to_string())?;
    Ok((&c.id,&l.id,id))
}
pub(crate) fn sync(doc:&mut Document,b:&mut Book)->Result<()>{
    let previous=wf::read(doc).ok();
    for w in &mut b.workflows{for i in 0..w.nodes.len(){
        if !is_node(&w.nodes[i]){continue}
        let src=source(doc,w,&w.nodes[i])?.map(|(c,l)|(c.to_owned(),l.to_owned()));
        if w.nodes[i].object_layer.is_some(){
            let(c,l,anchor)=owner(doc,&w.nodes[i])?;
            if src.as_ref().is_some_and(|(sc,sl)|sc!=c||sl!=anchor){return Err("2D Instance is bound to its original native anchor".into())}
            if !previous.as_ref().is_some_and(|old|old.workflows.iter().any(|ow|ow.id==w.id&&ow.nodes.iter().any(|n|is_node(n)&&n.id==w.nodes[i].id&&n.object_layer.as_deref()==Some(l)))){return Err("Copied 2D Instance controller; add a fresh Instance".into())}
            continue
        }
        let Some((cid,id))=src else{continue};
        if doc.composition().id!=cid{return Err("2D Instance source must be in current composition".into())}
        let c=doc.composition();if c.fps.den!=1||!(1..=240).contains(&c.fps.num){return Err("2D Instance preview requires integer native frame rate".into())}
        let frames=(c.duration.seconds()*c.fps.seconds()).round()as u32;
        if frames==0||Time::new(frames as i64,c.fps.num).map_err(|e|e.to_string())?!=c.duration{return Err("2D Instance preview requires exact frame duration".into())}
        w.width=c.width;w.height=c.height;w.fps=c.fps.num as u32;w.frames=frames;
        let owner=mograph::create(doc,Source::Layer(id)).map_err(|e|e.to_string())?;
        let c=doc.composition();let n=&mut w.nodes[i];n.item=Some(c.id.clone());n.item_name=c.name.clone();n.item_kind="composition".into();n.object_layer=Some(owner);n.object_instances=true;n.object_mesh_instances=false;n.motion_target_3d=Some(false);
    }}
    if b.workflows.iter().flat_map(|w|&w.nodes).any(is_node){crate::editor::feature(doc,FEATURE);}
    Ok(())
}
pub(crate) fn validate(doc:&Document,b:&Book)->Result<()>{
    let mut claimed=std::collections::BTreeSet::new();
    for w in &b.workflows{for n in &w.nodes{
        if !is_node(n){continue}
        if !doc.required_features.iter().any(|f|f==FEATURE)||n.target_geometry_stage.is_some()||n.density_target.is_some()||n.object_geometry||n.object_mesh_instances{return Err("Invalid native 2D Instance domain".into())}
        let src=source(doc,w,n)?;
        if n.object_layer.is_some(){
            let(c,l,anchor)=owner(doc,n)?;
            if !n.object_instances||n.motion_target_3d!=Some(false)||!claimed.insert((c,l))||src.is_some_and(|(sc,sl)|sc!=c||sl!=anchor){return Err("Native 2D Instance source and controller disagree".into())}
        }else if src.is_some()||n.item.is_some()||n.object_instances||n.motion_target_3d.is_some(){return Err("Connected 2D Instance must materialize native controller".into())}
    }}
    Ok(())
}
