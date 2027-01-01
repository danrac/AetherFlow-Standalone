//! Scoped native spline authoring. Every pose is mapped to the same stable
//! knot IDs, using the artist editor's native nine-channel curve tracks.
use crate::{curve3d::{self, Curve, Knot, Point}, document::{Document, Time},
    error, geometry, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all="camelCase", deny_unknown_fields)]
pub struct KnotPose {
    pub id: u32,
    pub anchor: Point,
    pub incoming: Point,
    pub outgoing: Point,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all="camelCase", deny_unknown_fields)]
pub struct Pose {
    pub time: Time,
    pub knots: Vec<KnotPose>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all="camelCase", deny_unknown_fields)]
pub struct Settings {
    pub id: String,
    pub asset_id: String,
    pub name: String,
    pub closed: bool,
    pub up: Point,
    pub interpolation: String,
    pub poses: Vec<Pose>,
}
fn invalid(message:&str)->crate::Error { error("INVALID_SPATIAL_CURVE","curve3d",message) }
impl Settings {
    pub(crate) fn validate_new_ids(&self,doc:&Document)->Result<()> {
        crate::creative::validate_new_path_ids(doc,&self.id,&self.asset_id)
    }
    fn curve(&self, duration:Time)->Result<Curve>{
        if self.name.trim().is_empty()||self.name.len()>256
            || !(1..=32).contains(&self.poses.len())
            || !matches!(self.interpolation.as_str(),"linear"|"hold")
            || !self.up.into_iter().all(|x| x.is_finite()&&x.abs()<=1e6)
            || curve3d::dot(self.up,self.up)<=1e-20 {
            return Err(invalid("Use a named curve, nonzero finite up vector, linear/hold interpolation and 1–32 ordered poses."));
        }
        let first=&self.poses[0];
        let count=first.knots.len();
        if !(2..=64).contains(&count)||(self.closed&&count<3)||first.time.validated()?.num!=0 {
            return Err(invalid("Use 2–64 knots (3 minimum for closed), with the first pose at time zero."));
        }
        let ids:Vec<_>=first.knots.iter().map(|k|k.id).collect();
        if ids.iter().copied().collect::<std::collections::BTreeSet<_>>().len()!=count || ids.contains(&0) {
            return Err(invalid("Knot IDs must be nonzero and unique."));
        }
        let mut curve=Curve{closed:self.closed,up:self.up,knots:first.knots.iter().map(|p|Knot{
            id:p.id,anchor:p.anchor,incoming:p.incoming,outgoing:p.outgoing,tracks:vec![]
        }).collect()};
        let mut last:Option<Time>=None;
        for pose in &self.poses{
            let t=pose.time.validated()?;
            if t.num<0||t.seconds()>86400.||t.compare(duration).is_gt()
                || last.is_some_and(|p|!p.compare(t).is_lt())
                || pose.knots.len()!=count || !pose.knots.iter().map(|k|k.id).eq(ids.iter().copied()) {
                return Err(invalid("Each strictly ordered in-range pose must contain the same knot IDs in the same order."));
            }
            for (k,p) in curve.knots.iter_mut().zip(&pose.knots){
                for (axis,v) in [p.anchor,p.incoming,p.outgoing].into_iter().flatten().enumerate(){
                    if !v.is_finite()||v.abs()>1e6 {return Err(invalid("All anchor and relative handle coordinates must be finite, within ±1000000 scene pixels."));}
                    if self.poses.len()>1 {k.edit(axis,v,t,true)?;}
                }
                for track in &mut k.tracks {track.interpolation=self.interpolation.clone();}
            }
            // Actual adaptive spline flattening/frame transport, not merely wire validation.
            last=Some(t);
        }
        for t in self.sample_times()?{curve.table(crate::parenting3d::IDENTITY,t)?;}
        Ok(curve)
    }
    fn sample_times(&self)->Result<Vec<Time>>{
        let mut samples=vec![];
        for (i,pose) in self.poses.iter().enumerate(){
            let t=pose.time.validated()?;
            samples.push(t);
            if i+1<self.poses.len() && self.interpolation=="linear" {
                let b=self.poses[i+1].time.validated()?;
                samples.push(Time::wide(t.num as i128*b.den as i128+b.num as i128*t.den as i128,2*t.den as i128*b.den as i128)?);
            }
        }
        Ok(samples)
    }
}
fn references(v:&Value,id:&str)->bool{
    match v {
        Value::String(s)=>s==id,
        Value::Array(a)=>a.iter().any(|v|references(v,id)),
        Value::Object(m)=>m.iter().any(|(k,v)|k==id||references(v,id)),
        _=>false
    }
}
fn wire_has<T:Serialize>(v:&T,id:&str)->Result<bool>{
    Ok(references(&serde_json::to_value(v).map_err(|_|invalid("Cannot inspect source dependency"))?,id))
}
/// Editing a shared source is deliberately not a general asset write grant.
/// Permit just a single native curve instance, and live Sweep recipes whose
/// instances all belong to the same composition. Refuse unknown dependencies
/// rather than modifying any other user's graph or asset.
pub(crate) fn edit_dependencies(doc:&Document,comp:&str,s:&Settings)->Result<Vec<String>>{
    let current=doc.compositions.iter().find(|c|c.id==comp).ok_or_else(||invalid("Composition missing"))?;
    let layer=current.layers.iter().find(|l|l.id==s.id&&l.source.as_deref()==Some(s.asset_id.as_str()))
        .ok_or_else(||invalid("Existing layer/source pair does not match"))?;
    let old=curve3d::get(doc,layer).ok_or_else(||invalid("Choose an existing native Curve3D layer"))?;
    if old.closed!=s.closed||!old.knots.iter().map(|k|k.id).eq(s.poses.first().into_iter().flat_map(|p|p.knots.iter().map(|k|k.id)))
        || layer.name!=s.name {return Err(invalid("Curve pose editing preserves existing name, closedness and ordered knot IDs."));}
    if doc.compositions.iter().flat_map(|c|&c.layers).filter(|l|l.source.as_deref()==Some(s.asset_id.as_str())).count()!=1 {
        return Err(invalid("Shared curve instances are not writable through this scoped operation."));
    }
    let mut consumers=vec![];
    let mut deps=vec![s.asset_id.clone()];
    for asset in &doc.assets {
        if asset.id==s.asset_id{continue;}
        if let Some(geometry::Geometry::Solid(solid))=geometry::recipe(asset) {
            if solid.guide.as_deref()==Some(s.asset_id.as_str()) {
                if !current.layers.iter().any(|l|l.source.as_deref()==Some(asset.id.as_str())) {
                    return Err(invalid("Sweep source has no instance in the granted composition."));
                }
                consumers.push(asset.id.clone());
                if !deps.contains(&solid.shape){deps.push(solid.shape.clone());}
                continue;
            }
        }
        if wire_has(asset,&s.asset_id)?{return Err(invalid("Unsupported shared curve asset dependency."));}
    }
    for id in std::iter::once(&s.asset_id).chain(consumers.iter()) {
        for c in doc.compositions.iter().filter(|c|c.id!=comp) {
            if wire_has(c,id)?{return Err(invalid("Source is referenced outside the granted composition."));}
        }
        for (key,value) in &doc.extensions {
            if key!=curve3d::EXT&&references(value,id){return Err(invalid("Curve or Sweep is referenced by a project extension; edit in the native artist editor instead."));}
        }
        if id!=&s.asset_id {
            for a in doc.assets.iter().filter(|a|&a.id!=id) {
                if wire_has(a,id)? {return Err(invalid("Sweep has an unsupported derived asset dependency."));}
            }
        }
    }
    Ok(deps)
}
pub(crate) fn apply(doc:&Document,comp:&str,s:&Settings,edit:bool)->Result<Document>{
    let mut next=doc.clone();
    let old=next.active_composition.clone();
    next.active_composition=Some(comp.into());
    let curve=s.curve(next.composition().duration)?;
    if edit{edit_dependencies(doc,comp,s)?;}else{
        s.validate_new_ids(doc)?;
        let (id,crate::session::Command::ReplaceDocument{document})=crate::editor::new_null_named(&next,&s.asset_id,&s.id,&s.name)? else{
            return Err(invalid("Expected native Null creation"));
        };
        next=crate::scene3d::toggle(&document,&[id],true)?;
    }
    curve3d::store(&mut next,&s.asset_id,curve)?;
    if edit{
        for asset in &next.assets{
            if let Some(g @ geometry::Geometry::Solid(solid))=geometry::recipe(asset){
                if solid.guide.as_deref()==Some(s.asset_id.as_str()){
                    for time in s.sample_times()?{geometry::evaluate(&next,g,time)?;}
                }
            }
        }
    }
    next.active_composition=old;
    next.validate()?;
    Ok(next)
}
/// Preflight live Sweep at all native guide key times and interval midpoints,
/// including when created in the same staged batch. Runtime still validates each
/// actual render time. This is not an unconditional guarantee of every in-between pose.
pub(crate) fn validate_sweep(doc:&Document,solid:&crate::profile_solid::Solid)->Result<()>{
    let Some(id)=&solid.guide else{return Ok(());};
    let curve=curve3d::items(doc)?.remove(id).ok_or_else(||invalid("Missing native Curve3D guide"))?;
    let mut times=vec![Time::new(0,1)?];
    for key in curve.knots.iter().flat_map(|k|&k.tracks).flat_map(|t|&t.keys){
        if !times.iter().any(|t|t.compare(key.time).is_eq()){
            times.push(key.time.validated()?);
            if times.len()>32{return Err(invalid("Scoped Sweep supports at most 32 distinct guide-key times."));}
        }
    }
    times.sort_by(|a,b|a.compare(*b));
    let mut samples=times.clone();
    for p in times.windows(2){
        samples.push(Time::wide(p[0].num as i128*p[1].den as i128+p[1].num as i128*p[0].den as i128,2*p[0].den as i128*p[1].den as i128)?);
    }
    for t in samples{geometry::evaluate(doc,&geometry::Geometry::Solid(solid.clone()),t)?;}
    Ok(())
}
pub(crate) fn schema()->Value{
    let point=json!({"type":"array","minItems":3,"maxItems":3,"items":{"type":"number","minimum":-1000000,"maximum":1000000}});
    let knot=json!({"type":"object","additionalProperties":false,"required":["id","anchor","incoming","outgoing"],"properties":{"id":{"type":"integer","minimum":1,"maximum":4294967295u64},"anchor":point,"incoming":point,"outgoing":point}});
    json!({"type":"object","additionalProperties":false,"required":["id","assetId","name","closed","up","interpolation","poses"],"properties":{
        "id":{"type":"string","minLength":1,"maxLength":128},"assetId":{"type":"string","minLength":1,"maxLength":128},"name":{"type":"string","minLength":1,"maxLength":256},
        "closed":{"type":"boolean"},"up":point,"interpolation":{"enum":["linear","hold"]},"poses":{"type":"array","minItems":1,"maxItems":32,"items":{
            "type":"object","additionalProperties":false,"required":["time","knots"],"properties":{"time":{"type":"object","additionalProperties":false,"required":["num","den"],"properties":{"num":{"type":"integer","minimum":0},"den":{"type":"integer","minimum":1}}},"knots":{"type":"array","minItems":2,"maxItems":64,"items":knot}}}}}})
}
