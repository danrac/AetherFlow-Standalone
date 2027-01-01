//! Conservative stationary-marker witness on already rendered, linear full frames.
//! Callers bind verified opaque primitives in normalized canvas coordinates.
use crate::render::Image;
#[derive(Clone, Copy)]
pub(super) struct Mark {
    pub center: [f32; 2],
    pub half: [f32; 2],
    pub fill: [f32; 3],
}
pub(super) fn witnessed(marks:&[Mark], frames:[&Image;3], count:usize)->bool {
    if !(1..=4).contains(&count) || marks.len()!=count {return false}
    for (i,m) in marks.iter().enumerate() {
        if (0..2).any(|a| !(0.004..=0.08).contains(&m.half[a]) ||
            !(m.half[a]*1.8..=1.-m.half[a]*1.8).contains(&m.center[a]))
            || !m.fill.iter().all(|c|(0.0..=1.0).contains(c)) { return false; }
        if marks[..i].iter().any(|n|(0..2).all(|a|
            (m.center[a]-n.center[a]).abs() <= 1.8*(m.half[a]+n.half[a]))) {return false}
    }
    marks.iter().all(|m| frames.iter().any(|image| at(*m,image)))
}
fn at(m:Mark, im:&Image)->bool {
    let [w,h]=[im.width as usize,im.height as usize];
    if w==0 || h==0 || w.checked_mul(h)!=Some(im.pixels.len()) || im.pixels.len()>262144 {return false}
    let mut core=0;
    let mut ring=[0usize;4];
    let mut seen=[0usize;4];
    // An interior block valid for both a rectangle and ellipse; side bands
    // outside the primitive bound prove it contrasts with local backing.
    let [l,r]=[-1.8f32,1.8].map(|q|((m.center[0]+m.half[0]*q)*w as f32) as usize);
    let [t,b]=[-1.8f32,1.8].map(|q|((m.center[1]+m.half[1]*q)*h as f32) as usize);
    for y in t..b.min(h) { for x in l..r.min(w) {
        let dx=(((x as f32+0.5)/w as f32-m.center[0])/m.half[0]).abs();
        let dy=(((y as f32+0.5)/h as f32-m.center[1])/m.half[1]).abs();
        let p=im.pixels[y*w+x];
        if !p.iter().all(|c|c.is_finite()) || p[3]<0.98 {continue}
        let d=(0..3).map(|a|(p[a]-m.fill[a]).abs()).fold(0.,f32::max);
        if dx<=0.48 && dy<=0.48 && d<=0.045 {core+=1}
        let side=if dx>=1.15 && dx<=1.65 && dy<=0.65 {Some(if x as f32+0.5<m.center[0]*w as f32 {0}else{1})}
            else if dy>=1.15 && dy<=1.65 && dx<=0.65 {Some(if y as f32+0.5<m.center[1]*h as f32 {2}else{3})} else {None};
        if let Some(k)=side {seen[k]+=1;if d>=0.18 {ring[k]+=1}}
    }}
    core>=3 && (0..4).all(|k|ring[k]>=2 && ring[k]*2>=seen[k])
}

const IDS:[&str;4]=["commission-mark-1","commission-mark-2","commission-mark-3","commission-mark-4"];
pub(super) fn mark_id(v:&serde_json::Value)->bool {v.as_str().is_some_and(|s|IDS.contains(&s))}
pub(super) fn accepted_marks(plan:&super::design_plan::OptionPlan, comp:&crate::document::Composition)->Option<Option<Vec<Mark>>> {
    use super::design_plan::{Layer,rgba};
    let count=plan.layers.iter().filter(|l| matches!(l,Layer::Primitive{id,..} if IDS.contains(&id.as_str()))).count();
    if count==0{return Some(None)}
    if count!=4||comp.width==0||comp.height==0{return None}
    let axes=[comp.width as f64,comp.height as f64];
    let mut marks=Vec::new();
    for expected in IDS {
        let Layer::Primitive{position,size,color,rotation:None,stroke:None,..}=
            plan.layers.iter().find(|l|matches!(l,Layer::Primitive{id,..} if id==expected))? else{return None};
        let n=comp.layers.iter().find(|l|l.name==expected)?;
        if n.position!=*position||!n.tracks.is_empty(){return None}
        let [r,g,b,alpha]=rgba(color).ok()?;
        if alpha!=255{return None}
        marks.push(Mark{
            center:std::array::from_fn(|a|((position[a]+size[a]/2.)/axes[a]) as f32),
            half:std::array::from_fn(|a|(size[a]/2./axes[a]) as f32),
            fill:[r,g,b].map(|v|{let x=v as f32/255.;if x<=0.04045{x/12.92}else{((x+0.055)/1.055).powf(2.4)}}),
        });
    }
    Some(Some(marks))
}
