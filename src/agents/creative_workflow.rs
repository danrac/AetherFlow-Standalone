//! Host-owned stages for scoped creative work. One reasoner; no new authority.
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stage {
    Designer,
    Animator,
    Reviewer,
    Repair,
}

impl Stage {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Designer => "Designer",
            Self::Animator => "Animator",
            Self::Reviewer => "Reviewer",
            Self::Repair => "Designer repair",
        }
    }
}

pub(super) struct Flow {
    pub stage: Stage,
    pub motion_required: bool,
    pub motion_verified: bool,
    pub repeats: u32,
    pub repair_used: bool,
    pub repair_sent: bool,
    pub repair_layer: Option<String>,
    pub repair_evidence: Option<Value>,
}
impl Flow {
    pub fn new(brief: &str) -> Self {
        let words: Vec<_> = brief.split(|c: char| !c.is_alphabetic())
            .filter(|word| !word.is_empty()).map(str::to_lowercase).collect();
        let is_motion = |w: &str| matches!(w, "animate" | "animated" | "animation" | "animating" | "keyframe" | "keyframes");
        let motion_required = words.iter().enumerate().any(|(i, word)|
            is_motion(word) && !words[i.saturating_sub(3)..i].iter()
                .any(|w| matches!(w.as_str(), "no" | "not" | "without" | "never" | "avoid" | "skip")));
        Self { stage: Stage::Designer, motion_required, motion_verified: false,
            repeats: 0, repair_used: false, repair_sent: false, repair_layer: None, repair_evidence: None }
    }
    pub fn permits_motion_finish(&self) -> bool {
        !self.motion_required || self.motion_verified
    }
    pub fn designer_stalled(&mut self) -> bool {
        self.repeats += 1;
        self.stage == Stage::Designer && self.repeats >= 2
    }
}

// Isolated baseline: a prepared draft is enough to start motion. This is a
// scheduling decision, not evidence that the design passes render review.
pub(super) fn handoff_design_budget(verified_layers: usize, elapsed_seconds: u64) -> bool {
    verified_layers >= 3 || (verified_layers >= 2 && elapsed_seconds >= 180)
}

pub(super) fn animator_budget_with_review_reserve(remaining_seconds: u64) -> u64 {
    remaining_seconds.saturating_sub(100)
}

pub(super) const ANIMATOR_PROPERTIES: [&str; 4] = ["position", "scale", "rotation", "opacity"];

pub(super) fn animator_track_supported(operation: &Value) -> bool {
    operation["kind"] == "track" && operation["track"]["property"].as_str()
        .is_some_and(|property| ANIMATOR_PROPERTIES.contains(&property))
}

/// One receipt format for all reasoning roles. Previously prepared work is
/// not the same as a successful edit for the current request.
pub(super) fn rejection_feedback(error: &Value, verified_preview: Option<u64>) -> Value {
    let path=error["path"].as_str().map(|text|text.chars().take(160).collect::<String>());
    let expected=error["expected"].as_str().or(error["message"].as_str())
        .map(|text|text.chars().take(420).collect::<String>());
    serde_json::json!({
        "status":"rejected","code":error["code"],"field":path,
        "rejectedValue":error["rejectedValue"].as_str().map(|v|v.chars().take(100).collect::<String>()),
        "expected":expected,
        "acceptedByThisAttempt":false,
        "lastVerifiedScratchPreviewId":verified_preview,
        "nativeStateUnchanged":error["nativeOutcome"]["materialChanged"].as_bool().map(|changed|!changed)
    })
}

/// Catch the normalized-vs-byte alpha mix-up in new text, before rendering.
pub(super) fn ambiguous_text_alpha(operation: &Value) -> Option<String> {
    fn single(operation:&Value, prefix:&str) -> Option<String> {
        if operation["kind"]=="text" && operation["style"]["color"][3].as_u64()==Some(1) {
            return Some(format!("{prefix}.style.color[3]"));
        }
        None
    }
    if operation["kind"]=="batch" {
        return operation["operations"].as_array()?.iter().enumerate()
            .find_map(|(i,op)|single(op,&format!("operation.operations[{i}]")));
    }
    single(operation,"operation")
}

