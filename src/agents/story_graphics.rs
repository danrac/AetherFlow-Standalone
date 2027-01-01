//! Flatten a validated motion handoff into its story's single scratch composition.
//! Creation, font grants, rendering and approval stay with the story proposal.
use super::{
    design_layout::{Direction, Side},
    design_plan::{Layer, OptionPlan},
    design_quality,
    editorial_handoff::{Anchor, MotionBrief},
    story_plan::GraphicWork,
};
use crate::{
    creative::{Operation, Resources},
    document::{LayerTiming, Time},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::atomic::{AtomicBool, Ordering},
};

pub(super) struct Slot {
    pub(super) id: String,
    prefix: String,
    option: OptionPlan,
    start: u64,
    end: u64,
    reserve_caption_space: bool,
    pub(super) speaker_span: Option<(String, u64, u64)>,
    pub commands: usize,
    pub fonts: BTreeSet<String>,
}

pub(super) struct Placement {
    pub id: String,
    pub frame: i64,
    start: u64,
    end: u64,
    // Swept extents for the design contract's straight entrance motion.
    rects: Vec<[f64; 4]>,
}
impl Placement {
    pub fn check_caption(
        &self,
        start: u64,
        end: u64,
        [x, y, w, h]: [f64; 4],
    ) -> Result<(), String> {
        if self.start < end
            && start < self.end
            && self
                .rects
                .iter()
                .any(|[l, t, r, b]| x < *r && *l < x + w && y < *b && *t < y + h)
        {
            return Err(format!("Graphic {} crosses the measured caption at {start}–{end} ms. Keep the label and its motion above y={y:.1} or clear of the text.",self.id));
        }
        Ok(())
    }
}

pub(super) fn bind(
    briefs: Vec<MotionBrief>,
    graphics: Vec<GraphicWork>,
    namespace: &str,
    canvas: [u32; 2],
    resources: &Resources,
) -> Result<Vec<Slot>, String> {
    if briefs.len() != graphics.len() || briefs.len() > 8 {
        return Err("A story preview supports at most eight bound graphics".into());
    }
    let mut slots = Vec::new();
    for (brief, work) in briefs.into_iter().zip(graphics) {
        if brief.id != work.id {
            return Err("Stale graphic handoff".into());
        }
        let design = work.design.ok_or_else(|| {
            format!(
                "Motion Designer treatment pending for {}. No partial cut prepared.",
                work.id
            )
        })?;
        let mut design = brief.bind(design, None).map_err(|e| e.to_string())?;
        let option = design.options.remove(0);
        if option.size != canvas {
            return Err(format!(
                "Graphic {} requires the story canvas {} × {}. No automatic rescaling.",
                work.id, canvas[0], canvas[1]
            ));
        }
        let prefix = format!(
            "{namespace}-g-{}",
            &crate::creative_knowledge::content_sha256(work.id.as_bytes())[..16]
        );
        // Count native layers and tracks before granting any command budget.
        // The flow solver adds only a panel and/or accent and repositions text.
        let mut counted = option.clone();
        let extra = counted.flow.take().map_or(0, |f| {
            usize::from(f.panel.is_some()) + usize::from(f.accent.is_some())
        });
        let commands =
            counted.operations(&prefix, &resources.fonts)?.len() + option.layers.len() + 2 * extra;
        let fonts = option
            .layers
            .iter()
            .filter_map(|l| match l {
                Layer::Text { font_id, .. } => Some(font_id.clone()),
                _ => None,
            })
            .collect();
        slots.push(Slot {
            id: work.id,
            prefix,
            option,
            start: brief.timeline_start_ms,
            end: brief.timeline_end_ms,
            reserve_caption_space: brief.reserve_caption_space,
            speaker_span: match brief.anchor {
                Anchor::SpeakerLabel {
                    source_id,
                    source_start_ms,
                    ..
                } => Some((
                    source_id,
                    source_start_ms,
                    source_start_ms + brief.timeline_end_ms - brief.timeline_start_ms,
                )),
                _ => None,
            },
            commands,
            fonts,
        });
    }
    Ok(slots)
}

