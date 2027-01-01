//! Bounded production utilities over existing semantic commands and scratch Sessions.
//! No model, document owner, pixel implementation or commit authority lives here.
use crate::{
    document::{Document, Layer, Shape, Time},
    error,
    session::{Command, Session},
    Result,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
    path::Path,
};
fn conflict(message: &str) -> crate::Error {
    error("DESIGN_CONFLICT", "lowerThird", message)
}
fn comp<'a>(doc: &'a Document, id: &str) -> Result<&'a crate::document::Composition> {
    doc.compositions
        .iter()
        .find(|c| c.id == id)
        .ok_or_else(|| error("MISSING_OBJECT", "composition", id))
}
fn layer<'a>(doc: &'a Document, c: &str, id: &str) -> Result<&'a Layer> {
    comp(doc, c)?
        .layers
        .iter()
        .find(|l| l.id == id)
        .ok_or_else(|| error("MISSING_OBJECT", "layer", id))
}
pub fn mapped_layer(doc: &Document, source: &str, target: &str, id: &str) -> Result<String> {
    let index = comp(doc, source)?
        .layers
        .iter()
        .position(|l| l.id == id)
        .ok_or_else(|| error("MISSING_OBJECT", "layer", id))?;
    Ok(format!("{target}.l{index}"))
}
/// Shared UI/native command operation. Shared source assets remain shared until
/// the existing text fork-on-edit command replaces a copied layer's source.
pub fn duplicate(doc: &mut Document, source: &str, id: &str, name: &str) -> Result<()> {
    if id == source
        || doc.compositions.iter().any(|c| c.id == id)
        || name.trim().is_empty()
        || name.chars().count() > 256
        || name.chars().any(char::is_control)
    {
        return Err(error(
            "INVALID_ARGUMENTS",
            "duplicate",
            "Choose a fresh ID and valid name",
        ));
    }
    let original = comp(doc, source)?.clone();
    let owned: BTreeSet<_> = original
        .layers
        .iter()
        .map(|l| l.id.as_str())
        .chain([source])
        .collect();
    fn refers(value: &Value, ids: &BTreeSet<&str>) -> bool {
        match value {
            Value::String(s) => ids.contains(s.as_str()),
            Value::Array(a) => a.iter().any(|v| refers(v, ids)),
            Value::Object(o) => o
                .iter()
                .any(|(k, v)| ids.contains(k.as_str()) || refers(v, ids)),
            _ => false,
        }
    }
    for (key, value) in &doc.extensions {
        if ![
            crate::parenting::EXT,
            crate::text::EXT,
            crate::workflows::EXT,
        ]
        .contains(&key.as_str())
            && refers(value, &owned)
        {
            return Err(error(
                "UNSUPPORTED_PROPERTY",
                "duplicate",
                &format!("Ownership remapping is not enrolled for {key}"),
            ));
        }
    }
    if original
        .layers
        .iter()
        .any(|l| l.scene_3d || l.extrusion.is_some() || l.camera.is_some() || l.light.is_some())
    {
        return Err(error(
            "UNSUPPORTED_PROPERTY",
            "duplicate",
            "Native duplicate currently requires 2D compositions",
        ));
    }
    let mapping: BTreeMap<_, _> = original
        .layers
        .iter()
        .enumerate()
        .map(|(i, l)| (l.id.clone(), format!("{id}.l{i}")))
        .collect();
    let mut copy = original.clone();
    copy.id = id.into();
    copy.name = name.into();
    for l in &mut copy.layers {
        let old = l.id.clone();
        l.id = mapping[&old].clone();
        if let Some(m) = &mut l.matte {
            m.layer = mapping
                .get(&m.layer)
                .ok_or_else(|| conflict("Matte dependency leaves template"))?
                .clone();
        }
        if let Some(mut p) = crate::parenting::link(doc, &old) {
            if let Some(parent) = p.parent {
                p.parent = Some(
                    mapping
                        .get(&parent)
                        .ok_or_else(|| conflict("Parent leaves template"))?
                        .clone(),
                );
            }
            doc.extensions
                .entry(crate::parenting::EXT.into())
                .or_insert_with(|| json!({}))[&l.id] = serde_json::to_value(p).unwrap();
        }
    }
    copy.layer_order = original
        .layer_order
        .iter()
        .map(|id| mapping[id].clone())
        .collect();
    doc.compositions.push(copy);
    crate::editor::feature(doc, "composition-instances.v1");
    Ok(())
}
fn local_ink(doc: &Document, l: &Layer) -> Result<[f64; 4]> {
    if l.source
        .as_ref()
        .is_some_and(|id| crate::text::source(doc, id).is_some())
    {
        let a = doc
            .assets
            .iter()
            .find(|a| Some(&a.id) == l.source.as_ref())
            .ok_or_else(|| conflict("Text asset missing"))?;
        let path = a
            .path
            .as_ref()
            .ok_or_else(|| conflict("Portable text outline missing"))?;
        let meta = std::fs::metadata(path)
            .map_err(|e| error("TEXT_ASSET_IO", "outline", &e.to_string()))?;
        if !meta.is_file() || meta.len() > 4194304 {
            return Err(conflict("Text outline exceeds measurement limits"));
        }
        let mut bytes = vec![];
        std::fs::File::open(path)
            .map_err(|e| error("TEXT_ASSET_IO", "outline", &e.to_string()))?
            .take(4194305)
            .read_to_end(&mut bytes)
            .map_err(|e| error("TEXT_ASSET_IO", "outline", &e.to_string()))?;
        if bytes.len() > 4194304 {
            return Err(conflict("Text outline grew beyond limit"));
        }
        let tree = resvg::usvg::Tree::from_data_nested(&bytes, &resvg::usvg::Options::default())
            .map_err(|e| error("INVALID_TEXT", "outline", &e.to_string()))?;
        let b = tree.root().abs_stroke_bounding_box();
        // Portable outlines are drawn at the document's intrinsic source
        // size, which may differ from the SVG viewport in a saved project.
        let x_scale = a.size[0] / f64::from(tree.size().width());
        let y_scale = a.size[1] / f64::from(tree.size().height());
        return Ok([
            f64::from(b.x()) * x_scale,
            f64::from(b.y()) * y_scale,
            f64::from(b.width()) * x_scale,
            f64::from(b.height()) * y_scale,
        ]);
    }
    if let Some(s) = &l.shape {
        return shape_bounds(s);
    }
    let size = crate::evaluate::source_material(doc, l).0;
    Ok([0., 0., size[0], size[1]])
}
fn shape_bounds(s: &Shape) -> Result<[f64; 4]> {
    if s.points.is_empty() {
        return Err(conflict("Empty shape"));
    }
    let (mut a, mut b) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in &s.points {
        for i in 0..2 {
            a[i] = a[i].min(p[i]);
            b[i] = b[i].max(p[i]);
        }
    }
    Ok([a[0], a[1], b[0] - a[0], b[1] - a[1]])
}
fn corners(r: [f64; 4]) -> [[f64; 2]; 4] {
    [
        [r[0], r[1]],
        [r[0] + r[2], r[1]],
        [r[0] + r[2], r[1] + r[3]],
        [r[0], r[1] + r[3]],
    ]
}
fn transformed(rect: [f64; 4], matrix: crate::parenting::Matrix) -> [f64; 4] {
    let points = corners(rect).map(|p| crate::parenting::point(matrix, p));
    let minx = points.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
    let miny = points.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
    let maxx = points
        .iter()
        .map(|p| p[0])
        .fold(f64::NEG_INFINITY, f64::max);
    let maxy = points
        .iter()
        .map(|p| p[1])
        .fold(f64::NEG_INFINITY, f64::max);
    [minx, miny, maxx - minx, maxy - miny]
}
fn frame_time(doc: &Document, frame: i64) -> Result<Time> {
    if frame < 0 || frame >= crate::editor::timeline_frames(doc)? {
        return Err(error(
            "TIME_OUT_OF_RANGE",
            "frame",
            "Frame outside composition",
        ));
    }
    crate::evaluate::frame_time(doc.composition(), frame)
}
pub fn text_bounds(doc: &Document, composition: &str, id: &str, frame: i64) -> Result<Value> {
    let l = layer(doc, composition, id)?;
    if l.source
        .as_ref()
        .is_none_or(|id| crate::text::source(doc, id).is_none())
    {
        return Err(error("INVALID_TEXT", "layer", "Editable text required"));
    }
    let ink = local_ink(doc, l)?;
    let mut view = doc.clone();
    view.active_composition = Some(composition.into());
    let t = frame_time(&view, frame)?;
    let world = crate::parenting::world(&view, l, t)?;
    Ok(
        json!({"compositionId":composition,"layerId":id,"frame":frame,"boundsFormat":"xywh","sourceInkBounds":ink,"compositionInkBounds":transformed(ink,world),"sourceSize":crate::evaluate::source_material(doc,l).0,"space":"unmasked stroke-inclusive outline geometry; excludes masks/effects/visible-pixel occlusion","fontSize":crate::text::source(doc,l.source.as_ref().unwrap()).unwrap().size}),
    )
}
/// One-line text and an inline rectangular backing. Reflow changes backing width
/// only; it never moves the ink, shrinks the font or modifies a keyframe.
pub fn validate_inline_reflow_pair(
    doc: &Document,
    composition: &str,
    text: &str,
    backing: &str,
) -> Result<()> {
    let c = comp(doc, composition)?;
    let text = layer(doc, composition, text)?;
    let backing = layer(doc, composition, backing)?;
    let ordinary = |l: &Layer| {
        l.visible
            && !l.scene_3d
            && !l.solo
            && !l.motion_blur
            && l.matte.is_none()
            && l.effects.is_empty()
            && l.masks.is_empty()
            && l.modifiers.is_empty()
            && l.expressions.is_empty()
    };
    let text_order = c.layer_order.iter().position(|id| id == &text.id);
    let backing_order = c.layer_order.iter().position(|id| id == &backing.id);
    if !ordinary(text)
        || !ordinary(backing)
        || !(backing_order < text_order)
        || backing.kind != "solid"
        || backing.source.is_some()
        || backing.shape.is_some()
        || backing.path_style.is_some()
        || backing.color_linear[3] <= 0.
        || c.motion_blur.enabled
        || c.layers.iter().any(|layer| layer.solo)
        || text
            .source
            .as_deref()
            .and_then(|id| crate::text::source(doc, id))
            .is_none_or(|style| style.content.contains('\n'))
    {
        return Err(conflict("Bind one editable line above a visible inline solid rectangle. Masks, expressions, effects, solo and motion blur are outside this reflow scope."));
    }
    Ok(())
}

