//! Typed, read-only caption evaluation. Publishing is a separate editor transaction.
use crate::{
    captions,
    document::Document,
    text::TextSource,
    workflows::{self, Book, Workflow},
};
#[derive(Clone, Debug, PartialEq)]
pub struct Value {
    pub layout: captions::Layout,
    pub source_composition: String,
    pub language: String,
    pub cues: Vec<captions::Cue>,
    pub style: TextSource,
}
pub fn evaluate(doc: &Document, w: &Workflow, node: &str) -> Result<Value, String> {
    workflows::check(&Book {
        version: 1,
        workflows: vec![w.clone()],
    })?;
    fn walk(doc: &Document, w: &Workflow, id: &str, depth: usize) -> Result<Value, String> {
        if depth > 64 {
            return Err("Caption graph depth exceeded".into());
        }
        let node = w
            .nodes
            .iter()
            .find(|n| n.id == id)
            .ok_or("Caption node missing")?;
        if node.muted { return Err(format!("{} is muted; Caption output unavailable",node.name)); }
        match node.kind.as_str() {
            "captions" => {
                let source = node.item.as_ref().ok_or("Choose a source composition")?;
                let track = captions::read_for(doc, source)?;
                let (cues, language) = if node.mode == "current" || node.mode == track.language {
                    (track.cues, track.language)
                } else {
                    (
                        track
                            .versions
                            .get(&node.mode)
                            .ok_or("Saved caption language missing")?
                            .cues
                            .clone(),
                        node.mode.clone(),
                    )
                };
                if cues.is_empty() {
                    return Err("Source composition has no saved captions".into());
                }
                Ok(Value {
                    source_composition: source.clone(),
                    cues,
                    language,
                    style: track.style,
                    layout: track.layout,
                })
            }
            "caption_style" | "caption_publish" => {
                let input = node
                    .inputs
                    .first()
                    .and_then(Option::as_ref)
                    .ok_or("Connect a Captions input")?;
                let mut value = walk(doc, w, &input.node, depth + 1)?;
                if node.kind == "caption_style" {
                    value.style = node.caption_style.clone().ok_or("Caption style missing")?;
                }
                Ok(value)
            }
            _ => Err("Expected a typed caption node".into()),
        }
    }
    walk(doc, w, node, 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn typed_caption_values_are_live_and_source_preserving() {
        let mut doc = crate::editor::blank();
        let source = doc.composition().id.clone();
        let mut track = captions::Track {
            cues: vec![captions::Cue {
                id: "cue-1".into(),
                start_ms: 0,
                end_ms: 1000,
                text: "Original".into(),
            }],
            ..Default::default()
        };
        captions::store(&mut doc, &track).unwrap();
        let mut w = workflows::new_workflow("caption-workflow", "Captions");
        let mut input = workflows::new_node(&w, "captions");
        workflows::bind(&doc, &mut input, &source).unwrap();
        let source_id = input.id.clone();
        w.nodes.push(input);
        let mut style = workflows::new_node(&w, "caption_style");
        style.caption_style.as_mut().unwrap().size = 32.;
        let style_id = style.id.clone();
        w.nodes.push(style);
        workflows::connect(
            &mut w,
            &style_id,
            0,
            Some(workflows::Link {
                node: source_id.clone(),
                port: "Captions".into(),
            }),
        )
        .unwrap();
        let before = serde_json::to_value(&doc).unwrap();
        let value = evaluate(&doc, &w, &style_id).unwrap();
        assert_eq!(value.style.size, 32.);
        assert_eq!(serde_json::to_value(&doc).unwrap(), before);
        track.cues[0].text = "Corrected".into();
        captions::store(&mut doc, &track).unwrap();
        assert_eq!(
            evaluate(&doc, &w, &style_id).unwrap().cues[0].text,
            "Corrected"
        );
        let output = workflows::new_node(&w, "image_output");
        let output_id = output.id.clone();
        w.nodes.push(output);
        let original = w.clone();
        assert!(workflows::connect(
            &mut w,
            &output_id,
            0,
            Some(workflows::Link {
                node: style_id.clone(),
                port: "Captions".into()
            })
        )
        .is_err());
        assert_eq!(w, original);
        assert!(workflows::connect(
            &mut w,
            &style_id,
            0,
            Some(workflows::Link {
                node: style_id.clone(),
                port: "Captions".into()
            })
        )
        .is_err());
        let encoded = serde_json::to_vec(&w).unwrap();
        let restored = serde_json::from_slice(&encoded).unwrap();
        assert_eq!(
            evaluate(&doc, &w, &style_id).unwrap(),
            evaluate(&doc, &restored, &style_id).unwrap()
        );
        w.nodes[0].item = Some("missing".into());
        assert!(evaluate(&doc, &w, &style_id)
            .unwrap_err()
            .contains("missing"));
    }
}
