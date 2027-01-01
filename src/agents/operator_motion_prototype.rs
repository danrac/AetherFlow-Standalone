//! Offline experiment only: an explicit operator confirms semantic facts.
//! Source excerpts bind the confirmation to this brief; this is not NLP.
use super::native_shape_batch as native;
use super::reports;
use serde_json::{json, Value};
use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Fact<'a> {
    pub role: &'a str,
    pub exact_role_source: &'a str,
    pub exact_motion_source: &'a str,
    pub frames: [u32; 2],
    pub degrees: [i32; 2],
    pub clockwise: bool,
}

pub(super) struct Confirmed<'a> {
    pub origin: &'a str,
    pub exact_time_source: &'a str,
    pub exact_hub_source: Option<&'a str>,
    pub tracks: &'a [Fact<'a>],
    pub shared: &'a [usize],
    commission: bool,
}

// Privately commissioned transcription of the single disclosed synthetic brief.
// Secure Studio ticket admission supplies authority; this also binds its bytes.
const SYNTHETIC_DIGEST: &str = "0e7312f042f30b2dcdeb59082e42b36accec6c554e9ea1e970121850d69681bb";
const CLOCK_TRACKS: [Fact<'static>;2]=[
    Fact{role:"hour hand",exact_role_source:"hour hand",exact_motion_source:"hour hand clockwise half a turn",frames:[0,30],degrees:[0,180],clockwise:true},
    Fact{role:"minute hand",exact_role_source:"minute hand",exact_motion_source:"minute hand clockwise six full turns",frames:[0,30],degrees:[0,2160],clockwise:true},
];
pub(super) fn commissioned(input:&reports::Input)->Result<Confirmed<'_>, &'static str>{
    if option_env!("AFS_PRIVATE_OPERATOR_MOTION_COMMISSION")!=Some("1")
        || crate::creative_knowledge::content_sha256(input.brief.as_bytes())!=SYNTHETIC_DIGEST {
        return Err("operator_motion_commission");
    }
    let spec=Confirmed{origin:&input.brief,exact_time_source:"from frame 0 to frame 30",
        exact_hub_source:Some("about the same fixed hub"),tracks:&CLOCK_TRACKS,shared:&[0,1],commission:true};
    #[cfg(test)]
    if std::env::var("AF_TEST_OPERATOR_CASE").as_deref()==Ok("advisory") {
        assert_eq!(check(input,&spec,false),Err("operator_motion_role"),
            "reproduce the prior private setter's rejection of a valid advisory citation");
    }
    check(input,&spec,true)?;
    Ok(spec)
}

fn unique(brief: &str, source: &str) -> bool {
    !source.trim().is_empty() && brief.match_indices(source).count() == 1
}