fn inline_axis_scale(matrix: crate::parenting::Matrix) -> bool {
    matrix[0] >= 0. && matrix[3] >= 0. && matrix[1].abs() <= 1e-6 && matrix[2].abs() <= 1e-6
}

fn backing_rect(matrix: crate::parenting::Matrix, size: [f64; 2]) -> [f64; 4] {
    [
        matrix[4],
        matrix[5],
        matrix[0] * size[0],
        matrix[3] * size[1],
    ]
}

/// Inspect visible reference frames for authored rectangles that contain a
/// single text line. Report all plausible owners so the caller can ask when
/// there is ambiguity instead of choosing a backing by name alone.
pub fn infer_inline_reflow_backings(
    doc: &Document,
    composition: &str,
    text: &str,
    reference_frame: i64,
) -> std::result::Result<Vec<(String, u32)>, String> {
    let mut view = doc.clone();
    view.active_composition = Some(composition.into());
    let c = comp(&view, composition).map_err(|error| error.message)?;
    let line = layer(&view, composition, text).map_err(|error| error.message)?;
    let frames = crate::evaluate::frame_count(c).map_err(|error| error.message)?;
    if !(1..=450).contains(&frames) || c.layers.len() > 32 {
        return Ok(Vec::new());
    }
    let backings = c
        .layers
        .iter()
        .filter(|candidate| {
            candidate.size[0] < f64::from(c.width) - 1.
                && candidate.size[1] < f64::from(c.height) * 0.75
                && validate_inline_reflow_pair(&view, composition, text, &candidate.id).is_ok()
        })
        .collect::<Vec<_>>();
    if backings.is_empty() {
        return Ok(Vec::new());
    }
    let ink = local_ink(&view, line).map_err(|error| error.message)?;
    let mut candidates = std::collections::BTreeMap::new();
    for frame in [
        reference_frame.clamp(0, frames - 1),
        frames / 2,
        frames * 3 / 4,
        frames - 1,
        0,
    ] {
        let time = crate::evaluate::frame_time(c, frame).map_err(|error| error.message)?;
        if !crate::evaluate::layer_active(line, time)
            || crate::evaluate::layer_values(line, time)
                .map_err(|error| error.message)?
                .1
                <= 1e-6
        {
            continue;
        }
        let world = crate::parenting::world(&view, line, time).map_err(|error| error.message)?;
        if !inline_axis_scale(world) || world[0] <= 1e-6 || world[3] <= 1e-6 {
            continue;
        }
        let text_bounds = transformed(ink, world);
        for backing in &backings {
            if !crate::evaluate::layer_active(backing, time)
                || crate::evaluate::layer_values(backing, time)
                    .map_err(|error| error.message)?
                    .1
                    <= 1e-6
            {
                continue;
            }
            let matrix =
                crate::parenting::world(&view, backing, time).map_err(|error| error.message)?;
            if !inline_axis_scale(matrix) || matrix[0] <= 1e-6 || matrix[3] <= 1e-6 {
                continue;
            }
            let rect = backing_rect(matrix, backing.size);
            if contains(rect, text_bounds) {
                let padding = ((rect[0] + rect[2] - text_bounds[0] - text_bounds[2]) / matrix[0])
                    .round()
                    .max(0.) as u32;
                candidates.entry(backing.id.clone()).or_insert(padding);
            }
        }
    }
    Ok(candidates.into_iter().collect())
}

