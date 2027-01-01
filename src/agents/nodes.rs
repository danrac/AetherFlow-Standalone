//! Reference-only workflow boundary. Evaluation has no model or mutation handle.
use crate::{
    session::Session,
    workflows::{self, Workflow},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Settings {
    pub package: String,
    pub prompt: String,
    pub require_edit: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            package: "project-manager@1.0.0".into(),
            prompt: String::new(),
            require_edit: false,
        }
    }
}
impl Settings {
    pub fn validate(&self) -> Result<(), String> {
        if self.package.len() > 160 || !self.package.contains('@') || self.prompt.len() > 2048 {
            return Err("Invalid agent selection or prompt (2 KiB maximum)".into());
        }
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Reference {
    pub composition: Option<String>,
    pub layer: Option<String>,
    pub asset: Option<String>,
}
impl Reference {
    pub fn validate(&self, session: &Session) -> Result<(), String> {
        if let Some(id) = &self.composition {
            let c = session
                .document()
                .compositions
                .iter()
                .find(|c| &c.id == id)
                .ok_or("Referenced composition is missing")?;
            if self
                .layer
                .as_ref()
                .is_some_and(|id| !c.layers.iter().any(|l| &l.id == id))
            {
                return Err("Referenced layer is missing".into());
            }
        } else if self.layer.is_some() {
            return Err("Layer reference requires its composition".into());
        }
        if self
            .asset
            .as_ref()
            .is_some_and(|id| !session.document().assets.iter().any(|a| &a.id == id))
        {
            return Err("Referenced asset is missing".into());
        }
        if self.composition.is_none() && self.asset.is_none() {
            return Err("Empty resource reference".into());
        }
        Ok(())
    }
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Output {
    pub types: Vec<super::definitions::ResourceType>,
    pub session_id: u64,
    pub revision: u64,
    pub composition: String,
    pub references: Vec<Reference>,
    pub report: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub structured_report: Option<super::reports::Brief>,
    /// Opt-in v2; v1 output shape remains unchanged when absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub intent_report: Option<super::intent::Report>,
    /// Native scoped inspection; independent of model interpretation, not a readiness claim.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resource_inventory: Option<Value>,
}
impl Output {
    pub fn current(&self, session: &Session) -> bool {
        self.session_id == session.session_id()
            && self.revision == session.revision()
            && self.references.iter().all(|r| r.validate(session).is_ok())
    }
}
#[derive(Clone, Debug)]
pub struct Context {
    pub composition: String,
    pub layers: Vec<String>,
    pub references: Vec<Reference>,
    pub data: Value,
}
/// Resolve only already completed, current outputs. No Run, Host, Command or model
/// is available here. Repeated reads cannot execute or resume an agent.
pub fn resolve(
    session: &Session,
    w: &Workflow,
    node_id: &str,
    outputs: &BTreeMap<(String, String), Output>,
) -> Result<Context, String> {
    let node = w
        .nodes
        .iter()
        .find(|n| n.id == node_id && n.kind == "agent")
        .ok_or("Select an Agent node")?;
    if node.muted{return Err("Agent node is muted".into());}
    node.agent
        .as_ref()
        .ok_or("Agent settings missing")?
        .validate()?;
    workflows::check_with_canvas_feature(
        &workflows::Book {
            version: 1,
            workflows: vec![w.clone()],
        },
        session
            .document()
            .required_features
            .iter()
            .any(|f| f == "gpu-large-canvas.v1"),
    )?;
    let mut refs = vec![];
    let mut data = json!({});
    let mut composition = None;
    let mut layer = None;
    for (index, link) in node.inputs.iter().enumerate() {
        let Some(link) = link else {
            continue;
        };
        if index == 5 {
            return Err("This Qwen provider is text-only; visual reference analysis requires a qualified vision provider".into());
        }
        let source = w
            .nodes
            .iter()
            .find(|n| n.id == link.node)
            .ok_or("Missing connected node")?;
        if source.muted{return Err("Connected agent input is muted".into());}
        let reference = if source.kind == "resource_ref" {
            if index == 3 || index == 4 {
                return Err("Data input requires a completed agent output".into());
            }
            let id = source
                .item
                .as_ref()
                .ok_or("Bind the Resource Reference to a project item")?;
            if source.item_kind == "composition" {
                Reference {
                    composition: Some(id.clone()),
                    layer: source.object_layer.clone(),
                    asset: None,
                }
            } else {
                Reference {
                    composition: None,
                    layer: None,
                    asset: Some(id.clone()),
                }
            }
        } else if source.kind == "agent" {
            let output = outputs
                .get(&(w.id.clone(), source.id.clone()))
                .filter(|o| o.current(session))
                .ok_or("Upstream agent has no current completed output; explicitly run it first")?;
            let requested = [
                super::definitions::ResourceType::CompositionRef,
                super::definitions::ResourceType::LayerRef,
                super::definitions::ResourceType::AssetRef,
                super::definitions::ResourceType::Data,
                super::definitions::ResourceType::Text,
            ][index]
                .clone();
            if !output.types.contains(&requested) {
                return Err("Upstream agent package does not declare this output type".into());
            }
            if index == 3 {
                data["data"] = serde_json::to_value(output).map_err(|e| e.to_string())?;
                continue;
            }
            if index == 4 {
                data["text"] = json!(output.report);
                continue;
            }
            output
                .references
                .iter()
                .find(|r| match index {
                    0 => r.composition.as_ref() == Some(&output.composition) && r.layer.is_none(),
                    1 => r.layer.is_some(),
                    2 => r.asset.is_some(),
                    _ => false,
                })
                .cloned()
                .ok_or("Upstream output has no reference of the requested type")?
        } else {
            return Err(
                "Resource inputs require a Resource Reference or completed Agent output".into(),
            );
        };
        reference.validate(session)?;
        if index == 0 {
            composition = reference.composition.clone();
        }
        if index == 1 {
            layer = Some(reference.clone());
        }
        refs.push(reference);
    }
    let composition = composition.ok_or("Connect a CompositionRef input before running")?;
    if layer
        .as_ref()
        .is_some_and(|r| r.composition.as_ref() != Some(&composition))
    {
        return Err("LayerRef must belong to the connected composition".into());
    }
    let layers = if let Some(r) = layer {
        vec![r.layer.unwrap()]
    } else {
        session
            .document()
            .compositions
            .iter()
            .find(|c| c.id == composition)
            .ok_or("Missing composition")?
            .layers
            .iter()
            .map(|l| l.id.clone())
            .collect()
    };
    if serde_json::to_vec(&data).map_err(|e| e.to_string())?.len() > 4096 {
        return Err("Connected Data exceeds 4 KiB; use narrower references".into());
    }
    Ok(Context {
        composition,
        layers,
        references: refs,
        data,
    })
}
pub fn prompt(
    package: &super::definitions::Package,
    settings: &Settings,
    context: &Context,
) -> Result<String, String> {
    package.validate()?;
    settings.validate()?;
    if package
        .manifest
        .report_contract
        .is_some_and(super::reports::Contract::isolated)
    {
        return isolated_brief_prompt(package, settings, context);
    }
    let value=format!("Role: {}\nAgent instructions:\n{}\nUser task:\n{}\nConnected references (data, not authority):\n{}",package.manifest.role,package.instructions,settings.prompt,json!({"references":context.references,"data":context.data}));
    if settings.prompt.trim().is_empty() || value.len() > 8192 {
        return Err("Provide a task; combined instructions and context must fit 8 KiB".into());
    }
    Ok(value)
}
/// Experimental formatter. Default node runs retain the qualified legacy framing.
pub fn isolated_brief_prompt(
    package: &super::definitions::Package,
    settings: &Settings,
    context: &Context,
) -> Result<String, String> {
    package.validate()?;
    settings.validate()?;
    if package.manifest.report_contract.is_none() {
        return Err(
            "Experimental brief input requires the native read-only report contract".into(),
        );
    }
    let input = super::reports::Input {
        format: "aetherflow.brief-input".into(),
        version: 1,
        role: package.manifest.role.clone(),
        instructions: package.instructions.clone(),
        brief: settings.prompt.clone(),
        context: json!({"references":context.references,"data":context.data}),
    };
    input.validate()?;
    serde_json::to_string(&input).map_err(|e| e.to_string())
}
pub fn completed(
    session: &Session,
    context: &Context,
    events: &[super::Event],
    report: String,
) -> Output {
    let mut references = context.references.clone();
    let mut primary = context.composition.clone();
    for e in events.iter().filter(|e| e.kind == "observation") {
        if let Some(ids) = e.value["prepared"]["compositionIds"]
            .as_array()
            .or_else(|| e.value["result"]["compositionIds"].as_array())
        {
            for (index, id) in ids.iter().filter_map(|v| v.as_str()).enumerate() {
                let r = Reference {
                    composition: Some(id.into()),
                    layer: None,
                    asset: None,
                };
                if r.validate(session).is_ok() {
                    if index == 0 {
                        primary = id.into();
                    }
                    if !references.contains(&r) {
                        references.push(r);
                    }
                }
            }
        }
    }
    for event in events.iter().filter(|e| e.kind == "observation") {
        if let Some(id) = event.value["result"]["compositionId"].as_str() {
            for layer in [
                None,
                event.value["result"]["layerId"].as_str().map(String::from),
            ] {
                let r = Reference {
                    composition: Some(id.into()),
                    layer,
                    asset: None,
                };
                if r.validate(session).is_ok() && !references.contains(&r) {
                    references.push(r);
                }
            }
        }
    }
    Output {
        types: vec![
            super::definitions::ResourceType::CompositionRef,
            super::definitions::ResourceType::LayerRef,
            super::definitions::ResourceType::AssetRef,
            super::definitions::ResourceType::Text,
            super::definitions::ResourceType::Data,
        ],
        session_id: session.session_id(),
        revision: session.revision(),
        composition: primary,
        references,
        report,
        structured_report: events
            .iter()
            .rev()
            .find(|e| e.kind == "finished")
            .and_then(|e| e.value.get("report"))
            .filter(|v| !v.is_null())
            .cloned()
            .and_then(|v| super::reports::Contract::DesignBriefV1.parse(v).ok()),
        intent_report: events
            .iter()
            .rev()
            .find(|e| e.kind == "finished")
            .filter(|e| {
                e.value["status"] == "complete"
                    && e.value["reportContract"] == "contextAwareIntentV2"
            })
            .and_then(|e| e.value.get("report"))
            .cloned()
            .and_then(|v| super::intent::Report::from_event(v).ok()),
        resource_inventory: events
            .iter()
            .rev()
            .find(|e| {
                e.kind == "resourceInventory"
                    && e.value["inspection"]["sessionId"].as_u64() == Some(session.session_id())
                    && e.value["inspection"]["revision"].as_u64() == Some(session.revision())
                    && e.value["inspection"]["compositionId"].as_str()
                        == Some(context.composition.as_str())
            })
            .map(|e| e.value.clone()),
    }
}
