//! Test-only, data-only batch over Studio's existing native primitive journal.
use super::{design_plan as d,reports};
use serde::Deserialize;
use serde_json::{Value,json};
use std::collections::BTreeSet;
pub const OPTION_ID:&str="native-shape-batch-v1";
pub(super) fn enabled(input:&reports::Input)->bool {
    cfg!(debug_assertions) && option_env!("AFS_PRIVATE_NATIVE_SHAPE_BATCH")==Some("1")
        && std::env::var("AETHERFLOW_PRIVATE_NATIVE_SHAPE_BATCH").as_deref()==Ok("1")
        && d::requirement_motion_source(&input.context,&input.brief).is_some()
        && d::scoped_rotation_evidence(&input.context,&input.brief).is_some()
        && input.context["canvas"]["width"].as_u64().zip(input.context["canvas"]["height"].as_u64())
            .is_some_and(|(w,h)|(1..=4096).contains(&w)&&(1..=4096).contains(&h))
}
pub(super) fn typed_outcomes() -> bool {
    if !cfg!(debug_assertions) || option_env!("AFS_PRIVATE_NATIVE_SHAPE_BATCH_OUTCOMES")!=Some("1")
        || crate::app_profile::local_test_path("assistant-latency").is_none() {
        return false;
    }
    // The existing signed companion supplies the ticket-bound mode. The old
    // shape reporting contract is selectable only inside the offline test binary.
    #[cfg(test)]
    if std::env::var("AETHERFLOW_PRIVATE_NATIVE_SHAPE_BATCH_OUTCOMES").as_deref()==Ok("0") {
        return false;
    }
    std::env::var("AETHERFLOW_PRIVATE_NATIVE_SHAPE_BATCH").as_deref()==Ok("1")
}

pub(super) fn motion_slots(input:&reports::Input) -> Option<Vec<Value>> {
    // Production pilot uses only the already ticket-bound companion switch.
    if !typed_outcomes() || option_env!("AFS_PRIVATE_NATIVE_SHAPE_BATCH_SLOTS")!=Some("1") {return None;}
    #[cfg(test)]
    if std::env::var("AETHERFLOW_PRIVATE_NATIVE_SHAPE_BATCH_SLOTS").as_deref()==Ok("0") {return None;}
    let (ids,_)=d::scoped_rotation_evidence(&input.context,&input.brief)?;
    Some(ids.into_iter().enumerate().map(|(slot,clause)|json!({"id":slot,"sourceClause":clause})).collect())
}

// Live authority is projected only from the authenticated one-use private
// command. Test fixtures can exercise the same wire without opening Studio.
pub(super) fn feasible_placement(input:&reports::Input)->bool {
    let gate=cfg!(test) || (option_env!("AFS_PRIVATE_ASSISTANT_DEBUG_PLACEMENT")==Some("1")
        && std::env::var("AETHERFLOW_PRIVATE_ASSISTANT_DEBUG_PLACEMENT").as_deref()==Ok("1")
        && std::env::var("AETHERFLOW_PRIVATE_ASSISTANT_DEBUG_RUN").ok()
            .is_some_and(|s|uuid::Uuid::parse_str(&s).is_ok()));
    gate && input.context["nativeBatchPlacementAuthority"]=="allDelegated" && motion_slots(input).is_some()
}

#[derive(Clone,Copy)]
struct AnchorInterval { lo:[f64;2], hi:[f64;2] }
impl AnchorInterval {
    fn intersect(self, other:Self)->Self {
        Self {lo:std::array::from_fn(|a|self.lo[a].max(other.lo[a])),
              hi:std::array::from_fn(|a|self.hi[a].min(other.hi[a]))}
    }
    fn anchor(self,fraction:[f64;2])->Result<[f64;2],&'static str> {
        if fraction.iter().any(|n|!n.is_finite()||!(0.0..=1.0).contains(n)){return Err("shape_batch_anchor_fraction");}
        if (0..2).any(|a|self.lo[a]>self.hi[a]){return Err("shape_batch_anchor_infeasible");}
        Ok(std::array::from_fn(|a|match fraction[a]{
            0.=>self.lo[a],1.=>self.hi[a],t=>self.lo[a]+(self.hi[a]-self.lo[a])*t
        }))
    }
}