impl Slot {
    pub fn compile(
        self,
        resources: &Resources,
        timing: (Time, u32, Option<[u32; 2]>),
        cancel: &AtomicBool,
        operations: &mut Vec<Operation>,
        warnings: &mut Vec<String>,
    ) -> Result<Placement, String> {
        let mut sizes = BTreeMap::new();
        let initial = self
            .option
            .initial_operations(&self.prefix, &resources.fonts)?;
        let mut texts = initial.iter().filter_map(|o| match o {
            Operation::Text { style, .. } => Some(style),
            _ => None,
        });
        for l in self.option.layers.iter().filter(|l| l.content().is_some()) {
            if cancel.load(Ordering::Acquire) {
                return Err("Graphic preparation cancelled".into());
            }
            let style = texts.next().ok_or("Missing graphic text operation")?;
            let draft =
                crate::creative::text_style_source(style, resources).map_err(|e| e.to_string())?;
            let meta = std::fs::metadata(&draft.font).map_err(|e| e.to_string())?;
            if !meta.is_file() || meta.len() > 64 * 1024 * 1024 {
                return Err("Choose a regular font up to 64 MiB".into());
            }
            let svg = crate::text::outlined_text(&draft, self.option.size[0], self.option.size[1])?;
            if svg.len() > 4 * 1024 * 1024 {
                return Err("Graphic text outline exceeds 4 MiB".into());
            }
            let tree = resvg::usvg::Tree::from_data_nested(svg.as_bytes(), &Default::default())
                .map_err(|e| e.to_string())?;
            let size = [
                f64::from(tree.size().width()),
                f64::from(tree.size().height()),
            ];
            if size == [1., 1.] {
                return Err(format!(
                    "Graphic {} has no visible outline for {}",
                    self.id,
                    l.id()
                ));
            }
            sizes.insert(l.id().to_owned(), size);
        }
        let (fps, caption_safe_bottom, face_lane) = timing;
        let mut viewport = self.option.size;
        if self.reserve_caption_space && self.option.flow.is_some() {
            viewport[1] = viewport[1].min(caption_safe_bottom);
        }
        let x_shift = face_lane.map_or(0., |[left, _]| f64::from(left));
        if let Some([left, right]) = face_lane {
            if self.option.flow.is_some() {
                viewport[0] = right.saturating_sub(left);
            }
        }
        let (mut resolved, fitted_spacing) = fit_flow(&self.option, viewport, &sizes)
            .map_err(|error| format!("Graphic {}: {error}", self.id))?;
        if face_lane.is_some() && self.option.flow.is_some() {
            for layer in &mut resolved.layers {
                match layer {
                    Layer::Rect { position, .. } | Layer::Primitive { position, .. } | Layer::Text { position, .. } => {
                        position[0] += x_shift
                    }
                }
            }
        }
        if fitted_spacing {
            warnings.push(format!(
                "Graphic {}: fitted proposed margins and padding to the measured available space.",
                self.id
            ));
        }
        let quality = design_quality::inspect(&resolved, &sizes)?;
        if !quality.blocking.is_empty() {
            return Err(quality.blocking.join(" "));
        }
        warnings.extend(quality.warnings);
        let mut rects = vec![];
        let mut settled = 0;
        for layer in &resolved.layers {
            let (p, size, motion) = match layer {
                Layer::Primitive{..}=>return Err("Compound rotation is unavailable in a locked editorial graphic".into()),
                Layer::Rect {
                    position,
                    size,
                    motion,
                    ..
                } => (*position, *size, motion),
                Layer::Text {
                    id,
                    position,
                    motion,
                    ..
                } => (
                    *position,
                    *sizes.get(id).ok_or("Missing graphic text measurement")?,
                    motion,
                ),
            };
            if (0..2).any(|i| p[i] < 0. || p[i] + size[i] > f64::from(resolved.size[i]) + 0.001) {
                return Err(format!(
                    "Graphic {} layer {} exceeds the measured story canvas. Revise the layout.",
                    self.id,
                    layer.id()
                ));
            }
            let [dx, dy] = motion.as_ref().map_or([0., 0.], |m| {
                settled = settled.max(((m.start + m.duration) * 1000.).round() as u64);
                m.offset
            });
            if let Some([left, right]) = face_lane {
                if p[0] + dx.min(0.) < f64::from(left)
                    || p[0] + size[0] + dx.max(0.) > f64::from(right) + 0.001
                {
                    return Err(format!("Graphic {} crosses sampled face clearance. Keep the whole label inside x={}–{}.", self.id, left, right));
                }
            }
            rects.push([
                p[0] + dx.min(0.),
                p[1] + dy.min(0.),
                p[0] + size[0] + dx.max(0.),
                p[1] + size[1] + dy.max(0.),
            ]);
        }
        let frame =
            super::story_proposals::sample(self.start + settled, self.end, fps).map_err(|_| {
                format!(
                    "Graphic {} needs a settled frame before its out point",
                    self.id
                )
            })?;
        let local = resolved.operations(&self.prefix, &resources.fonts)?;
        let timed = attach(local, self.start, self.end)?;
        if timed.len() != self.commands {
            return Err("Graphic command budget changed after layout".into());
        }
        operations.extend(timed);
        Ok(Placement {
            id: self.id,
            frame,
            start: self.start,
            end: self.end,
            rects,
        })
    }
}

