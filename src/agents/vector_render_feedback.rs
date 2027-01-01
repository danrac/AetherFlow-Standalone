//! Private proposal-only moving-layer visibility audit. Pixels and source data
//! never leave this module or become model input.
use super::design_plan::{FrameRotation, Layer, OptionPlan};
use crate::{capabilities::dispatch::{PreviewRequest,FeedbackSampleFailure}, document::Composition, render::Image};
use serde::Serialize;
use std::{sync::atomic::AtomicBool,time::{Duration,Instant}};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all="snake_case")]
pub enum ReviewCode { Visible, NoContribution, PivotMismatch, Inconclusive }
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Feedback {
    pub role:u8,
    pub sample_count:u8,
    // Only the immutable native draft sees the inventory mask; private receipts
    // carry neither option parameters nor source data.
    #[serde(skip)]
    pub(crate) inventory:u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Timing { pub structure_ms:u64, pub comparison_ms:u64, pub native_preview_ms:u64, pub renders:u8, #[serde(skip_serializing_if="Option::is_none")] pub(crate) sample_failure:Option<FeedbackSampleFailure> }
#[derive(Debug)]
pub struct MotionReviewStrip { pub frames:[i64;3], pub image:Image }
#[derive(Debug)]
pub(super) struct Review {
    pub code:ReviewCode, pub feedback:Option<Feedback>, pub timing:Timing,
    pub strip:Option<MotionReviewStrip>,
}
pub(super) const REVIEW_DEADLINE:Duration=Duration::from_millis(1500);
fn ms(t:Instant)->u64 { t.elapsed().as_millis().min(60_000) as u64 }

#[derive(Clone,Debug,PartialEq)]
pub(super) struct Fence(Vec<(String,[f64;2],[f64;2],FrameRotation)>);
pub(super) fn fence(plan:&super::design_plan::Design)->Option<Fence>{
    let [option]=plan.options.as_slice() else{return None;};
    Some(Fence(option.layers.iter().filter_map(|layer| match layer {
        Layer::Primitive{id,position,size,rotation:Some(r),..} => Some((id.clone(),*position,*size,r.clone())),
        _=>None
    }).collect()))
}
pub(super) struct Bound<'a> { role:u8, id:&'a str, frames:[i64;3] }
fn difference(a:f64,b:f64)->f64 {((a-b+180.).rem_euclid(360.)-180.).abs()}
fn middle(first:i64,last:i64,rotation:&FrameRotation)->Option<i64> {
    // Select an off-cycle interior position, not simply halfway through an
    // integral number of revolutions. At most 32 candidates on a slow span.
    let step=((last-first)/32).max(1);
    let span=last-first;
    (first+1..last).step_by(step as usize).max_by(|a,b| {
        let score=|f:i64| {
            let angle=rotation.from_degrees+(rotation.to_degrees-rotation.from_degrees)*(f-first) as f64/span as f64;
            difference(angle,rotation.from_degrees).min(difference(angle,rotation.to_degrees))
        };
        score(*a).total_cmp(&score(*b))
    })
}
fn bind<'a>(plan:&OptionPlan, comp:&'a Composition, quarter_preferred:bool) -> Result<Vec<Bound<'a>>,ReviewCode> {
    let mut moving=Vec::new();
    for l in &plan.layers {
        let Layer::Primitive{id,size,position,rotation:Some(r),..}=l else{continue;};
        if moving.len()==2 || size[0].min(size[1])<3. {return Err(ReviewCode::Inconclusive);}
        let native=comp.layers.iter().find(|l|l.name==*id).ok_or(ReviewCode::PivotMismatch)?;
        let track=native.tracks.iter().find(|t|t.property=="rotation").ok_or(ReviewCode::PivotMismatch)?;
        if native.transform.anchor!=r.pivot
            || native.position!=[position[0]+r.pivot[0],position[1]+r.pivot[1]]
            || track.interpolation!="linear" || track.has_side_modes() || track.keys.len()!=2
            || track.keys[0].time!=crate::document::Time::new(r.first_frame,30).map_err(|_|ReviewCode::PivotMismatch)?
            || track.keys[1].time!=crate::document::Time::new(r.last_frame,30).map_err(|_|ReviewCode::PivotMismatch)?
            || track.keys[0].value.as_f64()!=Some(r.from_degrees)
            || track.keys[1].value.as_f64()!=Some(r.to_degrees) {
            return Err(ReviewCode::PivotMismatch);
        }
        let quarter=r.first_frame+(r.last_frame-r.first_frame)/4;
        let angle=if r.last_frame>r.first_frame {
            r.from_degrees+(r.to_degrees-r.from_degrees)*(quarter-r.first_frame) as f64/(r.last_frame-r.first_frame) as f64
        }else{r.from_degrees};
        let center=if quarter_preferred && quarter>r.first_frame && quarter<r.last_frame
            && difference(angle,r.from_degrees)>=15. && difference(angle,r.to_degrees)>=15. {
            quarter
        }else{middle(r.first_frame,r.last_frame,r).ok_or(ReviewCode::Inconclusive)?};
        moving.push(Bound{role:moving.len() as u8,id:&native.id,frames:[r.first_frame,center,r.last_frame]});
    }
    if moving.is_empty(){return Err(ReviewCode::Inconclusive);}
    Ok(moving)
}