/// In the isolated creation flow, resolve the legacy 0–1 alpha mix-up
/// explicitly. Native opacity remains independently and deliberately editable.
pub(super) fn initialize_visible_text(operation: &mut Value) -> Vec<String> {
    let mut initialized=Vec::new();
    if operation["kind"]=="batch" {
        if let Some(items)=operation["operations"].as_array_mut() {
            for (i,item) in items.iter_mut().enumerate() {
                if item["kind"]=="text" && item["style"]["color"][3].as_u64()==Some(1) {
                    item["style"]["color"][3]=serde_json::json!(255);
                    initialized.push(format!("operation.operations[{i}].style.color[3]"));
                }
            }
        }
    } else if let Some(path)=ambiguous_text_alpha(operation) {
        operation["style"]["color"][3]=serde_json::json!(255);
        initialized.push(path);
    }
    initialized
}

pub(super) fn editable_target(operation: &Value, roster: &Value) -> bool {
    let kind=operation["kind"].as_str().unwrap_or_default();
    if kind=="batch" {
        // Batches may refer to IDs created earlier in the same transaction;
        // native sequential type validation handles those references.
        return true;
    }
    let Some(id)=operation["layer"].as_str() else { return true; };
    if !matches!(kind,"textContent"|"textStyle"|"track") { return true; }
    roster.as_array().into_iter().flatten().any(|layer| layer["id"]==id
        && match kind {
            "textContent"|"textStyle"=>layer["editableText"]==true,
            "track"=>layer["canAnimate2d"]==true,
            _=>false,
        })
}