fn placement_interval(canvas:[f64;2],size:[f64;2],pivot:Option<[f64;2]>)->Result<AnchorInterval,&'static str> {
    if (0..2).any(|a|!size[a].is_finite()||size[a]<=0.||size[a]>canvas[a]) {
        return Err("shape_batch_anchor_size");
    }
    let local=if let Some(p)=pivot {
        if p.iter().any(|n|!n.is_finite()||!(0.0..=1.0).contains(n)){return Err("shape_batch_invalid_pivot");}
        std::array::from_fn(|a|p[a]*size[a])
    }else{[0.;2]};
    let rest=AnchorInterval{lo:local,hi:std::array::from_fn(|a|canvas[a]-(size[a]-local[a]))};
    if pivot.is_none(){return Ok(rest);}
    let reach=local[0].max(size[0]-local[0]).hypot(local[1].max(size[1]-local[1]));
    Ok(rest.intersect(AnchorInterval{lo:[reach;2],hi:std::array::from_fn(|a|canvas[a]-reach)}))
}

/// Does the existing full-sweep guard admit this size at a worst-case
/// corner pivot? All other in-box pivots have no greater radial reach.
pub(super) fn full_sweep_size_has_clearance(canvas:[f64;2],size:[f64;2])->bool {
    placement_interval(canvas,size,Some([0.,0.])).ok().is_some_and(|interval|
        (0..2).all(|a|interval.hi[a]-interval.lo[a]>=0.01))
}

fn pair(v:Value)->Result<[f64;2],&'static str>{
    serde_json::from_value(v).map_err(|_|"shape_batch_anchor_wire")
}

fn required_hub_sets(input:&reports::Input,count:usize)->Result<Option<Vec<Vec<usize>>>,&'static str>{
    let raw=&input.context["nativeBatchRequiredSharedHubSlots"];
    if raw.is_null(){return Ok(None);}
    if !feasible_placement(input){return Err("shape_batch_anchor_required_scope");}
    let sets=raw.as_array().filter(|xs|(1..=4).contains(&xs.len())).ok_or("shape_batch_anchor_required_scope")?;
    let mut used=BTreeSet::new();
    let mut groups=Vec::new();
    for set in sets {
        let slots=set.as_array().filter(|xs|(2..=8).contains(&xs.len())).ok_or("shape_batch_anchor_required_scope")?;
        let mut group=Vec::new();
        for slot in slots {
            let slot=slot.as_u64().and_then(|i|usize::try_from(i).ok()).filter(|i|*i<count)
                .ok_or("shape_batch_anchor_required_scope")?;
            if !used.insert(slot){return Err("shape_batch_anchor_required_scope");}
            group.push(slot);
        }
        groups.push(group);
    }
    Ok(Some(groups))
}

#[derive(Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct IndependentPosition { part_id:String, fraction:[f64;2] }

fn bind_required_hubs(report:&mut Value,sets:&[Vec<usize>],linked:&[usize])->Result<(),&'static str>{
    let obj=report.as_object_mut().ok_or("shape_batch_anchor_wire")?;
    let values=obj.remove("hubPositions").ok_or("shape_batch_anchor_group_position_missing")?;
    let values=values.as_array().filter(|xs|xs.len()==sets.len()).ok_or("shape_batch_anchor_group_position_count")?;
    let independent=obj.remove("independentPositions").ok_or("shape_batch_anchor_independent_position_missing")?;
    if !independent.as_array().is_some_and(|xs|xs.len()<=8){return Err("shape_batch_anchor_independent_position_wire");}
    let independent:Vec<IndependentPosition>=serde_json::from_value(independent)
        .map_err(|_|"shape_batch_anchor_independent_position_wire")?;
    let parts=obj.get_mut("parts").and_then(Value::as_array_mut).ok_or("shape_batch_anchor_wire")?;
    let mut assignments=std::collections::BTreeMap::new();
    for (g,(group,fraction)) in sets.iter().zip(values).enumerate() {
        let f=pair(fraction.clone())?;
        if f.iter().any(|n|!n.is_finite()||!(0.0..=1.0).contains(n)){return Err("shape_batch_anchor_fraction");}
        for &slot in group {
            let part=*linked.get(slot).ok_or("shape_batch_motion_slot_missing")?;
            if assignments.insert(part,(g,f)).is_some(){return Err("shape_batch_motion_part_duplicate");}
        }
    }
    let mut by_id=std::collections::BTreeMap::new();
    for (index,row) in parts.iter().enumerate() {
        let row=row.as_object().ok_or("shape_batch_anchor_wire")?;
        if row.contains_key("anchor"){return Err("shape_batch_anchor_exact_conflict");}
        if row.contains_key("hubGroup") || row.contains_key("anchorFraction"){return Err("shape_batch_anchor_group_echo");}
        let id=row.get("id").and_then(Value::as_str).ok_or("shape_batch_anchor_wire")?;
        by_id.insert(id,index);
    }
    let mut positions=std::collections::BTreeMap::new();
    for row in independent {
        let i=*by_id.get(row.part_id.as_str()).ok_or("shape_batch_anchor_independent_part_unknown")?;
        if assignments.contains_key(&i){return Err("shape_batch_anchor_independent_part_bound");}
        if positions.insert(i,row.fraction).is_some(){return Err("shape_batch_anchor_independent_part_duplicate");}
    }
    if positions.len()+assignments.len()!=parts.len(){return Err("shape_batch_anchor_independent_position_missing");}
    for (i,row) in parts.iter_mut().enumerate() {
        if let Some((g,f))=assignments.get(&i) {
            row["anchorFraction"]=json!(f);
            row["hubGroup"]=json!(g);
        }else{
            row["anchorFraction"]=json!(positions[&i]);
            row["hubGroup"]=json!(-1);
        }
    }
    Ok(())
}

