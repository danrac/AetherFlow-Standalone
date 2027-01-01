//! Host execution observations and material-state guard; never model authority.
use serde_json::{json, Value};
use std::collections::BTreeMap;
#[derive(Clone)]
pub(super) struct Call {
    pub intent: String,
    pub capability: String,
    pub arguments: Value,
}
impl Call {
    pub fn key(&self) -> String {
        crate::creative_knowledge::content_sha256(
            &serde_json::to_vec(&(&self.capability, &self.arguments)).expect("validated action"),
        )
    }
    pub fn composition(&self) -> &str {
        self.arguments["compositionId"]
            .as_str()
            .expect("validated composition call")
    }
    pub fn layer(&self) -> Option<&str> {
        let operation = &self.arguments["operation"];
        operation["layer"]
            .as_str()
            .or_else(|| operation["id"].as_str())
    }
    pub fn summary(&self) -> Value {
        json!({"capability":self.capability,"operationKind":self.arguments["operation"]["kind"],"argumentsSha256":self.key(),"compositionId":self.composition(),"layerId":self.layer()})
    }
}
pub(super) enum Probe {
    Before(Call),
    Replay { call: Call, existing: String },
    After {
        call: Call,
        before: String,
        changed: bool,
        rejected: Option<Value>,
    },
}
impl Probe {
    pub fn call(&self) -> &Call {
        match self {
            Self::Before(call) | Self::Replay { call, .. } | Self::After { call, .. } => call,
        }
    }
    pub fn target_layer(&self) -> Option<&str> {
        match self {
            Self::Replay { existing, .. } => Some(existing),
            _ => self.call().layer(),
        }
    }
}

fn create_intent(call: &Call) -> Option<(String, Value)> {
    if call.capability != "creative.edit" { return None; }
    let mut operation = call.arguments["operation"].clone();
    // The explicit Duplicate tool is never treated as a replay. Batches keep
    // their separate transactional reference rules.
    if !matches!(operation["kind"].as_str(), Some("text" | "shape" | "path" | "instance")) {
        return None;
    }
    operation.as_object_mut()?.remove("id");
    Some((call.composition().to_owned(), operation))
}

struct CreatedLayer {
    intent: (String, Value),
    id: String,
}

#[derive(Default)]
pub(super) struct Control {
    pub snapshot: Value,
    pub last_outcome: Value,
    pub active: Option<(Call, String)>,
    blocked: BTreeMap<String, (String, bool)>,
    created: Vec<CreatedLayer>,
    pub suppressed_create_kind: Option<String>,
}
impl Control {
    pub fn completed_creates(&self, composition: &str) -> Vec<Value> {
        self.created.iter().filter(|row| row.intent.0 == composition)
            .map(|row| json!({"kind":row.intent.1["kind"],"name":row.intent.1["name"],"layerId":row.id}))
            .collect()
    }

    pub fn existing_for_create(&self, call: &Call) -> Option<&str> {
        let intent = create_intent(call)?;
        self.created.iter().find(|row| row.intent == intent).map(|row| row.id.as_str())
    }

    pub fn record_verified_create(&mut self, call: &Call) {
        if self.last_outcome["materialChanged"] != true { return; }
        self.suppressed_create_kind = None;
        // A compound construction is verified from the authoritative roster,
        // not the model's reported list or the new preview ID. Record each
        // native create independently so Animator can address its real ID.
        if call.capability=="creative.edit" && call.arguments["operation"]["kind"]=="batch" {
            let Some(operations)=call.arguments["operation"]["operations"].as_array() else {return;};
            for operation in operations {
                let component=Call {intent:call.intent.clone(),capability:call.capability.clone(),
                    arguments:json!({"compositionId":call.composition(),"operation":operation})};
                let Some(intent)=create_intent(&component) else {continue;};
                let Some(id)=operation["id"].as_str() else {continue;};
                if self.snapshot["editableLayers"].as_array().into_iter().flatten().any(|l| l["id"]==id) {
                    // Different IDs may intentionally draw identical repeated motifs.
                    self.created.retain(|row| row.intent.0!=call.composition() || row.id!=id);
                    self.created.push(CreatedLayer{intent,id:id.into()});
                }
            }
            return;
        }
        let Some(intent) = create_intent(call) else { return; };
        let Some(id) = call.layer().filter(|id|
            self.snapshot["target"]["layerId"].as_str() == Some(*id)
                && self.snapshot["target"]["exists"] == true) else { return; };
        self.created.retain(|row| row.intent != intent);
        self.created.push(CreatedLayer { intent, id: id.into() });
    }

    pub fn forget_created_layer(&mut self, composition: &str, id: &str) {
        self.created.retain(|row| row.intent.0 != composition || row.id != id);
    }