/// Only a single corroborated clipping issue on one verified authored layer
/// qualifies for repair. Do not rewrite an animated position track or its pivot.
pub(super) fn repair_candidate(review:&Value, roster:&Value, authored:&[Value]) -> Option<(String,Value)> {
    let cases=review["cases"].as_array()?;
    let [case]=cases.as_slice() else {return None;};
    if review["nativeClear"]!=true || case["vision"]["finding"]!="clipping" {return None;}
    let issues=case["nativeIssues"].as_array()?;
    let mut items=issues.iter().filter(|i|i["code"]=="OUTSIDE_COMPOSITION");
    let issue=items.next()?;
    let id=issue["layerId"].as_str()?;
    if items.any(|other|other["layerId"]!=id)
        || !authored.iter().any(|a|a["layerId"]==id)
        || !roster.as_array()?.iter().any(|r|r["id"]==id && r["canAnimate2d"]==true && r["positionAnimated"]==false) {
        return None;
    }
    let shown=issues.iter().filter(|i|i["code"]=="OUTSIDE_COMPOSITION" && i["layerId"]==id && i["frame"].as_i64().is_some_and(|f| f>0)).collect::<Vec<_>>();
    // A single opening-frame excursion may be intentional. Require evidence
    // beyond frame zero, and only allow a static 2D translation.
    let evidence=shown.first()?;
    Some((id.to_owned(),(*evidence).clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn isolated_handoff_preserves_review_time() {
        assert!(!handoff_design_budget(1, 560));
        assert!(!handoff_design_budget(2, 179));
        assert!(handoff_design_budget(2, 180));
        assert!(handoff_design_budget(3, 120));
        assert_eq!(animator_budget_with_review_reserve(317), 217);
        assert_eq!(animator_budget_with_review_reserve(75), 0);
    }

    #[test]
    fn animated_brief_is_not_finishable_with_static_design() {
        let mut flow=Flow::new("Design and animate a quiet botanical opener.");
        assert!(!flow.permits_motion_finish());
        assert!(!flow.designer_stalled());
        assert!(flow.designer_stalled());
        flow.motion_verified=true;
        assert!(flow.permits_motion_finish());
        assert!(Flow::new("Design a title card, do not animate it.").permits_motion_finish());
    }
    #[test]
    fn normalized_alpha_one_on_new_text_is_reported_at_the_exact_byte() {
        let bad=json!({"kind":"text","style":{"color":[0,0,0,1]}});
        assert_eq!(ambiguous_text_alpha(&bad).as_deref(),Some("operation.style.color[3]"));
        assert_eq!(ambiguous_text_alpha(&json!({"kind":"batch","operations":[bad]})).as_deref(),Some("operation.operations[0].style.color[3]"));
        assert!(ambiguous_text_alpha(&json!({"kind":"text","style":{"color":[0,0,0,255]}})).is_none());
        assert!(ambiguous_text_alpha(&json!({"kind":"shape","color":[0,0,0,1]})).is_none());
        let mut authored=json!({"kind":"batch","operations":[
            {"kind":"text","style":{"content":"Title","color":[3,17,24,1]}},
            {"kind":"text","style":{"content":"Ghost","color":[3,17,24,128]}},
            {"kind":"textStyle","style":{"color":[3,17,24,1]}}
        ]});
        assert_eq!(initialize_visible_text(&mut authored),vec!["operation.operations[0].style.color[3]"]);
        assert_eq!(authored["operations"][0]["style"]["color"],json!([3,17,24,255]));
        assert_eq!(authored["operations"][0]["style"]["content"],"Title");
        assert_eq!(authored["operations"][1]["style"]["color"][3],128);
        assert_eq!(authored["operations"][2]["style"]["color"][3],1);
    }

    #[test]
    fn rejection_distinguishes_bad_field_from_previous_valid_scratch() {
        let feedback=rejection_feedback(&json!({"code":"UNSUPPORTED_ANIMATOR_PROPERTY",
            "path":"operation.track.property","rejectedValue":"color",
            "expected":"Choose position, scale, rotation, or opacity.",
            "nativeOutcome":{"materialChanged":false}}), Some(9));
        assert_eq!(feedback["field"],"operation.track.property");
        assert_eq!(feedback["rejectedValue"],"color");
        assert_eq!(feedback["acceptedByThisAttempt"],false);
        assert_eq!(feedback["lastVerifiedScratchPreviewId"],9);
        assert_eq!(feedback["nativeStateUnchanged"],true);
        assert!(rejection_feedback(&json!({"code":"STALE"}),None)["nativeStateUnchanged"].is_null());
    }

    #[test]
    fn only_editable_targets_and_a_bounded_corroborated_repair_are_eligible() {
        let roster=json!([{"id":"word","canAnimate2d":true,"editableText":true,"positionAnimated":false},
            {"id":"plate","canAnimate2d":true,"editableText":false,"positionAnimated":true}]);
        assert!(editable_target(&json!({"kind":"textContent","layer":"word"}),&roster));
        assert!(!editable_target(&json!({"kind":"textContent","layer":"plate"}),&roster));
        assert!(!editable_target(&json!({"kind":"track","layer":"unknown"}),&roster));
        assert!(animator_track_supported(&json!({"kind":"track","track":{"property":"opacity"}})));
        assert!(!animator_track_supported(&json!({"kind":"track","track":{"property":"color"}})));
        assert!(!animator_track_supported(&json!({"kind":"track","track":{"property":"anchor"}})));
        let mut review=json!({"nativeClear":true,"cases":[{"vision":{"finding":"clipping"},
            "nativeIssues":[{"code":"OUTSIDE_COMPOSITION","layerId":"word","frame":15}]}]});
        let authored=vec![json!({"layerId":"word"}),json!({"layerId":"plate"})];
        assert_eq!(repair_candidate(&review,&roster,&authored).unwrap().0,"word");
        review["cases"][0]["nativeIssues"][0]["layerId"]=json!("plate");
        assert!(repair_candidate(&review,&roster,&authored).is_none());
        review["cases"][0]["nativeIssues"][0]["layerId"]=json!("word");
        review["cases"][0]["nativeIssues"][0]["frame"]=json!(0);
        assert!(repair_candidate(&review,&roster,&authored).is_none());
    }
}