fn visibly_differs(shown:&Image, omitted:&Image)->Option<bool> {
    if shown.width!=omitted.width || shown.height!=omitted.height
        || shown.pixels.len()!=omitted.pixels.len() || shown.pixels.is_empty()
        || shown.pixels.len()>262144 {return None;}
    let mut differing=0;
    for (a,b) in shown.pixels.iter().zip(&omitted.pixels) {
        if a.iter().chain(b).any(|v|!v.is_finite()){return None;}
        if a.iter().zip(b).any(|(p,q)| (p-q).abs()>0.055) {differing+=1;}
    }
    Some(differing>=3)
}
#[cfg(test)]
pub(super) fn examine<F>(plan:&OptionPlan, comp:&Composition, raster:F)->Review
where F:FnMut(i64,Option<&str>)->Option<Image> {
    examine_with_strip(plan,comp,false,raster)
}
pub(super) fn examine_with_strip<F>(plan:&OptionPlan, comp:&Composition, keep_strip:bool, mut raster:F)->Review
where F:FnMut(i64,Option<&str>)->Option<Image> {
    let began=Instant::now();
    let bind=bind(plan,comp,keep_strip);
    let frames=bind.as_ref().ok().and_then(|rows|rows.first()).map(|row|row.frames);
    // The prior simple-solid witness is a structural prefilter, never final
    // visible proof; mixed text and paths may be supported by real renderer.

    let structure_ms=ms(began);
    let phase=Instant::now();
    let mut renders=0;
    let mut originals=std::collections::BTreeMap::new();
    let result=(||{
        for row in bind? {
            let mut visible=false;
            for frame in row.frames {
                if let std::collections::btree_map::Entry::Vacant(entry)=originals.entry(frame) {
                    renders+=1;
                    entry.insert(raster(frame,None).ok_or(ReviewCode::Inconclusive)?);
                }
                renders+=1;
                let omitted=raster(frame,Some(row.id)).ok_or(ReviewCode::Inconclusive)?;
                visible |= visibly_differs(&originals[&frame],&omitted).ok_or(ReviewCode::Inconclusive)?;
            }
            if !visible {
                // A zero delta on a reduced frame alone could be undersampling.
                // An independent simple-solid witness must also find no visible
                // contribution for this *same* layer before a model retry.
                let corroborated=super::vector_solid_review::moving_role_invisible(comp,row.id,&row.frames);
                if !corroborated {return Err(ReviewCode::Inconclusive);}
                let inventory=witnessed_inventory(plan,comp,row.id,&row.frames);
                return Ok(Some(Feedback{role:row.role,sample_count:3,inventory}));
            }
        }
        let marks=if option_env!("AFS_PRIVATE_COMMISSION_MARK_WITNESS")==Some("1") {
            super::static_motif_witness::accepted_marks(plan,comp).ok_or(ReviewCode::Inconclusive)?
        } else { None };
        if let Some(marks)=marks{
            let [a,b,c]=frames.ok_or(ReviewCode::Inconclusive)?;
            let [a,b,c]=[a,b,c].map(|f|originals.get(&f).ok_or(ReviewCode::Inconclusive));
            if !super::static_motif_witness::witnessed(&marks,[a?,b?,c?],4){
                return Err(ReviewCode::Inconclusive);
            }
        }
        Ok(None)
    })();

    let (code,feedback)=match result {
        Ok(Some(f))=>(ReviewCode::NoContribution,Some(f)),Ok(None)=>(ReviewCode::Visible,None),
        Err(code)=>(code,None)
    };
    let strip=if keep_strip && code==ReviewCode::Visible {
        frames.and_then(|frames| {
            let image=review_strip([originals.get(&frames[0])?,originals.get(&frames[1])?,originals.get(&frames[2])?])?;
            Some(MotionReviewStrip{frames,image})
        })
    }else{None};
    Review{code,feedback,strip,timing:Timing{structure_ms,comparison_ms:ms(phase),native_preview_ms:0,renders,sample_failure:None}}
}

