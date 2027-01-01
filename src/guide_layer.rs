//! Explicit editor-only reference artwork. A guide is never part of the
//! production composition; the Composition Viewer blends it after scene resolve.
use crate::{document::{Document, Layer}, error, Result};
pub const FEATURE: &str="guide-layer.v1";

fn mentions(v:&serde_json::Value,id:&str)->bool {
    match v {
        serde_json::Value::String(s)=>s==id,
        serde_json::Value::Array(a)=>a.iter().any(|v|mentions(v,id)),
        serde_json::Value::Object(m)=>m.iter().any(|(k,v)| k==id||mentions(v,id)),
        _=>false,
    }
}

/// First supported scope: unbound, ordinary 2D still artwork or a solid.
/// No references may consume it, including through an opaque extension.
pub fn eligible(doc:&Document,layer:&Layer)->Result<()> {
    let refused=||error("UNSUPPORTED_GUIDE_LAYER",&layer.id,
        "Guide Layer supports independent 2D still images and solids with Normal blend; disconnect any graph, matte, parenting or other layer dependency first");
    if layer.kind!="solid" || layer.scene_3d || layer.camera.is_some() || layer.light.is_some()
        || layer.extrusion.is_some() || layer.material.is_some() || layer.matte.is_some()
        || layer.blend!="normal" || !layer.modifiers.is_empty() || !layer.effects.is_empty()
        || layer.motion_blur || layer.solo || layer.source.as_ref().is_some_and(|id|
            !doc.assets.iter().any(|a| &a.id==id && matches!(a.kind.as_str(),"image"|"solid")))
        || crate::project_color::active(doc)
    {return Err(refused())}
    for other in doc.compositions.iter().flat_map(|c|&c.layers).filter(|l|l.id!=layer.id) {
        if mentions(&serde_json::to_value(other).map_err(|_|refused())?,&layer.id){return Err(refused())}
    }
    if doc.extensions.iter().any(|(k,v)|k!="org.aetherflow.layer-labels" && mentions(v,&layer.id)){
        return Err(refused())
    }
    Ok(())
}

pub(crate) fn validate(doc:&Document)->Result<()> {
    for layer in doc.compositions.iter().flat_map(|c|&c.layers).filter(|l|l.guide_layer) {
        if !doc.required_features.iter().any(|f|f==FEATURE){return Err(error("MISSING_FEATURE",&layer.id,FEATURE))}
        eligible(doc,layer)?;
    }
    Ok(())
}

pub fn set(doc:&Document,id:&str,on:bool)->Result<Document>{
    let l=doc.composition().layers.iter().find(|l|l.id==id).ok_or_else(||error("MISSING_OBJECT",id,"Layer not found"))?;
    if on {eligible(doc,l)?;}
    let mut next=doc.clone();
    next.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().guide_layer=on;
    if on && !next.required_features.iter().any(|f|f==FEATURE){next.required_features.push(FEATURE.into());}
    if !next.compositions.iter().any(|c|c.layers.iter().any(|l|l.guide_layer)){next.required_features.retain(|f|f!=FEATURE);}
    next.validate()?;
    Ok(next)
}

/// Remove actual layer records before production render/cache/scene evaluation.
/// The original validated native document is untouched. No graph or consumer may
/// refer to these IDs (eligibility validator). Layer labels are editor metadata.
pub(crate) fn production(doc:&Document)->Option<Document> {
    if !doc.compositions.iter().any(|c|c.layers.iter().any(|l|l.guide_layer)){return None}
    let mut next=doc.clone();
    let mut removed=std::collections::BTreeSet::new();
    for c in &mut next.compositions {
        removed.extend(c.layers.iter().filter(|l|l.guide_layer).map(|l|l.id.clone()));
        c.layers.retain(|l|!l.guide_layer);
        c.layer_order.retain(|id|!removed.contains(id));
    }
    if let Some(labels)=next.extensions.get_mut("org.aetherflow.layer-labels").and_then(|v|v.as_object_mut()){labels.retain(|id,_|!removed.contains(id));}
    next.required_features.retain(|f|f!=FEATURE);
    Some(next)
}