fn lower_feasible_placement(report:&mut Value,canvas:[f64;2])->Result<(),&'static str>{
    let parts=report["parts"].as_array_mut().ok_or("shape_batch_anchor_wire")?;
    let mut entries=Vec::with_capacity(parts.len());
    let mut groups=std::collections::BTreeMap::<u64,([f64;2],AnchorInterval,usize)>::new();
    for part in parts.iter_mut(){
        let row=part.as_object_mut().ok_or("shape_batch_anchor_wire")?;
        if row.contains_key("anchor"){return Err("shape_batch_anchor_exact_conflict");}
        let fraction=pair(row.remove("anchorFraction").ok_or("shape_batch_anchor_wire")?)?;
        if fraction.iter().any(|n|!n.is_finite()||!(0.0..=1.0).contains(n)){return Err("shape_batch_anchor_fraction");}
        let g=row.remove("hubGroup").ok_or("shape_batch_anchor_wire")?;
        let g=if g.as_i64()==Some(-1){None}else{Some(g.as_u64().filter(|i|*i<8).ok_or("shape_batch_anchor_group")?)};
        let size=pair(row.get("size").ok_or("shape_batch_anchor_wire")?.clone())?;
        let pivot=match row.get("rotation"){
            Some(v) if v.is_object()=>Some(pair(v["localPivot"].clone())?),Some(v) if v.is_null()=>None,
            _=>return Err("shape_batch_anchor_wire")};
        let interval=placement_interval(canvas,size,pivot)?;
        if let Some(g)=g {
            if pivot.is_none(){return Err("shape_batch_anchor_group_static");}
            match groups.get_mut(&g){
                None=>{groups.insert(g,(fraction,interval,1));},
                Some((f,common,n))=>{
                    if *f!=fraction{return Err("shape_batch_anchor_group_conflict");}
                    *common=common.intersect(interval);
                    *n+=1;
                },
            }
        }
        entries.push((fraction,interval,g));
    }
    if groups.values().any(|(_,_,count)|*count<2){return Err("shape_batch_anchor_group_single");}
    for (part,(f,interval,g)) in parts.iter_mut().zip(entries){
        let use_interval=g.map(|g|groups[&g].1).unwrap_or(interval);
        part["anchor"]=json!(use_interval.anchor(f)?);
    }
    Ok(())
}

pub(super) fn resolved_intent(input:&reports::Input)->Option<Value>{
    let slots=motion_slots(input)?;
    required_hub_sets(input,slots.len()).ok().flatten()?;
    Some(json!({
        "target":"newScratchComposition",
        "existingLayerEditsAuthorized":false,
        "placement":"explicitlyDelegated",
        "appearance":"chooseWhereUnspecified",
        "reviewRequired":true
    }))
}

fn ordered_partition_schema(mut s:Value,sets:&[Vec<usize>],count:usize)->Value {
    let p=s["properties"].as_object_mut().unwrap();
    let mut row=p.remove("parts").unwrap()["items"].clone();
    let fields=row["properties"].as_object_mut().unwrap();
    let motion=fields.remove("rotation").unwrap()["oneOf"][1].clone();
    let mut fraction=fields.remove("anchor").unwrap();
    fraction["items"]=json!({"type":"number","minimum":0,"maximum":1});
    fields.insert("order".into(),json!({"type":"integer","minimum":0,"maximum":7}));
    row["required"]=json!(["id","shape","size","fill","order"]);
    let shared:BTreeSet<usize>=sets.iter().flatten().copied().collect();
    let other:Vec<usize>=(0..count).filter(|i|!shared.contains(i)).collect();
    let mut moving=row.clone();
    moving["required"].as_array_mut().unwrap().extend([json!("slot"),json!("motion")]);
    moving["properties"]["slot"]=json!({"enum":shared});
    moving["properties"]["motion"]=motion.clone();
    row["required"].as_array_mut().unwrap().push(json!("anchorFraction"));
    row["properties"]["anchorFraction"]=fraction.clone();
    if !other.is_empty() {
        row["properties"]["slot"]=json!({"enum":other});
        row["properties"]["motion"]=motion;
    }
    p.insert("groupedParts".into(),json!({"type":"array","maxItems":shared.len(),"items":moving}));
    p.insert("independentParts".into(),json!({"type":"array","maxItems":8-shared.len(),"items":row}));
    p.insert("hubPositions".into(),json!({"type":"array","maxItems":sets.len(),"items":fraction}));
    p.insert("reason".into(),json!({"enum":["none","missingEssentialSource","incompatibleRequirements","displayCopy","existingLayer","multipleDeliverables","unsupportedGeometry","unsupportedMotion"]}));
    s["required"]=json!(["disposition","reason","requirements","seconds","groupedParts","independentParts","hubPositions"]);
    s
}