pub(super) fn face_lane(
    path: &std::path::Path,
    span: (u64, u64),
    canvas_width: u32,
) -> Result<Option<[u32; 2]>, String> {
    let (start, end) = span;
    let path = path.to_str().ok_or("Speaker source path is not UTF-8")?;
    let bytes = crate::media::run_helper(&[
        "story-face-bounds".into(),
        path.into(),
        start.to_string(),
        end.to_string(),
    ])
    .map_err(|error| error.to_string())?;
    #[derive(serde::Deserialize)]
    struct Bounds {
        edges: Vec<[f64; 2]>,
        samples: u32,
    }
    let bounds: Bounds = serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
    if !(3..=21).contains(&bounds.samples)
        || bounds.edges.len() > 256
        || bounds
            .edges
            .iter()
            .any(|[min, max]| !(0. ..=*max).contains(min) || !(0. ..=1.).contains(max))
    {
        return Err("Invalid sampled face geometry".into());
    }
    if bounds.edges.is_empty() {
        return Ok(None);
    }
    let least = bounds.edges.iter().map(|b| b[0]).fold(1., f64::min);
    let most = bounds.edges.iter().map(|b| b[1]).fold(0., f64::max);
    let pad = (canvas_width / 40).max(8);
    let left_end = ((least * f64::from(canvas_width)).floor() as u32).saturating_sub(pad);
    let right_start = ((most * f64::from(canvas_width)).ceil() as u32)
        .saturating_add(pad)
        .min(canvas_width);
    let lane = if left_end >= canvas_width - right_start {
        [0, left_end]
    } else {
        [right_start, canvas_width]
    };
    if lane[1] - lane[0] < 64 {
        return Err("The speaker fills the available face-clearance lanes; review a different label position".into());
    }
    Ok(Some(lane))
}

