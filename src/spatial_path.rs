//! Optional spatial (geometric) Bezier handles for native combined XY Position
//! keys. Temporal interpolation still determines segment progress. This is
//! parameterized cubic motion, not an arc-length or constant-speed solver.
use crate::{document::{Key,Track,SpatialTangents,Time,Layer,Document},error,Result};
pub const FEATURE:&str="spatial-position-paths.v1";
fn fail(msg:&str)->crate::Error{error("SPATIAL_PATH_ERROR","Position Motion Path",msg)}
pub fn spatial(key:&Key)->SpatialTangents{key.tangents.and_then(|h|h.spatial).unwrap_or_default()}
pub fn has_spatial(track:&Track)->bool{track.keys.iter().any(|k|k.tangents.is_some_and(|h|h.spatial.is_some()))}
pub fn has_curve(a:&Key,b:&Key)->bool{spatial(a).outgoing.is_some()||spatial(b).incoming.is_some()}
fn offset(p:[f64;2],d:[f64;2])->[f64;2]{[p[0]+d[0],p[1]+d[1]]}
fn delta(a:[f64;2],b:[f64;2])->[f64;2]{[b[0]-a[0],b[1]-a[1]]}
fn third(p:[f64;2])->[f64;2]{[p[0]/3.,p[1]/3.]}
pub fn validate(track:&Track,features:&[String])->Result<()>{
    if !has_spatial(track){return Ok(());}
    if track.property!="position"{return Err(fail("Spatial handles are supported only on combined 2D Position keys"));}
    if !features.iter().any(|f|f==FEATURE){return Err(fail("Missing spatial-position-paths.v1 feature"));}
    for key in &track.keys{
        if let Some(handles)=key.tangents.and_then(|h|h.spatial){
            if handles.incoming.is_none()&&handles.outgoing.is_none(){return Err(fail("Empty spatial handle record"));}
            let p=crate::document::position(&key.value)?;
            for v in handles.incoming.into_iter().chain(handles.outgoing){
                if v.iter().any(|x|!x.is_finite()||x.abs()>1e9)||offset(p,v).iter().any(|x|!x.is_finite()||x.abs()>1e9){
                    return Err(fail("Spatial control points must be finite and within ±1e9 pixels"));
                }
            }
        }
    }
    Ok(())
}
/// Absolute cubic controls in Position's coordinate space. Missing sides use
/// one-third chord offsets, so un-authored neighbors stay straight naturally.
pub fn controls(a:&Key,b:&Key)->Result<[[f64;2];4]>{
    let p=crate::document::position(&a.value)?;
    let q=crate::document::position(&b.value)?;
    let out=spatial(a).outgoing.unwrap_or_else(||third(delta(p,q)));
    let incoming=spatial(b).incoming.unwrap_or_else(||third(delta(q,p)));
    Ok([p,offset(p,out),offset(q,incoming),q])
}
pub fn cubic(points:[[f64;2];4],u:f64)->[f64;2]{
    let u=u.clamp(0.,1.);
    if u==0.{return points[0];}if u==1.{return points[3];}
    let lerp=|a:[f64;2],b:[f64;2]|[a[0]+(b[0]-a[0])*u,a[1]+(b[1]-a[1])*u];
    let a=lerp(points[0],points[1]);let b=lerp(points[1],points[2]);let c=lerp(points[2],points[3]);
    lerp(lerp(a,b),lerp(b,c))
}
/// None keeps the exact existing straight-line code path, including floating
/// point rounding, on segments without authored spatial control points.
pub fn sample(a:&Key,b:&Key,eased_progress:f64)->Result<Option<[f64;2]>>{
    if !has_curve(a,b){return Ok(None);}
    Ok(Some(cubic(controls(a,b)?,eased_progress)))
}
/// Existing temporal fields stay untouched. A handle is a relative pixel
/// vector; moving or retiming its key carries the handle with that key.
pub fn set_handle(track:&mut Track,time:Time,incoming:bool,value:Option<[f64;2]>)->Result<()>{
    if track.property!="position"{return Err(fail("Use a combined Position track"));}
    let key=track.keys.iter_mut().find(|k|k.time.compare(time).is_eq()).ok_or_else(||fail("Selected key no longer exists"))?;
    let p=crate::document::position(&key.value)?;
    if value.is_some_and(|v|v.iter().any(|x|!x.is_finite()||x.abs()>1e9)||offset(p,v).iter().any(|x|!x.is_finite()||x.abs()>1e9)){
        return Err(fail("Spatial handle is outside supported coordinates"));
    }
    let mut tangents=key.tangents.unwrap_or_default();
    let mut handle=tangents.spatial.unwrap_or_default();
    if incoming{handle.incoming=value;}else{handle.outgoing=value;}
    tangents.spatial=(handle.incoming.is_some()||handle.outgoing.is_some()).then_some(handle);
    // Do not remove/overwrite pre-existing temporal tangent records.
    if key.tangents.is_some()||tangents.spatial.is_some(){key.tangents=Some(tangents);}
    Ok(())
}
/// First viewport authoring scope: local 2D combined Position tracks. The
/// renderer still applies valid parenting to a previously authored path;
/// the viewport tool refuses to claim a world-space trajectory for it.
fn validate_viewport_layer(doc:&Document,layer:&Layer)->Result<()> {
    if layer.scene_3d||layer.camera.is_some()||layer.light.is_some()||layer.object_transform.is_some(){
        return Err(fail("Motion Path editing currently supports 2D layers"));
    }
    if crate::parenting::link(doc,&layer.id).is_some_and(|l|l.parent.is_some()||l.offset!=crate::parenting::IDENTITY){
        return Err(fail("Motion Path editing currently supports unparented 2D layers; existing parenting is not changed"));
    }
    if ["positionX","positionY"].iter().any(|p|layer.expressions.get(*p).is_some_and(|e|e.enabled))||
        layer.animation_nodes.iter().any(|m|m.target==crate::animation_nodes::Target::Position)||!layer.modifiers.is_empty(){
        return Err(fail("Motion Path editing requires authored Position without an overriding expression or motion modifier"));
    }
    Ok(())
}
pub fn editable<'a>(doc:&Document,layer:&'a Layer)->Result<&'a Track>{
    validate_viewport_layer(doc,layer)?;
    if has_separated(layer){
        return Err(fail("Motion Path editing requires combined Position dimensions"));
    }
    let track=layer.tracks.iter().find(|t|t.property=="position").ok_or_else(||fail("Add at least two Position keyframes to edit Motion Path"))?;
    if track.keys.len()<2{return Err(fail("Add at least two Position keyframes to edit Motion Path"));}
    if track.keys.len()>512{return Err(fail("Viewport editing supports up to 512 Position keys; existing path remains renderable"));}
    Ok(track)
}

