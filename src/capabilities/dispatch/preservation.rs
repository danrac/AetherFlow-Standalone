//! Host-captured preservation criteria; never accepted as a permission grant from a model.
use crate::{document::Document, error, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Property {
    Layer,
    SourceText,
    Typography,
    Position,
    Transform,
    Tracks,
    Effects,
    Masks,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Target {
    pub composition_id: String,
    pub layer_id: String,
    pub property: Property,
}
pub(super) struct Captured {
    target: Target,
    value: Value,
}
fn value(doc: &Document, target: &Target) -> Result<Value> {
    let layer = doc
        .compositions
        .iter()
        .find(|c| c.id == target.composition_id)
        .and_then(|c| c.layers.iter().find(|l| l.id == target.layer_id))
        .ok_or_else(|| error("PROTECTED_PROPERTY", "layer", "Protected layer is missing"))?;
    let text = layer
        .source
        .as_ref()
        .and_then(|id| crate::text::source(doc, id));
    let mut view = doc.clone();
    view.active_composition = Some(target.composition_id.clone());
    Ok(match target.property {
        Property::Layer => {
            json!({"layer":layer,"source":layer.source.as_ref().and_then(|id|doc.assets.iter().find(|a|a.id==*id)),"text":text,"material":crate::lighting::surface(doc,&layer.id),"lighting":crate::lighting::light(&view)})
        }
        Property::SourceText => json!(text.map(|t| t.content)),
        Property::Typography => {
            let mut value = serde_json::to_value(text).unwrap();
            if let Some(object) = value.as_object_mut() {
                object.remove("source");
                object.remove("content");
            }
            value
        }
        Property::Position => if let Some(rig)=crate::rigging::preservation_witness(doc,&layer.id){json!({"position":layer.position,"rigging":rig})}else{json!(layer.position)},
        Property::Transform => {
            let mut value=json!({"transform":layer.transform,"objectTransform":layer.object_transform,"parenting":crate::parenting::link(doc,&layer.id)});
            if let Some(rig)=crate::rigging::preservation_witness(doc,&layer.id){value["rigging"]=rig;}
            value
        }
        Property::Tracks => json!(layer.tracks),
        Property::Effects => json!(layer.effects),
        Property::Masks => json!(layer.masks),
    })
}
impl Captured {
    pub(super) fn new(doc: &Document, target: Target) -> Result<Self> {
        let value = value(doc, &target)?;
        Ok(Self { target, value })
    }
    pub(super) fn check(&self, doc: &Document) -> Result<()> {
        if value(doc, &self.target)? != self.value {
            return Err(error(
                "PROTECTED_PROPERTY",
                &self.target.layer_id,
                &format!(
                    "Protected {:?} changed; original host-captured requirements are authoritative",
                    self.target.property
                ),
            ));
        }
        Ok(())
    }
    pub(super) fn target(&self) -> &Target {
        &self.target
    }
}