fn check(input: &reports::Input, c: &Confirmed<'_>, operator_source:bool) -> Result<(), &'static str> {
    if c.origin != input.brief || !unique(&input.brief, c.exact_time_source) {
        return Err("operator_motion_source");
    }
    let count = native::motion_slots(input).map_or(0, |s| s.len());
    if !native::enabled(input) || !native::feasible_placement(input)
        || !(1..=2).contains(&count) || c.tracks.len() != count {
        return Err("operator_motion_unsupported");
    }
    if c.shared.is_empty() {
        if c.exact_hub_source.is_some() || !input.context["nativeBatchRequiredSharedHubSlots"].is_null() {
            return Err("operator_motion_group");
        }
    } else if c.shared != [0, 1] || count != 2
        || input.context["nativeBatchRequiredSharedHubSlots"] != json!([[0, 1]])
        || !c.exact_hub_source.is_some_and(|s| unique(&input.brief, s)) {
        return Err("operator_motion_group");
    }
    let (source_ids, clauses)=super::design_plan::scoped_rotation_evidence(&input.context,&input.brief).ok_or("operator_motion_source")?;
    let mut roles = BTreeSet::new();
    let mut evidence = BTreeSet::new();
    for (slot,f) in c.tracks.iter().enumerate() {
        if f.role.is_empty() || f.role.len() > 64 || !roles.insert(f.role)
            || !unique(&input.brief, f.exact_role_source)
            || !unique(&input.brief, f.exact_motion_source)
            || if operator_source {
                clauses.iter().filter(|clause|clause.contains(f.exact_motion_source)).count()!=1
            } else { !clauses[source_ids[slot]].contains(f.exact_motion_source) }
            || !f.exact_motion_source.contains(f.exact_role_source)
            || !evidence.insert(f.exact_motion_source) {
            return Err("operator_motion_role");
        }
        let delta = i64::from(f.degrees[1]) - i64::from(f.degrees[0]);
        if f.frames[0] >= f.frames[1] || f.frames[1] >= 360 || delta == 0
            || (delta > 0) != f.clockwise || f.degrees.iter().any(|&n| i64::from(n).abs() > 2160) {
            return Err("operator_motion_incompatible");
        }
    }
    Ok(())
}

fn exact_compiled_commission(input:&reports::Input,c:&Confirmed<'_>)->bool{
    option_env!("AFS_PRIVATE_OPERATOR_MOTION_COMMISSION")==Some("1")
        && c.commission && c.tracks==CLOCK_TRACKS.as_slice()
        && crate::creative_knowledge::content_sha256(input.brief.as_bytes())==SYNTHETIC_DIGEST
}
const FIXED_ROLES:[&str;2]=["role0","role1"];
const ARTWORK_SIZES:[(&str,f64);12]=[
    ("hairline",0.015),("thin",0.02),("trim",0.035),("narrow",0.045),
    ("small",0.08),("compact",0.14),("medium",0.22),("broad",0.35),
    ("large",0.55),("wide",0.72),("full-short-edge",1.),("span-axis",1.),
];
fn artwork_size_tokens()->Value {json!(ARTWORK_SIZES.map(|(id,_)|id))}
fn feasible_mover_size_tokens(canvas:&Value)->Result<Vec<&'static str>,&'static str>{
    let sides=[canvas["width"].as_u64().filter(|v|*v>0).ok_or("operator_motion_wire")? as f64,
               canvas["height"].as_u64().filter(|v|*v>0).ok_or("operator_motion_wire")? as f64];
    let short=sides[0].min(sides[1]);
    let choices:Vec<_>=ARTWORK_SIZES.iter().filter_map(|&(id,ratio)|{
        // Restrict the domain, not the result: any Cartesian pair in the
        // resulting menu fits the unchanged conservative full-circle check.
        let px=short*ratio;
        (id!="span-axis" && px>=3. && native::full_sweep_size_has_clearance(sides,[px,px])).then_some(id)
    }).collect();
    if choices.len()<2{return Err("operator_motion_feasible_sizes_unavailable");}
    Ok(choices)
}

fn lower_artwork_size(size:&mut Value,canvas:&Value)->Result<(),&'static str>{
    let w=canvas["width"].as_u64().filter(|v|*v>0).ok_or("operator_motion_wire")? as f64;
    let h=canvas["height"].as_u64().filter(|v|*v>0).ok_or("operator_motion_wire")? as f64;
    let pair=size.as_array().filter(|v|v.len()==2).ok_or("operator_motion_size_choice")?;
    let px=|v:&Value,span:f64| {
        let label=v.as_str().ok_or("operator_motion_size_choice")?;
        let (_,scale)=ARTWORK_SIZES.iter().find(|(s,_)|*s==label).ok_or("operator_motion_size_choice")?;
        Ok::<_,&'static str>(if label=="span-axis"{span}else{w.min(h)*scale})
    };
    *size=json!([px(&pair[0],w)?,px(&pair[1],h)?]);
    Ok(())
}