/// Independent scalar paths share a time axis, not a vector Bezier handle.
/// Only existing authored scalar keys are editable in this view.
pub const AXES: [&str;2] = ["positionX","positionY"];
pub fn has_separated(layer:&Layer)->bool {
    layer.tracks.iter().any(|t|AXES.contains(&t.property.as_str()))
}
#[derive(Debug,Clone,PartialEq)]
pub struct SeparatedPath {
    pub tracks: [Option<Track>;2],
    base: [f64;2],
}
#[derive(Debug,Clone,Copy,PartialEq)]
pub struct SeparatedAnchor {
    pub time: Time,
    pub owns: [bool;2],
    pub value: [f64;2],
}
pub fn editable_separated(doc:&Document,layer:&Layer)->Result<SeparatedPath>{
    validate_viewport_layer(doc,layer)?;
    if !has_separated(layer){return Err(fail("No separated Position keys"));}
    // Mixed legacy combined/scalar ownership is not silently reinterpreted.
    if layer.tracks.iter().any(|t|t.property=="position"){
        return Err(fail("Mixed combined and separate Position tracks cannot be safely edited as one path; existing tracks remain unchanged"));
    }
    let separated=SeparatedPath{
        tracks:AXES.map(|axis|layer.tracks.iter().find(|t|t.property==axis).cloned()),
        base:layer.position,
    };
    let count=separated.times().len();
    if count<2{return Err(fail("Add at least two Position key times to edit Motion Path"));}
    if count>512{return Err(fail("Viewport editing supports up to 512 distinct Position key times; existing path remains renderable"));}
    Ok(separated)
}
impl SeparatedPath {
    pub fn times(&self)->Vec<Time>{
        let mut times=self.tracks.iter().flatten().flat_map(|track|track.keys.iter().map(|key|key.time)).collect::<Vec<_>>();
        times.sort_by(|a,b|a.compare(*b));times.dedup_by(|a,b|a.compare(*b).is_eq());times
    }
    pub fn ownership(&self,t:Time)->[bool;2]{
        std::array::from_fn(|axis|self.tracks[axis].as_ref().is_some_and(|track|track.keys.iter().any(|key|key.time.compare(t).is_eq())))
    }
    fn axis_value(&self,axis:usize,t:Time,left_limit:bool)->Result<f64>{
        let Some(track)=&self.tracks[axis]else{return Ok(self.base[axis]);};
        // Hold ends at the next authored key. For the left-hand polyline
        // endpoint, use the actual pre-jump value; never draw through a jump.
        if left_limit {
            if let Some(pair)=track.keys.windows(2).find(|pair|pair[1].time.compare(t).is_eq()) {
                if crate::evaluate::segment_interpolation(&track.interpolation,&pair[0],&pair[1])==Some(crate::evaluate::SegmentInterpolation::Hold){
                    return pair[0].value.as_f64().ok_or_else(||fail("Invalid scalar Position key"));
                }
            }
        }
        crate::evaluate::sample(track,t)?.as_f64().ok_or_else(||fail("Invalid scalar Position sample"))
    }
    pub fn position(&self,t:Time)->Result<[f64;2]>{
        Ok([self.axis_value(0,t,false)?,self.axis_value(1,t,false)?])
    }
    pub fn anchors(&self)->Result<Vec<SeparatedAnchor>>{
        self.times().into_iter().map(|time|Ok(SeparatedAnchor{time,owns:self.ownership(time),value:self.position(time)?})).collect()
    }
    /// A bounded sampled trajectory of the actual two independent native
    /// scalar evaluators. Intervals remain separate to preserve Hold jumps.
    pub fn polylines(&self)->Result<Vec<Vec<[f64;2]>>>{
        let times=self.times();
        if times.len()<2{return Ok(vec![]);}
        let steps=(4096/(times.len()-1)).clamp(4,24);
        let mut paths=Vec::with_capacity(times.len()-1);
        for window in times.windows(2){
            let a=window[0];let b=window[1];let mut points=Vec::with_capacity(steps+1);
            for i in 0..=steps {
                let t=if i==0{a}else if i==steps{b}else{
                    let n=i as i128;let count=steps as i128;
                    Time::wide(a.num as i128*b.den as i128*(count-n)+b.num as i128*a.den as i128*n,
                        a.den as i128*b.den as i128*count)?
                };
                points.push([self.axis_value(0,t,i==steps)?,self.axis_value(1,t,i==steps)?]);
            }
            paths.push(points);
        }
        Ok(paths)
    }
    /// Set only coordinates with an actual authored key at this exact time.
    /// No insertion, recombination, base-value change or temporal tangent edit.
    /// Validate owned coordinates before changing either track.
    pub fn move_anchor(&mut self,time:Time,value:[f64;2])->Result<()>{
        let owns=self.ownership(time);
        if !owns.into_iter().any(|v|v){return Err(fail("Selected Position key no longer exists"));}
        for axis in 0..2 {
            if owns[axis] {
                crate::document::property_value(AXES[axis],&serde_json::json!(value[axis]))?;
            }
        }
        for axis in 0..2 {
            if owns[axis] {
                self.tracks[axis].as_mut().unwrap().keys.iter_mut().find(|key|key.time.compare(time).is_eq()).unwrap().value=serde_json::json!(value[axis]);
            }
        }
        Ok(())
    }
    /// Only changed tracks are committed, together in one native transaction.
    pub fn changed_tracks(&self,original:&Self)->Vec<Track>{
        (0..2).filter_map(|axis|if self.tracks[axis]!=original.tracks[axis]{self.tracks[axis].clone()}else{None}).collect()
    }
}