#[cfg(test)]
pub(super) fn verify(request:&PreviewRequest,plan:&OptionPlan,cancel:&AtomicBool)->Review {
    verify_with_strip(request,plan,cancel,false)
}
pub(super) fn verify_with_strip(request:&PreviewRequest,plan:&OptionPlan,cancel:&AtomicBool,keep_strip:bool)->Review {
    let started=Instant::now();
    let Ok(comp)=request.scratch_composition_for_review() else {
        return Review{code:ReviewCode::Inconclusive,feedback:None,strip:None,timing:Timing{structure_ms:0,comparison_ms:0,native_preview_ms:0,renders:0,sample_failure:None}};
    };
    let mut failure=None;
    let mut review=examine_with_strip(plan,comp,keep_strip,|f,omit|{
        match request.render_feedback_sample(f,omit,cancel,&||started.elapsed()>=REVIEW_DEADLINE) {
            Ok(image)=>Some(image),
            Err(reason)=>{failure=Some(reason);None}
        }
    });
    if started.elapsed()>=REVIEW_DEADLINE && failure.is_none() {
        review.code=ReviewCode::Inconclusive;
        review.feedback=None;
        review.strip=None;
        failure=Some(FeedbackSampleFailure::Deadline);
    }
    if request.is_cancelled(cancel) {review.strip=None;}
    review.timing.sample_failure=failure;
    review
}

const TINTS:[(&str,f64);2]=[("#000000",0.),("#FFFFFF",1.)];
const SCALES:[f64;2]=[0.5,0.8];
const MAX_CHOICES:u32=8;

