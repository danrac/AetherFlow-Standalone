//! Test-only source-cited part contract. No runtime schema, model call or launch.
use super::{attributable, scene, Design, Host, Proposals, Session, Witness};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy)]
enum ShapeRule { Circle, DeliberateEllipse, Rect }
#[derive(Clone, Copy)]
enum Plane { Behind, Moving, Front }
struct Role<'a> {
    id: &'a str, clause: usize, citation: &'a str,
    shape: ShapeRule, plane: Plane, instances: usize,
}
fn contract(clauses: &[&str], roles: &[Role<'_>]) -> Result<Value, &'static str> {
    if roles.is_empty() || roles.len()>8 || clauses.len()>32 { return Err("role_budget"); }
    let mut fields = serde_json::Map::new();
    let mut required = vec![];
    let mut layer_budget=0;
    let mut operation_budget=0;
    for role in roles {
        let id=role.id;
        if id.is_empty() || id.len()>32 || !id.bytes().all(|b|b.is_ascii_lowercase() || b==b'-')
          || role.citation.trim().is_empty() || !clauses.get(role.clause).is_some_and(|s|s.contains(role.citation))
          || !(1..=8).contains(&role.instances) || fields.contains_key(id)
          || matches!(role.plane,Plane::Moving) && role.instances!=1
        { return Err("role_source_or_scope"); }
        layer_budget+=role.instances;
        operation_budget+=role.instances*if matches!(role.plane,Plane::Moving){4}else{1};
        let mut props=json!({"xy":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number","minimum":0}},
            "fill":{"type":"string","pattern":"^#[0-9A-Fa-f]{6}([0-9A-Fa-f]{2})?$"}});
        if matches!(role.shape,ShapeRule::Circle) {
            props["diameterPx"]=json!({"type":"number","exclusiveMinimum":0});
        } else {
            props["sizePx"]=json!({"type":"array","minItems":2,"maxItems":2,"items":{"type":"number","exclusiveMinimum":0}});
        }
        let mut keys=props.as_object().unwrap().keys().map(String::as_str).collect::<Vec<_>>();
        keys.sort_unstable();
        let entry=json!({"type":"object","additionalProperties":false,"required":keys,"properties":props});
        fields.insert(id.into(),json!({"type":"array","minItems":role.instances,"maxItems":role.instances,"items":entry}));
        required.push(id);
    }
    if layer_budget>24 || operation_budget>32 {return Err("native_operation_budget");}
    Ok(json!({"type":"object","additionalProperties":false,"properties":fields,"required":required,
        "description":"Values are physical pixels. A cited circle takes one diameter. A deliberate ellipse has independent axes. Use the exact role counts. Layers are compiled in host-owned behind, moving and foreground planes. Ensure moving subjects visibly differ from the surface behind them; foreground should not obscure the moving subjects throughout the selected frames unless cited. Do not omit the repeated required marks."}))
}

fn compile(
    roles:&[Role<'_>], source:&Value, fixed_motion:&BTreeMap<&str,Value>,
)->Result<Design,String> {
    let rows=source.as_object().ok_or("shape_response")?;
    if rows.len()!=roles.len(){return Err("role_coverage".into());}
    let mut layers=vec![];
    for plane in [Plane::Behind,Plane::Moving,Plane::Front] {
        for role in roles.iter().filter(|r|std::mem::discriminant(&r.plane)==std::mem::discriminant(&plane)) {
            let entries=rows.get(role.id).and_then(Value::as_array).ok_or("missing_role")?;
            if entries.len()!=role.instances {return Err("repeated_role_count".into());}
            let mut seen=BTreeSet::new();
            for (n,item) in entries.iter().enumerate() {
                let obj=item.as_object().ok_or("part_record")?;
                let pos=obj.get("xy").ok_or("position")?.clone();
                let color=obj.get("fill").ok_or("fill")?.clone();
                if !seen.insert(pos.to_string()) {return Err("repeated_position".into());}
                let (geometry,size)=match role.shape {
                    ShapeRule::Circle=>{
                        let d=obj.get("diameterPx").ok_or("circle_requires_single_pixel_diameter")?;
                        ("ellipse",json!([d,d]))
                    }
                    ShapeRule::DeliberateEllipse=>("ellipse",obj.get("sizePx").ok_or("ellipse_axes")?.clone()),
                    ShapeRule::Rect=>("rectangle",obj.get("sizePx").ok_or("shape_size")?.clone()),
                };
                if obj.len()!=3 {return Err("part_fields".into());}
                let rotation=if matches!(plane,Plane::Moving) { fixed_motion.get(role.id).ok_or("missing_motion")?.clone() } else {Value::Null};
                let id=if role.instances==1{role.id.to_owned()}else{format!("{}-{}",role.id,n+1)};
                layers.push(json!({"kind":"primitive","id":id,"position":pos,"size":size,"color":color,"geometry":geometry,"rotation":rotation}));
            }
        }
    }
    Design::parse(json!({"version":1,"message":"Controlled plan","options":[{"id":"proof","label":"Compass display", "size":[640,480],"seconds":2,"layers":layers}]}))
}
fn run_scratch(session:&Session, host:&mut Host, plan:&Design) -> Result<(Proposals, crate::capabilities::dispatch::PreviewRequest),String> {
    let mut p=Proposals::default();
    p.begin(host,session,plan,"fixture",&std::env::temp_dir().canonicalize().unwrap(),&BTreeMap::new())?;
    for _ in 0..100 {
        host.poll(session);
        if let Some(request)=p.take_native_preview_request_for_test(){return Ok((p,request));}
        p.poll(host,session);
        if !p.busy(){return Err(p.message);}
    }
    Err("preview_queue_budget".into())
}
/// Only this witness output is returned to one controlled proposal retry.
/// Initial and altered arrays are fixture outputs, not generated by a model.
fn review(comp:&crate::document::Composition)->Value {
    let mut warnings=vec![];
    for frame in [0,13,30] {
        let Some(slices)=scene(comp,frame) else {
            return json!({"review":"unknown_render_subset","repairAllowed":false});
        };
        for layer in comp.layers.iter().filter(|l|l.tracks.iter().any(|t|t.property=="rotation")) {
            match attributable(&slices,comp,&layer.name) {
               Witness::Visible=>(),
               Witness::Unknown=>return json!({"review":"inconclusive_visibility","repairAllowed":false}),
               _=>warnings.push(json!({"role":layer.name,"frame":frame,"issue":"no_distinguishable_contribution"})),
            }
        }
    }
    json!({"review":"sampled_simple_solids","warnings":warnings,"repairAllowed":!warnings.is_empty()})
}

#[test]
fn cited_roles_bind_roundness_repetition_and_one_visibility_correction() {
    if !super::super::super::design_plan::compound_enabled(){return;}
    let clauses = [
        "Compose a circular instrument face, with an elongated oval legend well.",
        "Place three distinct scale markers in the top row.",
        "Sweep the two independent pointers through their specified rotations.",
        "Keep a small center fastener in front.",
    ];
    let roles=[
        Role{id:"face",clause:0,citation:"circular instrument face",shape:ShapeRule::Circle,plane:Plane::Behind,instances:1},
        Role{id:"legend",clause:0,citation:"elongated oval legend well",shape:ShapeRule::DeliberateEllipse,plane:Plane::Behind,instances:1},
        Role{id:"marks",clause:1,citation:"three distinct scale markers",shape:ShapeRule::Rect,plane:Plane::Behind,instances:3},
        Role{id:"lead",clause:2,citation:"two independent pointers",shape:ShapeRule::Rect,plane:Plane::Moving,instances:1},
        Role{id:"trail",clause:2,citation:"two independent pointers",shape:ShapeRule::Rect,plane:Plane::Moving,instances:1},
        Role{id:"fastener",clause:3,citation:"center fastener in front",shape:ShapeRule::Circle,plane:Plane::Front,instances:1},
    ];
    let schema=contract(&clauses,&roles).unwrap();
    let timing=BTreeMap::from([
        ("lead",json!({"pivot":[5,66],"firstFrame":0,"lastFrame":30,"fromDegrees":0,"toDegrees":180})),
        ("trail",json!({"pivot":[2,94],"firstFrame":0,"lastFrame":30,"fromDegrees":0,"toDegrees":2160})),
    ]);
    let inadequate=json!({
       "face":[{"xy":[200,120],"diameterPx":240,"fill":"#DFD5BE"}],
       "legend":[{"xy":[100,389],"sizePx":[210,38],"fill":"#303952"}],
       "marks":[{"xy":[220,111],"sizePx":[12,7],"fill":"#596589"},{"xy":[318,108],"sizePx":[12,7],"fill":"#596589"},{"xy":[402,111],"sizePx":[12,7],"fill":"#596589"}],
       "lead":[{"xy":[315,174],"sizePx":[10,66],"fill":"#DFD5BE"}],
       "trail":[{"xy":[318,146],"sizePx":[4,94],"fill":"#235476"}],
       "fastener":[{"xy":[200,120],"diameterPx":240,"fill":"#DFD5BE"}]
    });
    let mut too_few=inadequate.clone();too_few["marks"].as_array_mut().unwrap().pop();
    assert_eq!(compile(&roles,&too_few,&timing).unwrap_err(),"repeated_role_count");
    let mut norm_trap=inadequate.clone();norm_trap["face"][0]=json!({"xy":[200,120],"sizePx":[240,120],"fill":"#DFD5BE"});
    assert_eq!(compile(&roles,&norm_trap,&timing).unwrap_err(),"circle_requires_single_pixel_diameter");
    assert!(contract(&clauses[..3],&roles).is_err());
    let parts=&schema["properties"];
    assert_eq!(parts["marks"]["minItems"],3);
    assert_eq!(parts["marks"]["maxItems"],3);
    assert!(parts["face"]["items"]["properties"].get("diameterPx").is_some());
    assert!(parts["legend"]["items"]["properties"].get("sizePx").is_some());

    let session=Session::new(crate::editor::blank()).unwrap();let before=session.snapshot().document;
    let mut host=Host::default();
    let (mut first,request)=run_scratch(&session,&mut host,&compile(&roles,&inadequate,&timing).unwrap()).unwrap();
    let problem=review(request.scratch_composition_for_test());
    assert_eq!(super::super::super::vector_solid_review::evaluate(request.scratch_composition_for_test()),
        super::super::super::vector_solid_review::Verdict::NoMovingContribution);
    let mut rejected=Proposals::default();
    rejected.begin(&mut host,&session,&compile(&roles,&inadequate,&timing).unwrap(),"runtime-guard",
        &std::env::temp_dir().canonicalize().unwrap(),&BTreeMap::new()).unwrap();
    rejected.enable_vector_visibility_trial();
    for _ in 0..100 {host.poll(&session);rejected.poll(&mut host,&session);if !rejected.busy(){break;}}
    assert_eq!(rejected.failure_stage(),Some(super::super::NativePreparationStage::VectorVisibility));
    assert!(!rejected.ready());
    rejected.cancel(&mut host);
    assert_eq!(problem["repairAllowed"],true);
    assert!(problem["warnings"].as_array().unwrap().len()>=4);
    first.cancel(&mut host);

    // One mocked alternative uses the constrained syntax plus the exact failure
    // evidence, not a render-time patch or an automatic aesthetic override.
    let controlled_repair=|schema:&Value, report:&Value, rejected:&Value| -> Value {
        assert_eq!(schema["additionalProperties"],false);
        assert_eq!(report["review"],"sampled_simple_solids");
        assert!(report["warnings"].as_array().unwrap().iter().any(|w|w["role"]=="trail"));
        let mut patched=rejected.clone();
        patched["fastener"][0]=json!({"xy":[313,233],"diameterPx":14,"fill":"#1C374E"});
        patched["lead"][0]["fill"]=json!("#C34538");
        patched
    };
    let corrected=controlled_repair(&schema,&problem,&inadequate);
    let (mut repaired,request)=run_scratch(&session,&mut host,&compile(&roles,&corrected,&timing).unwrap()).unwrap();
    let comp=request.scratch_composition_for_test();
    assert_eq!(review(comp)["warnings"],json!([]));
    assert_eq!(super::super::super::vector_solid_review::evaluate(comp),super::super::super::vector_solid_review::Verdict::Witnessed);
    assert_eq!(comp.layers.iter().find(|l|l.name=="face").unwrap().size,[240.,240.]);
    assert_eq!(comp.layers.iter().find(|l|l.name=="legend").unwrap().size,[210.,38.]);
    assert_eq!(comp.layers.iter().filter(|l|l.name.starts_with("marks-")).count(),3);
    assert_eq!(comp.layers.last().unwrap().name,"fastener");
    repaired.cancel(&mut host);
    assert_eq!(session.snapshot().document,before);
}