pub fn measured_inline_reflow_width(
    doc: &Document,
    composition: &str,
    text: &str,
    backing: &str,
    max_width: u32,
    right_padding: u32,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<f64> {
    use crate::evaluate::{frame_count, layer_active, layer_values};
    use std::sync::atomic::Ordering;
    validate_inline_reflow_pair(doc, composition, text, backing)?;
    let mut view = doc.clone();
    view.active_composition = Some(composition.into());
    let c = view.composition();
    let text = layer(&view, composition, text)?;
    let backing = layer(&view, composition, backing)?;
    let [base_width, height] = backing.size;
    if max_width > c.width || f64::from(max_width) < base_width || right_padding > max_width {
        return Err(conflict("Safe width must allow the authored backing and fit the composition. Choose a valid right padding."));
    }
    let frames = frame_count(c)?;
    if !(1..=450).contains(&frames) || c.layers.len() > 32 {
        return Err(conflict(
            "Measured template reflow supports up to 450 frames and 32 layers.",
        ));
    }
    let ink = local_ink(&view, text)?;
    if ink[2] <= 0. || ink[3] <= 0. {
        return Err(conflict("The editable line has no measurable visible ink."));
    }
    let mut measured = Vec::with_capacity(frames as usize);
    let mut required = base_width;
    for frame in 0..frames {
        if cancel.load(Ordering::Acquire) {
            return Err(error("CANCELLED", "reflow", "Template reflow cancelled"));
        }
        let t = crate::evaluate::frame_time(c, frame)?;
        let text_visible = layer_active(text, t) && layer_values(text, t)?.1 > 1e-6;
        let back_visible = layer_active(backing, t) && layer_values(backing, t)?.1 > 1e-6;
        if !text_visible && !back_visible {
            continue;
        }
        let panel = crate::parenting::world(&view, backing, t)?;
        let line_bounds = if text_visible {
            let matrix = crate::parenting::world(&view, text, t)?;
            if !inline_axis_scale(matrix) {
                return Err(conflict(
                    "Reflow requires axis-aligned text throughout its visible animation.",
                ));
            }
            if matrix[0] <= 1e-6 || matrix[3] <= 1e-6 {
                None
            } else {
                Some(transformed(ink, matrix))
            }
        } else {
            None
        };
        if !inline_axis_scale(panel) {
            return Err(conflict(
                "Reflow requires an axis-aligned backing throughout its visible animation.",
            ));
        }
        if !back_visible || panel[0] <= 1e-6 || panel[3] <= 1e-6 {
            if line_bounds.is_some() {
                return Err(conflict("The replacement text would be visible outside its backing during the authored animation."));
            }
            continue;
        }
        let rect = backing_rect(panel, backing.size);
        if let Some(bounds) = line_bounds {
            if bounds[0] < rect[0] - 0.05
                || bounds[1] < rect[1] - 0.05
                || bounds[1] + bounds[3] > rect[1] + rect[3] + 0.05
            {
                return Err(conflict("The replacement exceeds the backing’s existing top, bottom or left edge. Widening cannot fix this at the authored type size."));
            }
            required = required.max(
                ((bounds[0] + bounds[2] - rect[0]) / panel[0] + f64::from(right_padding)).ceil(),
            );
        }
        measured.push((t, panel, line_bounds));
    }
    if !measured.iter().any(|(_, _, bounds)| bounds.is_some()) {
        return Err(conflict(
            "No authored frame shows the bound text and backing.",
        ));
    }
    if required > f64::from(max_width)
        || measured.iter().any(|&(_, matrix, _)| {
            let [x, y, w, h] = backing_rect(matrix, [required, height]);
            x < -0.05
                || y < -0.05
                || x + w > f64::from(c.width) + 0.05
                || y + h > f64::from(c.height) + 0.05
        })
    {
        return Err(conflict("The copy and right padding exceed the authorized safe width or canvas during the existing animation. The type size and timing were preserved."));
    }
    // Preserve the foreground and unrelated editable labels below this plate.
    let mut above = false;
    for id in &c.layer_order {
        if id == &backing.id {
            above = true;
            continue;
        }
        if id == &text.id {
            continue;
        }
        let other = layer(&view, composition, id)?;
        let is_text = other
            .source
            .as_deref()
            .is_some_and(|id| crate::text::source(&view, id).is_some());
        if !above && !is_text {
            continue;
        }
        if !other.visible || matches!(other.kind.as_str(), "null" | "light") {
            continue;
        }
        if other.scene_3d
            || other.motion_blur
            || !other.effects.is_empty()
            || !other.modifiers.is_empty()
            || !other.expressions.is_empty()
            || other.path_style.is_some()
        {
            return Err(conflict(
                "A foreground layer has geometry that cannot be safely checked for overlap.",
            ));
        }
        let other_ink = local_ink(&view, other)?;
        for &(t, matrix, line_bounds) in &measured {
            if cancel.load(Ordering::Acquire) {
                return Err(error("CANCELLED", "reflow", "Template reflow cancelled"));
            }
            if !layer_active(other, t) || layer_values(other, t)?.1 <= 1e-6 {
                continue;
            }
            let bounds = transformed(other_ink, crate::parenting::world(&view, other, t)?);
            let [x, y, w, h] = backing_rect(matrix, [base_width, height]);
            if line_bounds.is_some_and(|line| intersects(line, bounds))
                || (required > base_width
                    && intersects([x + w, y, (required - base_width) * matrix[0], h], bounds))
            {
                return Err(conflict("The replacement text or widened backing would overlap an unrelated foreground layer."));
            }
        }
    }
    Ok(required)
}

/// Check new backing coverage against independently fitted peers after all widths are staged.
pub fn validate_inline_backing_clearance(
    doc: &Document,
    composition: &str,
    authored_widths: &[(String, f64)],
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<()> {
    if authored_widths.len() < 2 {
        return Ok(());
    }
    let mut view = doc.clone();
    view.active_composition = Some(composition.into());
    let c = comp(&view, composition)?;
    let backings = authored_widths
        .iter()
        .map(|(id, width)| Ok((layer(&view, composition, id)?, *width)))
        .collect::<Result<Vec<_>>>()?;
    for frame in 0..crate::evaluate::frame_count(c)? {
        if cancel.load(std::sync::atomic::Ordering::Acquire) {
            return Err(error("CANCELLED", "reflow", "Template reflow cancelled"));
        }
        let time = crate::evaluate::frame_time(c, frame)?;
        let mut visible = Vec::new();
        for &(backing, authored_width) in &backings {
            if !crate::evaluate::layer_active(backing, time)
                || crate::evaluate::layer_values(backing, time)?.1 <= 1e-6
            {
                continue;
            }
            let matrix = crate::parenting::world(&view, backing, time)?;
            let rect = backing_rect(matrix, backing.size);
            if rect[2] <= 1e-6 || rect[3] <= 1e-6 {
                continue;
            }
            let extra = (backing.size[0] - authored_width).max(0.) * matrix[0];
            if visible.iter().any(
                |&(other, other_rect, other_extra): &(&Layer, [f64; 4], f64)| {
                    other.id != backing.id
                        && ((extra > 0.
                            && intersects(
                                [rect[0] + rect[2] - extra, rect[1], extra, rect[3]],
                                other_rect,
                            ))
                            || (other_extra > 0.
                                && intersects(
                                    [
                                        other_rect[0] + other_rect[2] - other_extra,
                                        other_rect[1],
                                        other_extra,
                                        other_rect[3],
                                    ],
                                    rect,
                                )))
                },
            ) {
                return Err(conflict("The widened backing would overlap another text backing during the authored motion."));
            }
            visible.push((backing, rect, extra));
        }
    }
    Ok(())
}

/// Check final native ink after all requested text edits have been staged.
pub fn validate_template_text_layout(
    doc: &Document,
    composition: &str,
    edited: &[String],
    moving_text: bool,
    preferred_frame: i64,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<i64> {
    use crate::evaluate::{frame_count, frame_time, layer_active, layer_values};
    use std::sync::atomic::Ordering;
    let issue = |message: &str| error("DESIGN_CONFLICT", "templateText", message);
    let mut view = doc.clone();
    view.active_composition = Some(composition.into());
    let c = comp(&view, composition)?;
    let frames = frame_count(c)?;
    if !(1..=450).contains(&frames) || c.layers.len() > 32 {
        return Err(issue(
            "Editable text layout checks support up to 450 frames and 32 layers.",
        ));
    }
    if c.motion_blur.enabled || c.layers.iter().any(|layer| layer.solo) {
        return Err(issue(
            "Soloed layers or composition motion blur prevent a safe text layout check.",
        ));
    }
    let canvas = [0., 0., f64::from(c.width), f64::from(c.height)];
    let mut geometry = Vec::new();
    let first_edit = c
        .layer_order
        .iter()
        .position(|id| edited.contains(id))
        .ok_or_else(|| issue("The replacement text is missing from the composition copy."))?;
    for (index, id) in c.layer_order.iter().enumerate() {
        let l = layer(&view, composition, id)?;
        let is_text = l
            .source
            .as_deref()
            .is_some_and(|source| crate::text::source(&view, source).is_some());
        let changed = edited.contains(id);
        // Copy replacement needs to account for other text and occlusion.
        // Moving text also has to clear artwork behind its new placement.
        if !l.visible
            || matches!(l.kind.as_str(), "null" | "light" | "camera")
            || (!moving_text && !is_text && index < first_edit)
        {
            continue;
        }
        if l.scene_3d
            || l.motion_blur
            || !l.effects.is_empty()
            || !l.expressions.is_empty()
            || !l.modifiers.is_empty()
            || l.path_style.is_some()
        {
            return Err(issue(&format!(
                "I can’t safely measure the layout with {} in this composition.",
                l.name
            )));
        }
        let ink = local_ink(&view, l)?;
        if changed && (!is_text || ink[2] <= 0. || ink[3] <= 0.) {
            return Err(issue("The replacement has no measurable editable text."));
        }
        geometry.push((index, l, ink, is_text, changed));
    }
    let mut seen = BTreeSet::new();
    let mut preview = preferred_frame;
    let mut most_visible = 0;
    for frame in 0..frames {
        if cancel.load(Ordering::Acquire) {
            return Err(error(
                "CANCELLED",
                "templateText",
                "Template layout check cancelled",
            ));
        }
        let time = frame_time(c, frame)?;
        let mut visible = Vec::new();
        for &(index, l, ink, is_text, changed) in &geometry {
            if layer_active(l, time) && layer_values(l, time)?.1 > 1e-6 {
                let bounds = transformed(ink, crate::parenting::world(&view, l, time)?);
                visible.push((index, l, bounds, is_text, changed));
            }
        }
        let visible_edits = visible.iter().filter(|item| item.4).count();
        if visible_edits > most_visible
            || (visible_edits == most_visible
                && frame.abs_diff(preferred_frame) < preview.abs_diff(preferred_frame))
        {
            preview = frame;
            most_visible = visible_edits;
        }
        for &(index, l, bounds, _, _) in visible.iter().filter(|item| item.4) {
            seen.insert(&l.id);
            if !contains(canvas, bounds) {
                return Err(issue(&format!("The replacement in {} would go outside the canvas at its current type size on frame {frame}.", l.name)));
            }
            if let Some((_, other, _, _, _)) =
                visible.iter().find(|(other_index, _, other, is_text, _)| {
                    index != *other_index
                        && (*is_text
                            || *other_index > index
                            || (moving_text && !contains(*other, canvas)))
                        && intersects(bounds, *other)
                })
            {
                return Err(issue(&format!(
                    "{} would overlap {} on frame {frame}. {}",
                    l.name,
                    other.name,
                    if moving_text {
                        "Try a layout with more separation."
                    } else {
                        "Try shorter copy."
                    }
                )));
            }
        }
    }
    if seen.len() != edited.len() {
        return Err(issue(
            "At least one changed text field is never visible in this composition.",
        ));
    }
    Ok(preview)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MaskBinding {
    pub layer_id: String,
    pub mask_id: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Binding {
    pub composition_id: String,
    pub name_layer_id: String,
    pub title_layer_id: String,
    pub background_layer_id: String,
    pub masks: Vec<MaskBinding>,
    pub frame: i64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Variation {
    pub name: String,
    pub title: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    pub binding: Binding,
    pub variations: Vec<Variation>,
}
/// Bounded production batch size, shared by admission and resource accounting.
/// One revision reuses the same measured fitter as the original three-variant workflow.
pub fn variation_count(request: &Request) -> Result<usize> {
    let count = request.variations.len();
    if !(1..=3).contains(&count)
        || request.variations.iter().any(|v| {
            v.name.trim().is_empty()
                || v.title.trim().is_empty()
                || v.name.len() > 1024
                || v.title.len() > 1024
        })
    {
        return Err(conflict(
            "Provide one to three nonempty name/title variations, each at most 1 KiB",
        ));
    }
    Ok(count)
}
fn check_template(doc: &Document, b: &Binding) -> Result<()> {
    let c = comp(doc, &b.composition_id)?;
    if b.name_layer_id == b.title_layer_id
        || [b.name_layer_id.as_str(), b.title_layer_id.as_str()]
            .contains(&b.background_layer_id.as_str())
        || b.masks.len() > 8
        || c.layers.len() > 32
    {
        return Err(conflict(
            "Choose distinct text roles, a background and at most eight masks / 32 layers",
        ));
    }
    if c.layers.iter().any(|l| {
        l.scene_3d
            || l.path_style.is_some()
            || !l.effects.is_empty()
            || !l.modifiers.is_empty()
            || l.timing.is_some()
            || l.motion_blur
            || l.extrusion.is_some()
            || l.camera.is_some()
            || l.light.is_some()
            || l.matte.is_some()
    }) {
        return Err(conflict("Effects, vector-source paths, modifiers, timing, motion blur and 3D require further production qualification"));
    }
    for id in [&b.name_layer_id, &b.title_layer_id] {
        let l = layer(doc, &b.composition_id, id)?;
        if l.source
            .as_ref()
            .is_none_or(|id| crate::text::source(doc, id).is_none())
        {
            return Err(conflict("Bind two editable text layers"));
        }
    }
    let bg = layer(doc, &b.composition_id, &b.background_layer_id)?;
    if bg.kind != "solid"
        || bg.source.as_ref().is_some_and(|id| {
            doc.assets
                .iter()
                .find(|a| &a.id == id)
                .is_none_or(|a| a.kind != "solid")
        })
    {
        return Err(conflict(
            "Background must be inline geometry or a solid source",
        ));
    }
    let mut reference = doc.clone();
    reference.active_composition = Some(c.id.clone());
    let t = frame_time(&reference, b.frame)?;
    for id in [&b.name_layer_id, &b.title_layer_id, &b.background_layer_id] {
        let l = layer(doc, &c.id, id)?;
        if !l.visible || crate::evaluate::layer_values(l, t)?.1 <= 0.000001 {
            return Err(conflict(
                "Choose a reference frame where both text roles and the background are visible",
            ));
        }
    }
    let frames = crate::editor::timeline_frames(&{
        let mut d = doc.clone();
        d.active_composition = Some(c.id.clone());
        d
    })?;
    if frames > 240 {
        return Err(conflict(
            "This production profile validates at most 240 frames",
        ));
    }
    let unique: BTreeSet<_> = b.masks.iter().map(|m| (&m.layer_id, &m.mask_id)).collect();
    if unique.len() != b.masks.len() {
        return Err(conflict("Bind each mask owner/ID pair exactly once"));
    }
    for l in &c.layers {
        for m in l.masks.iter().filter(|m| m.enabled) {
            if !b
                .masks
                .iter()
                .any(|binding| binding.layer_id == l.id && m.id.as_ref() == Some(&binding.mask_id))
            {
                let required: Vec<_> = c
                    .layers
                    .iter()
                    .flat_map(|owner| {
                        owner
                            .masks
                            .iter()
                            .filter(|mask| mask.enabled)
                            .map(|mask| json!({"layerId":owner.id,"maskId":mask.id}))
                    })
                    .collect();
                return Err(conflict(&format!(
                    "Inspect and bind every enabled mask on its actual owner layer. Required owner/mask bindings: {}. Remove bindings for masks absent from their named layer.",
                    serde_json::to_string(&required).unwrap()
                )));
            }
        }
    }
    for m in &b.masks {
        if ![&b.name_layer_id, &b.title_layer_id, &b.background_layer_id].contains(&&m.layer_id) {
            return Err(conflict(
                "Masks on unrelated artwork require a separately qualified layout adapter",
            ));
        }
        if !layer(doc, &c.id, &m.layer_id)?
            .masks
            .iter()
            .any(|mask| mask.id.as_ref() == Some(&m.mask_id))
        {
            return Err(conflict("Stable mask binding not found"));
        }
    }
    Ok(())
}
/// Grow/shrink the right side, translating entire Bezier anchor/handle triples
/// together. This preserves corner handles instead of scaling their radii.
fn stretch(s: &mut Shape, delta: f64) -> Result<()> {
    let b = shape_bounds(s)?;
    if b[2] + delta <= 0. {
        return Err(conflict("Graphic has no remaining horizontal space"));
    }
    let mid = b[0] + b[2] / 2.;
    if s.kind == "bezier" {
        for triple in s.points.chunks_mut(3) {
            if triple[0][0] > mid {
                for p in triple {
                    p[0] += delta;
                }
            }
        }
    } else {
        for p in &mut s.points {
            if p[0] > mid {
                p[0] += delta;
            }
        }
    }
    let new = shape_bounds(s)?;
    if (new[2] - (b[2] + delta)).abs() > 0.01 {
        return Err(conflict(
            "Path topology cannot preserve its right-edge structure at this width",
        ));
    }
    Ok(())
}
/// Semantic scoped geometry/animation command; called only on copied resources.
pub fn fit(doc: &mut Document, b: &Binding, target: &str) -> Result<()> {
    check_template(doc, b)?;
    if target == b.composition_id {
        return Err(conflict("Production must preserve the source composition"));
    }
    let mut original = doc.clone();
    original.active_composition = Some(b.composition_id.clone());
    let t = frame_time(&original, b.frame)?;
    let bg = layer(&original, &b.composition_id, &b.background_layer_id)?;
    let matrix = crate::parenting::world(&original, bg, t)?;
    if matrix[1].abs() > 1e-7 || matrix[2].abs() > 1e-7 || matrix[0] <= 1e-7 || matrix[3] <= 1e-7 {
        return Err(conflict(
            "Reference frame requires an axis-aligned fully visible background",
        ));
    }
    if !bg.visible || crate::evaluate::layer_values(bg, t)?.1 <= 0.000001 {
        return Err(conflict(
            "Choose a reference frame where the background is visible",
        ));
    }
    let inverse = crate::parenting::inverse(matrix)?;
    let base = local_ink(&original, bg)?;
    let mut old_right = f64::NEG_INFINITY;
    for id in [&b.name_layer_id, &b.title_layer_id] {
        let l = layer(&original, &b.composition_id, id)?;
        let rect = transformed(
            local_ink(&original, l)?,
            crate::parenting::multiply(inverse, crate::parenting::world(&original, l, t)?),
        );
        if !contains(base, rect) {
            return Err(conflict("At the reference frame both text roles must fit inside the selected single background"));
        }
        old_right = old_right.max(rect[0] + rect[2]);
    }
    let padding = base[0] + base[2] - old_right;
    if padding < 0. {
        return Err(conflict(
            "Source already overflows its background at the reference frame",
        ));
    }
    let mut view = doc.clone();
    view.active_composition = Some(target.into());
    let bg_id = mapped_layer(doc, &b.composition_id, target, &b.background_layer_id)?;
    let new_bg = layer(&view, target, &bg_id)?;
    let new_inverse = crate::parenting::inverse(crate::parenting::world(&view, new_bg, t)?)?;
    let mut new_right = f64::NEG_INFINITY;
    for id in [&b.name_layer_id, &b.title_layer_id] {
        let id = mapped_layer(doc, &b.composition_id, target, id)?;
        let l = layer(&view, target, &id)?;
        let rect = transformed(
            local_ink(&view, l)?,
            crate::parenting::multiply(new_inverse, crate::parenting::world(&view, l, t)?),
        );
        new_right = new_right.max(rect[0] + rect[2]);
    }
    let delta = new_right + padding - (base[0] + base[2]);
    let material = crate::evaluate::source_material(doc, new_bg);
    let target_bg = crate::session::scoped::layer_mut(doc, target, &bg_id)?;
    target_bg.source = None;
    target_bg.color_linear = material.1;
    target_bg.size = material.0;
    target_bg.size[0] += delta;
    if let Some(shape) = &mut target_bg.shape {
        stretch(shape, delta)?;
    }
    for binding in &b.masks {
        let id = mapped_layer(doc, &b.composition_id, target, &binding.layer_id)?;
        let owner = layer(&view, target, &id)?;
        let m = crate::parenting::world(&view, owner, t)?;
        if m[1].abs() > 1e-7 || m[2].abs() > 1e-7 || m[0] <= 1e-7 {
            return Err(conflict(
                "Mask owner requires an axis-aligned reference transform",
            ));
        }
        let local_delta =
            if binding.layer_id == b.name_layer_id || binding.layer_id == b.title_layer_id {
                local_ink(&view, owner)?[2]
                    - local_ink(
                        &original,
                        layer(&original, &b.composition_id, &binding.layer_id)?,
                    )?[2]
            } else {
                delta * matrix[0] / m[0]
            };
        let target_layer = crate::session::scoped::layer_mut(doc, target, &id)?;
        let mask = target_layer
            .masks
            .iter_mut()
            .find(|m| m.id.as_ref() == Some(&binding.mask_id))
            .ok_or_else(|| conflict("Copied mask missing"))?;
        let base_shape = mask.shape.clone();
        let width = shape_bounds(&mask.shape)?[2];
        stretch(&mut mask.shape, local_delta)?;
        for track in &mut target_layer.tracks {
            if crate::mask_animation::address(&track.property)
                == Some((binding.mask_id.as_str(), "path"))
            {
                for key in &mut track.keys {
                    let mut shape = crate::mask_animation::path_shape(&base_shape, &key.value)?;
                    let factor = if width > 0. {
                        shape_bounds(&shape)?[2] / width
                    } else {
                        0.
                    };
                    if factor > 0. {
                        stretch(&mut shape, local_delta * factor)?;
                    }
                    key.value = crate::mask_animation::path_value(&shape)?;
                }
            }
        }
    }
    // Evaluate every authored frame, not just the hold frame. Scalar geometry
    // checks do not claim visible-pixel or model-driven visual validation.
    validate_fit(doc, b, target)?;
    Ok(())
}
fn contains(a: [f64; 4], b: [f64; 4]) -> bool {
    b[0] >= a[0] - 0.05
        && b[1] >= a[1] - 0.05
        && b[0] + b[2] <= a[0] + a[2] + 0.05
        && b[1] + b[3] <= a[1] + a[3] + 0.05
}
fn intersects(a: [f64; 4], b: [f64; 4]) -> bool {
    a[0] < b[0] + b[2] - 0.05
        && b[0] < a[0] + a[2] - 0.05
        && a[1] < b[1] + b[3] - 0.05
        && b[1] < a[1] + a[3] - 0.05
}
pub fn validate_fit(doc: &Document, b: &Binding, target: &str) -> Result<Value> {
    let mut old = doc.clone();
    old.active_composition = Some(b.composition_id.clone());
    let mut new = doc.clone();
    new.active_composition = Some(target.into());
    let frames = crate::editor::timeline_frames(&old)?;
    let ids = [&b.name_layer_id, &b.title_layer_id];
    let bg_id = mapped_layer(doc, &b.composition_id, target, &b.background_layer_id)?;
    let old_bg = layer(&old, &b.composition_id, &b.background_layer_id)?;
    let new_bg = layer(&new, target, &bg_id)?;
    let mut old_ink = BTreeMap::new();
    let mut new_ink = BTreeMap::new();
    for l in &old.composition().layers {
        old_ink.insert(l.id.clone(), local_ink(&old, l)?);
        let mapped = mapped_layer(doc, &b.composition_id, target, &l.id)?;
        new_ink.insert(
            mapped.clone(),
            local_ink(&new, layer(&new, target, &mapped)?)?,
        );
    }
    for id in ids {
        let a = crate::text::source(
            &old,
            layer(&old, &b.composition_id, id)?.source.as_ref().unwrap(),
        )
        .unwrap();
        let mapped = mapped_layer(doc, &b.composition_id, target, id)?;
        let mut n =
            crate::text::source(&new, layer(&new, target, &mapped)?.source.as_ref().unwrap())
                .unwrap();
        n.content = a.content.clone();
        n.source = a.source.clone();
        if n != a {
            return Err(conflict("Typography changed during production"));
        }
    }
    if (old_ink[&old_bg.id][3] - new_ink[&new_bg.id][3]).abs() > 0.01 {
        return Err(conflict("Graphic height changed"));
    }
    for original in &old.composition().layers {
        let id = mapped_layer(doc, &b.composition_id, target, &original.id)?;
        let copied = layer(&new, target, &id)?;
        if original.transform != copied.transform
            || original.expressions != copied.expressions
            || original.position != copied.position
            || original.opacity != copied.opacity
            || original.visible != copied.visible
        {
            return Err(conflict("Animation or authored transforms changed"));
        }
        let a: Vec<_> = original
            .tracks
            .iter()
            .filter(|t| {
                !matches!(
                    crate::mask_animation::address(&t.property),
                    Some((_, "path"))
                )
            })
            .collect();
        let n: Vec<_> = copied
            .tracks
            .iter()
            .filter(|t| {
                !matches!(
                    crate::mask_animation::address(&t.property),
                    Some((_, "path"))
                )
            })
            .collect();
        if a != n {
            return Err(conflict("Animation curves/timing changed"));
        }
    }
    let mut baseline_clipping = false;
    for frame in 0..frames {
        let t = frame_time(&old, frame)?;
        let old_bg_rect = transformed(
            old_ink[&old_bg.id],
            crate::parenting::world(&old, old_bg, t)?,
        );
        let new_bg_rect = transformed(
            new_ink[&new_bg.id],
            crate::parenting::world(&new, new_bg, t)?,
        );
        let canvas = [
            0.,
            0.,
            new.composition().width as f64,
            new.composition().height as f64,
        ];
        if (frame == b.frame
            || (old_bg.visible
                && crate::evaluate::layer_values(old_bg, t)?.1 > 0.000001
                && contains(canvas, old_bg_rect)))
            && !contains(canvas, new_bg_rect)
        {
            return Err(conflict(
                "Background and required margins cannot fit the composition",
            ));
        }
        if new_bg.visible && crate::evaluate::layer_values(new_bg, t)?.1 > 0.000001 {
            for other in &old.composition().layers {
                if other.id == b.background_layer_id
                    || ids.contains(&&other.id)
                    || other.kind == "null"
                    || !other.visible
                    || crate::evaluate::layer_values(other, t)?.1 <= 0.000001
                {
                    continue;
                }
                let original =
                    transformed(old_ink[&other.id], crate::parenting::world(&old, other, t)?);
                let mapped = mapped_layer(doc, &b.composition_id, target, &other.id)?;
                let changed = transformed(
                    new_ink[&mapped],
                    crate::parenting::world(&new, layer(&new, target, &mapped)?, t)?,
                );
                if !intersects(old_bg_rect, original) && intersects(new_bg_rect, changed) {
                    return Err(conflict(
                        "Extended background introduces an overlap with unrelated artwork",
                    ));
                }
            }
        }
        for id in ids {
            let old_text = layer(&old, &b.composition_id, id)?;
            let mapped = mapped_layer(doc, &b.composition_id, target, id)?;
            let new_text = layer(&new, target, &mapped)?;
            if !new_text.visible || crate::evaluate::layer_values(new_text, t)?.1 <= 0.000001 {
                continue;
            }
            let a = transformed(old_ink[id], crate::parenting::world(&old, old_text, t)?);
            let n = transformed(
                new_ink[&mapped],
                crate::parenting::world(&new, new_text, t)?,
            );
            if !contains(
                [
                    0.,
                    0.,
                    new.composition().width as f64,
                    new.composition().height as f64,
                ],
                n,
            ) {
                return Err(conflict(
                    "Text cannot fit the composition without violating size/position constraints",
                ));
            }
            if contains(old_bg_rect, a) && !contains(new_bg_rect, n) {
                return Err(conflict(
                    "New overflow or animation inconsistency at an authored frame",
                ));
            }
            baseline_clipping |= !contains(old_bg_rect, a);
            for other in &old.composition().layers {
                if other.id == *id
                    || other.id == b.background_layer_id
                    || other.kind == "null"
                    || !other.visible
                    || crate::evaluate::layer_values(other, t)?.1 <= 0.000001
                {
                    continue;
                }
                let original =
                    transformed(old_ink[&other.id], crate::parenting::world(&old, other, t)?);
                let other_id = mapped_layer(doc, &b.composition_id, target, &other.id)?;
                let after = layer(&new, target, &other_id)?;
                let changed =
                    transformed(new_ink[&other_id], crate::parenting::world(&new, after, t)?);
                if !intersects(a, original) && intersects(n, changed) {
                    return Err(conflict("New text overlap with another layer"));
                }
            }
        }
    }
    Ok(
        json!({"compositionId":target,"framesChecked":frames,"typographyPreserved":true,"graphicHeightPreserved":true,"baselineEntranceClipping":baseline_clipping,"visualValidation":"requires native GPU preview and human review; geometric checks are not a vision-model pass"}),
    )
}
pub fn prepare(
    doc: &Document,
    request: &Request,
    root: &Path,
) -> Result<(Vec<Command>, Vec<String>)> {
    check_template(doc, &request.binding)?;
    let count = variation_count(request)?;
    if doc.compositions.len() + count > 32 || doc.assets.len() + 2 * count > 256 {
        return Err(conflict(
            "Project capacity cannot hold the requested compositions and text assets",
        ));
    }
    let mut scratch = Session::new(doc.clone())?;
    let mut commands = vec![];
    let mut ids = vec![];
    for (index, v) in request.variations.iter().enumerate() {
        let id = format!("comp-{}", uuid::Uuid::new_v4());
        let duplicate = Command::DuplicateComposition {
            source: request.binding.composition_id.clone(),
            id: id.clone(),
            name: format!(
                "{} · {}",
                comp(doc, &request.binding.composition_id)?.name,
                index + 1
            ),
        };
        scratch.apply(scratch.revision(), std::slice::from_ref(&duplicate))?;
        commands.push(duplicate);
        for (original, content) in [
            (&request.binding.name_layer_id, &v.name),
            (&request.binding.title_layer_id, &v.title),
        ] {
            let target = mapped_layer(doc, &request.binding.composition_id, &id, original)?;
            let command = Command::SetTextContent {
                value: crate::text::prepare_content(
                    scratch.document(),
                    &id,
                    &target,
                    content,
                    root,
                )?,
            };
            scratch.apply(scratch.revision(), std::slice::from_ref(&command))?;
            commands.push(command);
        }
        let command = Command::FitLowerThird {
            binding: request.binding.clone(),
            composition: id.clone(),
        };
        scratch.apply(scratch.revision(), std::slice::from_ref(&command))?;
        commands.push(command);
        ids.push(id);
    }
    Ok((commands, ids))
}

/// Conservative scalar mask evidence. It does not replace pixel/vision review.
/// Only a single hard additive rectangular mask on a text role is repairable.
pub fn mask_clipping(doc: &Document, b: &Binding, target: &str) -> Result<Vec<Value>> {
    let mut view = doc.clone();
    view.active_composition = Some(target.into());
    let t = frame_time(&view, b.frame)?;
    let mut findings = vec![];
    for original in [&b.name_layer_id, &b.title_layer_id] {
        let id = mapped_layer(doc, &b.composition_id, target, original)?;
        let owner = layer(doc, target, &id)?;
        let masks = crate::mask_animation::evaluated_masks(owner, t)?;
        let active: Vec<_> = masks.iter().filter(|m| m.enabled).collect();
        if active.len() != 1 {
            continue;
        }
        let m = active[0];
        if m.mode != "add"
            || m.inverted
            || m.opacity < 0.999999
            || m.feather_axes().iter().any(|v|*v!=0.)
            || m.expansion != 0.
        {
            continue;
        }
        let rect = shape_bounds(&m.shape)?;
        let rectangular = m.shape.kind == "rectangle"
            || (m.shape.kind == "bezier"
                && m.shape.points.len() == 12
                && m.shape.points.iter().all(|p| {
                    (p[0] - rect[0]).abs() < 0.01 || (p[0] - rect[0] - rect[2]).abs() < 0.01
                })
                && m.shape.points.iter().all(|p| {
                    (p[1] - rect[1]).abs() < 0.01 || (p[1] - rect[1] - rect[3]).abs() < 0.01
                }));
        if !rectangular {
            continue;
        }
        let ink = local_ink(doc, owner)?;
        if ink[0] < rect[0] - 0.01
            || ink[1] < rect[1] - 0.01
            || ink[1] + ink[3] > rect[1] + rect[3] + 0.01
        {
            return Err(conflict("Text mask clips left/vertical ink; preserving height/position requires a different layout"));
        }
        let missing = ink[0] + ink[2] - (rect[0] + rect[2]);
        if missing > 0.01 {
            findings.push(json!({"compositionId":target,"layerId":id,"maskId":m.id,"frame":b.frame,"issue":"textMaskClipping","missingRightPixels":missing,"repairable":true}));
        }
    }
    Ok(findings)
}

/// Semantic correction; model text never supplies geometry or a write path.
pub fn repair_masks(doc: &mut Document, b: &Binding, target: &str) -> Result<()> {
    let issues = mask_clipping(doc, b, target)?;
    if issues.is_empty() {
        return Err(conflict("No native repairable text-mask clipping remains"));
    }
    for issue in issues {
        let layer_id = issue["layerId"].as_str().unwrap();
        let mask_id = issue["maskId"]
            .as_str()
            .ok_or_else(|| conflict("Mask needs a stable ID"))?;
        let delta = issue["missingRightPixels"].as_f64().unwrap() + 1.;
        let owner = crate::session::scoped::layer_mut(doc, target, layer_id)?;
        let mask = owner
            .masks
            .iter_mut()
            .find(|m| m.id.as_deref() == Some(mask_id))
            .ok_or_else(|| conflict("Mask vanished"))?;
        let base = mask.shape.clone();
        let width = shape_bounds(&base)?[2];
        stretch(&mut mask.shape, delta)?;
        for track in &mut owner.tracks {
            if crate::mask_animation::address(&track.property) == Some((mask_id, "path")) {
                for key in &mut track.keys {
                    let mut shape = crate::mask_animation::path_shape(&base, &key.value)?;
                    let fraction = shape_bounds(&shape)?[2] / width;
                    stretch(&mut shape, delta * fraction)?;
                    key.value = crate::mask_animation::path_value(&shape)?;
                }
            }
        }
    }
    validate_fit(doc, b, target)?;
    if !mask_clipping(doc, b, target)?.is_empty() {
        return Err(conflict("Mask correction did not resolve native clipping"));
    }
    Ok(())
}

/// Native scalar work-area bounds for a GPU detail view; never re-evaluate a
/// smaller composition or alter source pixels to make the model's input.
pub fn design_roi(doc: &Document, b: &Binding, target: &str) -> Result<[u32; 4]> {
    let mut view = doc.clone();
    view.active_composition = Some(target.into());
    let t = frame_time(&view, b.frame)?;
    let c = comp(doc, target)?;
    let mut bounds = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for original in [&b.name_layer_id, &b.title_layer_id, &b.background_layer_id] {
        let id = if target == b.composition_id {
            original.clone()
        } else {
            mapped_layer(doc, &b.composition_id, target, original)?
        };
        let owner = layer(doc, target, &id)?;
        let rect = transformed(
            local_ink(doc, owner)?,
            crate::parenting::world(&view, owner, t)?,
        );
        bounds[0] = bounds[0].min(rect[0]);
        bounds[1] = bounds[1].min(rect[1]);
        bounds[2] = bounds[2].max(rect[0] + rect[2]);
        bounds[3] = bounds[3].max(rect[1] + rect[3]);
    }
    let roi = [
        (bounds[0] - 16.).floor().clamp(0., c.width as f64) as u32,
        (bounds[1] - 16.).floor().clamp(0., c.height as f64) as u32,
        (bounds[2] + 16.).ceil().clamp(0., c.width as f64) as u32,
        (bounds[3] + 16.).ceil().clamp(0., c.height as f64) as u32,
    ];
    if roi[0] >= roi[2] || roi[1] >= roi[3] {
        return Err(conflict(
            "No visible design region for native vision review",
        ));
    }
    Ok(roi)
}