#[derive(Clone, Copy)]
enum BoundEdit { Tint(usize), Resize {slot:usize, fraction:usize} }
fn edit_for_bit(bit:u32)->BoundEdit {
    if bit<2 {BoundEdit::Tint(bit as usize)}
    else {BoundEdit::Resize{slot:(bit as usize-2)/2,fraction:(bit as usize-2)%2}}
}
fn resize_admitted(layers:&[Layer],target:usize,slot:usize)->bool {
    slot>target && matches!(layers.get(slot),Some(Layer::Primitive{rotation:None,stroke:None,..}))
}
fn witnessed_at_any(comp:&Composition,name:&str,frames:&[i64])->bool {
    use super::vector_solid_review::{attributable,scene,Witness};
    frames.iter().any(|&f|scene(comp,f).is_some_and(|s|attributable(&s,comp,name)==Witness::Visible))
}
fn witnessed_inventory(plan:&OptionPlan,comp:&Composition, id:&str,frames:&[i64])->u64 {
    // This counterfactual is deliberately narrower than the renderer. Unknown
    // text/masks/effects/outline semantics do not silently become eligible.
    if plan.layers.len()>13 || plan.layers.iter().any(|l|matches!(l,
        Layer::Text{..}|Layer::Primitive{stroke:Some(_),..})) {return 0;}
    let Some(target)=comp.layers.iter().position(|l|l.id==id) else{return 0;};
    let name=&comp.layers[target].name;
    let Some(plan_slot)=plan.layers.iter().position(|l|l.id()==name) else{return 0;};
    let mut inventory=0u64;
    for (i,(_,linear)) in TINTS.iter().enumerate() {
        let mut copy=comp.clone();
        let color=[*linear,*linear,*linear,1.];
        if copy.layers[target].color_linear!=color {
            copy.layers[target].color_linear=color;
            if witnessed_at_any(&copy,name,frames) {inventory|=1<<i;}
        }
    }
    for (slot,layer) in plan.layers.iter().enumerate() {
        if inventory.count_ones()>=MAX_CHOICES || !resize_admitted(&plan.layers,plan_slot,slot) {continue;}
        let Some(index)=comp.layers.iter().position(|l|l.name==layer.id()) else{continue;};
        // Only a foreground that causally hides the mover can be offered.
        let mut without=comp.clone();
        let overlay_id=&comp.layers[index].id;
        without.layer_order.retain(|l|l!=overlay_id);
        if !witnessed_at_any(&without,name,frames) {continue;}
        for (f,scale) in SCALES.into_iter().enumerate() {
            if inventory.count_ones()>=MAX_CHOICES {break;}
            let mut copy=comp.clone();
            let overlay=&mut copy.layers[index];
            for axis in 0..2 {
                let new=overlay.size[axis]*scale;
                overlay.position[axis]+=(overlay.size[axis]-new)/2.;
                overlay.size[axis]=new;
            }
            if witnessed_at_any(&copy,name,frames) {inventory|=1<<(2+slot*2+f);}
        }
    }
    inventory
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Repair { choice:String }
pub(super) struct RepairDraft { pub plan:super::design_plan::Design, pub issue:Feedback }
impl RepairDraft {
    fn role_index(&self)->Option<usize> {
        self.plan.options.first()?.layers.iter().enumerate()
            .filter(|(_,l)|matches!(l,Layer::Primitive{rotation:Some(_),..}))
            .nth(usize::from(self.issue.role)).map(|(i,_)|i)
    }
    fn options(&self)->Option<Vec<(u32,BoundEdit)>> {
        if self.issue.inventory==0 || self.issue.inventory.count_ones()>MAX_CHOICES {return None;}
        let layers=&self.plan.options.first()?.layers;
        let target=self.role_index()?;
        (0..64).filter(|b|self.issue.inventory&(1<<b)!=0).map(|bit| {
            let edit=edit_for_bit(bit);
            if let BoundEdit::Resize{slot,..}=edit {
                if !resize_admitted(layers,target,slot) {return None;}
            }
            Some((bit,edit))
        }).collect()
    }
    pub fn projection(&self)->Option<serde_json::Value> {
        let choices=self.options()?.iter().map(|(bit,edit)|{
            let id=format!("c{bit}");
            match edit {
                BoundEdit::Tint(i)=>serde_json::json!({"id":id,"action":"moving_fill","color":TINTS[*i].0}),
                BoundEdit::Resize {slot,fraction}=>serde_json::json!({"id":id,"action":"reduce_foreground",
                    "layer":slot,"relativeSize":SCALES[*fraction]}),
            }
        }).collect::<Vec<_>>();
        let compact=serde_json::json!({"review":{"issue":"no_visible_contribution","samples":self.issue.sample_count},
            "choices":choices});
        (serde_json::to_vec(&compact).ok()?.len()<=2048).then_some(compact)
    }
    pub fn apply(&self,value:serde_json::Value)->Result<super::design_plan::Design,&'static str> {
        let repair:Repair=serde_json::from_value(value).map_err(|_|"render_feedback_repair_shape")?;
        if repair.choice=="decline" {return Err("render_feedback_repair_declined");}
        let edit=self.options().and_then(|v|v.into_iter().find(|(b,_)|repair.choice==format!("c{b}")))
            .map(|(_,e)|e).ok_or("render_feedback_repair_unknown_choice")?;
        let target=self.role_index().ok_or("render_feedback_repair_scope")?;
        let mut plan=self.plan.clone();
        let layers=&mut plan.options[0].layers;
        match edit {
            BoundEdit::Tint(i)=>{
                let Layer::Primitive{color,..}=&mut layers[target] else {return Err("render_feedback_repair_scope");};
                if color.eq_ignore_ascii_case(TINTS[i].0) {return Err("render_feedback_repair_no_change");}
                *color=TINTS[i].0.into();
            }
            BoundEdit::Resize {slot,fraction}=>{
                let Layer::Primitive{position,size,..}=&mut layers[slot] else {return Err("render_feedback_repair_scope");};
                let scale=SCALES[fraction];
                for axis in 0..2 {
                    let new=size[axis]*scale;
                    position[axis]+=(size[axis]-new)/2.;
                    size[axis]=new;
                }
            }
        }
        plan.validate().map_err(|_|"render_feedback_repair_native_constraints")?;
        Ok(plan)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{agents::design_plan::Design, document::Time};
    use serde_json::json;
    pub(crate) fn shape(fill:&str)->Design {
        Design::parse(json!({"version":1,"message":"Rotor audit","options":[{"id":"test","label":"Kinetic sign","size":[640,480],
            "seconds":2,"layers":[
                {"kind":"primitive","id":"field","position":[0,0],"size":[640,480],"geometry":"rectangle","color":"#9494AE"},
                {"kind":"primitive","id":"arm","position":[310,160],"size":[20,80],"geometry":"rectangle","color":fill,
                  "rotation":{"pivot":[10,80],"firstFrame":0,"lastFrame":30,"fromDegrees":0,"toDegrees":2160}},
                {"kind":"primitive","id":"cap","position":[312,232],"size":[16,16],"geometry":"ellipse","color":"#333333"}
            ]}]})).unwrap()
    }
    fn scratch(plan:&Design)->Composition {
        // Compile exact registered operations into an independent native scratch
        // Session as the production journal does; no GPU for these tests.
        let mut d=crate::editor::blank();
        let comp=d.composition_mut();
        comp.width=640;comp.height=480;comp.fps=Time::new(30,1).unwrap();
        comp.duration=Time::new(2,1).unwrap();
        comp.layers.clear();comp.layer_order.clear();
        let mut session=crate::session::Session::new(d).unwrap();
        let composition=session.document().composition().id.clone();
        let root=std::env::temp_dir().canonicalize().unwrap();
        let grant=crate::creative::Resources::new(&root,Default::default()).unwrap();
        let ops=plan.options[0].operations("fixture",&Default::default()).unwrap();
        let commands=crate::creative::commands(session.document(),&composition,
            crate::creative::Operation::Batch{operations:ops},&grant).unwrap();
        session.apply(session.revision(),&commands).unwrap();
        session.document().composition().clone()
    }
    fn image(f:i64, v:f32)->Image {
        Image {role:crate::render::ImageRole::Color,width:2,height:2,time:Time::new(f,30).unwrap(),pixels:vec![[v,v,v,1.];4]}
    }
    #[test]
    fn render_review_checks_off_cycle_mixed_scratch_and_protects_pivot() {
        if !crate::agents::design_plan::compound_enabled(){return;}
        let clean=shape("#BB4210");
        let native=scratch(&clean);
        let option=&clean.options[0];
        let mut frames=Vec::new();
        let off=examine(option,&native,|f,omission|{
            if omission.is_none(){frames.push(f);}
            // Integer full-turn phases look identical in this deliberately
            // crafted witness. A genuine off-cycle sample distinguishes it.
            Some(image(f,if f%5!=0 && omission.is_none(){0.8}else{0.1}))
        });
        assert_eq!(off.code,ReviewCode::Visible);
        assert_eq!(off.timing.renders,6);
        assert_eq!(off.feedback,None);
        assert_eq!(frames.first(),Some(&0));
        assert_eq!(frames.last(),Some(&30));
        assert_ne!(frames[1]%5,0);
        let bad=shape("#BB421000");
        let native_bad=scratch(&bad);
        let report=examine(&bad.options[0],&native_bad,|f,_|Some(image(f,0.1)));
        assert_eq!(report.code,ReviewCode::NoContribution);
        let draft=RepairDraft{plan:bad,issue:report.feedback.unwrap()};
        assert!(draft.projection().is_some());
        let tint=draft.projection().unwrap()["choices"][0]["id"].clone();
        let corrected=draft.apply(json!({"choice":tint})).unwrap();
        assert_eq!(fence(&corrected),fence(&draft.plan));
        let result=examine(&corrected.options[0],&scratch(&corrected),|f,omit|Some(image(f,if omit.is_some(){0.1}else{0.8})));
        assert_eq!(result.code,ReviewCode::Visible);
        assert!(draft.apply(json!({"kind":"tintMoving","color":"#EE2211","pivot":[0,0]})).is_err());
        assert!(draft.apply(json!({"kind":"tintMoving","color":"#BB421000"})).is_err());
        assert!(draft.apply(json!({"kind":"resizeForeground","slot":0,"scale":0.4})).is_err());

        let mut cover=clean.clone();
        let Layer::Primitive{position,size,..}=&mut cover.options[0].layers[2] else{panic!()};
        *position=[200.,120.]; *size=[240.,240.];
        let blocked=examine(&cover.options[0],&scratch(&cover),|f,_|Some(image(f,0.15)));
        assert_eq!(blocked.code,ReviewCode::NoContribution);
        let foreground=RepairDraft{plan:cover,issue:blocked.feedback.unwrap()};
        let choice=foreground.projection().unwrap()["choices"][0]["id"].clone();
        let fixed=foreground.apply(json!({"choice":choice})).unwrap();
        assert_eq!(fence(&fixed),fence(&foreground.plan));
        let checked=examine(&fixed.options[0],&scratch(&fixed),|f,omit|Some(image(f,if omit.is_some(){0.1}else{0.8})));
        assert_eq!(checked.code,ReviewCode::Visible);
        let mut drift=scratch(&fixed);
        drift.layers.iter_mut().find(|l|l.name=="arm").unwrap().transform.anchor[0]+=1.;
        let wrong=examine(&fixed.options[0],&drift,|_,_|panic!("structural drift must stop before sampling"));
        assert_eq!(wrong.code,ReviewCode::PivotMismatch);
        assert_eq!(wrong.timing.renders,0);
        let unknown=examine(&clean.options[0],&native,|_,_|None);
        assert_eq!(unknown.code,ReviewCode::Inconclusive);
        assert_eq!(unknown.feedback,None);
    }
    #[test]
    fn closed_repairs_require_a_witness_for_this_mover_and_exact_option() {
        let mut cover=shape("#BB4210");
        let Layer::Primitive{position,size,..}=&mut cover.options[0].layers[2] else{panic!()};
        *position=[200.,120.]; *size=[240.,240.];
        let mut unrelated=cover.options[0].layers[2].clone();
        let Layer::Primitive{id,position,size,..}=&mut unrelated else{panic!()};
        *id="unrelated-badge".into(); *position=[8.,8.]; *size=[20.,20.];
        cover.options[0].layers.push(unrelated.clone());
        let comp=scratch(&cover);
        let selection=witnessed_inventory(&cover.options[0],&comp,
            &comp.layers.iter().find(|l|l.name=="arm").unwrap().id,&[0,2,30]);
        let draft=RepairDraft{plan:cover.clone(),issue:Feedback{role:0,sample_count:3,inventory:selection}};
        let choices=draft.projection().unwrap();
        assert!(choices["choices"].as_array().unwrap().iter().all(|v|v["layer"]==2));
        assert_eq!(draft.apply(json!({"choice":"c63"})).unwrap_err(),"render_feedback_repair_unknown_choice");
        assert_eq!(draft.apply(json!({"choice":"decline"})).unwrap_err(),"render_feedback_repair_declined");
        let chosen=choices["choices"][0]["id"].clone();
        assert!(draft.apply(json!({"choice":chosen,"scale":0.9})).is_err());
        let after=draft.apply(json!({"choice":chosen})).unwrap();
        assert_eq!(fence(&after),fence(&cover));
        assert_eq!(after.requirements,cover.requirements);
        assert_eq!(serde_json::to_value(&after.options[0].layers[3]).unwrap(),serde_json::to_value(&unrelated).unwrap());
        assert_eq!(serde_json::to_value(&after.options[0].layers[0]).unwrap(),serde_json::to_value(&cover.options[0].layers[0]).unwrap());
        let mut mixed=cover;
        mixed.options[0].layers.push(Layer::Text{id:"caption".into(),position:[15.,20.],text:"Exact editable copy".into(),font_id:"native-arial".into(),size:20.,color:"#FFFFFF".into(),weight:400,motion:None});
        assert_eq!(witnessed_inventory(&mixed.options[0],&comp,
            &comp.layers.iter().find(|l|l.name=="arm").unwrap().id,&[0,2,30]),0);
        let transparent=shape("#BB421000");
        let comp=scratch(&transparent);
        let mask=witnessed_inventory(&transparent.options[0],&comp,
            &comp.layers.iter().find(|l|l.name=="arm").unwrap().id,&[0,2,30]);
        assert!(mask>0 && mask<=3,"transparent mover should offer only tested opaque contrast");
        let mut shadow=comp.clone();
        shadow.layers.iter_mut().find(|l|l.name=="cap").unwrap().blend="multiply".into();
        assert_eq!(witnessed_inventory(&transparent.options[0],&shadow,
            &shadow.layers.iter().find(|l|l.name=="arm").unwrap().id,&[0,2,30]),0);
    }

    #[test]
    fn cpu_fixture_cost_does_not_count_as_native_render_or_inference() {
        if !crate::agents::design_plan::compound_enabled(){return;}
        let plan=shape("#BB4210");
        let c=scratch(&plan);
        let mut with=vec![[0.22,0.21,0.2,1.];320*180];
        for p in &mut with[20_000..20_016] {*p=[0.72,0.21,0.2,1.];}
        let without=vec![[0.22,0.21,0.2,1.];320*180];
        let mut structure=vec![];
        let mut comparison=vec![];
        for _ in 0..7 {
            let run=examine(&plan.options[0],&c,|f,omit|Some(Image {
                role:crate::render::ImageRole::Color,width:320,height:180,time:Time::new(f,30).unwrap(),
                pixels:if omit.is_some(){without.clone()}else{with.clone()}
            }));
            assert_eq!(run.code,ReviewCode::Visible);
            assert_eq!(run.timing.renders,6);
            assert_eq!(run.timing.native_preview_ms,0);
            structure.push(run.timing.structure_ms);
            comparison.push(run.timing.comparison_ms);
        }
        structure.sort();comparison.sort();
        println!("CPU fixture only: 7 paired trials at 320x180, six mocked sample readbacks per design, median structure={}ms reducer+copy={}ms, nativeRender=not_run model=not_run",structure[3],comparison[3]);
    }

    #[test]
    fn first_scratch_sample_failure_stage_is_closed_and_worker_safe() {
        use crate::{agents::design_proposals::Proposals,capabilities::live::Host,session::Session};
        use FeedbackSampleFailure as Failure;
        assert!(crate::agents::design_plan::compound_enabled(),"marked preview profile required");
        let session=Session::new(crate::editor::blank()).unwrap();
        let before=session.snapshot().document;
        let root=std::env::temp_dir().canonicalize().unwrap();
        let mut host=Host::default();
        let plan=shape("#BB4210");
        let mut proposals=Proposals::default();
        proposals.begin(&mut host,&session,&plan,"test-readback",&root,&Default::default()).unwrap();
        let request=(0..100).find_map(|_|{
            host.poll(&session);
            let request=proposals.take_native_preview_request_for_test();
            if request.is_none(){proposals.poll(&mut host,&session);}
            request
        }).expect("native scratch preview request");
        let request=std::thread::spawn(move || {
            let cancel=AtomicBool::new(false);
            assert_eq!(request.render_feedback_sample(0,None,&cancel,&||true).err(),Some(Failure::Deadline));
            assert_eq!(request.render_feedback_sample(-1,None,&cancel,&||false).err(),Some(Failure::FrameTime));
            assert_eq!(request.render_feedback_sample(0,Some("not-a-layer"),&cancel,&||false).err(),Some(Failure::MotionLayer));
            let review=verify(&request,&plan.options[0],&AtomicBool::new(true));
            assert_eq!(review.code,ReviewCode::Inconclusive);
            assert_eq!(review.timing.renders,1);
            assert_eq!(serde_json::to_value(review.timing).unwrap()["sample_failure"],"invalidated");
            request
        }).join().unwrap();
        proposals.cancel(&mut host);
        host.poll(&session);
        assert_eq!(request.render_feedback_sample(0,None,&AtomicBool::new(false),&||false).err(), Some(Failure::Invalidated));
        assert_eq!(session.snapshot().document,before);
    }

    #[test]
    #[ignore = "requires separately coordinated idle native GPU; no model or GUI"]
    fn native_offscreen_pair_verifies_render_feedback_without_live_mutation() {
        use crate::{agents::design_proposals::Proposals,capabilities::live::Host,session::Session};
        assert!(crate::agents::design_plan::compound_enabled(),"marked preview profile required");
        let session=Session::new(crate::editor::blank()).unwrap();
        let before=session.snapshot().document;
        let root=std::env::temp_dir().canonicalize().unwrap();
        let mut host=Host::default();
        for (plan,wanted) in [(shape("#BB4210"),ReviewCode::Visible),(shape("#BB421000"),ReviewCode::NoContribution)] {
            let mut proposals=Proposals::default();
            proposals.begin(&mut host,&session,&plan,"test-readback",&root,&Default::default()).unwrap();
            let request=(0..100).find_map(|_|{
                host.poll(&session);
                let request=proposals.take_native_preview_request_for_test();
                if request.is_none(){proposals.poll(&mut host,&session);}
                request
            }).expect("native scratch preview request");
            let result=verify(&request,&plan.options[0],&AtomicBool::new(false));
            assert_eq!(result.code,wanted,"stage timing: {:?}",result.timing);
            assert_eq!(result.timing.renders,6);
            assert!(!proposals.ready());
            proposals.cancel(&mut host);
            assert_eq!(session.snapshot().document,before);
        }
    }

}

// Offline review helper. Heading is an explicit operator-supplied visual
// requirement, not inferred from a layer name or applied to general artwork.
#[cfg(test)]
fn directional_extent(
    geometry: super::design_plan::PrimitiveKind, size:[f64;2], pivot:[f64;2],
    angle:f64, direction:[f64;2],
)->Option<(f64,f64)>{
    let len=direction[0].hypot(direction[1]);
    if !len.is_finite() || len<=0. || !angle.is_finite()
        || (0..2).any(|i|!size[i].is_finite() || size[i]<=0. ||
            !pivot[i].is_finite() || !(0. ..=size[i]).contains(&pivot[i])) {return None;}
    let (sin,cos)=angle.to_radians().sin_cos();
    let d=[(direction[0]*cos+direction[1]*sin)/len,
           (direction[1]*cos-direction[0]*sin)/len];
    let half=[size[0]/2.,size[1]/2.];
    let center=(half[0]-pivot[0])*d[0]+(half[1]-pivot[1])*d[1];
    let h=[(half[0]*d[0]).abs(),(half[1]*d[1]).abs()];
    let radius=match geometry {
        super::design_plan::PrimitiveKind::Rectangle=>h[0]+h[1],
        super::design_plan::PrimitiveKind::Ellipse=>h[0].hypot(h[1]),
    };
    Some((radius+center,radius-center))
}

#[cfg(test)]
pub(super) fn readable_common_heading(
    plan:&OptionPlan, direction:[f64;2],
)->Option<[[f64;2];2]>{
    let mut arms=Vec::new();
    for layer in &plan.layers {
        let Layer::Primitive{geometry,size,rotation:Some(r),stroke,..}=layer else{continue;};
        if stroke.is_some(){return None;}
        let (forward,back)=directional_extent(*geometry,*size,r.pivot,r.from_degrees,direction)?;
        // Explicit witness, not an aesthetic score: positive dominance and
        // at least 10% independent radial distinction.
        if forward<3. || back>forward/3. {return None;}
        arms.push([forward,back]);
    }
    let [a,b]=arms.as_slice() else{return None;};
    if a[0].min(b[0])*1.1>a[0].max(b[0]) {return None;}
    Some([*a,*b])
}

#[cfg(test)]
#[test]
fn heading_witness_rejects_centered_diameter_reverse_and_equal_length() {
    use super::design_plan::PrimitiveKind::*;
    assert_eq!(directional_extent(Rectangle,[8.,60.],[4.,60.],0.,[0.,-1.]),Some((60.,0.)));
    assert_eq!(directional_extent(Rectangle,[8.,60.],[4.,30.],0.,[0.,-1.]),Some((30.,30.)));
    let reversed=directional_extent(Rectangle,[8.,60.],[4.,60.],180.,[0.,-1.]).unwrap();
    assert!(reversed.0.abs()<1e-9 && (reversed.1-60.).abs()<1e-9);
    assert_eq!(directional_extent(Ellipse,[20.,20.],[10.,10.],0.,[0.,-1.]),Some((10.,10.)));
    assert!(directional_extent(Rectangle,[8.,60.],[4.,80.],0.,[0.,-1.]).is_none());
}

/// Assemble three already-rendered synthetic scratch samples without any
/// additional render, project mutation, file creation or production UI change.
pub(super) fn review_strip(samples:[&Image;3])->Option<Image>{
    use crate::render::ImageRole;
    let [first,off,last]=samples;
    let (w,h)=(first.width as usize,first.height as usize);
    let count=w.checked_mul(h)?;
    if count==0 || count>262144 ||
        samples.iter().any(|i| i.width as usize!=w || i.height as usize!=h ||
            i.pixels.len()!=count || i.role!=ImageRole::Color)
        || !(first.time.seconds()<off.time.seconds() && off.time.seconds()<last.time.seconds()){
        return None;
    }
    let mut pixels=Vec::with_capacity(count.checked_mul(3)?);
    for y in 0..h{
        for image in samples {pixels.extend_from_slice(&image.pixels[y*w..(y+1)*w]);}
    }
    Some(Image{role:ImageRole::Color,width:first.width.checked_mul(3)?,height:first.height,time:first.time,pixels})
}
