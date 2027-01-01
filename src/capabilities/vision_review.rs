//! Bounded read-only visual-review building blocks. The host must authorize
//! the selected reference, active composition, actual render provenance and
//! scope before invoking. This does NOT expose a new MCP capability, authorize
//! a render or commit, infer a reference alignment, or prove light causality.
use crate::{document::Document,error,Result};
use image::{Rgba,RgbaImage};
use serde::Serialize;
const MAX_INPUT_SIDE:u32=4096;
const MAX_CROP_SIDE:u32=1024;
const MAX_CANDIDATES:usize=16;

#[derive(Debug,Clone,Copy,PartialEq,Serialize)]
#[serde(rename_all="camelCase")]
pub struct UniformFit {
    pub scale:f64,
    pub offset:[f64;2],
    pub current_extent:[u32;2],
    pub reference_extent:[u32;2],
}
#[derive(Debug)]
pub struct MatchedCrop {
    pub fit:UniformFit,
    /// Actual current image coordinates: [left, top, right, bottom), not
    /// normalized or composition coordinates unless the image is Full.
    pub current_rect:[u32;4],
    pub current:RgbaImage,
    pub reference:RgbaImage,
}
fn fail(msg:&str)->crate::Error{error("INVALID_ARGUMENTS","visionReview",msg)}
fn valid_extent(w:u32,h:u32)->bool{w>0&&h>0&&w<=MAX_INPUT_SIDE&&h<=MAX_INPUT_SIDE}
/// Native visual payloads carry larger images than PDF sample records. Keep
/// the PDF decoder's own 700k encoded cap untouched. This pure, bounded
/// decoder admits only canonical base64, with no whitespace or permissive
/// padding, and derives the envelope from the actual 2/4 MiB decoded cap.
fn visual_base64(encoded:&str,limit:usize)->Result<Vec<u8>>{
    const MAX_VISUAL_BYTES:usize=4*1024*1024;
    if limit==0||limit>MAX_VISUAL_BYTES{return Err(fail("Invalid visual image byte allowance."));}
    let max_encoded=limit.checked_add(2).and_then(|n|n.checked_div(3)).and_then(|n|n.checked_mul(4)).ok_or_else(||fail("Visual image length overflowed."))?;
    if encoded.is_empty()||encoded.len()>max_encoded||encoded.len()%4!=0{return Err(fail("Visual image exceeds its encoded allowance or is malformed."));}
    let padding=if encoded.ends_with("=="){2}else if encoded.ends_with('='){1}else{0};
    let decoded_len=(encoded.len()/4).checked_mul(3).and_then(|n|n.checked_sub(padding)).ok_or_else(||fail("Visual image length overflowed."))?;
    if decoded_len>limit{return Err(fail("Visual image exceeds its decoded allowance."));}
    fn value(c:u8)->Result<u8>{Ok(match c{
        b'A'..=b'Z'=>c-b'A',b'a'..=b'z'=>c-b'a'+26,b'0'..=b'9'=>c-b'0'+52,b'+'=>62,b'/'=>63,
        _=>return Err(fail("Invalid visual image base64 alphabet.")),
    })}
    let mut decoded=Vec::with_capacity(decoded_len);
    let groups=encoded.len()/4;
    for (i,q) in encoded.as_bytes().chunks_exact(4).enumerate(){
        let a=value(q[0])?;let b=value(q[1])?;let final_group=i+1==groups;
        decoded.push((a<<2)|(b>>4));
        if q[2]==b'='{
            if !final_group||q[3]!=b'='||b&0x0f!=0{return Err(fail("Invalid visual image base64 padding."));}
            continue;
        }
        let c=value(q[2])?;decoded.push((b<<4)|(c>>2));
        if q[3]==b'='{
            if !final_group||c&0x03!=0{return Err(fail("Invalid visual image base64 padding."));}
            continue;
        }
        let d=value(q[3])?;decoded.push((c<<6)|d);
    }
    if decoded.len()!=decoded_len{return Err(fail("Visual image decoded length is inconsistent."));}
    Ok(decoded)
}
/// Decode only bounded native PNG payload, with presentation RGBA8 output.
/// Used by the host-authorized visual comparison route; no file/network IO.
pub fn presentation_png(encoded:&str,limit:usize)->Result<RgbaImage>{
    use image::ImageDecoder;
    let bytes=visual_base64(encoded,limit)?;
    let mut limits=image::Limits::default();limits.max_image_width=Some(MAX_INPUT_SIDE);limits.max_image_height=Some(MAX_INPUT_SIDE);limits.max_alloc=Some(80*1024*1024);
    let decoder=image::codecs::png::PngDecoder::with_limits(std::io::Cursor::new(bytes),limits).map_err(|_|fail("Invalid bounded native PNG"))?;
    if decoder.is_apng().map_err(|_|fail("Invalid native PNG"))?{return Err(fail("Animated PNG is not a sampled still"));}
    let dimensions=decoder.dimensions();if !valid_extent(dimensions.0,dimensions.1){return Err(fail("Native image exceeds its presentation bound"));}
    Ok(image::DynamicImage::from_decoder(decoder).map_err(|_|fail("Invalid bounded native PNG samples"))?.to_rgba8())
}
pub(crate) fn presentation_crop_png(img:&RgbaImage)->Result<Vec<u8>>{
    use image::ImageEncoder;
    let mut bytes=vec![];
    image::codecs::png::PngEncoder::new(&mut bytes).write_image(img.as_raw(),img.width(),img.height(),image::ExtendedColorType::Rgba8).map_err(|_|fail("Could not encode actual matched crop"))?;
    if bytes.len()>2*1024*1024{return Err(fail("Matched crop exceeds the native image response budget; select a smaller rectangle"));}
    Ok(bytes)
}

