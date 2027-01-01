//! Point-driven editable Bezier mask path animation. Measured attachment motion
//! maps authored control points in composition coordinates and then returns
//! them to the target layer's local coordinates. No raster matte generation.
use crate::{document::{Document,Layer,Mask,Shape,Track,Key,Time},editor,error,evaluate,mask_animation as ma,parenting,tracking,Result};
use serde::{Deserialize,Serialize};
pub const FEATURE:&str="point-mask-tracking.v1";
pub const EXT:&str="org.aetherflow.point-mask-tracking";
const MAX_COORDINATES:usize=180_000;
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Options{pub rotation:bool,pub scale:bool}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ownership{
    pub composition:String,pub tracker:String,pub target_layer:String,pub mask:String,
    pub first:i64,pub last:i64,pub reference:i64,pub options:Options,
    pub base_shape:Shape,pub original_track:Option<Track>,pub owned_hash:String,
}
fn fail(s:impl AsRef<str>)->crate::Error{error("MASK_TRACKING_ERROR",EXT,s.as_ref())}
pub fn read(doc:&Document)->Vec<Ownership>{
    doc.extensions.get(EXT).and_then(|v|serde_json::from_value(v.clone()).ok()).unwrap_or_default()
}
fn hash(track:&Track)->Result<String>{
    let bytes=serde_json::to_vec(track).map_err(|e|fail(e.to_string()))?;
    Ok(crate::creative_knowledge::content_sha256(&bytes))
}
pub fn validate(doc:&Document)->Result<()>{
    let Some(value)=doc.extensions.get(EXT)else{return Ok(());};
    if !doc.required_features.iter().any(|f|f==FEATURE){return Err(fail("Missing point-mask-tracking.v1 feature"));}
    let owners:Vec<Ownership>=serde_json::from_value(value.clone()).map_err(|e|fail(e.to_string()))?;
    if owners.len()>16{return Err(fail("At most 16 tracked mask paths"));}
    let mut targets=std::collections::BTreeSet::new();
    for o in owners{
        if o.composition.is_empty()||o.tracker.is_empty()||o.target_layer.is_empty()||o.mask.is_empty()
            ||o.first<0||o.last<=o.first||o.last-o.first>999||o.reference<o.first||o.reference>o.last
            ||!targets.insert((o.composition,o.target_layer,o.mask.clone()))
            ||o.owned_hash.len()!=64||!o.owned_hash.bytes().all(|c|c.is_ascii_hexdigit()){
            return Err(fail("Invalid mask tracking ownership"));
        }
        ma::path_value(&o.base_shape)?;
        if let Some(track)=&o.original_track{
            if track.property!=ma::property(&o.mask,"path")||track.keys.is_empty()||
                track.keys.len().saturating_mul(o.base_shape.points.len()).saturating_mul(2)>MAX_COORDINATES||
                track.keys.windows(2).any(|w|!w[0].time.compare(w[1].time).is_lt()) {
                return Err(fail("Invalid saved pre-tracking path"));
            }
            for key in &track.keys {key.time.validated()?;ma::path_shape(&o.base_shape,&key.value)?;}
        }
    }
    Ok(())
}
fn store(doc:&mut Document,owners:&[Ownership])->Result<()>{
    if owners.is_empty(){doc.extensions.remove(EXT);}else{
        doc.extensions.insert(EXT.into(),serde_json::to_value(owners).map_err(|e|fail(e.to_string()))?);
        editor::feature(doc,FEATURE);
    }
    validate(doc)
}
fn target<'a>(doc:&'a Document,layer_id:&str,mask_id:&str)->Result<(&'a Layer,&'a Mask)>{
    let layer=doc.composition().layers.iter().find(|l|l.id==layer_id).ok_or_else(||fail("Mask target layer missing"))?;
    if layer.scene_3d||layer.object_transform.is_some()||layer.camera.is_some()||layer.light.is_some(){
        return Err(fail("Mask tracking requires a 2D target layer"));
    }
    let mask=layer.masks.iter().find(|m|m.id.as_deref()==Some(mask_id)).ok_or_else(||fail("Select a mask with a persistent identity"))?;
    ma::path_value(&mask.shape).map_err(|_|fail("Convert the selected mask to an editable Bezier path before tracking"))?;
    Ok((layer,mask))
}
pub fn is_owned(doc:&Document,layer:&str,mask:&str)->bool{
    read(doc).iter().any(|o|o.composition==doc.composition().id&&o.target_layer==layer&&o.mask==mask)
}
fn point_world(doc:&Document,t:&tracking::Tracker,source:&Layer,point:&tracking::Point,frame:i64,similarity:bool)->Result<[f64;2]>{
    let s=point.samples.iter().find(|s|s.frame==frame).ok_or_else(||fail(format!("Missing {} sample at frame {frame}",point.name)))?;
    if !s.valid||(!s.manual&&(s.correlation<t.min_correlation||s.margin<t.min_margin))||
        s.source.fingerprint!=t.source_fingerprint||s.source.full_size!=t.full_size||
        s.source.analysis_size!=t.analysis_size||s.source.requested.compare(tracking::source_time(doc,&t.layer,frame)?).is_ne()||
        s.center.iter().chain(&s.offset).any(|v|!v.is_finite()) {
        return Err(fail(format!("Unresolved, low-confidence or stale {} sample at frame {frame}. Correct or reanalyze; no path keys written.",point.name)));
    }
    let time=evaluate::frame_time(doc.composition(),frame)?;
    let size=evaluate::source_material(doc,source).0;
    let m=parenting::multiply(parenting::world(doc,source,time)?,[size[0]/t.full_size[0] as f64,0.,0.,size[1]/t.full_size[1] as f64,0.,0.]);
    parenting::inverse(m)?;
    if similarity{
        let x=m[0].hypot(m[1]);let y=m[2].hypot(m[3]);
        if x<1e-9||(x-y).abs()>1e-6*x||(m[0]*m[2]+m[1]*m[3]).abs()>1e-6*x*y||m[0]*m[3]-m[1]*m[2]<=0.{
            return Err(fail("Rotation/scale requires uniform, unsheared positive source mapping"));
        }
    }
    Ok(parenting::point(m,[s.center[0]+s.offset[0],s.center[1]+s.offset[1]]))
}
fn motion(reference:[[f64;2];2],current:[[f64;2];2],options:Options)->Result<parenting::Matrix>{
    let (angle,ratio)=if options.rotation||options.scale{tracking::similarity(reference,current)?}else{(0.,1.)};
    let angle=if options.rotation{angle}else{0.};let scale=if options.scale{ratio}else{1.};
    if !(0.05..=20.).contains(&scale){return Err(fail("Measured mask scale outside 0.05–20×"));}
    let (s,c)=angle.to_radians().sin_cos();
    let mut m=[c*scale,s*scale,-s*scale,c*scale,0.,0.];
    let anchor=parenting::point(m,reference[0]);m[4]=current[0][0]-anchor[0];m[5]=current[0][1]-anchor[1];
    Ok(m)
}
fn baseline_at(base:&Shape,track:Option<&Track>,time:Time)->Result<Shape>{
    match track{Some(track)=>ma::path_shape(base,&evaluate::sample(track,time)?),None=>Ok(base.clone())}
}
/// Creates only the selected path track; other mask fields/track data stay as authored.
/// Existing path animation is replaced in full only by explicit request.
pub fn apply(doc:&Document,tracker_id:&str,target_layer:&str,mask_id:&str,options:Options,replace:bool)->Result<Document>{
    let list=tracking::read(doc);
    let t=list.iter().find(|t|t.id==tracker_id&&t.composition==doc.composition().id).ok_or_else(||fail("Choose a saved tracker"))?;
    tracking::validate_source(doc,t)?;
    let source=doc.composition().layers.iter().find(|l|l.id==t.layer).ok_or_else(||fail("Tracked source missing"))?;
    let (layer,mask)=target(doc,target_layer,mask_id)?;
    if t.points.is_empty()||t.points.len()>2{return Err(fail("Track one or two points before applying to a mask"));}
    let two=options.rotation||options.scale;
    if two&&t.points.len()!=2{return Err(fail("Rotation or uniform scale requires two measured points"));}
    let frames=editor::timeline_frames(doc)?;
    if t.first<0||t.last<=t.first||t.last>=frames||t.last-t.first>999||t.reference<t.first||t.reference>t.last{
        return Err(fail("Choose a continuous analyzed range and a reference frame inside it"));
    }
    let (first,last)=editor::clip_frames(doc,layer);
    if (t.first as f64)<first || t.last as f64>=last{return Err(fail("The selected mask layer does not cover the entire tracked interval"));}
    let property=ma::property(mask_id,"path");
    let actual=layer.tracks.iter().find(|tr|tr.property==property);
    let mut owners=read(doc);
    let previous=owners.iter().find(|o|o.composition==t.composition&&o.target_layer==target_layer&&o.mask==mask_id);
    let is_same=if let (Some(owner),Some(actual))=(previous,actual){
        owner.tracker==t.id&&owner.base_shape==mask.shape&&hash(actual)?==owner.owned_hash
    }else{false};
    if actual.is_some()&&!is_same&&!replace{return Err(fail("Mask Path already has animation or was edited. Enable Replace existing Path animation explicitly or target a different mask."));}
    let original=if is_same{previous.unwrap().original_track.clone()}else{actual.cloned()};
    if original.as_ref().is_some_and(|tr|tr.keys.len().saturating_mul(mask.shape.points.len()).saturating_mul(2)>MAX_COORDINATES)||
       (t.last-t.first+3)as usize*mask.shape.points.len()*2>MAX_COORDINATES{
        return Err(fail("Path keys exceed the bounded tracking budget; shorten the range or simplify the Bezier topology"));
    }
    let ref_time=evaluate::frame_time(doc.composition(),t.reference)?;
    let ref_shape=baseline_at(&mask.shape,original.as_ref(),ref_time)?;
    let measure=|f|->Result<[[f64;2];2]>{
        let a=point_world(doc,t,source,&t.points[0],f,two)?;
        let b=if two{point_world(doc,t,source,&t.points[1],f,true)?}else{a};
        Ok([a,b])
    };
    let reference=measure(t.reference)?;
    let ref_world=parenting::world(doc,layer,ref_time)?;
    parenting::inverse(ref_world)?;
    let mut track=Track{property:property.clone(),interpolation:"linear".into(),keys:vec![]};
    if t.first>0{
        let time=evaluate::frame_time(doc.composition(),t.first-1)?;
        track.keys.push(Key{time,value:ma::path_value(&baseline_at(&mask.shape,original.as_ref(),time)?)?,tangents:None});
    }
    for frame in t.first..=t.last{
        let time=evaluate::frame_time(doc.composition(),frame)?;
        let current=measure(frame)?;
        let current_world=parenting::world(doc,layer,time)?;
        let inverse=parenting::inverse(current_world)?;
        let matrix=parenting::multiply(parenting::multiply(inverse,motion(reference,current,options)?),ref_world);
        let mut shape=ref_shape.clone();
        if frame!=t.reference{for p in &mut shape.points{*p=parenting::point(matrix,*p);}}
        track.keys.push(Key{time,value:ma::path_value(&shape)?,tangents:None});
    }
    if t.last+1<frames{
        let time=evaluate::frame_time(doc.composition(),t.last+1)?;
        track.keys.push(Key{time,value:ma::path_value(&baseline_at(&mask.shape,original.as_ref(),time)?)?,tangents:None});
    }
    ma::validate_track(layer,&track)?;
    let mut d=doc.clone();
    let target=d.composition_mut().layers.iter_mut().find(|l|l.id==target_layer).unwrap();
    if let Some(existing)=target.tracks.iter_mut().find(|tr|tr.property==property){*existing=track.clone();}
    else{target.tracks.push(track.clone());}
    owners.retain(|o|o.composition!=t.composition||o.target_layer!=target_layer||o.mask!=mask_id);
    owners.push(Ownership{composition:t.composition.clone(),tracker:t.id.clone(),target_layer:target_layer.into(),mask:mask_id.into(),
        first:t.first,last:t.last,reference:t.reference,options,base_shape:mask.shape.clone(),original_track:original,owned_hash:hash(&track)?});
    owners.sort_by(|a,b|a.composition.cmp(&b.composition).then(a.target_layer.cmp(&b.target_layer)).then(a.mask.cmp(&b.mask)));
    for feature in [ma::FEATURE_IDENTITIES,ma::FEATURE_ANIMATED]{editor::feature(&mut d,feature);}
    store(&mut d,&owners)?;
    if d.serialize()?.len()>crate::document::MAX_JSON_BYTES{return Err(fail("Result would exceed safe project size; reduce tracked frame count"));}
    Ok(d)
}
/// Restore the exact pre-tracking path track while keeping all mask scalar controls.
pub fn restore(doc:&Document,target_layer:&str,mask_id:&str)->Result<Document>{
    let (layer,mask)=target(doc,target_layer,mask_id)?;
    let property=ma::property(mask_id,"path");
    let mut owners=read(doc);
    let o=owners.iter().find(|o|o.composition==doc.composition().id&&o.target_layer==target_layer&&o.mask==mask_id)
        .cloned().ok_or_else(||fail("No mask tracking ownership"))?;
    let actual=layer.tracks.iter().find(|tr|tr.property==property).ok_or_else(||fail("Tracked path was removed; preserve artist edits"))?;
    if mask.shape!=o.base_shape||hash(actual)?!=o.owned_hash{return Err(fail("Tracked Path was manually edited; Undo or edit it normally rather than overwriting artist changes"));}
    let mut d=doc.clone();
    let target=d.composition_mut().layers.iter_mut().find(|l|l.id==target_layer).unwrap();
    let index=target.tracks.iter().position(|tr|tr.property==property).unwrap();
    if let Some(original)=o.original_track{target.tracks[index]=original;}else{target.tracks.remove(index);}
    owners.retain(|v|v.composition!=o.composition||v.target_layer!=target_layer||v.mask!=mask_id);
    store(&mut d,&owners)?;d.validate()?;Ok(d)
}