fn fixed_role_schema(s:&mut Value, canvas:&Value)->Result<(),&'static str>{
    let fields=s["properties"].as_object_mut().ok_or("operator_motion_wire")?;
    let group=fields.remove("groupedParts").ok_or("operator_motion_wire")?;
    let mut own=fields.remove("independentParts").ok_or("operator_motion_wire")?;
    let static_fields=own["items"]["properties"].as_object_mut().ok_or("operator_motion_wire")?;
    for k in ["order","slot","motion"] {static_fields.remove(k);}
    own["items"]["required"]=json!(["id","shape","size","fill","anchorFraction"]);
    let limit=canvas["width"].as_u64().zip(canvas["height"].as_u64())
        .map(|(w,h)|w.max(h)).filter(|n|*n>0).ok_or("operator_motion_wire")?;
    // Use a homogeneous pair to keep the admitted flat grammar. Native
    // placement still enforces each canvas axis independently.
    let size=if option_env!("AFS_PRIVATE_OPERATOR_ARTWORK_ASSETS")==Some("1") {
        json!({"type":"array","minItems":2,"maxItems":2,"items":{"enum":artwork_size_tokens()}})
    }else{json!({"type":"array","minItems":2,"maxItems":2,
        "items":{"type":"number","minimum":1,"maximum":limit}})};
    let fill=json!({"type":"string","minLength":7,"maxLength":7,"pattern":"^#[0-9A-Fa-f]{6}$"});
    own["items"]["properties"]["id"]["pattern"]=json!("^[A-Za-z0-9_-]{1,32}$");
    own["items"]["properties"]["size"]=size.clone();
    own["items"]["properties"]["fill"]=fill.clone();
    fields.insert("stationary".into(),own);
    let g=&group["items"]["properties"];
    // Keep the grammar flat. Required role objects are empty only on a
    // non-proposal; native validation requires all four fields on a proposal.
    let mover_size=if option_env!("AFS_PRIVATE_ARTWORK_SWEEP_MENU")==Some("1")
        && option_env!("AFS_PRIVATE_OPERATOR_ARTWORK_ASSETS")==Some("1") {
        json!({"type":"array","minItems":2,"maxItems":2,"items":{"enum":feasible_mover_size_tokens(canvas)?}})
    }else{size};
    let row=json!({"type":"object","additionalProperties":false,"properties":{
        "shape":g["shape"],"size":mover_size,"fill":fill,
        "localPivot":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number","minimum":0,"maximum":1}}
    }});
    for name in FIXED_ROLES {fields.insert(name.into(),row.clone());}
    if option_env!("AFS_PRIVATE_OPERATOR_ARTWORK_ASSETS")==Some("1") {
        fields.remove("requirements").ok_or("operator_motion_wire")?;
        s["required"]=json!(["disposition","reason","seconds","stationary","role0","role1","hubPositions"]);
    } else {
        s["required"]=json!(["disposition","reason","requirements","seconds","stationary","role0","role1","hubPositions"]);
    }
    Ok(())
}
fn lower_fixed_roles(report:&mut Value,canvas:&Value)->Result<(),&'static str>{
    let obj=report.as_object_mut().ok_or("operator_motion_wire")?;
    if ["groupedParts","independentParts"].iter().any(|key|obj.contains_key(*key)){
        return Err("operator_motion_fixed_extra");
    }
    let proposal=obj.get("disposition").and_then(Value::as_str)==Some("proposal");
    let mut stationary=obj.remove("stationary").and_then(|v|v.as_array().cloned())
        .filter(|v|v.len()<=6).ok_or("operator_motion_stationary")?;
    if option_env!("AFS_PRIVATE_COMMISSION_MARK_WITNESS")==Some("1") && proposal && stationary.iter().filter(|r| super::static_motif_witness::mark_id(&r["id"])).count()!=4 {
        return Err("operator_motion_marker_count");
    }
    for (i,row) in stationary.iter_mut().enumerate(){
        let m=row.as_object_mut().ok_or("operator_motion_stationary")?;
        if m.len()!=5 || !["id","shape","size","fill","anchorFraction"].iter().all(|k|m.contains_key(*k)) {
            return Err("operator_motion_stationary");
        }
        if option_env!("AFS_PRIVATE_OPERATOR_ARTWORK_ASSETS")==Some("1") {
            lower_artwork_size(m.get_mut("size").ok_or("operator_motion_stationary")?,canvas)?;
        }
        m.insert("order".into(),json!(i));
    }
    let mut moving=Vec::new();
    for (slot,key) in FIXED_ROLES.into_iter().enumerate() {
        let mut row=obj.remove(key).ok_or("operator_motion_fixed_missing")?;
        let m=row.as_object_mut().ok_or("operator_motion_fixed_shape")?;
        if !proposal {
            if !m.is_empty(){return Err("operator_motion_fixed_decline");}
            continue;
        }
        if m.len()!=4 || !["shape","size","fill","localPivot"].iter().all(|k|m.contains_key(*k)) {
            return Err("operator_motion_fixed_shape");
        }
        if option_env!("AFS_PRIVATE_OPERATOR_ARTWORK_ASSETS")==Some("1") {
            let size=m.get_mut("size").ok_or("operator_motion_fixed_shape")?;
            if option_env!("AFS_PRIVATE_ARTWORK_SWEEP_MENU")==Some("1") {
                let allowed=feasible_mover_size_tokens(canvas)?;
                if !size.as_array().is_some_and(|pair|pair.len()==2 &&
                    pair.iter().all(|v|v.as_str().is_some_and(|id|allowed.contains(&id)))) {
                    return Err("operator_motion_size_outside_sweep_menu");
                }
            }
            lower_artwork_size(size,canvas)?;
        }
        moving.push(json!({"id":format!("moving-role-{slot}"),"slot":slot,"order":stationary.len()+slot,
            "shape":m["shape"],"size":m["size"],"fill":m["fill"],"motion":{"localPivot":m["localPivot"]}}));
    }
    obj.insert("groupedParts".into(),json!(moving));
    obj.insert("independentParts".into(),json!(stationary));
    Ok(())
}

