//! A bounded, style-only revision of one pending native design option.
use crate::agents::design_plan::{rgba, Design, Layer, OptionPlan};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeSet;

#[derive(Debug, Deserialize)]
#[serde(tag = "decision", rename_all = "camelCase", deny_unknown_fields)]
pub enum Revision {
    Revise { edits: Vec<StyleEdit> },
    Clarify { question: String },
}

#[derive(Debug, Deserialize)]
#[serde(tag = "target", rename_all = "camelCase", deny_unknown_fields)]
pub enum StyleEdit {
    Layer {
        index: usize,
        color: Option<String>,
        position: Option<[f64; 2]>,
        size: Option<f64>,
    },
    Panel {
        color: String,
    },
    Accent {
        color: String,
    },
    Flow {
        gap: f64,
    },
}

pub(super) fn context(option: &OptionPlan) -> Value {
    let layers: Vec<_> = option.layers.iter().enumerate().map(|(index, layer)| match layer {
        Layer::Rect { position, size, color, .. } => json!({
            "index":index,"kind":"rectangle","position":position,"dimensions":size,"color":color,
        }),
        Layer::Primitive { .. }=>json!({"index":index,"kind":"unsupported"}),
        Layer::Text { position, size, color, .. } => json!({
            "index":index,"kind":"text","position":position,"textSize":size,"color":color,
        }),
    }).collect();
    let flow = option.flow.as_ref().map(|flow| json!({
        "direction":flow.direction,"anchor":flow.anchor,"align":flow.align,"margin":flow.margin,"gap":flow.gap,
        "panelColor":flow.panel.as_ref().map(|panel| &panel.color),
        "accentColor":flow.accent.as_ref().map(|accent| &accent.color),
    }));
    json!({"canvas":option.size,"layers":layers,"flow":flow})
}

pub(super) fn schema(option: &OptionPlan) -> Value {
    let color = json!({"type":"string","pattern":"^#[0-9A-Fa-f]{6}([0-9A-Fa-f]{2})?$"});
    let mut styles = vec![json!({"type":"object","additionalProperties":false,
        "required":["target","index"],"properties":{
        "target":{"const":"layer"},"index":{"type":"integer","minimum":0,"maximum":option.layers.len().saturating_sub(1)},
        "color":color,"position":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"}},
        "size":{"type":"number","minimum":12,"maximum":192}
    }})];
    if let Some(flow) = &option.flow {
        styles.push(json!({"type":"object","additionalProperties":false,"required":["target","gap"],
            "properties":{"target":{"const":"flow"},"gap":{"type":"number","minimum":0,"maximum":128}}}));
        for (name, available) in [
            ("panel", flow.panel.is_some()),
            ("accent", flow.accent.is_some()),
        ] {
            if available {
                styles.push(json!({"type":"object","additionalProperties":false,"required":["target","color"],
                    "properties":{"target":{"const":name},"color":color}}));
            }
        }
    }
    let revise = json!({"type":"object","additionalProperties":false,"required":["decision","edits"],
        "properties":{"decision":{"const":"revise"},"edits":{"type":"array","minItems":1,"maxItems":24,"items":{"oneOf":styles}}}});
    json!({"oneOf":[revise,{"type":"object","additionalProperties":false,"required":["decision","question"],
        "properties":{"decision":{"const":"clarify"},"question":{"type":"string","minLength":1,"maxLength":300}}}]})
}

impl Revision {
    pub fn merge(self, previous: &Design, target: &str, brief: &str) -> Result<Design, String> {
        if Design::revision_target(brief, previous)? != target {
            return Err("The follow-up must identify the selected pending option.".into());
        }
        let edits = match self {
            Self::Revise { edits } if (1..=24).contains(&edits.len()) => edits,
            Self::Revise { .. } => {
                return Err("The cloud revision needs 1–24 style changes.".into())
            }
            Self::Clarify { question }
                if !question.trim().is_empty() && question.chars().count() <= 300 =>
            {
                return Err(question)
            }
            Self::Clarify { .. } => {
                return Err("Clarify which supported visual properties should change.".into())
            }
        };
        let mut result = previous.clone();
        let option = result
            .options
            .iter_mut()
            .find(|option| option.id == target)
            .ok_or("The selected option no longer exists.")?;
        let mut seen = BTreeSet::new();
        for edit in edits {
            let property = match &edit {
                StyleEdit::Layer { index, .. } => (0, *index),
                StyleEdit::Panel { .. } => (1, 0),
                StyleEdit::Accent { .. } => (2, 0),
                StyleEdit::Flow { .. } => (3, 0),
            };
            if !seen.insert(property) {
                return Err("The cloud revision listed one target more than once.".into());
            }
            match edit {
                StyleEdit::Layer {
                    index,
                    color,
                    position,
                    size,
                } => {
                    let layer = option
                        .layers
                        .get_mut(index)
                        .ok_or("The revision referenced a layer outside the selected option.")?;
                    if position.is_some()
                        && option.flow.is_some()
                        && matches!(&*layer, Layer::Text { .. })
                    {
                        return Err("Text placement in this option uses measured flow. Request a flow spacing adjustment.".into());
                    }
                    let (current_color, current_position) = match layer {
                        Layer::Text {
                            color,
                            position,
                            size: text_size,
                            ..
                        } => {
                            if let Some(size) = size {
                                *text_size = size;
                            }
                            (color, position)
                        }
                        Layer::Rect {
                            color, position, ..
                        } if size.is_none() => (color, position),
                        Layer::Primitive { .. }=>return Err("Compound motion is only available in the isolated local design experiment.".into()),
                        Layer::Rect { .. } => {
                            return Err(
                                "Text size is only available on existing text layers.".into()
                            )
                        }
                    };
                    if let Some(color) = color {
                        rgba(&color)?;
                        *current_color = color;
                    }
                    if let Some(position) = position {
                        *current_position = position;
                    }
                }
                StyleEdit::Panel { color } => {
                    rgba(&color)?;
                    option
                        .flow
                        .as_mut()
                        .and_then(|flow| flow.panel.as_mut())
                        .ok_or("The selected option has no measured panel.")?
                        .color = color;
                }
                StyleEdit::Accent { color } => {
                    rgba(&color)?;
                    option
                        .flow
                        .as_mut()
                        .and_then(|flow| flow.accent.as_mut())
                        .ok_or("The selected option has no measured accent.")?
                        .color = color;
                }
                StyleEdit::Flow { gap } => {
                    option
                        .flow
                        .as_mut()
                        .ok_or("The selected option has no measured flow.")?
                        .gap = gap;
                }
            }
        }
        result.changed_options = vec![target.into()];
        result.copy_edits.clear();
        result.message = "Cloud style revision awaiting native preview and approval.".into();
        result.validate_revision_target(previous, brief)?;
        Ok(result)
    }
}
