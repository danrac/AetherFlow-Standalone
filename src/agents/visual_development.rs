//! Visual development is a host-owned gate between rough layout and downstream
//! creative work; plans are advisory, native edit receipts prove construction.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LayoutElement {
    layer_id: String,
    status: LayoutStatus,
    intent: String,
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum LayoutStatus {
    Intentional,
    Placeholder,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Decision {
    layer_id: String,
    action: Disposition,
    reason: String,
    replacement_ids: Vec<String>,
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum Disposition {
    Keep,
    Refine,
    Rebuild,
    Remove,
}
#[derive(Clone, Debug)]
enum Pending {
    Layout(Vec<LayoutElement>),
    Development {
        decisions: Vec<Decision>,
        before: Value,
        title_repairs: BTreeSet<String>,
    },
}
#[derive(Default)]
pub(super) struct Gate {
    pending: Option<Pending>,
    layout: Vec<LayoutElement>,
    candidates: BTreeMap<String, String>,
    attempts: usize,
    constructed: bool,
    approved: bool,
    decisions_history: Vec<Vec<Decision>>,
    contrast_targets: BTreeSet<String>,
}
/// A contradiction is a bad review receipt, not an instruction to move art.
/// At most one retry of the identical pixel evidence (two total per stage).
/// An unchanged render cannot turn unresolved subjective critique into a pass
/// merely because the reviewer changes its mind on another call.
#[derive(Default)]
pub(super) struct ReviewLedger {
    contradicted: std::collections::BTreeSet<String>,
    subjective_rejections: std::collections::BTreeSet<String>,
}
#[derive(Debug, PartialEq, Eq)]
pub(super) enum ReviewDecision {
    Proceed,
    RetryContradiction,
    StopContradiction,
    StopUnchangedJudgment,
}
impl ReviewLedger {
    pub fn assess(
        &mut self,
        render_identity: &str,
        contradictions: &Value,
        vision: &Value,
    ) -> ReviewDecision {
        if contradictions.as_array().is_some_and(|a| !a.is_empty()) {
            if self.contradicted.len() >= 2 || !self.contradicted.insert(render_identity.to_owned())
            {
                return ReviewDecision::StopContradiction;
            }
            return ReviewDecision::RetryContradiction;
        }
        if self.subjective_rejections.contains(render_identity) {
            return ReviewDecision::StopUnchangedJudgment;
        }
        let d = &vision["development"];
        let unresolved = matches!(vision["finding"].as_str(), Some("design" | "uncertain"))
            || ["conceptFidelity", "focalHierarchy", "intentionalArtwork"]
                .iter()
                .any(|k| d[*k] != "approve");
        if unresolved {
            self.subjective_rejections
                .insert(render_identity.to_owned());
        }
        ReviewDecision::Proceed
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    Develop,
    Approved,
    Exhausted,
}
fn roster(v: &Value) -> Result<BTreeMap<String, &Value>, String> {
    let a = v
        .as_array()
        .filter(|v| v.len() <= 32)
        .ok_or("Missing bounded native layer roster")?;
    let mut out = BTreeMap::new();
    for e in a {
        let id = e["id"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 128)
            .ok_or("Missing native layer identity")?;
        if out.insert(id.to_owned(), e).is_some() {
            return Err("Duplicate native layer identity".into());
        }
    }
    Ok(out)
}
fn bounded(s: &str) -> bool {
    !s.trim().is_empty() && s.chars().count() <= 180
}
fn visible(v: &Value) -> bool {
    v["visible"] != false && v["opacity"].as_f64().unwrap_or(1.) > 0. && v["editableText"] != true
}
fn fingerprint(v: &Value) -> Option<&str> {
    v["visualFingerprint"]
        .as_str()
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
}
fn object(properties: Value) -> Value {
    let required = properties
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect::<Vec<_>>();
    json!({"type":"object","additionalProperties":false,"required":required,"properties":properties})
}
pub(super) fn layout_schema(mut schema: Value) -> Value {
    schema["properties"]["layoutElements"] = json!({"type":"array","minItems":1,"maxItems":12,"items":object(json!({"layerId":{"type":"string","maxLength":128},"status":{"enum":["intentional","placeholder"]},"intent":{"type":"string","minLength":1,"maxLength":180}}))});
    schema["required"]
        .as_array_mut()
        .unwrap()
        .push(json!("layoutElements"));
    schema
}
impl Gate {
    pub fn active(&self) -> bool {
        self.constructed || matches!(self.pending, Some(Pending::Layout(_)))
    }
    pub fn approved(&self) -> bool {
        self.approved
    }
    pub fn set_contrast_targets(&mut self, issues: &Value) {
        self.contrast_targets = issues
            .as_array()
            .into_iter()
            .flatten()
            .filter(|v| v["code"] == "PROVISIONAL_TEXT_CONTRAST")
            .filter_map(|v| v["layerId"].as_str().map(str::to_owned))
            .collect();
    }
    pub fn needs_contrast_repair(&self) -> bool {
        !self.contrast_targets.is_empty()
    }
    pub fn context(&self) -> Value {
        json!({"phase":"Visual Development Designer","layoutElements":self.layout,"pendingArtwork":self.candidates.iter().map(|(id,intent)|json!({"layerId":id,"intent":intent})).collect::<Vec<_>>(),"attempt":self.attempts+1,"maxAttempts":2,"provisionalFillRepairTargets":self.contrast_targets,"rule":"Decide keep, refine, rebuild, or remove for every pending artwork ID. Keep only when it is deliberately resolved art, not a rough block. Rebuild means remove the old ID and create new editable replacement IDs. Use native edits; review decides if these express the concept."})
    }
    pub fn review_context(&self) -> Value {
        json!({"layoutElements":self.layout,"candidateArtwork":self.candidates.keys().collect::<Vec<_>>(),"hasExecutedDevelopmentPlan":self.attempts>0,"criteria":"Visual Development ONLY: concept fidelity in realized artwork, focal hierarchy, intentional artwork, and visibly readable provisional title. Crude placeholders, weak realized concept/hierarchy, obscured text or uncertainty must be marked revise. Do not grade final typography treatment, materials, shaders, lighting polish or animation: their specialists run next. Provisional text may remain plain but must be readable. If no lettering is requested or present, provisional title readability is not a blocker."})
    }
    pub fn stage_layout(&mut self, value: &Value, batch: &Value) -> Result<(), String> {
        let layout: Vec<LayoutElement> = serde_json::from_value(value.clone())
            .map_err(|e| format!("Invalid layoutElements: {e}"))?;
        let ids = batch["operations"]
            .as_array()
            .ok_or("Expected native layout batch")?
            .iter()
            .map(|o| {
                (
                    o["id"].as_str().unwrap_or_default(),
                    o["kind"].as_str().unwrap_or_default(),
                )
            })
            .collect::<BTreeMap<_, _>>();
        let declared = layout
            .iter()
            .map(|e| e.layer_id.as_str())
            .collect::<BTreeSet<_>>();
        if layout.len() != ids.len()
            || declared.len() != ids.len()
            || !layout.iter().all(|e| {
                ids.contains_key(e.layer_id.as_str())
                    && bounded(&e.intent)
                    && !(e.status == LayoutStatus::Placeholder
                        && ids[e.layer_id.as_str()] == "text")
            })
        {
            return Err("Declare exactly one layout role and intent for every new layer; editable text cannot be an artwork placeholder".into());
        }
        self.pending = Some(Pending::Layout(layout));
        Ok(())
    }
    pub fn development_schema(&self, native: Value) -> Value {
        let ids = self.candidates.keys().collect::<Vec<_>>();
        let mut decision = object(
            json!({"layerId":{"type":"string"},"action":{"enum":["keep","refine","rebuild","remove"]},"reason":{"type":"string","minLength":1,"maxLength":180},"replacementIds":{"type":"array","maxItems":8,"items":{"type":"string","maxLength":128}}}),
        );
        if !ids.is_empty() {
            decision["properties"]["layerId"]["enum"] = json!(ids);
        }
        object(
            json!({"kind":{"const":"visualDevelopment"},"decisions":{"type":"array","minItems":ids.len(),"maxItems":ids.len(),"items":decision},"nativeEdit":{"oneOf":[native,{"type":"null"}]}}),
        )
    }
    pub fn stage_development(
        &mut self,
        value: &Value,
        before: &Value,
    ) -> Result<Option<Value>, String> {
        if self.approved
            || !self.constructed
            || self.attempts >= 2
            || value["kind"] != "visualDevelopment"
            || value.get("nativeEdit").is_none()
            || value.as_object().is_none_or(|o| o.len() != 3)
        {
            return Err("Invalid or exhausted Visual Development plan".into());
        }
        let decisions: Vec<Decision> = serde_json::from_value(value["decisions"].clone())
            .map_err(|e| format!("Invalid visual development decisions: {e}"))?;
        let rows = roster(before)?;
        let ids = decisions
            .iter()
            .map(|d| d.layer_id.as_str())
            .collect::<BTreeSet<_>>();
        if decisions.len() != self.candidates.len()
            || ids != self.candidates.keys().map(String::as_str).collect()
            || !decisions.iter().all(|d| {
                bounded(&d.reason)
                    && rows
                        .get(&d.layer_id)
                        .is_some_and(|r| r["editableText"] != true)
            })
        {
            return Err(
                "Resolve every current artwork placeholder exactly once using actual native IDs"
                    .into(),
            );
        }
        let native = value["nativeEdit"].clone();
        let operations: Vec<&Value> = if native.is_null() {
            vec![]
        } else if native["kind"] == "batch" {
            native["operations"]
                .as_array()
                .ok_or("Expected native batch")?
                .iter()
                .collect()
        } else {
            vec![&native]
        };
        let created = operations
            .iter()
            .filter(|o| matches!(o["kind"].as_str(), Some("shape" | "path")))
            .filter_map(|o| o["id"].as_str())
            .collect::<BTreeSet<_>>();
        let removed = |id: &str| {
            operations
                .iter()
                .any(|o| o["kind"] == "remove" && o["layer"] == id)
        };
        let changed = |id: &str| {
            operations.iter().any(|o| {
                o["layer"] == id
                    && matches!(
                        o["kind"].as_str(),
                        Some("property" | "effects" | "editPath" | "pathStyle" | "blend")
                    )
                    && o["property"] != "name"
            })
        };
        let mut replacements = BTreeSet::new();
        for d in &decisions {
            let valid = match d.action {
                Disposition::Keep => {
                    !removed(&d.layer_id) && !changed(&d.layer_id) && d.replacement_ids.is_empty()
                }
                Disposition::Refine => {
                    !removed(&d.layer_id) && changed(&d.layer_id) && d.replacement_ids.is_empty()
                }
                Disposition::Remove => removed(&d.layer_id) && d.replacement_ids.is_empty(),
                Disposition::Rebuild => {
                    removed(&d.layer_id)
                        && !d.replacement_ids.is_empty()
                        && d.replacement_ids.len() <= 8
                        && d.replacement_ids.iter().all(|id| {
                            !rows.contains_key(id)
                                && created.contains(id.as_str())
                                && replacements.insert(id.clone())
                        })
                }
            };
            if !valid {
                return Err(format!(
                    "Decision for {} does not match the proposed native edits",
                    d.layer_id
                ));
            }
        }
        let mut title_repairs = BTreeSet::new();
        for op in &operations {
            if op["kind"] == "text" {
                return Err("Visual Development cannot create new title copy".into());
            }
            let id = op["layer"].as_str();
            if op["kind"] == "textStyle"
                || id.is_some_and(|id| rows.get(id).is_some_and(|r| r["editableText"] == true))
            {
                let id=id.filter(|id|self.contrast_targets.contains(*id)).ok_or("Only native-measured failing provisional title IDs may receive fill correction")?;
                if op["kind"] != "textStyle" || !title_repairs.insert(id.to_owned()) {
                    return Err(
                        "Provisional correction changes exactly one fill style per failing title"
                            .into(),
                    );
                }
                let expected = &rows[id]["textSource"]["provisionalFillStyle"];
                let mut expected: Value = serde_json::to_value(
                    serde_json::from_value::<crate::creative::TextStyle>(expected.clone())
                        .map_err(|_| "Exact authorized current title style unavailable")?,
                )
                .unwrap();
                let mut proposed: Value = serde_json::to_value(
                    serde_json::from_value::<crate::creative::TextStyle>(op["style"].clone())
                        .map_err(|_| "Invalid provisional fill style")?,
                )
                .unwrap();
                let old_color = expected.as_object_mut().unwrap().remove("color");
                let new_color = proposed.as_object_mut().unwrap().remove("color");
                if expected != proposed || old_color == new_color {
                    return Err("Copy the authorized current style exactly and choose only a different provisional RGBA fill; typography stays locked".into());
                }
            }
        }
        if operations.is_empty()
            && (decisions.is_empty() || !decisions.iter().all(|d| d.action == Disposition::Keep))
        {
            return Err("A rejected artwork needs actual native development edits or an explicit keep decision for every placeholder".into());
        }
        self.pending = Some(Pending::Development {
            decisions,
            before: before.clone(),
            title_repairs,
        });
        Ok((!native.is_null()).then_some(native))
    }
    pub fn reject_pending(&mut self) {
        self.pending = None;
    }
    pub fn verify_native(&mut self, after: &Value) -> Result<(), String> {
        let state = self
            .pending
            .take()
            .ok_or("Missing declared visual development intent")?;
        let rows = roster(after)?;
        match state {
            Pending::Layout(layout) => {
                if rows.len() != layout.len()
                    || !layout.iter().all(|e| rows.contains_key(&e.layer_id))
                {
                    return Err("Layout report differs from verified native construction".into());
                }
                self.candidates = layout
                    .iter()
                    .filter(|e| e.status == LayoutStatus::Placeholder)
                    .map(|e| (e.layer_id.clone(), e.intent.clone()))
                    .collect();
                self.layout = layout;
                self.constructed = true;
            }
            Pending::Development {
                decisions,
                before,
                title_repairs,
            } => {
                let old = roster(&before)?;
                if old.iter().any(|(id, row)| {
                    row["editableText"] == true
                        && rows.get(id).is_none_or(|new| {
                            new["textSource"]["contentSha256"] != row["textSource"]["contentSha256"]
                                || (title_repairs.contains(id)
                                    && (new["textSource"]["provisionalStyleFingerprint"]
                                        != row["textSource"]["provisionalStyleFingerprint"]
                                        || [
                                            "positionPx",
                                            "sizePx",
                                            "anchorPx",
                                            "scale",
                                            "rotationDegrees",
                                        ]
                                        .iter()
                                        .any(|k| new[*k] != row[*k])))
                        })
                }) {
                    return Err(
                        "Development changed locked text content or removed its editable layer"
                            .into(),
                    );
                }
                let mut next = BTreeMap::new();
                let confirmed_decisions = decisions.clone();
                for d in decisions {
                    let intent = self
                        .candidates
                        .get(&d.layer_id)
                        .ok_or("Missing original artwork intent")?
                        .clone();
                    let new = rows.get(&d.layer_id);
                    let valid = match d.action {
                        Disposition::Keep => new.is_some_and(|v| {
                            visible(v)
                                && fingerprint(v).is_some()
                                && fingerprint(v) == fingerprint(old[&d.layer_id])
                        }),
                        Disposition::Refine => new.is_some_and(|v| {
                            visible(v)
                                && fingerprint(v).is_some()
                                && fingerprint(v) != fingerprint(old[&d.layer_id])
                        }),
                        Disposition::Remove => new.is_none(),
                        Disposition::Rebuild => {
                            new.is_none()
                                && d.replacement_ids.iter().all(|id| {
                                    rows.get(id)
                                        .is_some_and(|v| visible(v) && !old.contains_key(id))
                                })
                        }
                    };
                    if !valid {
                        return Err(format!("Native outcome did not fulfill {}", d.layer_id));
                    }
                    match d.action {
                        Disposition::Keep | Disposition::Refine => {
                            next.insert(d.layer_id, intent);
                        }
                        Disposition::Rebuild => {
                            for id in d.replacement_ids {
                                next.insert(id, intent.clone());
                            }
                        }
                        Disposition::Remove => {}
                    }
                }
                self.candidates = next;
                self.decisions_history.push(confirmed_decisions);
                self.attempts += 1;
            }
        }
        Ok(())
    }
    /// Report what the validated artwork stage actually constructed. Later
    /// specialist stages may contribute follow-on evidence; never claim them.
    pub fn rationale(&self, roster: &Value, review: &Value) -> Value {
        let actual=roster.as_array().into_iter().flatten().map(|l|json!({"layerId":l["id"],"name":l["name"],"geometryBoundsAtFrame0":l["geometryBoundsAtFrame0"],"colorLinear":l["colorLinear"],"editableText":l["editableText"],"textSource":l["textSource"],"effectStack":l["effectStack"]})).collect::<Vec<_>>();
        json!({"format":"aetherflow.visual-development-rationale-v1","plannedLayout":self.layout,"executedDevelopmentDecisions":self.decisions_history,"actualNativeLayers":actual,"renderReview":review,"limits":"Visual Development stage only. Typography, Looks, Shading, Lighting, and Motion require their own delivered evidence; this does not claim those stages ran."})
    }
    pub fn review(
        &mut self,
        vision: &Value,
        native_clear: bool,
        remaining_seconds: u64,
        roster_value: &Value,
    ) -> Result<Outcome, String> {
        let criteria = &vision["development"];
        let rows = roster(roster_value)?;
        let unresolved = criteria["unresolvedPlaceholders"]
            .as_array()
            .filter(|v| v.len() <= 12)
            .ok_or("Missing rendered placeholder review")?;
        if criteria.as_object().is_none_or(|o| o.len() != 6)
            || [
                "conceptFidelity",
                "focalHierarchy",
                "intentionalArtwork",
                "provisionalTitleReadability",
            ]
            .iter()
            .any(|k| {
                !matches!(
                    criteria[*k].as_str(),
                    Some("approve" | "revise" | "uncertain")
                )
            })
        {
            return Err("Incomplete visual development review rubric".into());
        }
        for id in unresolved {
            let id = id
                .as_str()
                .filter(|id| rows.get(*id).is_some_and(|r| visible(r)))
                .ok_or("Reviewer referenced non-native or text placeholder")?;
            self.candidates.entry(id.into()).or_insert_with(|| {
                "Reviewer identified unresolved artwork; refine against original concept".into()
            });
        }
        let clear = native_clear
            && vision["finding"] == "none"
            && unresolved.is_empty()
            && [
                "conceptFidelity",
                "focalHierarchy",
                "intentionalArtwork",
                "provisionalTitleReadability",
            ]
            .iter()
            .all(|k| criteria[*k] == "approve")
            && (self.candidates.is_empty() || self.attempts > 0);
        if clear {
            self.approved = true;
            self.candidates.clear();
            return Ok(Outcome::Approved);
        }
        if self.attempts >= 2 || remaining_seconds < 100 {
            Ok(Outcome::Exhausted)
        } else {
            Ok(Outcome::Develop)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capabilities::dispatch::{
        self, Grant, Invocation, Outcome as NativeOutcome, PreparedInvocation,
    };
    use crate::session::Session;
    use std::sync::atomic::AtomicBool;
    fn call(session: &Session, comp: &str, id: &str, args: Value) -> Invocation {
        Invocation {
            version: 1,
            session_id: session.session_id(),
            expected_revision: session.revision(),
            capability: id.into(),
            arguments: if args.get("compositionId").is_none() {
                let mut a = args;
                a["compositionId"] = json!(comp);
                a
            } else {
                args
            },
        }
    }
    fn inspect(
        session: &Session,
        grant: &Grant,
        preview: &PreparedInvocation,
        comp: &str,
    ) -> Value {
        let result = dispatch::extend(
            session,
            grant,
            preview,
            &call(
                session,
                comp,
                "composition.inspect",
                json!({"stateOnly":true}),
            ),
            &AtomicBool::new(false),
        )
        .unwrap();
        match result {
            NativeOutcome::Inspected(v) => v["nativeExecutionState"]["editableLayers"].clone(),
            _ => panic!("native inspection required"),
        }
    }
    fn native_render_review(
        session: &Session,
        grant: &Grant,
        preview: &PreparedInvocation,
        comp: &str,
        gate: &Gate,
        finding: &str,
        unresolved: Value,
    ) -> (Value, bool) {
        let request = dispatch::extend(
            session,
            grant,
            preview,
            &call(
                session,
                comp,
                "design.reviewRepresentative",
                json!({"sampleCount":3,"divisor":4,"focus":"Review visual development concept"}),
            ),
            &AtomicBool::new(false),
        )
        .unwrap();
        let NativeOutcome::Review(mut request) = request else {
            panic!("native review required")
        };
        request.general.as_mut().unwrap().visual_development = Some(gate.review_context());
        let (payload, frames) = request.render_payload(&AtomicBool::new(false)).unwrap();
        assert!(
            payload["cases"][0]["images"]
                .as_array()
                .is_some_and(|a| !a.is_empty())
        );
        assert!(payload["cases"][0]["visualDevelopment"].is_object());
        let criteria = if finding == "none" {
            "approve"
        } else {
            "revise"
        };
        let answer = json!({"compositionId":comp,"finding":finding,"evidence":"Scripted critique of native render for regression","notes":[],"development":{"conceptFidelity":criteria,"focalHierarchy":criteria,"intentionalArtwork":criteria,"provisionalTitleReadability":criteria,"unresolvedPlaceholders":unresolved,"geometryObservations":[]}});
        let result=request.complete(&json!({"visualReview":[answer],"frameEvidence":frames,"receipt":{"profile":"scripted-test"}})).unwrap();
        (result.report["cases"][0]["vision"].clone(), result.clear)
    }
    fn run_case(exhaust: bool) {
        let mut doc = crate::editor::blank();
        doc.composition_mut().layers.clear();
        doc.composition_mut().layer_order.clear();
        let session = Session::new(doc).unwrap();
        let comp = session.document().composition().id.clone();
        let mut grant = Grant::read_only(&session, std::slice::from_ref(&comp)).unwrap();
        let root = std::env::temp_dir().canonicalize().unwrap();
        let resources = crate::creative::Resources::new(&root, Default::default()).unwrap();
        grant
            .allow_creative(&session, std::slice::from_ref(&comp), resources, false)
            .unwrap();
        let layout = json!({"kind":"batch","operations":[{"kind":"shape","id":"bg","name":"Background","position":[0,0],"size":[640,360],"color":[0.02,0.03,0.05,1.]},{"kind":"shape","id":"shard","name":"Rough shard","position":[120,90],"size":[210,130],"color":[0.1,0.25,0.6,1.]}]});
        let manifest = json!([{"layerId":"bg","status":"intentional","intent":"Negative space"},{"layerId":"shard","status":"placeholder","intent":"Fractured focal glass"}]);
        let mut gate = Gate::default();
        assert!(gate.stage_layout(&json!([]), &layout).is_err());
        gate.stage_layout(&manifest, &layout).unwrap();
        let NativeOutcome::Prepared(mut preview) = dispatch::invoke(
            &session,
            &grant,
            &call(
                &session,
                &comp,
                "creative.edit",
                json!({"operation":layout}),
            ),
            &AtomicBool::new(false),
        )
        .unwrap() else {
            panic!("layout construction")
        };
        let mut layers = inspect(&session, &grant, &preview, &comp);
        gate.verify_native(&layers).unwrap();
        let (review, clear) = native_render_review(
            &session,
            &grant,
            &preview,
            &comp,
            &gate,
            "design",
            json!(["shard"]),
        );
        assert_eq!(
            gate.review(&review, clear, 300, &layers).unwrap(),
            Outcome::Develop
        );
        assert!(!gate.approved());
        // A rename-only edit cannot satisfy a refinement. A rebuild must remove
        // the intended source and create actual distinct native editable art.
        let bad = json!({"kind":"visualDevelopment","decisions":[{"layerId":"shard","action":"refine","reason":"Rename it","replacementIds":[]}],"nativeEdit":{"kind":"property","property":"name","layer":"shard","value":"Finished"}});
        assert!(gate.stage_development(&bad, &layers).is_err());
        let plan = json!({"kind":"visualDevelopment","decisions":[{"layerId":"shard","action":"rebuild","reason":"Angular glass contour","replacementIds":["glass"]}],"nativeEdit":{"kind":"batch","operations":[{"kind":"remove","layer":"shard"},{"kind":"shape","id":"glass","name":"Angular glass","position":[120,90],"size":[210,130],"color":[0.1,0.25,0.6,1.],"shape":{"kind":"polygon","points":[[0,18],[120,0],[210,64],[100,130],[60,85]]}}]}});
        let edit = gate.stage_development(&plan, &layers).unwrap().unwrap();
        let NativeOutcome::Prepared(next) = dispatch::extend(
            &session,
            &grant,
            &preview,
            &call(&session, &comp, "creative.edit", json!({"operation":edit})),
            &AtomicBool::new(false),
        )
        .unwrap() else {
            panic!("development construction")
        };
        preview = next;
        layers = inspect(&session, &grant, &preview, &comp);
        gate.verify_native(&layers).unwrap();
        assert!(!gate.approved());
        let (review, clear) = native_render_review(
            &session,
            &grant,
            &preview,
            &comp,
            &gate,
            if exhaust { "design" } else { "none" },
            if exhaust { json!(["glass"]) } else { json!([]) },
        );
        if !exhaust {
            let mut illegible = review.clone();
            illegible["development"]["provisionalTitleReadability"] = json!("revise");
            assert_eq!(
                gate.review(&illegible, clear, 300, &layers).unwrap(),
                Outcome::Develop,
                "an unreadable provisional title cannot pass even if the generic finding says none"
            );
            assert!(!gate.approved());
        }
        let result = gate.review(&review, clear, 300, &layers).unwrap();
        if exhaust {
            assert_eq!(result, Outcome::Develop);
            let plan = json!({"kind":"visualDevelopment","decisions":[{"layerId":"glass","action":"keep","reason":"Retain the angular form","replacementIds":[]}],"nativeEdit":null});
            assert!(gate.stage_development(&plan, &layers).unwrap().is_none());
            gate.verify_native(&layers).unwrap();
            let (review, clear) = native_render_review(
                &session,
                &grant,
                &preview,
                &comp,
                &gate,
                "design",
                json!(["glass"]),
            );
            assert_eq!(
                gate.review(&review, clear, 300, &layers).unwrap(),
                Outcome::Exhausted
            );
            assert!(!gate.approved());
            assert!(gate.stage_development(&plan, &layers).is_err());
        } else {
            assert_eq!(result, Outcome::Approved);
            assert!(gate.approved());
            let rationale = gate.rationale(&layers, &review);
            assert_eq!(
                rationale["executedDevelopmentDecisions"][0][0]["replacementIds"],
                json!(["glass"])
            );
            assert!(
                rationale["actualNativeLayers"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|l| l["layerId"] == "glass")
            );
        }
        // Transactions remained scratch; even approval did not apply to the user's timeline.
        assert_eq!(session.revision(), 0);
        assert!(session.document().composition().layers.is_empty());
    }
    #[test]
    fn native_visual_development_rejected_repaired_and_approved() {
        run_case(false);
    }
    #[test]
    fn native_visual_development_exhaustion_does_not_advance() {
        run_case(true);
    }
    #[test]
    fn native_provisional_text_contrast_rejects_false_approval_and_accepts_only_fill_repair() {
        let Some(path) = std::env::var_os("AFS_LOW_CONTRAST_FIXTURE") else {
            return;
        };
        let doc = crate::storage::open(std::path::Path::new(&path)).unwrap();
        let session = Session::new(doc).unwrap();
        let comp = session.document().composition().id.clone();
        let mut grant = Grant::read_only(&session, std::slice::from_ref(&comp)).unwrap();
        let root = std::env::temp_dir().join(format!(
            "afs-provisional-contrast-style-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let mut fonts = crate::creative::system_fonts();
        let bound_font = session
            .document()
            .composition()
            .layers
            .iter()
            .find_map(|l| {
                l.source
                    .as_ref()
                    .and_then(|id| crate::text::source(session.document(), id))
            })
            .unwrap()
            .font;
        if !fonts
            .values()
            .any(|p| p == std::path::Path::new(&bound_font))
        {
            if fonts.len() == 128 {
                let last = fonts.keys().next_back().unwrap().clone();
                fonts.remove(&last);
            }
            fonts.insert(
                "fixture-current-font".into(),
                std::path::PathBuf::from(bound_font).canonicalize().unwrap(),
            );
        }
        let resources =
            crate::creative::Resources::new(&root.canonicalize().unwrap(), fonts).unwrap();
        grant
            .allow_creative(&session, std::slice::from_ref(&comp), resources, false)
            .unwrap();
        let title = session
            .document()
            .composition()
            .layers
            .iter()
            .find(|l| {
                l.source
                    .as_ref()
                    .and_then(|id| crate::text::source(session.document(), id))
                    .is_some()
            })
            .unwrap()
            .id
            .clone();
        let other = session
            .document()
            .composition()
            .layers
            .iter()
            .find(|l| l.id != title)
            .unwrap()
            .id
            .clone();
        let NativeOutcome::Prepared(preview)=dispatch::invoke(&session,&grant,&call(&session,&comp,"creative.edit",json!({"operation":{"kind":"property","property":"name","layer":other,"value":"Test-only scratch review"}})),&AtomicBool::new(false)).unwrap()else{panic!("expected scratch preview")};
        let layers = inspect(&session, &grant, &preview, &comp);
        let mut gate = Gate::default();
        let manifest=layers.as_array().unwrap().iter().map(|l|json!({"layerId":l["id"],"status":"intentional","intent":"Existing verified layout fixture"})).collect::<Vec<_>>();
        let batch = json!({"operations":layers.as_array().unwrap().iter().map(|l|json!({"id":l["id"],"kind":if l["editableText"]==true{"text"}else{"shape"}})).collect::<Vec<_>>()});
        gate.stage_layout(&json!(manifest), &batch).unwrap();
        gate.verify_native(&layers).unwrap();
        let review = |preview: &PreparedInvocation,
                      gate: &Gate,
                      false_center: bool,
                      subjective_reject: bool| {
            let NativeOutcome::Review(mut request)=dispatch::extend(&session,&grant,preview,&call(&session,&comp,"design.reviewRepresentative",json!({"sampleCount":3,"divisor":4,"focus":"Native provisional title contrast"})),&AtomicBool::new(false)).unwrap() else {panic!("expected review request")};
            request.general.as_mut().unwrap().visual_development = Some(gate.review_context());
            let (payload, frames) = request.render_payload(&AtomicBool::new(false)).unwrap();
            assert!(
                payload["cases"][0]["visualDevelopment"]["provisionalTextLegibility"].is_object()
            );
            let claims=frames[0]["titleGeometryFacts"].as_array().unwrap().iter().map(|f|json!({"layerId":f["layerId"],"horizontalCenter":if false_center {json!("centered")}else{f["horizontalCenter"].clone()},"verticalCenter":f["verticalCenter"],"canvasBounds":f["canvasBounds"],"titleSafeReference":f["titleSafeReference"],"declaredFontWeight":f["declaredFontWeight"]})).collect::<Vec<_>>();
            let approval = json!({"compositionId":comp,"finding":if subjective_reject{"design"}else{"none"},"evidence":if subjective_reject{"Accurate left offset, but subjectively unbalanced."}else{"Scripted approval"},"notes":[],"development":{"conceptFidelity":"approve","focalHierarchy":if subjective_reject{"revise"}else{"approve"},"intentionalArtwork":"approve","provisionalTitleReadability":"approve","unresolvedPlaceholders":[],"geometryObservations":claims}});
            request.complete(&json!({"visualReview":[approval],"frameEvidence":frames,"receipt":{"profile":"scripted"}})).unwrap()
        };
        let low = review(&preview, &gate, false, false);
        let case = &low.report["cases"][0];
        println!(
            "Actual low contrast measurement: {}",
            case["provisionalTextLegibility"]
        );
        assert!(!low.clear);
        assert_eq!(case["provisionalTextLegibility"]["status"], "fail");
        assert!(
            case["nativeIssues"]
                .as_array()
                .unwrap()
                .iter()
                .any(|i| i["code"] == "PROVISIONAL_TEXT_CONTRAST" && i["layerId"] == title)
        );
        gate.set_contrast_targets(&case["nativeIssues"]);
        assert_eq!(
            gate.review(&case["vision"], low.clear, 300, &layers)
                .unwrap(),
            Outcome::Develop
        );
        let mut style = layers
            .as_array()
            .unwrap()
            .iter()
            .find(|l| l["id"] == title)
            .unwrap()["textSource"]["provisionalFillStyle"]
            .clone();
        assert!(style.is_object());
        style["color"] = json!([245, 245, 245, 255]);
        let mut forbidden = style.clone();
        forbidden["weight"] = json!(900);
        let bad = json!({"kind":"visualDevelopment","decisions":[],"nativeEdit":{"kind":"textStyle","layer":title,"style":forbidden}});
        assert!(gate.stage_development(&bad, &layers).is_err());
        let plan = json!({"kind":"visualDevelopment","decisions":[],"nativeEdit":{"kind":"textStyle","layer":title,"style":style}});
        let edit = gate.stage_development(&plan, &layers).unwrap().unwrap();
        let NativeOutcome::Prepared(repaired) = dispatch::extend(
            &session,
            &grant,
            &preview,
            &call(&session, &comp, "creative.edit", json!({"operation":edit})),
            &AtomicBool::new(false),
        )
        .unwrap() else {
            panic!("native fill correction")
        };
        let after = inspect(&session, &grant, &repaired, &comp);
        gate.verify_native(&after).unwrap();
        let pass = review(&repaired, &gate, false, false);
        println!(
            "Actual repaired contrast measurement: {}",
            pass.report["cases"][0]["provisionalTextLegibility"]
        );
        assert!(pass.clear);
        assert_eq!(
            pass.report["cases"][0]["provisionalTextLegibility"]["status"],
            "pass"
        );
        assert_eq!(
            gate.review(&pass.report["cases"][0]["vision"], pass.clear, 300, &after)
                .unwrap(),
            Outcome::Approved
        );
        // Move the same corrected title to the left in a separate native
        // scratch revision. A factual claim of centered must be refused,
        // while accurate subjective criticism remains legitimate.
        let NativeOutcome::Prepared(shifted)=dispatch::extend(&session,&grant,&repaired,&call(&session,&comp,"creative.edit",json!({"operation":{"kind":"property","property":"position","layer":title,"value":[470,360]}})),&AtomicBool::new(false)).unwrap()else{panic!("native left-offset title")};
        let false_claim = review(&shifted, &gate, true, false);
        let facts = &false_claim.report["cases"][0]["titleGeometryFacts"][0];
        println!("Measured left-offset title: {}", facts);
        assert_eq!(facts["horizontalCenter"], "leftOfCenter");
        assert!(!false_claim.clear);
        let contradictions = &false_claim.report["cases"][0]["geometryReviewContradictions"];
        assert!(
            contradictions
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v["field"] == "horizontalCenter"
                    && v["claimed"] == "centered"
                    && v["measured"] == "leftOfCenter")
        );
        let mut ledger = ReviewLedger::default();
        assert_eq!(
            ledger.assess(
                "same-render",
                contradictions,
                &false_claim.report["cases"][0]["vision"]
            ),
            ReviewDecision::RetryContradiction
        );
        assert_eq!(
            ledger.assess(
                "same-render",
                contradictions,
                &false_claim.report["cases"][0]["vision"]
            ),
            ReviewDecision::StopContradiction
        );
        let valid_critique = review(&shifted, &gate, false, true);
        assert!(
            valid_critique.report["cases"][0]["geometryReviewContradictions"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            valid_critique.report["cases"][0]["vision"]["development"]["focalHierarchy"],
            "revise"
        );
        let mut ledger = ReviewLedger::default();
        assert_eq!(
            ledger.assess(
                "valid-left",
                &json!([]),
                &valid_critique.report["cases"][0]["vision"]
            ),
            ReviewDecision::Proceed
        );
        assert_eq!(
            ledger.assess(
                "valid-left",
                &json!([]),
                &false_claim.report["cases"][0]["vision"]
            ),
            ReviewDecision::StopUnchangedJudgment
        );
        assert_eq!(session.revision(), 0); // existing project unchanged; only test scratch
    }
}