/// Fit discretionary layout choices made for a new story graphic. The
/// original canvas, ink, type, colours and keyframe timing are preserved.
fn fit_flow(
    option: &OptionPlan,
    viewport: [u32; 2],
    sizes: &BTreeMap<String, [f64; 2]>,
) -> Result<(OptionPlan, bool), String> {
    let Some(flow) = &option.flow else {
        return option.resolve_flow(sizes).map(|resolved| (resolved, false));
    };
    let ink = option
        .layers
        .iter()
        .filter_map(|layer| {
            layer.content().map(|_| {
                sizes
                    .get(layer.id())
                    .copied()
                    .ok_or("Missing graphic ink size")
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut fitted = option.clone();
    fitted.size = viewport;
    if flow.place(viewport, &ink).is_ok() {
        let mut resolved = fitted.resolve_flow(sizes)?;
        resolved.size = option.size;
        return Ok((resolved, false));
    }

    let interpolate = |requested: f64, min: f64, fraction: f64| {
        let floor = requested.min(min);
        floor + (requested - floor) * fraction
    };
    let scaled = |ratio: [f64; 2]| {
        let mut layout = flow.clone();
        for (axis, fraction) in ratio.into_iter().enumerate() {
            layout.margin[axis] = interpolate(flow.margin[axis], 4., fraction);
            if let Some(panel) = &mut layout.panel {
                panel.padding[axis] = interpolate(panel.padding[axis], 4., fraction);
            }
        }
        let axis = usize::from(flow.direction == Direction::Column);
        layout.gap = interpolate(flow.gap, 4., ratio[axis]);
        if let Some(accent) = &mut layout.accent {
            let axis = usize::from(matches!(accent.side, Side::Top | Side::Bottom));
            accent.gap = interpolate(accent.gap, 2., ratio[axis]);
        }
        layout
    };
    scaled([0., 0.]).place(viewport, &ink)?;
    let mut ratio = [0., 0.];
    for axis in 0..2 {
        ratio[axis] = 1.;
        if scaled(ratio).place(viewport, &ink).is_ok() {
            continue;
        }
        let (mut low, mut high) = (0., 1.);
        for _ in 0..12 {
            ratio[axis] = (low + high) / 2.;
            if scaled(ratio).place(viewport, &ink).is_ok() {
                low = ratio[axis];
            } else {
                high = ratio[axis];
            }
        }
        ratio[axis] = low;
    }
    fitted.flow = Some(scaled(ratio));
    let mut resolved = fitted.resolve_flow(sizes)?;
    resolved.size = option.size;
    Ok((resolved, true))
}

/// Layer visibility is interval-based, but native transform and opacity keys
/// are sampled in composition time. Offset keys exactly once, never the cut.
fn attach(local: Vec<Operation>, start: u64, end: u64) -> Result<Vec<Operation>, String> {
    let at = |ms: u64| {
        Time::new(i64::try_from(ms).map_err(|e| e.to_string())?, 1000).map_err(|e| e.to_string())
    };
    let start = at(start)?;
    let end = at(end)?;
    if !start.compare(end).is_lt() {
        return Err("Graphic has no visible interval".into());
    }
    let mut result = Vec::new();
    for mut op in local {
        match &mut op {
            Operation::Shape { id, .. } | Operation::Text { id, .. } => {
                let layer = id.clone();
                result.push(op);
                result.push(Operation::Timing {
                    layer,
                    value: Some(LayerTiming {
                        start,
                        in_point: start,
                        out_point: end,
                    }),
                });
            }
            Operation::Track { track, .. } => {
                for key in &mut track.keys {
                    key.time =
                        crate::evaluate::add_time(start, key.time).map_err(|e| e.to_string())?;
                    if key.time.compare(start).is_lt() || key.time.compare(end).is_gt() {
                        return Err("Graphic animation exceeds its story interval".into());
                    }
                }
                result.push(op);
            }
            _ => return Err("Unexpected operation in graphic design".into()),
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn attachment_keeps_geometry_and_offsets_keys_once_on_fractional_edit() {
        let option:OptionPlan=serde_json::from_value(json!({"id":"label","label":"Speaker","seconds":2,"size":[640,360],
            "layers":[{"kind":"rect","id":"backing","position":[20,110],"size":[240,66],"color":"#164929",
              "motion":{"offset":[-10,0],"start":0.25,"duration":0.5,"fade":true}}]})).unwrap();
        let ops = attach(
            option.operations("edit", &BTreeMap::new()).unwrap(),
            2385,
            4385,
        )
        .unwrap();
        let [Operation::Shape {
            id, position, size, ..
        }, Operation::Timing {
            layer,
            value: Some(t),
        }, Operation::Track { track: opacity, .. }, Operation::Track {
            track: movement, ..
        }] = ops.as_slice()
        else {
            panic!()
        };
        assert_eq!(id, layer);
        assert_eq!(*position, [20., 110.]);
        assert_eq!(*size, [240., 66.]);
        assert_eq!(t.start, Time::new(2385, 1000).unwrap());
        assert_eq!(t.in_point, t.start);
        assert_eq!(t.out_point, Time::new(4385, 1000).unwrap());
        for track in [opacity, movement] {
            assert_eq!(track.keys[0].time, Time::new(2635, 1000).unwrap());
            assert_eq!(track.keys[1].time, Time::new(3135, 1000).unwrap());
        }
        assert_eq!(
            crate::evaluate::sample(movement, t.start).unwrap(),
            json!([10., 110.])
        );
        assert_eq!(
            crate::evaluate::sample(opacity, t.start).unwrap(),
            json!(0.)
        );
        assert!(attach(
            option.operations("edit", &BTreeMap::new()).unwrap(),
            2385,
            2500
        )
        .is_err());
    }
    #[test]
    fn measured_spacing_fits_the_viewport_without_changing_the_type_or_motion() {
        let option: OptionPlan = serde_json::from_value(json!({
            "id":"title","label":"Opening","seconds":3,"size":[640,360],
            "flow":{"anchor":"center","align":"center","direction":"row","margin":[80,80],"gap":40,
                "panel":{"color":"#1a1a1a","padding":[64,32]}},
            "layers":[{"kind":"text","id":"title","text":"The exact title","fontId":"arial","size":52,
                "weight":700,"color":"#ffffff","position":[0,0],
                "motion":{"offset":[0,0],"start":0,"duration":1.2,"fade":true}}]
        })).unwrap();
        let sizes = BTreeMap::from([("title".into(), [596., 50.])]);
        assert!(option.resolve_flow(&sizes).is_err());
        let (resolved, adjusted) = fit_flow(&option, [640, 200], &sizes).unwrap();
        assert!(adjusted);
        assert_eq!(resolved.size, [640, 360]);
        let mut unchanged = option.layers[0].clone();
        let [Layer::Rect { position, size, .. }, actual @ Layer::Text {
            position: text_position,
            ..
        }] = resolved.layers.as_slice()
        else {
            panic!("Expected a native panel and text");
        };
        if let Layer::Text { position, .. } = &mut unchanged {
            *position = *text_position;
        }
        assert_eq!(*actual, unchanged);
        assert!(position[0] >= 0. && position[0] + size[0] <= 640.);
        assert!(position[1] >= 0. && position[1] + size[1] <= 200.);
        assert!(fit_flow(&option, [596, 200], &sizes).is_err());
    }

    #[test]
    fn caption_clearance_depends_on_measured_bounds_and_time() {
        let p = Placement {
            id: "speaker".into(),
            frame: 42,
            start: 1500,
            end: 3500,
            rects: vec![[0., 150., 310., 220.]],
        };
        assert!(p.check_caption(0, 1500, [80., 190., 460., 100.]).is_ok());
        assert!(p
            .check_caption(1500, 3100, [80., 190., 460., 100.])
            .is_err());
        assert!(p.check_caption(1500, 3100, [80., 220., 460., 70.]).is_ok());
        assert!(p.check_caption(3500, 4500, [80., 190., 460., 100.]).is_ok());
    }
}