/// Centered uniform fit, not stretch. Explicitly return mapping; the caller
/// must disclose this alignment and cannot call it a matched camera view.
pub fn centered_fit(current:[u32;2],reference:[u32;2])->Result<UniformFit>{
    if !valid_extent(current[0],current[1])||!valid_extent(reference[0],reference[1]){
        return Err(fail("Use bounded nonempty images up to 4096 pixels per side."));
    }
    let scale=(current[0] as f64/reference[0] as f64).min(current[1] as f64/reference[1] as f64);
    let offset=std::array::from_fn(|i|(current[i] as f64-reference[i] as f64*scale)*0.5);
    Ok(UniformFit{scale,offset,current_extent:current,reference_extent:reference})
}
fn bilinear(img:&RgbaImage,sx:f64,sy:f64)->Rgba<u8>{
    // Sample at real pixel centers; clamp only at the finite fitted edge.
    let x=sx.clamp(0.,(img.width()-1) as f64);
    let y=sy.clamp(0.,(img.height()-1) as f64);
    let x0=x.floor() as u32;let y0=y.floor() as u32;
    let x1=(x0+1).min(img.width()-1);let y1=(y0+1).min(img.height()-1);
    let fx=x-x0 as f64;let fy=y-y0 as f64;
    // Preserve an exact sample, including fully transparent pixel bytes.
    if fx==0.&&fy==0.{return *img.get_pixel(x0,y0);}
    let values=[(img.get_pixel(x0,y0),(1.-fx)*(1.-fy)),(img.get_pixel(x1,y0),fx*(1.-fy)),
        (img.get_pixel(x0,y1),(1.-fx)*fy),(img.get_pixel(x1,y1),fx*fy)];
    let mut alpha=0.;let mut rgb=[0.;3];
    for (pixel,w) in values{
        let a=pixel[3] as f64/255.;alpha+=a*w;
        for i in 0..3{rgb[i]+=pixel[i] as f64*a*w;}
    }
    let mut out=[0;4];
    if alpha>0.{for i in 0..3{out[i]=(rgb[i]/alpha).round().clamp(0.,255.) as u8;}}
    out[3]=(alpha*255.).round().clamp(0.,255.) as u8;
    Rgba(out)
}
/// Copy the current crop unchanged; resample the selected reference to the
/// same current-image pixel lattice only, using a single uniform scale in
/// both axes. Refuse any crop touching non-reference letterbox padding.
/// Both inputs are already decoded presentation RGBA8. No color conversion,
/// no upscaling of native evidence, no render, no artistic manipulation.
pub fn matched_crop(current:&RgbaImage,reference:&RgbaImage,rect:[u32;4])->Result<MatchedCrop>{
    matched_crop_on_lattice(current,reference,rect,[current.width(),current.height()],[0,0])
}
/// Actual native ROI samples remain on the original composition pixel
/// lattice. No full image or enlarged current crop is generated. Local
/// returned-image rectangle maps to its exact original origin.
pub fn matched_crop_on_lattice(current:&RgbaImage,reference:&RgbaImage,rect:[u32;4],extent:[u32;2],origin:[u32;2])->Result<MatchedCrop>{
    if !valid_extent(current.width(),current.height())||origin[0].checked_add(current.width()).is_none_or(|v|v>extent[0])||origin[1].checked_add(current.height()).is_none_or(|v|v>extent[1]){
        return Err(fail("Native image lies outside its original reference fit lattice"));
    }
    let fit=centered_fit(extent,[reference.width(),reference.height()])?;
    let [local_l,local_t,local_r,local_b]=rect;
    if local_r<=local_l||local_b<=local_t||local_r>current.width()||local_b>current.height()||local_r-local_l>MAX_CROP_SIDE||local_b-local_t>MAX_CROP_SIDE{
        return Err(fail("Choose a nonempty current-image crop up to 1024 pixels per side."));
    }
    let [l,t,r,b]=[origin[0]+local_l,origin[1]+local_t,origin[0]+local_r,origin[1]+local_b];
    let end=[fit.offset[0]+reference.width() as f64*fit.scale,fit.offset[1]+reference.height() as f64*fit.scale];
    // Full-pixel footprint, not merely pixel centers, must lie in reference.
    if (l as f64)<fit.offset[0]-1e-9||(t as f64)<fit.offset[1]-1e-9||(r as f64)>end[0]+1e-9||(b as f64)>end[1]+1e-9 {
        return Err(fail("Crop crosses the reference letterbox. Select the overlapping image area."));
    }
    let native=image::imageops::crop_imm(current,local_l,local_t,r-l,b-t).to_image();
    let matched=RgbaImage::from_fn(r-l,b-t,|x,y|{
        let sx=((l+x) as f64+0.5-fit.offset[0])/fit.scale-0.5;
        let sy=((t+y) as f64+0.5-fit.offset[1])/fit.scale-0.5;
        bilinear(reference,sx,sy)
    });
    Ok(MatchedCrop{fit,current_rect:[l,t,r,b],current:native,reference:matched})
}
#[derive(Debug,Serialize)]
#[serde(rename_all="camelCase")]
pub struct SceneObjectCandidate {
    pub layer_id:String,
    pub name:String,
    pub source_id:Option<String>,
    /// Projected native editor selection cage, NOT a pixel visibility proof.
    pub projected_cage:Option<[f64;4]>,
    pub candidate_status:&'static str,
    pub light_link_membership:Option<serde_json::Value>,
}
#[derive(Debug,Serialize)]
#[serde(rename_all="camelCase")]
pub struct SceneLightCandidate {
    pub layer_id:String,
    pub name:String,
    pub world_position:[f64;3],
    pub world_rotation:[f64;3],
    pub emission_direction:[f64;3],
    pub evaluated_settings:serde_json::Value,
}
#[derive(Debug,Serialize)]
#[serde(rename_all="camelCase")]
pub struct SceneCandidates {
    pub composition_id:String,
    pub frame:i64,
    pub composition_rect:[f64;4],
    pub objects:Vec<SceneObjectCandidate>,
    pub active_native_lights:Vec<SceneLightCandidate>,
    pub attribution:&'static str,
}
/// Actual native IDs and current-frame evaluated light settings. Explicit
/// candidate IDs are required; avoids traversing every arbitrary mesh or
/// unbounded MoGraph expansion. Cage intersections are spatial candidates
/// only, with no inference of occlusion, shadow, reflection or light energy.
pub fn scene_candidates(doc:&Document,composition_id:&str,frame:i64,rect:[f64;4],candidate_ids:&[String],cancelled:&dyn Fn()->bool)->Result<SceneCandidates>{
    let c=doc.composition();
    if c.id!=composition_id||candidate_ids.len()>MAX_CANDIDATES{
        return Err(fail("Select up to sixteen layers in the active composition."));
    }
    let [l,t,r,b]=rect;
    if !rect.iter().all(|v|v.is_finite())||l<0.||t<0.||r<=l||b<=t||r>c.width as f64||b>c.height as f64{
        return Err(fail("Select a nonempty crop inside the composition."));
    }
    let time=crate::evaluate::frame_time(c,frame)?;
    let mut seen=std::collections::BTreeSet::new();
    let mut objects=vec![];
    for id in candidate_ids {
        if cancelled(){return Err(error("CANCELLED","visionReview","Visual inspection cancelled."));}
        if !seen.insert(id){continue;}
        let layer=c.layers.iter().find(|layer|&layer.id==id).ok_or_else(||fail("Candidate layer is absent from the active composition."))?;
        let mut row=SceneObjectCandidate{layer_id:id.clone(),name:layer.name.clone(),source_id:layer.source.clone(),
            projected_cage:None,candidate_status:"unresolved",light_link_membership:crate::light_linking::membership(doc,id)};
        if !crate::evaluate::layer_enabled_in_scope(doc,layer,time){row.candidate_status="inactive";}
        else if !layer.scene_3d||layer.camera.is_some()||layer.light.is_some()||crate::mograph3d::generator(layer)||!layer.modifiers.is_empty(){
            row.candidate_status="unsupportedLayerOrInstancedGeometry";
        }else if layer.extrusion.is_some()||layer.source.as_ref().is_some_and(|source|doc.assets.iter().any(|a|&a.id==source&&a.kind=="mesh"&&a.primitive.is_some())){
            // This is the same native selection cage used in the real viewer,
            // not a substitute triangle/ID pass or a claim of actual visibility.
            if let Ok((points,_,_))=crate::scene3d::selection_geometry(doc,layer,time){
                if !points.is_empty()&&points.len()<=64{
                    let all=points.into_iter().map(|point|crate::scene3d::project_point(doc,point,time)).collect::<Result<Vec<_>>>();
                    if let Ok(projected)=all{
                        if projected.iter().all(|p|p.is_some_and(|v|v.iter().all(|x|x.is_finite()))){
                            let mut bounds=[f64::INFINITY,f64::INFINITY,f64::NEG_INFINITY,f64::NEG_INFINITY];
                            for [x,y] in projected.into_iter().flatten(){bounds[0]=bounds[0].min(x);bounds[1]=bounds[1].min(y);bounds[2]=bounds[2].max(x);bounds[3]=bounds[3].max(y);}
                            row.projected_cage=Some(bounds);
                            row.candidate_status=if bounds[0]<r&&bounds[2]>l&&bounds[1]<b&&bounds[3]>t{"projectedCageOverlap"}else{"projectedCageOutside"};
                        }else{row.candidate_status="incompleteNearPlaneProjection";}
                    }
                }
            }
        }else{row.candidate_status="unsupportedSource";}
        objects.push(row);
    }
    let mut lights=vec![];
    for (id,light) in crate::scene_lights::resolved_with_ids(doc,time)?{
        if cancelled(){return Err(error("CANCELLED","visionReview","Visual inspection cancelled."));}
        let layer=c.layers.iter().find(|layer|layer.id==id).ok_or_else(||fail("Resolved light is absent."))?;
        let pose=crate::light_graph::world_pose(doc,layer,time)?.ok_or_else(||fail("Resolved light pose is absent."))?;
        lights.push(SceneLightCandidate{layer_id:id,name:layer.name.clone(),world_position:pose.position,world_rotation:pose.rotation,
            emission_direction:light.emission,evaluated_settings:crate::scene_lights::settings_inspection(&light.source)});
    }
    Ok(SceneCandidates{composition_id:c.id.clone(),frame,composition_rect:rect,objects,active_native_lights:lights,
        attribution:"Projected cage candidates and resolved native lights only; no per-pixel visibility or light attribution proof."})
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn uniform_fit_equal_scale_actual_pixels_and_letterbox_refusal(){
        let current=RgbaImage::from_fn(8,6,|x,y|Rgba([x as u8*16,y as u8*24,0,255]));
        let reference=RgbaImage::from_fn(8,4,|x,y|Rgba([0,x as u8*16,y as u8*24,255]));
        let pair=matched_crop(&current,&reference,[2,1,6,5]).unwrap();
        assert_eq!(pair.fit.scale,1.);assert_eq!(pair.fit.offset,[0.,1.]);
        assert_eq!(*pair.current.get_pixel(0,0),*current.get_pixel(2,1));
        assert_eq!(*pair.reference.get_pixel(0,0),*reference.get_pixel(2,0));
        assert_eq!(*pair.reference.get_pixel(3,3),*reference.get_pixel(5,3));
        assert!(matched_crop(&current,&reference,[0,0,3,3]).is_err());
        let exact=matched_crop(&current,&current,[1,1,5,5]).unwrap();assert_eq!(exact.current,exact.reference);
        let flat=RgbaImage::from_pixel(4,3,Rgba([10,20,30,255]));
        let scaled=matched_crop(&current,&flat,[0,0,8,6]).unwrap();
        assert_eq!(scaled.fit.scale,2.);assert!(scaled.reference.pixels().all(|p|p.0==[10,20,30,255]));
    }
    #[test]
    fn actual_native_scene_ids_and_lights_not_false_attribution(){
        let base=crate::editor::blank();
        let (doc,center)=crate::primitives::add(&base,"cube").unwrap();
        let (doc,far)=crate::primitives::add(&doc,"cube").unwrap();
        let (mut doc,light)=crate::scene_lights::create(&doc,crate::scene_lights::Kind::Spot).unwrap();
        let c=doc.composition();let (w,h)=(c.width as f64,c.height as f64);let comp=c.id.clone();
        doc.composition_mut().layers.iter_mut().find(|l|l.id==far).unwrap().object_transform.as_mut().unwrap().position=[w*3.,h*0.5,0.];
        let p=[w*0.4,h*0.1,230.];
        doc.composition_mut().layers.iter_mut().find(|l|l.id==light).unwrap().object_transform.as_mut().unwrap().position=p;
        let before=doc.clone();
        let report=scene_candidates(&doc,&comp,0,[w*0.25,h*0.25,w*0.75,h*0.75],&[center.clone(),far.clone()],&||false).unwrap();
        assert_eq!(report.objects[0].layer_id,center);assert_eq!(report.objects[0].candidate_status,"projectedCageOverlap");
        assert_eq!(report.objects[1].candidate_status,"projectedCageOutside");
        assert_eq!(report.active_native_lights[0].layer_id,light);assert_eq!(report.active_native_lights[0].world_position,p);
        assert_eq!(report.active_native_lights[0].evaluated_settings["kind"],"spot");
        assert!(report.attribution.contains("no per-pixel"));assert_eq!(doc,before);
        assert!(scene_candidates(&doc,"other",0,[0.,0.,w,h],&[],&||false).is_err());
        assert!(scene_candidates(&doc,&comp,0,[0.,0.,w,h],&[far],&||true).is_err());
    }
}

#[cfg(test)]
#[test]
fn visual_decoder_canonical_padding_and_size_bound(){
    assert_eq!(visual_base64("AA==",1).unwrap(),vec![0]);
    assert_eq!(visual_base64("AAE=",2).unwrap(),vec![0,1]);
    assert_eq!(visual_base64("AAEC",3).unwrap(),vec![0,1,2]);
    for bad in ["AB==","AAF=","AA=A","AA==AAAA","A===","AA E","AAAA=",""]{assert!(visual_base64(bad,4).is_err(),"{bad}");}
    assert!(visual_base64("AAEC",2).is_err());assert!(visual_base64("AA==",0).is_err());
    assert!(visual_base64("AA==",4*1024*1024+1).is_err());
}
