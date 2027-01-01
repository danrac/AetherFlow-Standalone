//! A bounded reasoning artifact for the existing iterative Run. Plans confer no authority.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Plan {
    pub concept: String,
    pub objectives: Vec<String>,
    pub visual_hierarchy: Vec<String>,
    pub animation_strategy: String,
    pub steps: Vec<Step>,
    pub review_frames: Vec<i64>,
    pub completion_criteria: Vec<String>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Step {
    pub description: String,
    pub capabilities: Vec<String>,
    pub depends_on: Vec<usize>,
}
impl Plan {
    pub fn validate(&self, tools: &[Value]) -> Result<(), String> {
        let strings = |values: &[String]| {
            !values.is_empty()
                && values.len() <= 16
                && values
                    .iter()
                    .all(|v| !v.trim().is_empty() && v.len() <= 512)
        };
        if self.concept.trim().is_empty()
            || self.concept.len() > 2048
            || self.animation_strategy.len() > 1024
            || !strings(&self.objectives)
            || !strings(&self.visual_hierarchy)
            || !strings(&self.completion_criteria)
            || self.steps.is_empty()
            || self.steps.len() > 16
            || self.review_frames.len() > 16
            || self.review_frames.iter().any(|f| *f < 0)
            || serde_json::to_vec(self).map_err(|e| e.to_string())?.len() > 8192
        {
            return Err("Creative plan exceeds bounded text/step/frame limits".into());
        }
        for (index, step) in self.steps.iter().enumerate() {
            if step.description.trim().is_empty()
                || step.description.len() > 512
                || step.capabilities.len() > 8
                || step.depends_on.len() > 16
            {
                return Err(format!(
                    "Plan steps[{index}] exceeds description/capability/dependency limits"
                ));
            }
            if step
                .depends_on
                .iter()
                .any(|dependency| *dependency >= index)
            {
                return Err(format!(
                    "Plan steps[{index}].dependsOn must reference earlier zero-based step indices"
                ));
            }
            if let Some(id) = step.capabilities.iter().find(|id| {
                !tools.iter().any(|tool| {
                    tool["id"] == id.as_str()
                        && (tool["enabled"] != false || tool["schemaDiscoveryRequired"] == true)
                })
            }) {
                return Err(format!("Plan steps[{index}].capabilities contains an undiscovered or disabled native capability ID: {}. Use capability IDs from the discovered tool registry", id.chars().take(128).collect::<String>()));
            }
        }
        Ok(())
    }
    /// Refine the native plan schema with the same scoped IDs accepted by validation.
    pub fn action_schema_for(tools: &[Value]) -> Value {
        let mut schema = Self::action_schema();
        let ids = tools
            .iter()
            .filter(|tool| tool["enabled"] != false || tool["schemaDiscoveryRequired"] == true)
            .filter_map(|tool| tool["id"].as_str())
            .collect::<Vec<_>>();
        schema["properties"]["plan"]["properties"]["steps"]["items"]["properties"]
            ["capabilities"]["items"]["enum"] = json!(ids);
        schema
    }
    /// The isolated visual construction pipeline owns phase ordering and sampling.
    /// The model supplies creative thought, not a dependency graph or tool grants.
    pub fn host_scheduled_schema() -> Value {
        let mut schema=Self::action_schema();
        let plan=&mut schema["properties"]["plan"];
        plan["properties"].as_object_mut().unwrap().remove("reviewFrames");
        plan["required"].as_array_mut().unwrap().retain(|v|v!="reviewFrames");
        let steps=&mut plan["properties"]["steps"];
        steps["maxItems"]=json!(5);
        let step=&mut steps["items"];
        step["properties"].as_object_mut().unwrap().remove("dependsOn");
        step["properties"].as_object_mut().unwrap().remove("capabilities");
        step["required"]=json!(["description"]);
        schema
    }
    /// Plans are advisory, not executable. The native scheduler supplies safe
    /// ordering and representative sample frames, independent of model numbering.
    pub fn normalize_host_scheduled(value:&mut Value) {
        let plan=&mut value["plan"];
        if let Some(fields)=plan.as_object_mut(){fields.insert("reviewFrames".into(),json!([]));}
        if let Some(steps)=plan["steps"].as_array_mut(){
            for (i,step) in steps.iter_mut().enumerate(){
                if let Some(fields)=step.as_object_mut(){
                    fields.insert("capabilities".into(),json!([]));
                    fields.insert("dependsOn".into(),if i==0 {json!([])} else {json!([i-1])});
                }
            }
        }
    }
    pub fn action_schema() -> Value {
        let short = json!({"type":"string","minLength":1,"maxLength":512});
        let list = json!({"type":"array","minItems":1,"maxItems":16,"items":short});
        json!({"type":"object","additionalProperties":false,"required":["kind","plan"],"properties":{"kind":{"const":"plan"},"plan":{"type":"object","additionalProperties":false,"required":["concept","objectives","visualHierarchy","animationStrategy","steps","reviewFrames","completionCriteria"],"properties":{"concept":{"type":"string","minLength":1,"maxLength":2048},"objectives":list,"visualHierarchy":list,"animationStrategy":{"type":"string","maxLength":1024},"steps":{"type":"array","minItems":1,"maxItems":16,"items":{"type":"object","additionalProperties":false,"required":["description","capabilities","dependsOn"],"properties":{"description":short,"capabilities":{"type":"array","maxItems":8,"items":{"type":"string"}},"dependsOn":{"type":"array","maxItems":16,"items":{"type":"integer","minimum":0}}}}},"reviewFrames":{"type":"array","maxItems":16,"items":{"type":"integer","minimum":0}},"completionCriteria":list}}}})
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plan_is_bounded_and_cannot_invent_tools_or_future_dependencies() {
        let mut p = Plan {
            concept: "Original concept".into(),
            objectives: vec!["Legibility".into()],
            visual_hierarchy: vec!["Title then data".into()],
            animation_strategy: "Stagger then hold".into(),
            steps: vec![Step {
                description: "Inspect".into(),
                capabilities: vec!["composition.inspect".into()],
                depends_on: vec![],
            }],
            review_frames: vec![0, 30],
            completion_criteria: vec!["Editable and valid".into()],
        };
        let tools = vec![json!({"id":"composition.inspect"})];
        assert!(p.validate(&tools).is_ok());
        p.steps[0].depends_on.push(0);
        assert!(p.validate(&tools).is_err());
        assert!(p
            .validate(&tools)
            .unwrap_err()
            .contains("steps[0].dependsOn"));
        p.steps[0].depends_on.clear();
        p.steps[0].capabilities[0] = "shell.execute".into();
        assert!(p.validate(&tools).is_err());
        assert!(p.validate(&tools).unwrap_err().contains("shell.execute"));
    }
    #[test]
    fn host_scheduled_plan_keeps_design_and_does_not_retry_numbering() {
        let schema=Plan::host_scheduled_schema();
        assert!(schema["properties"]["plan"]["properties"]["reviewFrames"].is_null());
        assert_eq!(schema["properties"]["plan"]["properties"]["steps"]["items"]["required"],json!(["description"]));
        let mut value=json!({"kind":"plan","plan":{"concept":"Editorial title","objectives":["Strong hierarchy"],"visualHierarchy":["Title then image"],"animationStrategy":"Settle","steps":[{"description":"Construct","dependsOn":[0],"capabilities":["shell.execute"]},{"description":"Refine","dependsOn":[8,1]}],"completionCriteria":["Editable composition"]}});
        Plan::normalize_host_scheduled(&mut value);
        let p:Plan=serde_json::from_value(value["plan"].clone()).unwrap();
        assert_eq!(p.concept,"Editorial title"); assert!(p.validate(&[]).is_ok());
        assert_eq!(p.steps[1].depends_on,vec![0]);assert!(p.steps[0].capabilities.is_empty());
    }
    #[test]
    fn plan_schema_exposes_only_scoped_usable_native_capability_ids() {
        let tools = vec![
            json!({"id":"composition.inspect","enabled":true}),
            json!({"id":"creative.edit","enabled":false,"schemaDiscoveryRequired":true}),
            json!({"id":"shell.execute","enabled":false}),
        ];
        let schema = Plan::action_schema_for(&tools);
        assert_eq!(
            schema["properties"]["plan"]["properties"]["steps"]["items"]["properties"]
                ["capabilities"]["items"]["enum"],
            json!(["composition.inspect", "creative.edit"])
        );
    }
}
