//! Editable point-tracker stabilization. A hidden native 2D compensation null
//! is inserted above an unparented source; source tracks remain untouched.
//! The inverse measurement is composed in source-local coordinates and then
//! conjugated into comp space, preserving independently authored motion.
use crate::{document::{Document,Layer,Key,Track,Time},editor,error,evaluate,parenting,tracking,Result};
use serde::{Deserialize,Serialize};
pub const EXT:&str="org.aetherflow.motion-stabilization";
pub const FEATURE:&str="motion-stabilization.v1";

#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Options{pub position:bool,pub rotation:bool,pub scale:bool}
impl Default for Options{fn default()->Self{Self{position:true,rotation:false,scale:false}}}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ownership{
    pub tracker:String,pub composition:String,pub source_layer:String,pub helper:String,
    pub reference:i64,pub first:i64,pub last:i64,pub options:Options,
    pub owned_tracks:Vec<Track>,
}
fn fail(s:impl AsRef<str>)->crate::Error{error("STABILIZATION_ERROR",EXT,s.as_ref())}
pub fn read(doc:&Document)->Vec<Ownership>{
    doc.extensions.get(EXT).and_then(|v|serde_json::from_value(v.clone()).ok()).unwrap_or_default()
}
pub fn validate(doc:&Document)->Result<()> {
    let Some(value)=doc.extensions.get(EXT)else{return Ok(());};
    if !doc.required_features.iter().any(|f|f==FEATURE){return Err(fail("Missing motion-stabilization.v1 feature"));}
    let list:Vec<Ownership>=serde_json::from_value(value.clone()).map_err(|e|fail(e.to_string()))?;
    let mut seen=std::collections::BTreeSet::new();
    let mut seen_helper=std::collections::BTreeSet::new();
    let mut seen_source=std::collections::BTreeSet::new();
    if list.len()>16{return Err(fail("Stabilization limit: 16"));}
    for owner in list {
        if owner.tracker.is_empty()||owner.composition.is_empty()||owner.source_layer.is_empty()||owner.helper.is_empty()||
            owner.helper==owner.source_layer||!seen.insert((owner.composition.clone(),owner.tracker.clone()))||
            !seen_helper.insert((owner.composition.clone(),owner.helper.clone()))||
            !seen_source.insert((owner.composition.clone(),owner.source_layer.clone()))||
            owner.first<0||owner.last<owner.first||owner.last-owner.first>999||owner.reference<owner.first||owner.reference>owner.last||
            owner.owned_tracks.len()!=3||(!owner.options.position&&!owner.options.rotation&&!owner.options.scale){
            return Err(fail("Invalid stabilization ownership"));
        }
        for (track,property) in owner.owned_tracks.iter().zip(["position","rotation","scale"]){
            if track.property!=property || track.interpolation!="linear" || track.keys.is_empty()||track.keys.len()>1002||
                track.keys.iter().any(|k|k.tangents.is_some()||k.time.validated().is_err()||crate::document::property_value(property,&k.value).is_err())||
                track.keys.windows(2).any(|w|!w[0].time.compare(w[1].time).is_lt()){
                return Err(fail("Invalid previously owned stabilization tracks"));
            }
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
fn current_owner<'a>(doc:&Document,owners:&'a[Ownership],tracker_id:&str)->Option<&'a Ownership>{
    owners.iter().find(|v|v.composition==doc.composition().id && v.tracker==tracker_id)
}
pub fn is_applied(doc:&Document,tracker:&str)->bool{current_owner(doc,&read(doc),tracker).is_some()}
fn layer<'a>(doc:&'a Document,id:&str)->Result<&'a Layer>{
    doc.composition().layers.iter().find(|l|l.id==id).ok_or_else(||fail("Stabilization source or helper missing"))
}
fn verify_owned(doc:&Document,b:&Ownership)->Result<()>{
    let helper=layer(doc,&b.helper)?;
    if helper.kind!="null"||helper.scene_3d||helper.position!=[0.,0.]||helper.transform!=Default::default()||
        helper.tracks!=b.owned_tracks||!helper.expressions.is_empty()||!helper.modifiers.is_empty()||!helper.animation_nodes.is_empty()||
        parenting::link(doc,&b.helper).is_some(){
        return Err(fail("Stabilization helper was edited or reparented. Preserve those edits; undo them before reapplying or removing."));
    }
    let link=parenting::link(doc,&b.source_layer).ok_or_else(||fail("Stabilization source was detached"))?;
    if link.parent.as_deref()!=Some(b.helper.as_str())||link.offset!=parenting::IDENTITY{
        return Err(fail("Stabilization source parenting changed; preserve those edits"));
    }
    if doc.composition().layers.iter().any(|l|l.id!=b.source_layer&&parenting::link(doc,&l.id).is_some_and(|p|p.parent.as_deref()==Some(b.helper.as_str()))){
        return Err(fail("Another layer uses the stabilization helper; preserve that parenting before replacing or removing"));
    }
    Ok(())
}
fn detach(doc:&mut Document,id:&str){
    if let Some(map)=doc.extensions.get_mut(parenting::EXT).and_then(|v|v.as_object_mut()){map.remove(id);}
}
fn pair_measure(doc:&Document,t:&tracking::Tracker,p:&tracking::Point,frame:i64,size:[f64;2])->Result<[f64;2]>{
    let s=p.samples.iter().find(|s|s.frame==frame).ok_or_else(||fail(format!("Missing {} sample at frame {frame}",p.name)))?;
    if !s.valid||(!s.manual&&(s.correlation<t.min_correlation||s.margin<t.min_margin))||
        s.source.fingerprint!=t.source_fingerprint||s.source.full_size!=t.full_size||
        s.source.analysis_size!=t.analysis_size||s.source.requested.compare(tracking::source_time(doc,&t.layer,frame)?).is_ne()||
        s.center.iter().chain(&s.offset).any(|v|!v.is_finite()){
        return Err(fail(format!("Invalid, low-confidence or stale {} sample at frame {frame}; correct/reanalyze it",p.name)));
    }
    Ok([(s.center[0]+s.offset[0])*size[0]/t.full_size[0] as f64,(s.center[1]+s.offset[1])*size[1]/t.full_size[1] as f64])
}
fn similarity_matrix(m:parenting::Matrix)->Result<(f64,f64)>{
    let a=m[0].hypot(m[1]);let b=m[2].hypot(m[3]);
    if !a.is_finite()||!b.is_finite()||a<1e-9||(a-b).abs()>1e-6*a||
        (m[0]*m[2]+m[1]*m[3]).abs()>1e-6*a*b||m[0]*m[3]-m[1]*m[2]<=0.{
        return Err(fail("Rotation/scale stabilization requires a positive uniform, unsheared 2D transform"));
    }
    Ok((m[1].atan2(m[0]).to_degrees(),a))
}
fn inverse_local(reference:[[f64;2];2],current:[[f64;2];2],options:Options)->Result<parenting::Matrix>{
    let (angle,ratio)=if options.rotation||options.scale{tracking::similarity(reference,current)?}else{(0.,1.)};
    let angle=if options.rotation{-angle}else{0.};
    let scale=if options.scale{1./ratio}else{1.};
    // No guessed zoom or crop. Keep the feature where it is for rotation-only
    // or scale-only; Position explicitly pins it to the reference.
    let desired=if options.position{reference[0]}else{current[0]};
    let (s,c)=angle.to_radians().sin_cos();
    let mut m=[c*scale,s*scale,-s*scale,c*scale,0.,0.];
    let at=parenting::point(m,current[0]);
    m[4]=desired[0]-at[0];m[5]=desired[1]-at[1];
    if m.iter().any(|v|!v.is_finite())||!(0.05..=20.).contains(&scale){
        return Err(fail("Measured scale is outside the supported stabilization range (0.05–20×)"));
    }
    Ok(m)
}
fn append(tracks:&mut[Track],time:Time,m:parenting::Matrix,previous:&mut f64)->Result<()>{
    let (mut angle,scale)=similarity_matrix(m)?;
    while angle-*previous>180.{angle-=360.;}
    while angle-*previous< -180.{angle+=360.;}
    *previous=angle;
    for (track,value) in tracks.iter_mut().zip([serde_json::json!([m[4],m[5]]),serde_json::json!(angle),serde_json::json!([scale,scale])]){
        track.keys.push(Key{time,value,tangents:None});
    }
    Ok(())
}
fn solve_tracks(doc:&Document,t:&tracking::Tracker,source:&Layer,options:Options)->Result<Vec<Track>>{
    if !options.position&&!options.rotation&&!options.scale{return Err(fail("Enable at least one measured channel"));}
    let two=options.rotation||options.scale;
    if two && t.points.len()!=2{return Err(fail("Rotation/uniform scale stabilization requires two measured points"));}
    if t.reference<t.first||t.reference>t.last||t.last<=t.first{return Err(fail("Choose a reference inside a continuous analyzed range of at least two frames"));}
    let frames=editor::timeline_frames(doc)?;
    if t.first<0||t.last>=frames||t.last-t.first>999{return Err(fail("Invalid analyzed range"));}
    let size=evaluate::source_material(doc,source).0;
    let points=|frame|->Result<[[f64;2];2]>{
        let a=pair_measure(doc,t,&t.points[0],frame,size)?;
        let b=if two{pair_measure(doc,t,&t.points[1],frame,size)?}else{a};
        Ok([a,b])
    };
    let reference=points(t.reference)?;
    let mut tracks=["position","rotation","scale"].into_iter().map(|property|Track{property:property.into(),interpolation:"linear".into(),keys:vec![]}).collect::<Vec<_>>();
    let mut previous=0.;
    if t.first>0{append(&mut tracks,evaluate::frame_time(doc.composition(),t.first-1)?,parenting::IDENTITY,&mut previous)?;}
    for frame in t.first..=t.last {
        let time=evaluate::frame_time(doc.composition(),frame)?;
        let local=points(frame)?;
        let measured=inverse_local(reference,local,options)?;
        let world=parenting::world(doc,source,time)?;
        if two {similarity_matrix(world)?;}
        // Preserve authored layer animation: W * S * inverse(W), then native
        // parenting produces (W*S*inverse(W))*W = W*S.
        let comp=if frame==t.reference{parenting::IDENTITY}else{
            parenting::multiply(parenting::multiply(world,measured),parenting::inverse(world)?)
        };
        append(&mut tracks,time,comp,&mut previous)?;
    }
    if t.last+1<frames{append(&mut tracks,evaluate::frame_time(doc.composition(),t.last+1)?,parenting::IDENTITY,&mut previous)?;}
    Ok(tracks)
}
/// Bake into a separate native null. No source item/disk changes; no crop.
pub fn apply(doc:&Document,tracker_id:&str,options:Options)->Result<Document>{
    let trackers=tracking::read(doc);
    let t=trackers.iter().find(|t|t.id==tracker_id&&t.composition==doc.composition().id).ok_or_else(||fail("Tracker missing"))?;
    tracking::validate_source(doc,t)?;
    if t.points.is_empty()||t.points.len()>2{return Err(fail("Select one or two measured tracking points"));}
    let mut owners=read(doc);
    let old=current_owner(doc,&owners,tracker_id).cloned();
    if let Some(b)=&old{
        if b.source_layer!=t.layer{return Err(fail("Tracking source changed"));}
        verify_owned(doc,b)?;
    }else if parenting::link(doc,&t.layer).is_some(){
        return Err(fail("Source already has parenting. Stabilization currently requires an unparented 2D source; existing links are not changed."));
    }
    if owners.iter().any(|b|b.composition==t.composition&&b.tracker!=t.id&&b.source_layer==t.layer){
        return Err(fail("Another stabilization owns this source"));
    }
    let mut d=doc.clone();
    if old.is_some(){detach(&mut d,&t.layer);}
    let source=layer(&d,&t.layer)?.clone();
    let tracks=solve_tracks(&d,t,&source,options)?;
    let helper=if let Some(b)=&old{b.helper.clone()}else{
        let mut l=editor::blank().composition().layers[0].clone();
        l.id=editor::unique_layer_id(&d);
        l.name=format!("{} · Stabilize Motion",source.name);
        l.kind="null".into();l.source=None;l.tracks.clear();l.effects.clear();l.shape=None;l.masks.clear();
        l.timing=None;l.visible=false;l.position=[0.,0.];l.size=[16.,16.];l.transform=Default::default();
        l.expressions.clear();l.modifiers.clear();l.animation_nodes.clear();
        let id=l.id.clone();
        d.composition_mut().layer_order.push(id.clone());d.composition_mut().layers.push(l);
        let asset_id=editor::unique_layer_id(&d);
        d.assets.push(crate::document::ProjectItem{
            primitive:None,path_geometry:None,id:asset_id.clone(),name:format!("{} · Stabilization null",source.name),
            kind:"null".into(),size:[16.,16.],path:None,duration:None,shape:None,color_linear:[0.;4]});
        d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().source=Some(asset_id);
        editor::feature(&mut d,"null-items.v1");editor::feature(&mut d,"project-items.v1");
        id
    };
    d.composition_mut().layers.iter_mut().find(|l|l.id==helper).unwrap().tracks=tracks.clone();
    // Reference compensation is identity; use a literal identity bind rather
    // than recomputing an offset from a previously stabilized source.
    d.extensions.entry(parenting::EXT.into()).or_insert_with(||serde_json::json!({}))[t.layer.as_str()]=
        serde_json::to_value(parenting::Link{parent:Some(helper.clone()),offset:parenting::IDENTITY}).unwrap();
    for feature in ["layer-parenting.v1","transform-2d.v1"]{editor::feature(&mut d,feature);}
    owners.retain(|b|b.composition!=t.composition||b.tracker!=t.id);
    owners.push(Ownership{tracker:t.id.clone(),composition:t.composition.clone(),source_layer:t.layer.clone(),helper,
        reference:t.reference,first:t.first,last:t.last,options,owned_tracks:tracks});
    owners.sort_by(|a,b|a.composition.cmp(&b.composition).then(a.tracker.cmp(&b.tracker)));
    store(&mut d,&owners)?;d.validate()?;Ok(d)
}
/// Remove only an unmodified owned helper; preserve source and project assets.
pub fn remove(doc:&Document,tracker_id:&str)->Result<Document>{
    let mut owners=read(doc);
    let b=current_owner(doc,&owners,tracker_id).cloned().ok_or_else(||fail("No applied stabilization"))?;
    verify_owned(doc,&b)?;
    let mut d=doc.clone();detach(&mut d,&b.source_layer);
    d.composition_mut().layers.retain(|l|l.id!=b.helper);
    d.composition_mut().layer_order.retain(|id|id!=&b.helper);
    owners.retain(|v|v.composition!=b.composition||v.tracker!=b.tracker);
    store(&mut d,&owners)?;d.validate()?;Ok(d)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inverse_similarity_stabilizes_both_points_and_preserves_authored_motion(){
        let reference=[[17.,43.],[56.,23.]];
        let (s,c)=25_f64.to_radians().sin_cos();
        let camera=[c*1.2,s*1.2,-s*1.2,c*1.2,6.,-9.];
        let current=reference.map(|q|parenting::point(camera,q));
        let inverse=inverse_local(reference,current,Options{position:true,rotation:true,scale:true}).unwrap();
        let author=[1.7,0.,0.,1.7,45.,-12.];
        let helper=parenting::multiply(parenting::multiply(author,inverse),parenting::inverse(author).unwrap());
        for i in 0..2{
            let actual=parenting::point(parenting::multiply(helper,author),current[i]);
            let expected=parenting::point(author,reference[i]);
            assert!((actual[0]-expected[0]).hypot(actual[1]-expected[1])<1e-10);
        }
        let rotation_only=inverse_local(reference,current,Options{position:false,rotation:true,scale:false}).unwrap();
        let first=parenting::point(rotation_only,current[0]);
        assert!((first[0]-current[0][0]).hypot(first[1]-current[0][1])<1e-10);
        assert!(inverse_local(reference,[current[0];2],Options{position:true,rotation:true,scale:true}).is_err());
    }

    #[test]
    fn stabilization_ownership_refuses_bad_measurements_and_preserves_source_keys(){
        let path=std::env::temp_dir().join(format!("afs-stabilization-unit-{}.png",std::process::id()));
        image::RgbaImage::from_pixel(64,64,image::Rgba([30,80,120,255])).save(&path).unwrap();
        let mut doc=editor::blank();
        doc.composition_mut().width=64;doc.composition_mut().height=64;
        let source="stabilization-source";
        doc.assets.push(crate::document::ProjectItem{primitive:None,path_geometry:None,id:source.into(),name:"Test source".into(),kind:"image".into(),size:[64.,64.],path:Some(path.display().to_string()),duration:None,shape:None,color_linear:[1.;4]});
        let l=&mut doc.composition_mut().layers[0];l.source=Some(source.into());l.size=[64.,64.];l.position=[0.,0.];l.tracks=vec![Track{property:"position".into(),interpolation:"linear".into(),keys:vec![
            Key{time:Time::new(0,1).unwrap(),value:serde_json::json!([0.,0.]),tangents:None},
            Key{time:Time::new(3,24).unwrap(),value:serde_json::json!([6.,9.]),tangents:None}
        ]}];l.transform=Default::default();
        let id=l.id.clone();
        for feature in ["project-items.v1","media-sources.v1","transform-2d.v1"]{editor::feature(&mut doc,feature);}
        let fingerprint=crate::media::fingerprint(doc.assets.iter().find(|a|a.id==source).unwrap()).unwrap();
        let samples=(0..4).map(|frame|{
            let requested=tracking::source_time(&doc,&id,frame).unwrap();
            tracking::Sample{frame,source:crate::media::FrameIdentity{requested,pts:requested,full_size:[64,64],analysis_size:[64,64],pixel_aspect:1.,fingerprint:fingerprint.clone()},
                center:[20.+frame as f64*3.,20.+frame as f64],offset:[0.;2],valid:true,manual:false,correlation:0.95,margin:0.3,variance:0.25,reason:"Synthetic measurement".into()}
        }).collect();
        let tracker=tracking::Tracker{version:1,id:"tracker-stabilize-fixture".into(),name:"Synthetic measured motion".into(),composition:doc.composition().id.clone(),layer:id.clone(),source:source.into(),source_fingerprint:fingerprint,
            source_revision:1,source_timing:None,composition_fps:doc.composition().fps,reference:1,first:0,last:3,full_size:[64,64],analysis_size:[64,64],backend:"zncc-pyramid-v1".into(),min_correlation:0.8,min_margin:0.025,
            points:vec![tracking::Point{id:"point-1".into(),name:"First point".into(),center:[20.,20.],offset:[0.;2],feature_radius:5.,search_radius:15.,anchors:vec![],samples}],analyzed_ranges:vec![[0,3]],binding:None};
        tracking::store(&mut doc,std::slice::from_ref(&tracker)).unwrap();doc.validate().unwrap();
        let original=layer(&doc,&id).unwrap().clone();
        let stable=apply(&doc,&tracker.id,Options::default()).unwrap();
        assert_eq!(layer(&stable,&id).unwrap(),&original);
        let owner=read(&stable).pop().unwrap();
        assert_eq!(apply(&stable,&tracker.id,Options::default()).unwrap(),stable);
        let reopened=Document::parse(&stable.serialize().unwrap()).unwrap();
        assert_eq!(read(&stable),read(&reopened));
        // Measured feature is held at the reference *in source coordinates*;
        // independent intentional source motion remains visible.
        for frame in 0..=3{
            let time=evaluate::frame_time(doc.composition(),frame).unwrap();
            let measured=tracker.points[0].samples[frame as usize].center;
            let actual=parenting::point(parenting::world(&stable,layer(&stable,&id).unwrap(),time).unwrap(),measured);
            let expected=parenting::point(parenting::world(&doc,&original,time).unwrap(),tracker.points[0].samples[1].center);
            assert!((actual[0]-expected[0]).hypot(actual[1]-expected[1])<1e-8);
        }
        let mut edited=stable.clone();
        edited.composition_mut().layers.iter_mut().find(|l|l.id==owner.helper).unwrap().tracks[0].keys[0].value=serde_json::json!([123.,456.]);
        assert!(apply(&edited,&tracker.id,Options::default()).is_err());
        assert!(remove(&edited,&tracker.id).is_err());
        let removed=remove(&stable,&tracker.id).unwrap();
        assert_eq!(layer(&removed,&id).unwrap(),&original);
        assert!(parenting::link(&removed,&id).is_none());
        assert!(!is_applied(&removed,&tracker.id));
        let mut invalid=doc.clone();let mut t=tracker.clone();
        t.points[0].samples[2].correlation=0.1;
        tracking::store(&mut invalid,&[t]).unwrap();
        assert!(apply(&invalid,&tracker.id,Options::default()).is_err());
        assert!(apply(&doc,&tracker.id,Options{position:true,rotation:true,scale:false}).is_err());
        let mut session=crate::session::Session::new(doc.clone()).unwrap();
        session.apply(0,&[crate::session::Command::ReplaceDocument{document:stable.clone()}]).unwrap();
        session.undo(1).unwrap();assert_eq!(session.snapshot().document,doc);
        session.redo(2).unwrap();assert_eq!(session.snapshot().document,stable);
        let _=std::fs::remove_file(path);
    }
}
