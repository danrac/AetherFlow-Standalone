//! Scoped semantic commands used by native tools and trusted integrations.
use super::Command;
use crate::{
    document::{Composition, Document, Time},
    error, Result,
};

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CompositionPatch {
    pub name: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<Time>,
    pub duration: Option<Time>,
}

pub fn layer_mut<'a>(
    doc: &'a mut Document,
    composition: &str,
    layer: &str,
) -> Result<&'a mut crate::document::Layer> {
    doc.compositions
        .iter_mut()
        .find(|c| c.id == composition)
        .and_then(|c| c.layers.iter_mut().find(|l| l.id == layer))
        .ok_or_else(|| error("MISSING_OBJECT", "layer", "Layer not found in composition"))
}

pub(super) fn apply(doc: &mut Document, command: &Command) -> Result<bool> {
    match command {
        Command::DuplicateComposition { source, id, name } => {
            crate::production::duplicate(doc, source, id, name)?
        }
        Command::RepairLowerThirdMasks {
            binding,
            composition,
        } => crate::production::repair_masks(doc, binding, composition)?,
        Command::FitLowerThird {
            binding,
            composition,
        } => crate::production::fit(doc, binding, composition)?,
        Command::CreateComposition {
            id,
            name,
            width,
            height,
            fps,
            duration,
        } => {
            doc.compositions.push(Composition {
                default_camera_reference: None,
                id: id.clone(),
                name: name.clone(),
                width: *width,
                height: *height,
                fps: fps.validated()?,
                duration: duration.validated()?,
                working_space: doc.composition().working_space.clone(),
                coverage: doc.composition().coverage.clone(),
                scene_samples: 1,
                render_engine: Default::default(),
                motion_blur: Default::default(),
                layer_order: vec![],
                layers: vec![],
            });
            crate::editor::feature(doc, "composition-instances.v1");
            if u64::from(*width) * u64::from(*height) > crate::document::MAX_PIXELS as u64 {
                crate::editor::feature(doc, "gpu-large-canvas.v1");
            }
        }
        Command::UpdateComposition { composition, patch } => {
            let c = doc
                .compositions
                .iter_mut()
                .find(|c| c.id == *composition)
                .ok_or_else(|| error("MISSING_OBJECT", "composition", "Composition not found"))?;
            if let Some(v) = &patch.name {
                c.name = v.clone();
            }
            let width=patch.width.unwrap_or(c.width);let height=patch.height.unwrap_or(c.height);
            let enrolled=crate::scene_render_settings::resize_projection(c,width,height)?;
            if let Some(v) = patch.fps {
                c.fps = v.validated()?;
            }
            if let Some(v) = patch.duration {
                c.duration = v.validated()?;
            }
            if u64::from(c.width) * u64::from(c.height) > crate::document::MAX_PIXELS as u64 {
                crate::editor::feature(doc, "gpu-large-canvas.v1");
            }
            if enrolled {crate::editor::feature(doc,crate::scene_render_settings::CAMERA_RESIZE_FEATURE);}
        }
        Command::RenameLayer {
            composition,
            layer,
            name,
        } => {
            layer_mut(doc, composition, layer)?.name = name.clone();
        }
        Command::SetLayerShape {
            composition,
            layer,
            shape,
        } => {
            let target = layer_mut(doc, composition, layer)?;
            if target.kind != "solid" || target.path_style.is_some() {
                return Err(error(
                    "UNSUPPORTED_PROPERTY",
                    "shape",
                    "Choose a solid layer without a vector-path source",
                ));
            }
            target.shape = shape.clone();
            if shape.is_some() {
                crate::editor::feature(doc, "shape-masks.v1");
            }
            if shape.as_ref().is_some_and(|s| s.kind == "bezier") {
                crate::editor::feature(doc, "bezier-paths.v1");
            }
        }
        Command::SetMaskShape {
            composition,
            layer,
            mask,
            shape,
        } => {
            let target = layer_mut(doc, composition, layer)?
                .masks
                .iter_mut()
                .find(|m| m.id.as_ref() == Some(mask))
                .ok_or_else(|| error("MISSING_OBJECT", "mask", "Stable mask ID not found"))?;
            target.shape = shape.clone();
            crate::editor::feature(doc, "shape-masks.v1");
            if shape.kind == "bezier" {
                crate::editor::feature(doc, "bezier-paths.v1");
            }
        }
        Command::SetTextContent { value } => crate::text::apply_content(doc, value)?,
        _ => return Ok(false),
    }
    Ok(true)
}