// Lower only the authenticated shared mode into the previously validated
// placement/track representation. Retain the author's explicit painter order;
// never infer which row comes first from the two arrays or from a part ID.
fn lower_ordered_partition(report:&mut Value,sets:&[Vec<usize>],slot_count:usize)->Result<(),&'static str> {
    let obj=report.as_object_mut().ok_or("shape_batch_partition_wire")?;
    if ["parts","tracks","independentPositions"].iter().any(|k|obj.contains_key(*k)){
        return Err("shape_batch_partition_legacy_fields");
    }
    let groups=obj.remove("groupedParts").ok_or("shape_batch_partition_group_rows_missing")?;
    let groups=groups.as_array().ok_or("shape_batch_partition_wire")?;
    let own=obj.remove("independentParts").ok_or("shape_batch_partition_independent_rows_missing")?;
    let own=own.as_array().ok_or("shape_batch_partition_wire")?;
    if groups.len().saturating_add(own.len())>8{return Err("shape_batch_part_budget");}
    let shared:BTreeSet<usize>=sets.iter().flatten().copied().collect();
    if obj.get("disposition").and_then(Value::as_str)==Some("proposal") && groups.len()!=shared.len() {
        return Err("shape_batch_partition_group_count");
    }
    let mut all=std::collections::BTreeMap::new();
    let mut tracks=Vec::new();
    let mut positions=Vec::new();
    for (group,row) in groups.iter().map(|v|(true,v)).chain(own.iter().map(|v|(false,v))) {
        let mut row=row.as_object().ok_or("shape_batch_partition_wire")?.clone();
        let rank=row.remove("order").ok_or("shape_batch_partition_order_missing")?
            .as_u64().filter(|n|*n<8).ok_or("shape_batch_partition_order_range")?;
        if ["anchor","hubGroup","rotation"].iter().any(|key|row.contains_key(*key)){
            return Err("shape_batch_partition_row_extra");
        }
        let id=row.get("id").and_then(Value::as_str).ok_or("shape_batch_partition_wire")?.to_owned();
        let slot=row.remove("slot");
        let motion=row.remove("motion");
        if group && row.contains_key("anchorFraction"){return Err("shape_batch_partition_row_extra");}
        match (slot,motion){
            (Some(slot),Some(motion))=>{
                let i=slot.as_u64().and_then(|n|usize::try_from(n).ok())
                    .filter(|n|*n<slot_count).ok_or("shape_batch_motion_slot_unknown")?;
                if shared.contains(&i)!=group{return Err("shape_batch_partition_slot_class");}
                let mut m=motion.as_object().ok_or("shape_batch_partition_motion_wire")?.clone();
                if m.insert("slot".into(),slot).is_some() || m.insert("partId".into(),json!(id)).is_some(){
                    return Err("shape_batch_partition_row_extra");
                }
                tracks.push(Value::Object(m));
            }
            (None,None) if !group=>(),
            _=>return Err("shape_batch_partition_motion_wire"),
        }
        if !group {
            let fraction=row.remove("anchorFraction").ok_or("shape_batch_anchor_independent_position_missing")?;
            positions.push(json!({"partId":id,"fraction":fraction}));
        }
        if all.insert(rank,Value::Object(row)).is_some(){return Err("shape_batch_partition_order_duplicate");}
    }
    if !all.keys().copied().eq(0..all.len() as u64){return Err("shape_batch_partition_order_gap");}
    obj.insert("parts".into(),Value::Array(all.into_values().collect()));
    obj.insert("tracks".into(),Value::Array(tracks));
    obj.insert("independentPositions".into(),Value::Array(positions));
    Ok(())
}