pub(super) fn request(input: &reports::Input, c: &Confirmed<'_>) -> Result<(Value, Value), &'static str> {
    check(input, c, exact_compiled_commission(input,c))?;
    let mut schema = native::report_schema(input);
    let list: &[&str] = if c.shared.is_empty() { &["tracks"] } else { &["groupedParts"] };
    for key in list {
        let p = &mut schema["properties"][*key]["items"];
        let m = if c.shared.is_empty() { p } else { &mut p["properties"]["motion"] };
        let fields = m["properties"].as_object_mut().ok_or("operator_motion_wire")?;
        for k in ["firstFrame", "lastFrame", "fromDegrees", "toDegrees"] { fields.remove(k); }
        m["required"].as_array_mut().ok_or("operator_motion_wire")?
            .retain(|v| !matches!(v.as_str(), Some("firstFrame"|"lastFrame"|"fromDegrees"|"toDegrees")));
    }
    if exact_compiled_commission(input,c){fixed_role_schema(&mut schema,&input.context["canvas"])?;}
    let roles = c.tracks.iter().enumerate().map(|(i,f)| json!({
        "slot":i,"role":f.role,"frames":f.frames,"unwrappedDegrees":f.degrees
    })).collect::<Vec<_>>();
    Ok((schema, json!({"editorConfirmedMotion":roles,"sharedSlots":c.shared,
        "note":"Choose editable art, painter order and part-local pivots only. Editor supplies keys. Do not echo keys."})))
}

pub(super) fn compile(input: &reports::Input, c: &Confirmed<'_>, mut report: Value)
    -> Result<super::design_plan::Design, &'static str> {
    check(input, c, exact_compiled_commission(input,c))?;
    let shared = !c.shared.is_empty();
    if exact_compiled_commission(input,c){
        if option_env!("AFS_PRIVATE_OPERATOR_ARTWORK_ASSETS")==Some("1") {
            // This branch is tied to the exact operator-confirmed synthetic brief:
            // one new design, no requested display copy or alternatives, and
            // two verified motion tracks. No model echo can change these facts.
            let report=report.as_object_mut().ok_or("operator_motion_wire")?;
            if report.contains_key("requirements"){return Err("operator_motion_requirements_echo");}
            report.insert("requirements".into(),json!({
                "optionCount":1,"countEvidence":null,"copyLines":[],
                "distinctOptions":false,"stackedLines":false,"animationRequired":true
            }));
        }
        lower_fixed_roles(&mut report,&input.context["canvas"])?;
    }
    let rows = report[if shared { "groupedParts" } else { "tracks" }]
        .as_array_mut().ok_or("operator_motion_wire")?;
    if rows.len() > c.tracks.len() { return Err("operator_motion_slot"); }
    for row in rows {
        let f = row["slot"].as_u64().and_then(|v| usize::try_from(v).ok())
            .and_then(|v| c.tracks.get(v)).ok_or("operator_motion_slot")?;
        let keys = if shared { &mut row["motion"] } else { row };
        let fields = keys.as_object_mut().ok_or("operator_motion_wire")?;
        for (key, val) in [
            ("firstFrame",json!(f.frames[0])),("lastFrame",json!(f.frames[1])),
            ("fromDegrees",json!(f.degrees[0])),("toDegrees",json!(f.degrees[1]))
        ] {
            if fields.insert(key.into(), val).is_some() { return Err("operator_motion_echo"); }
        }
    }
    native::compile(input, report)
}

#[test]
fn locks_clock_and_independent_holdout_without_model_choosing_keys() {
    use super::design_plan::Layer;
    for shared in [true,false] {
        let brief = if shared {
            "Design a clock on a wall from scratch. Keep the wall and round face still. Start both hands pointing at 12 and animate from frame 0 to frame 30. Rotate the hour hand clockwise half a turn, and the minute hand clockwise six full turns. Give the hands separate editable rotation tracks about the same fixed hub. Add four restrained, contrasting dial marks."
        } else {
            "Invent an exhibit with two separately mounted pointers. Animate from frame 4 to frame 36. Spin the amber vane counterclockwise two turns and the cyan vane clockwise a quarter turn."
        };
        let mut input=reports::Input{format:"aetherflow.brief-input".into(),version:1,role:"Artist".into(),instructions:"Review only".into(),brief:brief.into(),
            context:json!({"nativeGroundedNewDesign":true,"nativeScopedRotations":[1,1],"nativeBatchPlacementAuthority":"allDelegated","canvas":{"width":480,"height":400}})};
        if shared {input.context["nativeBatchRequiredSharedHubSlots"]=json!([[0,1]]);}
        let frames=if shared {[0,30]} else {[4,36]};
        let facts=if shared {
            [Fact{role:"hour hand",exact_role_source:"hour hand",exact_motion_source:"hour hand clockwise half a turn",frames,degrees:[0,180],clockwise:true},
             Fact{role:"minute hand",exact_role_source:"minute hand",exact_motion_source:"minute hand clockwise six full turns",frames,degrees:[0,2160],clockwise:true}]
        } else {
            [Fact{role:"amber vane",exact_role_source:"amber vane",exact_motion_source:"amber vane counterclockwise two turns",frames,degrees:[0,-720],clockwise:false},
             Fact{role:"cyan vane",exact_role_source:"cyan vane",exact_motion_source:"cyan vane clockwise a quarter turn",frames,degrees:[0,90],clockwise:true}]
        };
        let clauses=super::intent::evidence::source_clauses(brief).unwrap();
        input.context["nativeScopedRotations"]=json!(facts.iter().map(|f| clauses.iter().position(|clause|clause.contains(f.exact_motion_source)).unwrap()).collect::<Vec<_>>());
        let mut sign=Confirmed{origin:brief,exact_time_source:if shared {"from frame 0 to frame 30"}else{"from frame 4 to frame 36"},
            exact_hub_source:shared.then_some("about the same fixed hub"),tracks:&facts,shared:if shared {&[0,1]}else{&[]},commission:false};
        let (wire, projected)=request(&input,&sign).unwrap();
        assert_eq!(projected["editorConfirmedMotion"][1]["unwrappedDegrees"],json!(facts[1].degrees));
        let new=wire.to_string(); let old=native::report_schema(&input).to_string();
        assert!(!new.contains("fromDegrees") && !new.contains("lastFrame") && new.len()<old.len());
        let req=json!({"optionCount":1,"countEvidence":null,"copyLines":[],"distinctOptions":false,"stackedLines":false,"animationRequired":true});
        let report=if shared {
            json!({"disposition":"proposal","reason":"none","requirements":req,"seconds":2,"hubPositions":[[0.5,0.5]],"independentParts":[
                {"id":"wall","order":0,"anchorFraction":[0.5,0.5],"shape":"rectangle","size":[480,400],"fill":"#253346"},
                {"id":"face","order":1,"anchorFraction":[0.5,0.5],"shape":"ellipse","size":[220,220],"fill":"#DFC39A"}],
                "groupedParts":[{"id":"second","slot":1,"order":3,"shape":"rectangle","size":[9,80],"fill":"#2F598D","motion":{"localPivot":[0.5,1]}},
                    {"id":"first","slot":0,"order":2,"shape":"rectangle","size":[18,56],"fill":"#421910","motion":{"localPivot":[0.5,1]}}]})
        } else {
            json!({"disposition":"proposal","reason":"none","requirements":req,"seconds":2,
                "parts":[{"id":"wall","anchorFraction":[0.5,0.5],"hubGroup":-1,"shape":"rectangle","size":[480,400],"fill":"#253346"},
                    {"id":"first","anchorFraction":[0.22,0.5],"hubGroup":-1,"shape":"rectangle","size":[14,65],"fill":"#B07912"},
                    {"id":"second","anchorFraction":[0.78,0.5],"hubGroup":-1,"shape":"rectangle","size":[8,48],"fill":"#29BBBB"}],
                "tracks":[{"slot":1,"partId":"second","localPivot":[0.5,1]},
                          {"slot":0,"partId":"first","localPivot":[0.5,1]}]})
        };
        let p=compile(&input,&sign,report.clone()).unwrap();
        let layers=&p.options[0].layers;
        let mut pivots=Vec::new();
        for (id,fact) in ["first","second"].into_iter().zip(facts) {
            let Layer::Primitive{position,rotation:Some(r),..}=layers.iter().find(|l|l.id()==id).unwrap() else {panic!("missing mover")};
            assert_eq!([r.first_frame,r.last_frame],frames.map(i64::from));
            assert_eq!([r.from_degrees,r.to_degrees],fact.degrees.map(f64::from));
            pivots.push([position[0]+r.pivot[0],position[1]+r.pivot[1]]);
        }
        assert_eq!(pivots[0]==pivots[1],shared);
        assert!(layers.iter().any(|l|l.id()=="wall" && matches!(l,Layer::Primitive{rotation:None,..})));
        use crate::session::Session;
        let mut session=Session::new(crate::editor::blank()).unwrap();
        let before=session.snapshot().document;
        let mut host=crate::capabilities::live::Host::default();
        let mut proposals=super::design_proposals::Proposals::default();
        let root=std::env::temp_dir().canonicalize().unwrap();
        proposals.begin(&mut host,&session,&p,"operator-motion",&root,&Default::default()).unwrap();
        proposals.enable_vector_render_feedback_trial();
        let native=(0..100).find_map(|f|{
            host.set_view(&session,f,vec![],None);
            host.poll_mut(&mut session);
            let r=proposals.take_native_preview_request_for_test();
            if r.is_none(){proposals.poll(&mut host,&session);}
            r
        }).expect("native scratch");
        let scratch=native.scratch_composition_for_test();
        let audit=super::vector_render_feedback::examine(&p.options[0],scratch,|f,omit|
            native.cpu_preview_sample_for_test(f,omit).ok());
        assert_eq!(audit.code,super::vector_render_feedback::ReviewCode::Visible);
        let sample=|f|native.cpu_preview_sample_for_test(f,None).unwrap().pixels;
        assert!(sample(frames[0] as i64)!=sample(7));
        assert!(sample(7)!=sample(frames[1] as i64));
        assert_eq!(session.snapshot().document,before);
        println!("shared={shared} schema_bytes={}->{} facts_bytes={}",old.len(),new.len(),projected.to_string().len());
        let mut echo=report.clone();
        if shared {echo["groupedParts"][0]["motion"]["toDegrees"]=json!(2160);}
        else {echo["tracks"][0]["toDegrees"]=json!(90);}
        assert_eq!(compile(&input,&sign,echo).unwrap_err(),"operator_motion_echo");
        let mut wrong=report.clone();
        if shared {wrong["groupedParts"][0]["slot"]=json!(0);}
        else {wrong["tracks"][0]["slot"]=json!(0);}
        assert_eq!(compile(&input,&sign,wrong).unwrap_err(),"shape_batch_motion_slot_duplicate");
        let mut missing=report.clone();
        missing[if shared {"groupedParts"}else{"tracks"}].as_array_mut().unwrap().pop();
        assert!(compile(&input,&sign,missing).is_err());
        let mut copy=report.clone();copy["requirements"]["copyLines"]=json!(["required"]);
        assert!(compile(&input,&sign,copy).is_err());
        let mut stale=input.clone(); stale.brief.push('!');
        assert_eq!(request(&stale,&sign).unwrap_err(),"operator_motion_source");
        let mut ordinary=input.clone();ordinary.context["nativeBatchPlacementAuthority"]=json!("locked");
        assert_eq!(request(&ordinary,&sign).unwrap_err(),"operator_motion_unsupported");
        let mut contradictory=facts;contradictory[0].degrees[1]=0;
        sign.tracks=&contradictory;
        assert_eq!(request(&input,&sign).unwrap_err(),"operator_motion_incompatible");
        let mut ambiguous=facts;ambiguous[0].exact_motion_source=ambiguous[1].exact_motion_source;
        sign.tracks=&ambiguous;
        assert_eq!(request(&input,&sign).unwrap_err(),"operator_motion_role");
    }
}

#[test]
fn sweep_menu_all_pairs_admitted_at_worst_pivot_without_changing_geometry() {
    for (w,h) in [(480,400),(1920,1080),(1080,1920),(4096,64)] {
        let canvas=json!({"width":w,"height":h});
        let names=feasible_mover_size_tokens(&canvas).unwrap();
        assert!(!names.contains(&"span-axis") && !names.contains(&"large"));
        for &width in &names {
            for &height in &names {
                let mut pair=json!([width,height]);
                lower_artwork_size(&mut pair,&canvas).unwrap();
                let size=[pair[0].as_f64().unwrap(),pair[1].as_f64().unwrap()];
                assert!(native::full_sweep_size_has_clearance([w as f64,h as f64],size));
                if width==height {assert_eq!(size[0],size[1]);}
            }
        }
    }
    assert!(!native::full_sweep_size_has_clearance([480.,400.],[212.,24.]));
}
