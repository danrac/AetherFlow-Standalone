//! Narrow read-only visibility witness for normal-blend native vector solids.
use crate::{document::{Composition, Layer, Time, Transform}, evaluate};


const PER_SAMPLE_DELTA: f64 = 0.08;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Witness { Visible, Missing, NoPaint, OccludedOrLowSeparation, Unknown }
pub(super) struct Slice<'a> {
    layer: &'a Layer,
    pos: [f64;2],
    transform: Transform,
    opacity: f64,
}
impl Slice<'_> {
    fn includes(&self, world: [f64; 2]) -> bool {
        let point=evaluate::local(world,self.pos,&self.transform);
        let [w,h]=self.layer.size;
        let [x,y]=point;
        if x<0.||x>=w||y<0.||y>=h { return false; }
        self.layer.shape.as_ref().is_none_or(|shape|shape.kind=="rectangle"
            || ((x/w-0.5)*2.).powi(2)+((y/h-0.5)*2.).powi(2)<1.)
    }
}
pub(super) fn scene(comp:&Composition, frame:i64)->Option<Vec<Slice<'_>>> {
    let time=Time::new(frame,30).ok()?;
    comp.layer_order.iter().map(|id|{
        let l=comp.layers.iter().find(|l|l.id==*id)?;
        if l.source.is_some() || !l.effects.is_empty() || l.blend!="normal" || l.kind!="solid"
           || !l.visible || !l.masks.is_empty() || l.matte.is_some() || l.scene_3d || l.object_transform.is_some() || l.timing.is_some()
           || !l.modifiers.is_empty() || !l.expressions.is_empty()
           || l.shape.as_ref().is_some_and(|shape| !matches!(shape.kind.as_str(),"rectangle"|"ellipse"))
        { return None; }
        let (pos,opacity)=evaluate::layer_values(l,time).ok()?;
        Some(Slice{layer:l,pos,opacity,transform:evaluate::transform(l,time).ok()?})
    }).collect()
}
fn color(scene:&[Slice<'_>], p:[f64;2], skip:Option<&str>) -> [f64;4] {
    let mut result = [0.;4];
    for s in scene {
        if skip==Some(s.layer.name.as_str()) || !s.includes(p) {continue;}
        let c=s.layer.color_linear;
        let a=c[3]*s.opacity;
        for i in 0..3 {result[i]=c[i]*a+result[i]*(1.-a);}
        result[3]=a+result[3]*(1.-a);
    }
    result
}
pub(super) fn attributable(scene:&[Slice<'_>], comp:&Composition, role:&str)->Witness {
    let Some(layer)=scene.iter().find(|v|v.layer.name==role) else {return Witness::Missing;};
    if layer.opacity*layer.layer.color_linear[3]<=0. { return Witness::NoPaint; }
    let [w,h]=layer.layer.size;
    // A conservative whole-frame visibility witness, not a legibility or contrast
    // claim. Insufficient sample or unsupported render features means review.
    if w.min(h)<2. || w*h<16. { return Witness::Unknown; }
    let mut count=0;
    for y in 0..11 {
        for x in 0..11 {
            let p=evaluate::world([w*(f64::from(x)+0.5)/11.,h*(f64::from(y)+0.5)/11.],layer.pos,&layer.transform);
            if p[0]<0. || p[1]<0. || p[0]>=f64::from(comp.width) || p[1]>=f64::from(comp.height) || !layer.includes(p) {continue;}
            let actual=color(scene,p,None); let omitted=color(scene,p,Some(role));
            if actual.into_iter().zip(omitted).any(|(a,b)|(a-b).abs()>=PER_SAMPLE_DELTA) { count+=1; }
        }
    }
    if count>=4 {Witness::Visible}else{Witness::OccludedOrLowSeparation}
}

#[derive(Debug,PartialEq,Eq)]
pub(super) enum Verdict { Witnessed, NoMovingContribution, Inconclusive }
pub(super) fn evaluate(comp:&Composition) -> Verdict {
    let mut sampled=false;
    for layer in &comp.layers {
        let Some(track)=layer.tracks.iter().find(|t|t.property=="rotation") else{continue;};
        let (Some(first),Some(last))=(track.keys.first(),track.keys.last()) else {return Verdict::Inconclusive;};
        let frame=|t:Time| {
            let n=t.num.checked_mul(30)?;
            (t.den>0 && n%t.den==0).then(|| n/t.den)
        };
        let (Some(first),Some(last))=(frame(first.time),frame(last.time)) else {return Verdict::Inconclusive;};
        let duration=last-first;
        if duration<1 {return Verdict::Inconclusive;}
        sampled=true;
        let mut found=false;
        for f in [first,first+duration/3,first+duration/2,first+duration*2/3,last] {
            let Some(slices)=scene(comp,f) else {return Verdict::Inconclusive;};
            match attributable(&slices,comp,&layer.name) {
                Witness::Visible=>found=true,
                Witness::Missing|Witness::Unknown=>return Verdict::Inconclusive,
                _=>(),
            }
        }
        // Deliberate overlap at a single phase is not an error. Only flag
        // supported geometry with no distinguishable contribution at any sample.
        if !found{return Verdict::NoMovingContribution;}
    }
    if sampled{Verdict::Witnessed}else{Verdict::Inconclusive}
}


pub(super) fn moving_role_invisible(comp:&Composition,id:&str,frames:&[i64])->bool {
    let Some(layer)=comp.layers.iter().find(|l|l.id==id) else{return false;};
    if layer.visible && layer.color_linear[3]==0. && layer.source.is_none() && layer.effects.is_empty() {
        return true;
    }
    !frames.is_empty() && frames.iter().all(|f| scene(comp,*f).is_some_and(|s|
        matches!(attributable(&s,comp,&layer.name),Witness::NoPaint|Witness::OccludedOrLowSeparation)))
}