pub(super) fn report_schema(input:&reports::Input) -> Value {
    let mut s=schema();
    if typed_outcomes() {
        s["required"].as_array_mut().unwrap().push(json!("reason"));
        s["properties"]["disposition"]=json!({"enum":["proposal","needsClarification","requiresCapability"]});
        s["properties"]["reason"]=json!({"enum":["none","ambiguous","displayCopy","existingLayer","multipleDeliverables","unsupportedGeometry","unsupportedMotion"]});
    }
    if let Some(slots)=motion_slots(input) {
        if let Ok(Some(hubs))=required_hub_sets(input,slots.len()){
            return ordered_partition_schema(s,&hubs,slots.len());
        }
        let part=&mut s["properties"]["parts"]["items"];
        let mut motion=part["properties"].as_object_mut().unwrap().remove("rotation").unwrap()["oneOf"][1].clone();
        part["required"].as_array_mut().unwrap().retain(|v|v!="rotation");
        if feasible_placement(input) {
            part["required"].as_array_mut().unwrap().retain(|v|v!="anchor");
            part["required"].as_array_mut().unwrap().extend([json!("anchorFraction"),json!("hubGroup")]);
            let p=part["properties"].as_object_mut().unwrap();
            let mut fraction=p.remove("anchor").unwrap();
            fraction["items"]=json!({"type":"number","minimum":0,"maximum":1});
            p.insert("anchorFraction".into(),fraction);
            p.insert("hubGroup".into(),json!({"enum":[-1,0,1,2,3,4,5,6,7]}));
        }
        for k in ["slot","partId"] {motion["required"].as_array_mut().unwrap().push(json!(k));}
        motion["properties"]["slot"]=json!({"enum":slots.iter().map(|v|v["id"].clone()).collect::<Vec<_>>()});
        motion["properties"]["partId"]=json!({"type":"string","minLength":1,"maxLength":32});
        s["required"].as_array_mut().unwrap().push(json!("tracks"));
        s["properties"]["tracks"]=json!({"type":"array","maxItems":slots.len(),"items":motion});
    }
    s
}

fn lower_motion_slots(report:&mut Value, count:usize) -> Result<Vec<usize>,&'static str> {
    let obj=report.as_object_mut().ok_or("shape_batch_outcome_wire")?;
    let tracks=obj.remove("tracks").ok_or("shape_batch_motion_links_missing")?;
    let tracks=tracks.as_array().ok_or("shape_batch_motion_links_wire")?;
    if obj.get("disposition").and_then(Value::as_str)!=Some("preview") && !tracks.is_empty() {
        return Err("shape_batch_outcome_wire");
    }
    if tracks.len()>count {return Err("shape_batch_motion_excess");}
    let parts=obj.get_mut("parts").and_then(Value::as_array_mut).ok_or("shape_batch_motion_links_wire")?;
    if parts.len()>8 {return Err("shape_batch_part_budget");}
    let mut indices=std::collections::BTreeMap::new();
    for (index, part) in parts.iter_mut().enumerate() {
        let p=part.as_object_mut().ok_or("shape_batch_motion_links_wire")?;
        let id=p.get("id").and_then(Value::as_str).ok_or("shape_batch_motion_links_wire")?.to_owned();
        if indices.insert(id,index).is_some(){return Err("shape_batch_duplicate_id");}
        if p.insert("rotation".into(),Value::Null).is_some(){return Err("shape_batch_motion_inline_forbidden");}
    }
    let mut seen_slots=BTreeSet::new();
    let mut linked=vec![usize::MAX;count];
    let mut seen_parts=BTreeSet::new();
    for track in tracks {
        let mut t=track.as_object().ok_or("shape_batch_motion_links_wire")?.clone();
        let slot=t.remove("slot").and_then(|v|v.as_u64()).filter(|slot|*slot<count as u64)
            .ok_or("shape_batch_motion_slot_unknown")?;
        if !seen_slots.insert(slot){return Err("shape_batch_motion_slot_duplicate");}
        let part=t.remove("partId").and_then(|id|id.as_str().and_then(|id|indices.get(id)).copied())
            .ok_or("shape_batch_motion_part_unknown")?;
        if !seen_parts.insert(part){return Err("shape_batch_motion_part_duplicate");}
        linked[slot as usize]=part;
        parts[part]["rotation"]=Value::Object(t);
    }
    if seen_slots.len()!=count {return Err("shape_batch_motion_slot_missing");}
    Ok(linked)
}