pub fn has_active(doc:&Document)->bool {doc.composition().layers.iter().any(|l|l.guide_layer&&l.visible)}

/// Actual native post-scene blend. The resident source remains clean and the
/// caller must never put this editor-only display in a RAM/export cache.
pub fn overlay(doc:&Document,time:crate::document::Time,divisor:u32,
    base:&crate::gpu_frame::GpuFrame,cancelled:&dyn Fn()->bool)->Result<crate::gpu_frame::GpuFrame>{
    use crate::{evaluate,render::{self,RenderTarget},gpu_compositor::GpuCanvas};
    let comp=doc.composition();
    let target=RenderTarget::for_composition(comp,if [base.width(),base.height()]==[comp.width,comp.height]{1}else{divisor})?;
    let guides:Vec<_>=comp.layer_order.iter().filter_map(|id|comp.layers.iter().find(|l|&l.id==id))
        .filter(|l|l.guide_layer&&evaluate::layer_enabled(l,time)).collect();
    if guides.is_empty(){return Ok(base.clone())}
    // The canvas ping-pongs. Never borrow the clean resident texture as
    // a writable backdrop: multiple guide layers could overwrite that source.
    let mut canvas=GpuCanvas::new(base.width(),base.height(),time,base.depth(),base.hdr())?;
    canvas.blend_frame(base,"normal",cancelled)?;
    for layer in guides {
        render::check_cancelled(cancelled)?;
        let frame=render::gpu_layer_frame_depth(doc,layer,time,0,target,cancelled)?
            .ok_or_else(||error("UNSUPPORTED_GUIDE_LAYER",&layer.id,"Guide did not produce a resident 2D frame"))?;
        let frame=if frame.width()!=base.width()||frame.height()!=base.height(){
            crate::gpu_resample::resize_box(&frame,base.width(),base.height(),cancelled)?
        }else{frame};
        canvas.blend_frame(&frame,"normal",cancelled)?;
    }
    canvas.finish()
}

/// Editor-only Guide composition on an already native shaded ROI. Evaluate
/// each independent 2D Guide through its existing full-domain source path,
/// then copy only its exact original-coordinate pixels into the ROI. No
/// full-frame 3D render or altered Guide sampling/blend/precision, and no
/// insertion into production/export/RAM cache.
pub(crate) fn overlay_region(doc:&Document,time:crate::document::Time,region:crate::region_render::RegionRect,
    base:&crate::gpu_frame::GpuFrame,cancelled:&dyn Fn()->bool)->Result<crate::gpu_frame::GpuFrame>{
    use crate::{evaluate,render::{self,RenderTarget},gpu_compositor::GpuCanvas};
    let comp=doc.composition();region.check(comp.width,comp.height)?;
    if region.extent()!=[base.width(),base.height()]{return Err(crate::region_render::unsupported("Guide overlay region extent mismatch"));}
    let guides:Vec<_>=comp.layer_order.iter().filter_map(|id|comp.layers.iter().find(|l|&l.id==id))
        .filter(|l|l.guide_layer&&evaluate::layer_enabled(l,time)).collect();
    if guides.is_empty(){return Ok(base.clone());}
    let target=RenderTarget::full(comp);
    let [w,h]=region.extent();let mut canvas=GpuCanvas::new(w,h,time,base.depth(),base.hdr())?;
    canvas.blend_frame(base,"normal",cancelled)?;
    for layer in guides{
        render::check_cancelled(cancelled)?;
        let frame=render::gpu_layer_frame_depth(doc,layer,time,0,target,cancelled)?
            .ok_or_else(||error("UNSUPPORTED_GUIDE_LAYER",&layer.id,"Guide did not produce a resident 2D frame"))?;
        let frame=if frame.width()!=comp.width||frame.height()!=comp.height{
            crate::gpu_resample::resize_box(&frame,comp.width,comp.height,cancelled)?
        }else{frame};
        let crop=crate::region_render::guide_crop(&frame,region,cancelled)?;
        canvas.blend_frame(&crop,"normal",cancelled)?;
        crate::profile_capture::count("Region native editor Guide layers",1);
    }
    canvas.finish()
}