#[cfg(test)]
mod tests{
    use super::*;
    fn mask(id:&str,x:f64)->Mask{
        Mask{id:Some(id.into()),name:Some(id.into()),shape:Shape{kind:"bezier".into(),points:vec![
            [x-1.,9.],[x,10.],[x+2.,11.],[x+10.,9.],[x+12.,10.],[x+14.,12.],
            [x+14.,20.],[x+12.,22.],[x+10.,24.],[x+2.,24.],[x,22.],[x-1.,20.]]},
            inverted:false,enabled:true,mode:"add".into(),opacity:0.75,feather:2.,feather_y:Some(4.),expansion:1.}
    }
    #[test]
    fn tracked_mask_preserves_handles_other_controls_ownership_and_undo(){
        let path=std::env::temp_dir().join(format!("afs-mask-tracking-unit-{}.png",std::process::id()));
        image::RgbaImage::from_pixel(64,64,image::Rgba([20,30,40,255])).save(&path).unwrap();
        let mut d=editor::blank();d.composition_mut().width=128;d.composition_mut().height=128;
        let source_id="track-mask-fixture-source";
        d.assets.push(crate::document::ProjectItem{id:source_id.into(),name:"Source".into(),kind:"image".into(),size:[64.,64.],path:Some(path.display().to_string()),duration:None,shape:None,path_geometry:None,primitive:None,color_linear:[1.;4]});
        let source=&mut d.composition_mut().layers[0];source.source=Some(source_id.into());source.size=[64.,64.];source.position=[0.,0.];source.transform=Default::default();source.tracks.clear();let sid=source.id.clone();
        let mut target=editor::blank().composition().layers[0].clone();target.id="target-mask-layer".into();target.name="Mask on another transformed layer".into();
        target.position=[3.,4.];target.size=[64.,64.];target.transform.scale=[1.5,0.75];target.transform.anchor=[0.,0.];
        target.masks=vec![mask("mask-a",8.),mask("mask-b",38.)];
        // If the independent occlusion-mask feature is integrated, this same
        // ownership regression verifies the role stays on the animated mask.
        if crate::document::FEATURES.contains(&"occlusion-masks.v1"){
            target.masks[0].mode="occlusion:add".into();
            editor::feature(&mut d,"occlusion-masks.v1");
        }
        target.tracks=vec![Track{property:ma::property("mask-a","opacity"),interpolation:"linear".into(),keys:vec![
            Key{time:Time::new(0,1).unwrap(),value:serde_json::json!(0.75),tangents:None},
            Key{time:Time::new(2,24).unwrap(),value:serde_json::json!(0.4),tangents:None}]}];
        let tid=target.id.clone();
        d.composition_mut().layer_order.push(tid.clone());d.composition_mut().layers.push(target.clone());
        for f in ["project-items.v1","media-sources.v1","transform-2d.v1","shape-masks.v1","bezier-paths.v1",ma::FEATURE_IDENTITIES,ma::FEATURE_ANIMATED,ma::FEATURE_FEATHER_AXES]{editor::feature(&mut d,f);}
        let fingerprint=crate::media::fingerprint(d.assets.iter().find(|a|a.id==source_id).unwrap()).unwrap();
        let make_point=|id:&str,ref_pos:[f64;2]|{
            let samples=(0..3).map(|frame|{
                let requested=tracking::source_time(&d,&sid,frame).unwrap();
                // Frames rotate 90° and enlarge 1.5× about (12,12), then move by (4,6).
                let center=if frame==0{ref_pos}else{[16.-1.5*(ref_pos[1]-12.),18.+1.5*(ref_pos[0]-12.)]};
                tracking::Sample{frame,source:crate::media::FrameIdentity{requested,pts:requested,full_size:[64,64],analysis_size:[64,64],pixel_aspect:1.,fingerprint:fingerprint.clone()},
                    center,offset:[0.,0.],valid:true,manual:false,correlation:0.95,margin:0.25,variance:0.2,reason:"synthetic controlled measurement".into()}
            }).collect();
            tracking::Point{id:id.into(),name:id.into(),center:ref_pos,offset:[0.;2],feature_radius:5.,search_radius:20.,anchors:vec![],samples}
        };
        let tracker=tracking::Tracker{version:1,id:"mask-tracker".into(),name:"Controlled tracker".into(),composition:d.composition().id.clone(),layer:sid.clone(),source:source_id.into(),source_fingerprint:fingerprint.clone(),source_revision:0,source_timing:None,
            composition_fps:d.composition().fps,reference:0,first:0,last:2,full_size:[64,64],analysis_size:[64,64],backend:"zncc-pyramid-v1".into(),min_correlation:0.8,min_margin:0.025,
            points:vec![make_point("p0",[12.,12.]),make_point("p1",[24.,12.])],analyzed_ranges:vec![[0,2]],binding:None};
        tracking::store(&mut d,std::slice::from_ref(&tracker)).unwrap();d.validate().unwrap();
        let options=Options{rotation:true,scale:true};
        let after=apply(&d,&tracker.id,&tid,"mask-a",options,false).unwrap();
        let layer=after.composition().layers.iter().find(|l|l.id==tid).unwrap();
        assert_eq!(layer.masks,target.masks,"mask base, feather axes, role, opacity, other masks unchanged");
        assert_eq!(layer.tracks[0],target.tracks[0]);
        assert_eq!(d.assets,after.assets);
        assert_eq!(after.composition().layers[0],d.composition().layers[0]);
        let time=Time::new(1,24).unwrap();
        let shape=ma::evaluated_masks(layer,time).unwrap()[0].shape.clone();
        let reference=parenting::world(&d,&target,Time::new(0,1).unwrap()).unwrap();
        let current=parenting::world(&after,layer,time).unwrap();
        for (a,b) in target.masks[0].shape.points.iter().zip(&shape.points){
            let p=parenting::point(reference,*a);
            let expected=[16.-1.5*(p[1]-12.),18.+1.5*(p[0]-12.)];
            let got=parenting::point(current,*b);
            assert!((expected[0]-got[0]).hypot(expected[1]-got[1])<1e-9);
        }
        assert_eq!(apply(&after,&tracker.id,&tid,"mask-a",options,false).unwrap(),after);
        let reopened=Document::parse(&after.serialize().unwrap()).unwrap();
        assert_eq!(read(&reopened),read(&after));
        let mut modified=after.clone();
        modified.composition_mut().layers.iter_mut().find(|l|l.id==tid).unwrap().tracks.iter_mut().find(|tr|tr.property==ma::property("mask-a","path")).unwrap().keys[0].value[0]=serde_json::json!(55.);
        assert!(apply(&modified,&tracker.id,&tid,"mask-a",options,false).is_err());
        assert!(restore(&modified,&tid,"mask-a").is_err());
        let restored=restore(&after,&tid,"mask-a").unwrap();
        assert_eq!(restored.composition().layers.iter().find(|l|l.id==tid).unwrap(),&target);
        let mut bad=d.clone();let mut tracker_bad=tracker.clone();tracker_bad.points[0].samples[1].valid=false;tracking::store(&mut bad,&[tracker_bad]).unwrap();
        assert!(apply(&bad,&tracker.id,&tid,"mask-a",options,false).is_err());
        // Explicit replacement is required for an authored Path track, even Hold.
        let mut authored=d.clone();let l=authored.composition_mut().layers.iter_mut().find(|l|l.id==tid).unwrap();
        l.tracks.push(Track{property:ma::property("mask-a","path"),interpolation:"hold".into(),keys:vec![
            Key{time:Time::new(0,1).unwrap(),value:ma::path_value(&l.masks[0].shape).unwrap(),tangents:None}]});
        editor::feature(&mut authored,"eased-tracks.v1");authored.validate().unwrap();
        assert!(apply(&authored,&tracker.id,&tid,"mask-a",options,false).is_err());
        let replaced=apply(&authored,&tracker.id,&tid,"mask-a",options,true).unwrap();
        assert_eq!(restore(&replaced,&tid,"mask-a").unwrap().composition().layers,authored.composition().layers);
        let mut session=crate::session::Session::new(d.clone()).unwrap();
        session.apply(0,&[crate::session::Command::ReplaceDocument{document:after.clone()}]).unwrap();
        session.undo(1).unwrap();assert_eq!(session.snapshot().document,d);
        session.redo(2).unwrap();assert_eq!(session.snapshot().document,after);
        let _=std::fs::remove_file(path);
    }
}