fn admit_typed_outcome(report:&mut Value,resolved:bool) -> Result<(),&'static str> {
    let obj=report.as_object_mut().ok_or("shape_batch_outcome_wire")?;
    let reason=obj.remove("reason").ok_or("shape_batch_outcome_wire")?;
    let empty=obj.get("parts").and_then(Value::as_array).is_some_and(Vec::is_empty);
    let disposition=obj.get_mut("disposition").ok_or("shape_batch_outcome_wire")?;
    match (disposition.as_str(),reason.as_str(),empty) {
        (Some("proposal"),Some("none"),false)=>{*disposition=json!("preview");Ok(())}
        (Some("needsClarification"),Some("ambiguous"),true) if !resolved=>Err("shape_batch_clarification_ambiguous"),
        (Some("needsClarification"),Some("missingEssentialSource"),true) if resolved=>Err("shape_batch_clarification_missing_source"),
        (Some("needsClarification"),Some("incompatibleRequirements"),true) if resolved=>Err("shape_batch_clarification_incompatible"),
        (Some("requiresCapability"),Some("displayCopy"),true)=>Err("shape_batch_capability_display_copy"),
        (Some("requiresCapability"),Some("existingLayer"),true)=>Err("shape_batch_capability_existing_layer"),
        (Some("requiresCapability"),Some("multipleDeliverables"),true)=>Err("shape_batch_capability_multiple_deliverables"),
        (Some("requiresCapability"),Some("unsupportedGeometry"),true)=>Err("shape_batch_capability_geometry"),
        (Some("requiresCapability"),Some("unsupportedMotion"),true)=>Err("shape_batch_capability_motion"),
        _=>Err("shape_batch_outcome_wire"),
    }
}

pub(super) fn schema()->Value {
    let vec2=json!({"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"}});
    let rotate=json!({"type":"object","additionalProperties":false,
        "required":["localPivot","firstFrame","lastFrame","fromDegrees","toDegrees"],
        "properties":{"localPivot":vec2,"firstFrame":{"type":"integer","minimum":0,"maximum":359},
            "lastFrame":{"type":"integer","minimum":1,"maximum":359},"fromDegrees":{"type":"number"},"toDegrees":{"type":"number"}}});
    json!({"type":"object","additionalProperties":false,
        "required":["disposition","requirements","seconds","parts"],
        "properties":{"disposition":{"enum":["preview","unsupported"]},"requirements":d::Requirements::schema(),
        "seconds":{"type":"integer","minimum":1,"maximum":12},
        "parts":{"type":"array","maxItems":8,"items":{"type":"object","additionalProperties":false,
            "required":["id","shape","anchor","size","fill","rotation"],
            "properties":{"id":{"type":"string","minLength":1,"maxLength":32},
                "shape":{"enum":["rectangle","ellipse"]},"anchor":vec2,"size":vec2,
                "fill":{"type":"string","minLength":7,"maxLength":7},"rotation":{"oneOf":[{"type":"null"},rotate]}}}}}})
}
#[derive(Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct Batch {disposition:Disposition,requirements:Value,seconds:u32,parts:Vec<Part>}
#[derive(Deserialize,PartialEq)]
#[serde(rename_all="camelCase")]
enum Disposition {Preview,Unsupported}
#[derive(Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct Part {
    id:String,shape:d::PrimitiveKind,anchor:[f64;2],size:[f64;2],fill:String,rotation:Option<Rotation>
}
#[derive(Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct Rotation {local_pivot:[f64;2],first_frame:i64,last_frame:i64,from_degrees:f64,to_degrees:f64}