    pub fn context(&self) -> Value {
        json!({"state":self.snapshot,"lastEditOutcome":self.last_outcome,"meaning":"Host-owned native facts, independent of truncated history. A new preview ID is not material progress. Omitted inventory is unknown. A confirmed missing-target or ineffective edit is stopped while its exact native target state is unchanged; choose fresh inspection/replanning or a different needed operation."})
    }
    pub fn check(&mut self, call: &Call, fingerprint: &str) -> Result<bool, String> {
        match self.blocked.get_mut(&call.key()) {
            Some((old, offered)) if old.as_str() == fingerprint => {
                if !*offered {
                    *offered = true;
                    return Ok(false);
                }
                Err("NO_PROGRESS: equivalent rejected or ineffective edit repeated against unchanged native target state after a recovery opportunity; no repeated edit dispatched".into())
            }
            _ => Ok(true),
        }
    }
    pub fn complete(
        &mut self,
        call: &Call,
        before: &str,
        reported_changed: bool,
        rejected: Option<&Value>,
    ) -> Result<(), String> {
        let after = self.snapshot["target"]["fingerprint"]
            .as_str()
            .ok_or("Missing authoritative target fingerprint")?;
        let changed = before != after;
        if (!reported_changed || rejected.is_some()) && changed {
            return Err(
                "NATIVE_STATE_CONFLICT: rejected/no-op operation changed its target material state"
                    .into(),
            );
        }
        let disposition = if rejected.is_some() {
            "rejected"
        } else if changed {
            "changed"
        } else {
            "noOp"
        };
        // An absent target is confirmed by the owner, not inferred from a truncated
        // inventory. Other rejection reasons may depend on resources outside this
        // target; they retain the existing bounded recovery instead of a false ban.
        let persistent = rejected.is_none_or(|error| {
            error["code"] == "MISSING_OBJECT"
                && error["path"] == "layer"
                && self.snapshot["target"]["scope"] == "layer"
                && self.snapshot["target"]["exists"] == false
        });
        if !changed && persistent {
            if self.blocked.len() >= 128 && !self.blocked.contains_key(&call.key()) {
                return Err("Execution guard capacity exhausted".into());
            }
            self.blocked
                .insert(call.key(), (after.to_owned(), rejected.is_some()));
        }
        self.last_outcome = json!({"action":call.summary(),"disposition":disposition,"nativeReportedChanged":reported_changed,"materialChanged":changed,"beforeTargetFingerprint":before,"afterTargetFingerprint":after,"error":rejected,"sessionId":self.snapshot["sessionId"],"revision":self.snapshot["revision"],"previewId":self.snapshot["previewId"]});
        Ok(())
    }
}

#[cfg(test)]
mod intent_tests {
    use super::*;

    fn call(comp: &str, kind: &str, id: &str, name: &str, x: i32) -> Call {
        Call { intent:"author a design element".into(), capability:"creative.edit".into(),
            arguments:json!({"compositionId":comp,"operation":{
                "kind":kind,"id":id,"name":name,"position":[x,120]
            }}) }
    }

    #[test]
    fn construction_records_only_layers_in_the_native_roster() {
        let call=Call {intent:"whole block-in".into(),capability:"creative.edit".into(),arguments:json!({
            "compositionId":"scratch","operation":{"kind":"batch","operations":[
                {"kind":"text","id":"title","name":"Title"},
                {"kind":"shape","id":"plate","name":"Plate"},
                {"kind":"shape","id":"missing","name":"Missing"}]}})};
        let mut state=Control::default();
        state.snapshot=json!({"editableLayers":[{"id":"plate"},{"id":"title"}]});
        state.record_verified_create(&call);
        assert!(state.completed_creates("scratch").is_empty());
        state.last_outcome=json!({"materialChanged":true});
        state.record_verified_create(&call);
        assert_eq!(state.completed_creates("scratch"),vec![json!({"kind":"text","name":"Title","layerId":"title"}),json!({"kind":"shape","name":"Plate","layerId":"plate"})]);
        assert!(state.completed_creates("different").is_empty());
    }

    #[test]
    fn verified_creates_reuse_the_native_layer_only_for_the_same_scoped_intent() {
        for (kind, name) in [("text","Seed Vault"),("shape","Signal frame")] {
            let a=call("scratch",kind,"first",name,20);
            let repeated=call("scratch",kind,"new",name,20);
            let mut state=Control::default();
            state.snapshot=json!({"target":{"layerId":"first","exists":true}});
            state.record_verified_create(&a);
            assert!(state.existing_for_create(&repeated).is_none());
            state.last_outcome=json!({"materialChanged":true});
            state.record_verified_create(&a);
            assert_eq!(state.existing_for_create(&repeated),Some("first"));
            assert_eq!(state.completed_creates("scratch")[0]["layerId"],"first");
            assert!(state.existing_for_create(&call("other",kind,"new",name,20)).is_none());
            assert!(state.existing_for_create(&call("scratch",kind,"new",name,40)).is_none());
            assert!(state.existing_for_create(&call("scratch","duplicate","new",name,20)).is_none());
            state.forget_created_layer("scratch","first");
            assert!(state.existing_for_create(&repeated).is_none());
        }
    }
}