pub(super) fn compile(input:&reports::Input,mut report:Value)->Result<d::Design,&'static str>{
    if !enabled(input){return Err("shape_batch_not_admitted");}
    if let Some(slots)=motion_slots(input) {
        let hubs=required_hub_sets(input,slots.len())?;
        if let Some(sets)=hubs.as_ref(){lower_ordered_partition(&mut report,sets,slots.len())?;}
        if hubs.is_none() && (report.get("hubPositions").is_some() || report.get("independentPositions").is_some()){return Err("shape_batch_anchor_required_scope");}
        // Declines cannot smuggle tracks or hub placements.
        if report["disposition"]!="proposal" && (!report["tracks"].as_array().is_some_and(Vec::is_empty)
            || hubs.is_some() && (!report["hubPositions"].as_array().is_some_and(Vec::is_empty)
                || !report["independentPositions"].as_array().is_some_and(Vec::is_empty))) {
            return Err("shape_batch_outcome_wire");
        }
        admit_typed_outcome(&mut report,hubs.is_some())?;
        let linked=lower_motion_slots(&mut report,slots.len())?;
        if let Some(sets)=hubs {bind_required_hubs(&mut report,&sets,&linked)?;}
        if feasible_placement(input) {
            lower_feasible_placement(&mut report,[input.context["canvas"]["width"].as_f64().unwrap(),
                input.context["canvas"]["height"].as_f64().unwrap()])?;
        }
    } else if typed_outcomes() {admit_typed_outcome(&mut report,false)?;}
    let b:Batch=serde_json::from_value(report).map_err(|_|"shape_batch_wire")?;
    if b.disposition==Disposition::Unsupported {return Err("shape_batch_provider_declined");}
    let requirements=d::Requirements::parse_source(b.requirements,&input.brief).map_err(|_|"shape_batch_source_requirements")?;
    if !requirements.copy_lines.is_empty(){return Err("shape_batch_text_required");}
    if requirements.option_count!=1 || requirements.distinct_options{return Err("shape_batch_option_count");}
    if requirements.stacked_lines{return Err("shape_batch_text_layout_required");}
    if !requirements.animation_required{return Err("shape_batch_animation_not_declared");}
    if b.parts.is_empty(){return Err("shape_batch_empty");}
    if b.parts.len()>8 {return Err("shape_batch_part_budget");}
    if !(1..=12).contains(&b.seconds){return Err("shape_batch_duration_budget");}
    let (ids,_)=d::scoped_rotation_evidence(&input.context,&input.brief).ok_or("shape_batch_not_admitted")?;
    match b.parts.iter().filter(|l|l.rotation.is_some()).count().cmp(&ids.len()) {
        std::cmp::Ordering::Less=>return Err("shape_batch_motion_short"),
        std::cmp::Ordering::Greater=>return Err("shape_batch_motion_excess"),
        _=>(),
    }
    let canvas:[u32;2]=[
        input.context["canvas"]["width"].as_u64().unwrap() as u32,
        input.context["canvas"]["height"].as_u64().unwrap() as u32,
    ];
    let mut seen=BTreeSet::new();
    let mut layers=Vec::new();
    for p in b.parts {
        if !seen.insert(p.id.clone()){return Err("shape_batch_duplicate_id");}
        if p.fill.len()!=7 || !p.fill.starts_with('#') || !p.fill.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit) {
            return Err("shape_batch_invalid_fill");
        }
        let mut position=p.anchor;
        let rotation=if let Some(r)=p.rotation {
            if r.from_degrees==r.to_degrees{return Err("shape_batch_motion_static");}
            if !r.local_pivot.into_iter().all(|v|v.is_finite() && (0.0..=1.0).contains(&v)){
                return Err("shape_batch_invalid_pivot");
            }
            // Layer plan position is its top-left; native compile reconstructs the
            // canvas anchor from the exact same local fraction and dimensions.
            let pivot=[r.local_pivot[0]*p.size[0],r.local_pivot[1]*p.size[1]];
            for i in 0..2{position[i]-=pivot[i];}
            Some(d::FrameRotation{pivot,first_frame:r.first_frame,last_frame:r.last_frame,
                from_degrees:r.from_degrees,to_degrees:r.to_degrees})
        } else {None};
        layers.push(d::Layer::Primitive{id:p.id,position,size:p.size,color:p.fill,geometry:p.shape,stroke:None,rotation});
    }
    let plan=d::Design{version:1,message:"Review the editable shape batch before applying.".into(),requirements:Some(requirements),
        options:vec![d::OptionPlan{id:OPTION_ID.into(),label:"Editable shape animation".into(),size:canvas,seconds:b.seconds,
            flow:None,layers}],changed_options:vec![],copy_edits:vec![]};
    plan.validate_classified().map_err(|(gate,_)|gate)?;
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{creative, document::Time, session::{Command,Session}};
    #[test]
    fn delegated_placement_randomized_rest_sweep_and_group_invariants() {
        let mut state=0x49b187aeu32;
        let mut next=||{state=state.wrapping_mul(1664525).wrapping_add(1013904223);f64::from(state)/f64::from(u32::MAX)};
        let mut checks=0;
        for _ in 0..512 {
            let canvas=[64.+next()*4032.,64.+next()*4032.];
            let short=canvas[0].min(canvas[1]);
            let a=[1.+next()*short*0.2,1.+next()*short*0.2];
            let b=[1.+next()*short*0.2,1.+next()*short*0.2];
            let pa=[next(),next()];let pb=[next(),next()];
            let f=[next(),next()];
            let static_anchor=placement_interval(canvas,a,None).unwrap().anchor(f).unwrap();
            assert!((0..2).all(|i|static_anchor[i]>=0.&&static_anchor[i]+a[i]<=canvas[i]+1e-9));
            let common=placement_interval(canvas,a,Some(pa)).unwrap().intersect(placement_interval(canvas,b,Some(pb)).unwrap());
            for fraction in [[0.,0.],[1.,1.],f] {
                let hub=common.anchor(fraction).unwrap();
                for (size,p) in [(a,pa),(b,pb)] {
                    let local=[size[0]*p[0],size[1]*p[1]];
                    let reach=local[0].max(size[0]-local[0]).hypot(local[1].max(size[1]-local[1]));
                    for ax in 0..2 {
                        assert!(hub[ax]-local[ax]>=-1e-9&&hub[ax]-local[ax]+size[ax]<=canvas[ax]+1e-9);
                        assert!(hub[ax]-reach>=-1e-9&&hub[ax]+reach<=canvas[ax]+1e-9);
                    }
                    checks+=1;
                }
            }
        }
        assert_eq!(checks,3072);
        assert_eq!(placement_interval([128.,64.],[100.,20.],Some([0.,1.])).unwrap().anchor([0.5,0.5]),Err("shape_batch_anchor_infeasible"));
    }
    fn input()->reports::Input {
        reports::Input{format:"aetherflow.brief-input".into(),version:1,role:"Motion artist".into(),
            instructions:"Native review only".into(),
            brief:"Create a rotating panel in a separate design. Turn the pointer clockwise from frame 0 to frame 30.".into(),
            context:json!({"nativeGroundedNewDesign":true,"nativeScopedRotations":[1],
                "canvas":{"width":480,"height":400}})}
    }
    fn batch()->Value {
        let mut v=json!({"disposition":"preview","seconds":2,"requirements":{"optionCount":1,"countEvidence":null,
            "copyLines":[],"distinctOptions":false,"stackedLines":false,"animationRequired":true},"parts":[
            {"id":"plate","shape":"rectangle","anchor":[0,0],"size":[480,400],"fill":"#263346","rotation":null},
            {"id":"pointer","shape":"rectangle","anchor":[240,200],"size":[10,60],"fill":"#CD5F32","rotation":{
              "localPivot":[0.5,1],"firstFrame":0,"lastFrame":30,"fromDegrees":0,"toDegrees":180}}]});
        if typed_outcomes() {v["reason"]=json!("none");v["disposition"]=json!("proposal");}
        v
    }
    #[test]
    fn native_shape_batch_hard_guards_and_one_prepared_journal_undo() {
        let input=input();
        if !enabled(&input){return;}
        let mut draft=batch();draft["parts"][1]["id"]=json!("plate");
        assert_eq!(compile(&input,draft).unwrap_err(),"shape_batch_duplicate_id");
        let mut draft=batch();draft["parts"][1]["deleteExisting"]=json!("anything");
        assert_eq!(compile(&input,draft).unwrap_err(),"shape_batch_wire");
        let mut draft=batch();draft["parts"][1]["rotation"]["localPivot"]=json!([0.5,1.4]);
        assert_eq!(compile(&input,draft).unwrap_err(),"shape_batch_invalid_pivot");
        let mut draft=batch();draft["parts"][1]["anchor"]=json!([5,64]);
        assert_eq!(compile(&input,draft).unwrap_err(),"shape_batch_native_sweep_clearance");
        let mut draft=batch();draft["parts"][1]["rotation"]["lastFrame"]=json!(60);
        assert_eq!(compile(&input,draft).unwrap_err(),"shape_batch_native_frame_duration");
        let mut draft=batch();draft["parts"][1]["fill"]=json!("#CD5F3200");
        assert_eq!(compile(&input,draft).unwrap_err(),"shape_batch_invalid_fill");
        let mut draft=batch();draft["requirements"]["copyLines"]=json!(["rotating panel"]);
        assert_eq!(compile(&input,draft).unwrap_err(),"shape_batch_text_required");
        let mut undersized=input.clone();undersized.context["canvas"]["width"]=json!(63);
        assert_eq!(compile(&undersized,batch()).unwrap_err(),"shape_batch_native_option_envelope");
        let mut ungrounded=input.clone();ungrounded.context["nativeGroundedNewDesign"]=json!(false);
        assert_eq!(compile(&ungrounded,batch()).unwrap_err(),"shape_batch_not_admitted");

        // Controlled explicit acceptance of prepared commands in a throwaway
        // journal, not a preview receipt and never a live Apply.
        let plan=compile(&input,batch()).unwrap();
        let option=&plan.options[0]; let id=option.composition_id("shape-batch-undo");
        let mut target=Session::new(crate::editor::blank()).unwrap();
        let before=target.snapshot().document;
        let make=Command::CreateComposition{id:id.clone(),name:option.label.clone(),width:480,height:400,
            fps:Time::new(30,1).unwrap(),duration:Time::new(2,1).unwrap()};
        let mut scratch=Session::new(before.clone()).unwrap();
        scratch.apply(scratch.revision(),std::slice::from_ref(&make)).unwrap();
        let root=std::env::temp_dir().canonicalize().unwrap();
        let resources=creative::Resources::new(&root,Default::default()).unwrap();
        let mut edits=vec![make];
        edits.extend(creative::commands(scratch.document(),&id,creative::Operation::Batch{
            operations:option.operations("shape-batch-undo",&Default::default()).unwrap()
        },&resources).unwrap());
        target.apply(target.revision(),&edits).unwrap();
        assert_eq!(target.history().actions.len(),1);
        let made=target.snapshot().document;
        assert!(made.compositions.iter().any(|c|c.id==id));
        target.undo(target.revision()).unwrap();
        assert_eq!(target.snapshot().document,before);
        target.redo(target.revision()).unwrap();
        assert_eq!(target.snapshot().document,made);
    }
}
