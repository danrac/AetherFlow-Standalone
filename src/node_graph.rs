//! A composition image graph. Every connection carries a rendered RGBA image.
use crate::{
    document::{Document, Effect, Time},
    error,
    render::{self, Image},
    Result,
};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
pub const EXT: &str = "org.aetherflow.node-graphs";
pub const MAX_COMPILED_NODES: usize = 256;
pub const EXPANDED_GRAPH_FEATURE: &str = "expanded-node-graph-capacity.v1";
const GPU_NODE_CACHE_BUDGET_BYTES: u64 = 512 * 1024 * 1024;
// A node can be evaluating while its cached inputs are still live. Reserve
// room for the output plus two pass-local RGBA32F surfaces before starting a
// cache miss; the post-insertion check below then accounts for actual frames.
const GPU_NODE_TRANSIENT_SURFACES: u64 = 3;

#[cfg(test)]
thread_local! {
    static LAST_GRAPH_FRAME_CSE_HITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static CSE_PRELOOKUP_CANCEL_AT: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
    static CSE_PRELOOKUP_COUNT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static CSE_PRELOOKUP_CANCEL_SIGNAL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub(crate) fn take_last_graph_frame_cse_hits() -> usize {
    LAST_GRAPH_FRAME_CSE_HITS.with(std::cell::Cell::take)
}

#[cfg(test)]
fn test_cse_cancel_on_prelookup(ordinal: usize) {
    CSE_PRELOOKUP_COUNT.with(|count| count.set(0));
    CSE_PRELOOKUP_CANCEL_SIGNAL.with(|signal| signal.set(false));
    CSE_PRELOOKUP_CANCEL_AT.with(|target| target.set(Some(ordinal)));
}

#[cfg(test)]
fn test_cse_prelookup_cancelled() -> bool {
    CSE_PRELOOKUP_CANCEL_SIGNAL.with(std::cell::Cell::get)
}

#[cfg(test)]
fn test_cse_prelookup_count() -> usize {
    CSE_PRELOOKUP_COUNT.with(std::cell::Cell::get)
}

#[cfg(test)]
struct TestCseCancelGuard;

#[cfg(test)]
impl Drop for TestCseCancelGuard {
    fn drop(&mut self) {
        CSE_PRELOOKUP_CANCEL_AT.with(|target| target.set(None));
        CSE_PRELOOKUP_COUNT.with(|count| count.set(0));
        CSE_PRELOOKUP_CANCEL_SIGNAL.with(|signal| signal.set(false));
    }
}

/// Reject a composition input that would create a cycle or exceed the
/// document's existing eight-composition nesting limit.
pub fn preflight_composition_input(doc: &Document, source: &str) -> Result<()> {
    preflight_composition_input_at(doc, &doc.composition().id, source)
}

/// Reject a composition source insertion at an explicit target composition.
/// This is used by inline Object Input editing while its parent composition
/// remains active in the Studio session.
pub fn preflight_composition_input_at(
    doc: &Document,
    target_composition: &str,
    source: &str,
) -> Result<()> {
    if !doc
        .compositions
        .iter()
        .any(|composition| composition.id == target_composition)
    {
        return Err(error(
            "MISSING_OBJECT",
            target_composition,
            "target composition not found",
        ));
    }
    if crate::glb_import::has_assembly(doc,source){
        return Err(error("UNSUPPORTED_FEATURE",source,
            "Add the 3D assembly to the Timeline; a single Item Input cannot represent its editable scene children"));
    }
    let parent = target_composition;
    if !doc.compositions.iter().any(|c| c.id == source) {
        return Ok(());
    }
    // Detect whether the proposed source already reaches the target before
    // applying memoized depth calculations. Depth memoization across roots
    // alone can hide this newly closed path when it reuses a completed node.
    fn reaches_target(
        doc: &Document,
        id: &str,
        target: &str,
        visiting: &mut BTreeSet<String>,
        visited: &mut BTreeSet<String>,
    ) -> bool {
        if id == target {
            return true;
        }
        if !visited.insert(id.to_owned()) {
            return false;
        }
        if !visiting.insert(id.to_owned()) {
            return false;
        }
        let found = doc
            .compositions
            .iter()
            .find(|composition| composition.id == id)
            .is_some_and(|composition| {
                composition
                    .layers
                    .iter()
                    .filter_map(|layer| layer.source.as_deref())
                    .filter(|child| {
                        doc.compositions
                            .iter()
                            .any(|composition| composition.id == *child)
                    })
                    .any(|child| reaches_target(doc, child, target, visiting, visited))
            });
        visiting.remove(id);
        found
    }
    if reaches_target(
        doc,
        source,
        parent,
        &mut BTreeSet::new(),
        &mut BTreeSet::new(),
    ) {
        return Err(error(
            "COMPOSITION_CYCLE",
            source,
            "composition input would create a cycle",
        ));
    }
    fn depth(
        doc: &Document,
        id: &str,
        parent: &str,
        added_source: &str,
        stack: &mut Vec<String>,
        completed: &mut BTreeMap<String, usize>,
    ) -> Result<usize> {
        if stack.iter().any(|active| active == id) {
            return Err(error(
                "COMPOSITION_CYCLE",
                id,
                "composition input would create a cycle",
            ));
        }
        if let Some(depth) = completed.get(id) {
            return Ok(*depth);
        }
        let composition = doc
            .compositions
            .iter()
            .find(|composition| composition.id == id)
            .ok_or_else(|| error("MISSING_OBJECT", id, "composition input not found"))?;
        stack.push(id.into());
        let mut child_ids: Vec<&str> = composition
            .layers
            .iter()
            .filter_map(|layer| layer.source.as_deref())
            .filter(|source| doc.compositions.iter().any(|c| c.id == *source))
            .collect();
        if id == parent {
            child_ids.push(added_source);
        }
        let mut longest_child = 0;
        for child in child_ids {
            longest_child =
                longest_child.max(depth(doc, child, parent, added_source, stack, completed)?);
        }
        stack.pop();
        let result = longest_child + 1;
        if result > 8 {
            return Err(error(
                "LIMIT_EXCEEDED",
                id,
                "composition nesting must be at most 8 levels",
            ));
        }
        completed.insert(id.into(), result);
        Ok(result)
    }
    let mut completed = BTreeMap::new();
    for composition in &doc.compositions {
        depth(
            doc,
            &composition.id,
            parent,
            source,
            &mut Vec::new(),
            &mut completed,
        )?;
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Node {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layer_inputs: Vec<LayerInputBinding>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maps: Option<crate::texture_maps::Settings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub difference_matte: Option<DifferenceMatteSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gradient_wipe: Option<GradientWipeSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blend_image: Option<BlendImageSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compound_arithmetic: Option<CompoundArithmeticSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calculations: Option<CalculationsSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stereo_views: Option<StereoViewsSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compound_blur: Option<CompoundBlurSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vector_blur: Option<VectorBlurSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texturize: Option<TexturizeSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment_map: Option<EnvironmentMapSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_link: Option<ColorLinkSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub displacement_map: Option<DisplacementMapSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub posterize_time: Option<PosterizeTimeSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_difference: Option<TimeDifferenceSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub echo: Option<EchoSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temporal_blend: Option<TemporalBlendSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timewarp: Option<TimewarpSettings>,
    pub id: String,
    pub name: String,
    pub kind: String,
    #[serde(default)]
    pub layer: Option<String>,
    #[serde(default)]
    pub effect: Option<Effect>,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub secondary: Option<String>,
    #[serde(default = "normal")]
    pub mode: String,
    #[serde(default)]
    pub position: [f32; 2],
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DifferenceMatteView {
    #[default]
    Final,
    Source,
    Matte,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DifferenceMatteSettings {
    pub tolerance: f32,
    pub softness: f32,
    pub view: DifferenceMatteView,
}

impl Default for DifferenceMatteSettings {
    fn default() -> Self {
        Self {
            tolerance: 15.0,
            softness: 0.0,
            view: DifferenceMatteView::Final,
        }
    }
}

impl DifferenceMatteSettings {
    pub(crate) fn valid(self) -> bool {
        (0.0..=100.0).contains(&self.tolerance) && (0.0..=100.0).contains(&self.softness)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GradientWipeSettings {
    pub completion: f32,
    pub softness: f32,
    pub invert: bool,
}

impl GradientWipeSettings {
    pub(crate) fn valid(self) -> bool {
        (0.0..=100.0).contains(&self.completion) && (0.0..=100.0).contains(&self.softness)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompoundBlurSettings {
    pub radius: f32,
    pub invert: bool,
}
impl Default for CompoundBlurSettings {
    fn default() -> Self {
        Self {
            radius: 20.0,
            invert: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TexturizeSettings {
    pub direction: f32,
    pub contrast: f32,
}
impl Default for TexturizeSettings {
    fn default() -> Self {
        Self {
            direction: 135.0,
            contrast: 1.0,
        }
    }
}
impl TexturizeSettings {
    pub(crate) fn valid(self) -> bool {
        (-360.0..=360.0).contains(&self.direction) && (0.0..=2.0).contains(&self.contrast)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnvironmentMapSettings {
    pub mapping: u8,
    pub pan: f32,
    pub height: f32,
    pub filter: bool,
}

impl Default for EnvironmentMapSettings {
    fn default() -> Self {
        Self {
            mapping: 0,
            pan: 0.0,
            height: 10.0,
            filter: true,
        }
    }
}

impl EnvironmentMapSettings {
    pub(crate) fn valid(self) -> bool {
        self.mapping <= 2
            && (-360.0..=360.0).contains(&self.pan)
            && (0.0..=100.0).contains(&self.height)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ColorLinkSettings {
    pub blend: u8,
    pub opacity: f32,
}

impl Default for ColorLinkSettings {
    fn default() -> Self {
        Self {
            blend: 0,
            opacity: 100.0,
        }
    }
}

impl ColorLinkSettings {
    pub(crate) fn valid(self) -> bool {
        self.blend <= 2 && (0.0..=100.0).contains(&self.opacity)
    }
}

pub const VECTOR_BLUR_MODES: [&str; 5] = [
    "Natural",
    "Constant Length",
    "Perpendicular",
    "Direction Center",
    "Direction Fading",
];
pub const VECTOR_BLUR_CHANNELS: [&str; 8] = [
    "Red",
    "Green",
    "Blue",
    "Alpha",
    "Luminance",
    "Lightness",
    "Hue",
    "Saturation",
];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VectorBlurSettings {
    pub amount: f32,
    pub angle: f32,
    pub softness: u8,
    pub channel: u8,
    pub mode: u8,
}

impl Default for VectorBlurSettings {
    fn default() -> Self {
        Self {
            amount: 10.0,
            angle: 0.0,
            softness: 0,
            channel: 4,
            mode: 0,
        }
    }
}
impl VectorBlurSettings {
    fn valid(self) -> bool {
        (0.0..=128.0).contains(&self.amount)
            && (-360.0..=360.0).contains(&self.angle)
            && self.softness <= 7
            && usize::from(self.mode) < VECTOR_BLUR_MODES.len()
            && usize::from(self.channel) < VECTOR_BLUR_CHANNELS.len()
    }
}

pub const STEREO_VIEWS: [&str; 9] = [
    "Side by Side",
    "Over Under",
    "Interlace",
    "Red Green",
    "Red Blue",
    "Balanced Color",
    "Balanced Red Green",
    "Balanced Red Blue",
    "Difference",
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StereoViewsSettings {
    pub view: u8,
    pub swap: bool,
    pub convergence: f32,
    pub vertical: f32,
}

impl StereoViewsSettings {
    fn valid(self) -> bool {
        usize::from(self.view) < STEREO_VIEWS.len()
            && (-1000.0..=1000.0).contains(&self.convergence)
            && (-1000.0..=1000.0).contains(&self.vertical)
    }
}

pub const CALCULATIONS_CHANNELS: [&str; 6] = ["RGBA", "Gray", "Red", "Green", "Blue", "Alpha"];
pub const CALCULATIONS_BLEND_MODES: [&str; 9] = [
    "Normal",
    "Multiply",
    "Screen",
    "Overlay",
    "Add",
    "Subtract",
    "Difference",
    "Darken",
    "Lighten",
];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CalculationsSettings {
    pub input_channel: u8,
    pub invert_input: bool,
    pub secondary_channel: u8,
    pub invert_secondary: bool,
    pub secondary_opacity: f32,
    pub blend: u8,
    pub preserve_transparency: bool,
}

impl Default for CalculationsSettings {
    fn default() -> Self {
        Self {
            input_channel: 0,
            invert_input: false,
            secondary_channel: 0,
            invert_secondary: false,
            secondary_opacity: 100.0,
            blend: 0,
            preserve_transparency: false,
        }
    }
}
impl CalculationsSettings {
    fn valid(self) -> bool {
        usize::from(self.input_channel) < CALCULATIONS_CHANNELS.len()
            && usize::from(self.secondary_channel) < CALCULATIONS_CHANNELS.len()
            && usize::from(self.blend) < CALCULATIONS_BLEND_MODES.len()
            && (0.0..=100.0).contains(&self.secondary_opacity)
    }
}

pub const COMPOUND_ARITHMETIC_OPERATORS: [&str; 15] = [
    "Copy",
    "Add",
    "Subtract",
    "Multiply",
    "Difference",
    "And",
    "Or",
    "Xor",
    "Lighten",
    "Darken",
    "Minimum",
    "Maximum",
    "Screen",
    "Overlay",
    "Hard Light",
];
pub const COMPOUND_ARITHMETIC_CHANNELS: [&str; 3] = ["RGB", "ARGB", "Alpha"];
pub const COMPOUND_ARITHMETIC_OVERFLOW: [&str; 3] = ["Clip", "Wrap", "Scale"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompoundArithmeticSettings {
    pub operator: u8,
    pub channels: u8,
    pub overflow: u8,
    pub original: f32,
}

impl CompoundArithmeticSettings {
    fn valid(self) -> bool {
        usize::from(self.operator) < COMPOUND_ARITHMETIC_OPERATORS.len()
            && usize::from(self.channels) < COMPOUND_ARITHMETIC_CHANNELS.len()
            && usize::from(self.overflow) < COMPOUND_ARITHMETIC_OVERFLOW.len()
            && (0.0..=100.0).contains(&self.original)
    }
}

pub const BLEND_IMAGE_MODES: [&str; 5] = [
    "Crossfade",
    "Color Only",
    "Tint Only",
    "Darken Only",
    "Lighten Only",
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlendImageSettings {
    pub mode: u8,
    pub original: f32,
}

impl BlendImageSettings {
    fn valid(self) -> bool {
        usize::from(self.mode) < BLEND_IMAGE_MODES.len() && (0.0..=100.0).contains(&self.original)
    }
}

pub const DISPLACEMENT_CHANNELS: [&str; 11] = [
    "Red",
    "Green",
    "Blue",
    "Alpha",
    "Luminance",
    "Hue",
    "Lightness",
    "Saturation",
    "Full",
    "Half",
    "Off",
];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DisplacementMapSettings {
    pub x_channel: u8,
    pub y_channel: u8,
    pub max_x: f32,
    pub max_y: f32,
    pub wrap: bool,
}

impl Default for DisplacementMapSettings {
    fn default() -> Self {
        Self {
            x_channel: 0,
            y_channel: 1,
            max_x: 5.0,
            max_y: 5.0,
            wrap: false,
        }
    }
}

impl DisplacementMapSettings {
    pub(crate) fn valid(self) -> bool {
        usize::from(self.x_channel) < DISPLACEMENT_CHANNELS.len()
            && usize::from(self.y_channel) < DISPLACEMENT_CHANNELS.len()
            && (-32_000.0..=32_000.0).contains(&self.max_x)
            && (-32_000.0..=32_000.0).contains(&self.max_y)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PosterizeTimeSettings {
    pub frame_rate: f32,
}

impl Default for PosterizeTimeSettings {
    fn default() -> Self {
        Self { frame_rate: 12.0 }
    }
}

impl PosterizeTimeSettings {
    fn valid(self) -> bool {
        (0.1..=99.0).contains(&self.frame_rate)
    }

    fn sample(self, time: Time) -> Result<Time> {
        // Preserve rational output and exact bucket boundaries at milliframe
        // precision. Do not use f32 seconds to decide boundaries.
        let milli_rate = (f64::from(self.frame_rate) * 1000.0).round() as i128;
        let tick = (i128::from(time.num) * milli_rate).div_euclid(i128::from(time.den) * 1000);
        Time::wide(tick * 1000, milli_rate)
    }
}

pub const ECHO_OPERATORS: [&str; 7] = [
    "Add",
    "Maximum",
    "Minimum",
    "Screen",
    "Composite In Back",
    "Composite In Front",
    "Blend",
];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EchoSettings {
    pub offset_frames: i16,
    pub echoes: u8,
    pub intensity: f32,
    pub decay: f32,
    pub operator: u8,
}

impl Default for EchoSettings {
    fn default() -> Self {
        Self {
            offset_frames: -1,
            echoes: 1,
            intensity: 1.0,
            decay: 0.5,
            operator: 5,
        }
    }
}

impl EchoSettings {
    fn valid(self) -> bool {
        (-720..=720).contains(&self.offset_frames)
            && self.echoes <= 8
            && (0.0..=1.0).contains(&self.intensity)
            && (0.0..=1.0).contains(&self.decay)
            && usize::from(self.operator) < ECHO_OPERATORS.len()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemporalBlendSettings {
    pub backward: u8,
    pub forward: u8,
}

impl Default for TemporalBlendSettings {
    fn default() -> Self {
        Self {
            backward: 3,
            forward: 3,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimewarpSettings {
    pub speed: i16,
    pub source_frame: i32,
    pub use_source_frame: bool,
    pub frame_mix: bool,
}

impl Default for TimewarpSettings {
    fn default() -> Self {
        Self {
            speed: 50,
            source_frame: 0,
            use_source_frame: false,
            frame_mix: true,
        }
    }
}

impl TimewarpSettings {
    fn valid(self) -> bool {
        (0..=1000).contains(&self.speed) && (-100000..=100000).contains(&self.source_frame)
    }

    fn sample(
        self,
        time: Time,
        comp: &crate::document::Composition,
    ) -> Result<(Time, Option<(Time, f32)>)> {
        let rate = comp.fps;
        let fps_num = i128::from(rate.num);
        let fps_den = i128::from(rate.den);
        let last = (i128::from(comp.duration.num) * fps_num - 1)
            / (i128::from(comp.duration.den) * fps_den);
        let (numerator, denominator) = if self.use_source_frame {
            (i128::from(self.source_frame), 1)
        } else {
            (
                i128::from(time.num) * i128::from(self.speed) * fps_num,
                100 * i128::from(time.den) * fps_den,
            )
        };
        let first = numerator.div_euclid(denominator).clamp(0, last);
        let start = Time::wide(first * fps_den, fps_num)?;
        let fraction = numerator.rem_euclid(denominator);
        let next = if self.frame_mix && fraction > 0 && numerator >= 0 && first < last {
            Some((
                Time::wide((first + 1) * fps_den, fps_num)?,
                (fraction as f64 / denominator as f64) as f32,
            ))
        } else {
            None
        };
        Ok((start, next))
    }
}

fn offset_sample_time(time: Time, rate: Time, frames: i32) -> Result<Time> {
    let offset = i128::from(frames) * i128::from(rate.den);
    Time::wide(
        i128::from(time.num) * i128::from(rate.num) + offset * i128::from(time.den),
        i128::from(time.den) * i128::from(rate.num),
    )
}

pub const TIME_DIFFERENCE_ALPHA: [&str; 9] = [
    "Original",
    "Target",
    "Blend",
    "Max",
    "Full On",
    "Lightness Of Result",
    "Max Of Result",
    "Alpha Difference",
    "Alpha Difference Only",
];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimeDifferenceSettings {
    pub offset_frames: i16,
    pub contrast: f32,
    pub absolute: bool,
    pub alpha: u8,
}

impl Default for TimeDifferenceSettings {
    fn default() -> Self {
        Self {
            offset_frames: -1,
            contrast: 0.0,
            absolute: true,
            alpha: 4,
        }
    }
}

impl TimeDifferenceSettings {
    pub(crate) fn valid(self) -> bool {
        (-720..=720).contains(&self.offset_frames)
            && (0.0..=100.0).contains(&self.contrast)
            && usize::from(self.alpha) < TIME_DIFFERENCE_ALPHA.len()
    }

    fn reference_time(self, time: Time, comp: &crate::document::Composition) -> Result<Time> {
        let rate = comp.fps;
        let shifted = offset_sample_time(time, rate, i32::from(self.offset_frames))?;
        if shifted.num < 0 {
            return Time::new(0, 1);
        }
        if !shifted.compare(comp.duration).is_lt() {
            let end_frames_num = i128::from(comp.duration.num) * i128::from(rate.num);
            let end_frames_den = i128::from(comp.duration.den) * i128::from(rate.den);
            let last = (end_frames_num - 1) / end_frames_den;
            return Time::wide(last * i128::from(rate.den), i128::from(rate.num));
        }
        Ok(shifted)
    }
}

/// A layer-ID-addressed connection from an image-processing branch to the
/// canonical Timeline Stack. Its vector order is not render order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayerInputBinding {
    pub layer_id: String,
    pub node_id: String,
}
fn normal() -> String {
    "normal".into()
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Graph {
    pub enabled: bool,
    pub nodes: Vec<Node>,
}
pub fn get(doc: &Document) -> Option<Graph> {
    doc.extensions
        .get(EXT)?
        .get(&doc.composition().id)
        .and_then(|v| serde_json::from_value(v.clone()).ok())
}
pub fn store(doc: &mut Document, graph: &Graph) {
    store_for_composition(doc, &doc.composition().id.clone(), graph);
}

/// Store a graph against its canonical composition ID without changing the
/// document's active composition.
pub fn store_for_composition(doc: &mut Document, composition: &str, graph: &Graph) {
    if graph.nodes.len()>32 {crate::editor::feature(doc,EXPANDED_GRAPH_FEATURE);}
    if graph.nodes.iter().any(|n|n.effect.as_ref().is_some_and(crate::effects::grid_uses_new_controls)){crate::editor::feature(doc,crate::effects::GRID_MATERIAL_FEATURE);}
    if graph.nodes.iter().any(|n|n.kind=="composite" && crate::document::expanded_blend_mode(&n.mode)) {
        crate::editor::feature(doc, crate::document::EXPANDED_BLEND_FEATURE);
    }
    if graph
        .nodes
        .iter()
        .filter_map(|node| node.effect.as_ref())
        .any(|effect| !effect.expressions.is_empty())
    {
        crate::editor::feature(doc, "effect-expressions.v1");
    }
    if graph.nodes.iter().any(|n| n.maps.is_some()) {
        crate::editor::feature(doc, "texture-maps.v1");
    }
    if graph.nodes.iter().any(|n|n.maps.as_ref().is_some_and(|m|m.relief.is_some())){crate::editor::feature(doc,crate::texture_maps::RELIEF_FEATURE);}
    if graph
        .nodes
        .iter()
        .any(|node| node.kind == "composition_stack")
    {
        crate::editor::feature(doc, "composition-stack.v1");
    }
    if graph.nodes.iter().any(|node| {
        node.kind == "layer_input"
            || (!node.layer_inputs.is_empty() && node.kind == "composition_stack")
    }) {
        crate::editor::feature(doc, "composition-stack-inputs.v1");
    }
    if graph
        .nodes
        .iter()
        .any(|node| node.kind == "difference_matte")
    {
        crate::editor::feature(doc, "difference-matte-node.v1");
    }
    if graph.nodes.iter().any(|node| node.kind == "gradient_wipe") {
        crate::editor::feature(doc, "gradient-wipe-node.v1");
    }
    if graph
        .nodes
        .iter()
        .any(|node| node.kind == "displacement_map")
    {
        crate::editor::feature(doc, "displacement-map-node.v1");
    }
    if graph.nodes.iter().any(|node| node.kind == "posterize_time") {
        crate::editor::feature(doc, "posterize-time-node.v1");
    }
    if graph
        .nodes
        .iter()
        .any(|node| node.kind == "time_difference")
    {
        crate::editor::feature(doc, "time-difference-node.v1");
    }
    if graph.nodes.iter().any(|node| node.kind == "echo") {
        crate::editor::feature(doc, "echo-node.v1");
    }
    if graph.nodes.iter().any(|node| node.kind == "temporal_blend") {
        crate::editor::feature(doc, "temporal-blend-node.v1");
    }
    if graph.nodes.iter().any(|node| node.kind == "timewarp") {
        crate::editor::feature(doc, "timewarp-node.v1");
    }
    if graph.nodes.iter().any(|node| node.kind == "blend_image") {
        crate::editor::feature(doc, "blend-image-node.v1");
    }
    if graph
        .nodes
        .iter()
        .any(|node| node.kind == "compound_arithmetic")
    {
        crate::editor::feature(doc, "compound-arithmetic-node.v1");
    }
    if graph.nodes.iter().any(|node| node.kind == "calculations") {
        crate::editor::feature(doc, "calculations-node.v1");
    }
    if graph.nodes.iter().any(|node| node.kind == "stereo_views") {
        crate::editor::feature(doc, "stereo-views-node.v1");
    }
    if graph.nodes.iter().any(|node| node.kind == "compound_blur") {
        crate::editor::feature(doc, "compound-blur-node.v1");
    }
    if graph.nodes.iter().any(|node| node.kind == "vector_blur") {
        crate::editor::feature(doc, "vector-blur-node.v1");
    }
    if graph.nodes.iter().any(|node| node.kind == "texturize") {
        crate::editor::feature(doc, "texturize-node.v1");
    }
    if graph
        .nodes
        .iter()
        .any(|node| node.kind == "environment_map")
    {
        crate::editor::feature(doc, "environment-map-node.v1");
    }
    if graph.nodes.iter().any(|node| node.kind == "color_link") {
        crate::editor::feature(doc, "color-link-node.v1");
    }
    doc.extensions
        .entry(EXT.into())
        .or_insert_with(|| serde_json::json!({}))[composition] =
        serde_json::to_value(graph).unwrap();
    crate::editor::feature(doc, "node-graph.v1");
}

pub fn get_for_composition(doc: &Document, composition: &str) -> Option<Graph> {
    doc.extensions
        .get(EXT)?
        .get(composition)
        .and_then(|value| serde_json::from_value(value.clone()).ok())
}

/// Create one real layer instance in `target_composition` and its matching
/// Object Input node. Existing graph nodes, edges, and output wiring are
/// retained. The caller commits the returned Document as one undoable edit.
pub fn add_layer_input_to_composition(
    doc: &Document,
    target_composition: &str,
    source: &str,
) -> Result<(String, Document)> {
    preflight_composition_input_at(doc, target_composition, source)?;
    if !doc.assets.iter().any(|asset| asset.id == source)
        && !doc
            .compositions
            .iter()
            .any(|composition| composition.id == source)
    {
        return Err(error("MISSING_OBJECT", source, "source item not found"));
    }
    let active_composition = doc.active_composition.clone();
    let mut scoped = doc.clone();
    scoped.active_composition = Some(target_composition.to_owned());
    let (layer_id, command) = crate::editor::centered_instance(&scoped, source)?;
    let crate::session::Command::ReplaceDocument { mut document } = command else {
        return Err(error(
            "INVALID_GRAPH",
            source,
            "composition input did not produce a document edit",
        ));
    };
    document.active_composition = active_composition;
    let layer_name = document
        .compositions
        .iter()
        .find(|composition| composition.id == target_composition)
        .and_then(|composition| composition.layers.iter().find(|layer| layer.id == layer_id))
        .map(|layer| layer.name.clone())
        .ok_or_else(|| {
            error(
                "MISSING_OBJECT",
                &layer_id,
                "created composition layer not found",
            )
        })?;
    let mut graph = get_for_composition(&document, target_composition).unwrap_or_default();
    let mut node = new_node(&graph, "source");
    node.name = layer_name;
    node.layer = Some(layer_id.clone());
    graph.nodes.push(node);
    store_for_composition(&mut document, target_composition, &graph);
    document.validate()?;
    Ok((layer_id, document))
}

/// Return a validated document with one target composition's canonical order
/// updated. This keeps timeline order edits scoped when another composition
/// remains active in the editor.
pub fn reordered_composition_document(
    doc: &Document,
    target_composition: &str,
    layer: &str,
    display_gap: usize,
) -> Result<Document> {
    let mut document = doc.clone();
    let composition = document
        .compositions
        .iter_mut()
        .find(|composition| composition.id == target_composition)
        .ok_or_else(|| {
            error(
                "MISSING_OBJECT",
                target_composition,
                "target composition not found",
            )
        })?;
    if !composition.layer_order.iter().any(|id| id == layer) {
        return Err(error(
            "MISSING_OBJECT",
            layer,
            "layer not found in target composition",
        ));
    }
    composition.layer_order = reordered_layer_order(&composition.layer_order, layer, display_gap);
    document.validate()?;
    Ok(document)
}
pub fn active(doc: &Document) -> bool {
    get(doc).is_some_and(|g| g.enabled)
}

/// The composition graph currently carries rendered color images only. An
/// audio-only or camera layer therefore has no supported graph output.
pub fn source_output(doc: &Document, layer_id: &str) -> Option<&'static str> {
    let layer = doc
        .composition()
        .layers
        .iter()
        .find(|layer| layer.id == layer_id)?;
    if layer.kind == "adjustment"
        || layer.camera.is_some()
        || layer.source.as_ref().is_some_and(|source| {
            doc.assets
                .iter()
                .any(|asset| asset.id == *source && asset.kind == "audio")
        })
    {
        None
    } else {
        Some("Image")
    }
}

pub fn source_layer_exists(doc: &Document, layer_id: &str) -> bool {
    doc.composition()
        .layers
        .iter()
        .any(|layer| layer.id == layer_id)
}

/// Return the stable source-layer identity carried through a Layer Input and
/// its effect/passthrough chain. Image-only graph branches return `None`.
pub fn contribution_layer_for_node(graph: &Graph, node_id: &str) -> Option<String> {
    contribution_layer(graph, node_id, &mut BTreeSet::new())
        .ok()
        .flatten()
}

/// Whether every consumer of this node can preserve layer-contribution
/// provenance if it is switched from Image to Layer Input.
pub fn can_become_layer_input(graph: &Graph, node_id: &str) -> bool {
    fn consumers_are_compatible(graph: &Graph, node_id: &str, seen: &mut BTreeSet<String>) -> bool {
        if !seen.insert(node_id.to_owned()) {
            return true;
        }
        graph
            .nodes
            .iter()
            .filter(|node| {
                node.source.as_deref() == Some(node_id)
                    || node.secondary.as_deref() == Some(node_id)
                    || node
                        .layer_inputs
                        .iter()
                        .any(|input| input.node_id == node_id)
            })
            .all(|consumer| match consumer.kind.as_str() {
                "effect" | "passthrough" | "posterize_time" | "echo" | "temporal_blend"
                | "timewarp" => consumers_are_compatible(graph, &consumer.id, seen),
                "matte"
                | "time_difference"
                | "difference_matte"
                | "gradient_wipe"
                | "blend_image"
                | "compound_arithmetic"
                | "calculations"
                | "compound_blur"
                | "vector_blur"
                | "texturize"
                | "environment_map"
                | "color_link"
                | "displacement_map"
                    if consumer.source.as_deref() == Some(node_id)
                        && consumer.secondary.as_deref() != Some(node_id) =>
                {
                    consumers_are_compatible(graph, &consumer.id, seen)
                }
                "composition_stack" => true,
                _ => false,
            })
    }
    consumers_are_compatible(graph, node_id, &mut BTreeSet::new())
}

/// Explain why a canonical layer cannot yet be used as a post-appearance
/// graph contribution. Keep this contract shared by renderer and editor UI.
pub fn contribution_unavailable_reason(doc: &Document, layer_id: &str) -> Option<&'static str> {
    let composition = doc.composition();
    let Some(layer) = composition.layers.iter().find(|layer| layer.id == layer_id) else {
        return Some("This input references a removed timeline layer; rebind it to continue");
    };
    if layer.scene_3d || layer.camera.is_some() || layer.light.is_some() {
        Some("3D, camera, and light layers are not supported as independent graph inputs")
    } else if !layer.modifiers.is_empty() {
        Some("Modifier-expanded layers are not supported as independent graph inputs")
    } else if composition.motion_blur.enabled
        && composition
            .layers
            .iter()
            .any(|candidate| candidate.motion_blur && candidate.visible)
    {
        Some("Disable composition motion blur to process individual layers in the graph")
    } else {
        source_output(doc, layer_id)
            .is_none()
            .then_some("This layer has no supported image output")
    }
}

/// Find the graph input bound to a canonical composition layer ID.
pub fn source_node_for_layer<'a>(
    doc: &Document,
    graph: &'a Graph,
    layer_id: &str,
) -> Option<&'a Node> {
    if !source_layer_exists(doc, layer_id) {
        return None;
    }
    graph
        .nodes
        .iter()
        .find(|node| node.kind == "source" && node.layer.as_deref() == Some(layer_id))
}

/// Move one layer to a drop gap measured in the timeline's front-to-back
/// display order. The stored composition order uses the reverse orientation.
pub fn reordered_layer_order(order: &[String], dragged: &str, display_gap: usize) -> Vec<String> {
    let mut display = order.iter().rev().cloned().collect::<Vec<_>>();
    let Some(index) = display.iter().position(|id| id == dragged) else {
        return order.to_vec();
    };
    let layer = display.remove(index);
    display.insert(display_gap.min(display.len()), layer);
    display.reverse();
    display
}
pub fn validate(doc: &Document) -> Result<()> {
    let Some(value) = doc.extensions.get(EXT) else {
        return Ok(());
    };
    if !doc.required_features.iter().any(|f| f == "node-graph.v1") {
        return Err(error(
            "MISSING_FEATURE",
            EXT,
            "graph requires node-graph.v1",
        ));
    }
    let map = value
        .as_object()
        .ok_or_else(|| error("INVALID_GRAPH", EXT, "expected composition map"))?;
    for (id, value) in map {
        let _c = doc
            .compositions
            .iter()
            .find(|c| &c.id == id)
            .ok_or_else(|| error("INVALID_REFERENCE", id, "graph composition missing"))?;
        let graph: Graph = serde_json::from_value(value.clone())
            .map_err(|e| error("INVALID_GRAPH", id, &e.to_string()))?;
        if graph.nodes.iter().any(|n| n.maps.is_some())
            && !doc.required_features.iter().any(|f| f == "texture-maps.v1")
        {
            return Err(error("MISSING_FEATURE", id, "texture-maps.v1 required"));
        }
        if graph.nodes.iter().any(|n|n.maps.as_ref().is_some_and(|m|m.relief.is_some()))&&!doc.required_features.iter().any(|f|f==crate::texture_maps::RELIEF_FEATURE){return Err(error("MISSING_FEATURE",id,"texture-maps-multiscale-relief.v1 required"));}
        if graph.nodes.iter().any(|node| {
            node.kind == "layer_input"
                || (!node.layer_inputs.is_empty() && node.kind == "composition_stack")
        }) && !doc
            .required_features
            .iter()
            .any(|feature| feature == "composition-stack-inputs.v1")
        {
            return Err(error(
                "MISSING_FEATURE",
                id,
                "layer contribution inputs require composition-stack-inputs.v1",
            ));
        }
        if graph
            .nodes
            .iter()
            .any(|node| node.kind == "composition_stack")
            && !doc
                .required_features
                .iter()
                .any(|feature| feature == "composition-stack.v1")
        {
            return Err(error(
                "MISSING_FEATURE",
                id,
                "Timeline Stack requires composition-stack.v1",
            ));
        }
        if graph.nodes.len() > MAX_COMPILED_NODES {
            return Err(error("LIMIT_EXCEEDED", id, "Compiled graph exceeds 256 node records; split it into smaller live texture compositions"));
        }
        if graph.nodes.len()>32&&!doc.required_features.iter().any(|f|f==EXPANDED_GRAPH_FEATURE){return Err(error("MISSING_FEATURE",id,"Expanded node graph requires expanded-node-graph-capacity.v1"));}
        let mut ids = BTreeSet::new();
        for n in &graph.nodes {
            if n.id.is_empty()
                || !ids.insert(&n.id)
                || !n.position.iter().all(|p| p.is_finite())
                || ![
                    "texture_map",
                    "source",
                    "layer_input",
                    "composition_stack",
                    "effect",
                    "posterize_time",
                    "time_difference",
                    "echo",
                    "temporal_blend",
                    "timewarp",
                    "composite",
                    "matte",
                    "difference_matte",
                    "gradient_wipe",
                    "blend_image",
                    "compound_arithmetic",
                    "calculations",
                    "stereo_views",
                    "compound_blur",
                    "vector_blur",
                    "texturize",
                    "environment_map",
                    "color_link",
                    "displacement_map",
                    "output",
                    "passthrough",
                ]
                .contains(&n.kind.as_str())
            {
                return Err(error("INVALID_GRAPH", id, "invalid or duplicate node"));
            }
        }
        for n in &graph.nodes {
            if n.kind == "composition_stack"
                && (n.layer.is_some()
                    || n.effect.is_some()
                    || n.maps.is_some()
                    || n.source.is_some()
                    || n.secondary.is_some())
            {
                return Err(error(
                    "INVALID_GRAPH",
                    &n.id,
                    "Timeline Stack is a canonical composition source and has no input binding",
                ));
            }
            for input in [&n.source, &n.secondary].into_iter().flatten() {
                if !ids.contains(input) {
                    return Err(error("INVALID_REFERENCE", &n.id, "input node missing"));
                }
            }
            if n.kind != "composition_stack" && !n.layer_inputs.is_empty() {
                return Err(error(
                    "INVALID_GRAPH",
                    &n.id,
                    "only Timeline Stack can accept per-layer contribution inputs",
                ));
            }
            if n.kind == "composition_stack" {
                let mut layer_ids = BTreeSet::new();
                for binding in &n.layer_inputs {
                    if !layer_ids.insert(binding.layer_id.as_str())
                        || binding.layer_id.is_empty()
                        || binding.layer_id.len() > 128
                        || !binding.layer_id.bytes().all(|b| {
                            b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.'
                        })
                    {
                        return Err(error(
                            "INVALID_REFERENCE",
                            &n.id,
                            "stack contribution layer ID is invalid or duplicated",
                        ));
                    }
                    if !ids.contains(&binding.node_id) {
                        return Err(error(
                            "INVALID_REFERENCE",
                            &n.id,
                            "stack contribution node is missing",
                        ));
                    }
                }
            }
            if n.kind == "layer_input" {
                let layer_id = n.layer.as_deref().ok_or_else(|| {
                    error(
                        "INVALID_GRAPH",
                        &n.id,
                        "Layer Input needs a stable layer ID",
                    )
                })?;
                if layer_id.is_empty()
                    || layer_id.len() > 128
                    || !layer_id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
                    || n.effect.is_some()
                    || n.maps.is_some()
                    || n.source.is_some()
                    || n.secondary.is_some()
                {
                    return Err(error(
                        "INVALID_REFERENCE",
                        &n.id,
                        "Layer Input needs a valid stable layer ID and has no inputs",
                    ));
                }
            }
            if n.kind == "source"
                && n.layer.as_ref().is_some_and(|id| {
                    id.is_empty()
                        || id.len() > 128
                        || !id.bytes().all(|b| {
                            b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.'
                        })
                })
            {
                return Err(error("INVALID_REFERENCE", &n.id, "invalid source layer ID"));
            }
            if (n.kind == "texture_map") != n.maps.is_some()
                || n.maps.as_ref().is_some_and(|s| !s.valid())
                || (n.kind == "texture_map"
                    && !crate::texture_maps::PORTS.contains(&n.mode.as_str()))
            {
                return Err(error(
                    "INVALID_GRAPH",
                    &n.id,
                    "Invalid texture map settings",
                ));
            }
            if n.kind == "effect"
                && !n
                    .effect
                    .as_ref()
                    .is_some_and(|e| e.kind != "roto_brush" && crate::effects::valid(e))
            {
                return Err(error("INVALID_EFFECT", &n.id, "effect missing or invalid"));
            }
            if let Some(effect) = n.effect.as_ref() {
                if crate::effects::grid_uses_new_controls(effect)&&!doc.required_features.iter().any(|f|f==crate::effects::GRID_MATERIAL_FEATURE){return Err(error("MISSING_FEATURE",&n.id,"grid-material-mask.v1 required"));}
                if !effect.expressions.is_empty()
                    && !doc
                        .required_features
                        .iter()
                        .any(|f| f == "effect-expressions.v1")
                {
                    return Err(error(
                        "MISSING_FEATURE",
                        &n.id,
                        "effect-expressions.v1 required",
                    ));
                }
                if effect.id.is_some() {
                    return Err(error(
                        "UNSUPPORTED_FEATURE",
                        &n.id,
                        "stable effect IDs are layer-scoped; inline graph effects cannot carry an ID",
                    ));
                }
                crate::effects::validate_particle_appearance(effect)
                    .map_err(|message| error("INVALID_EFFECT", &n.id, message))?;
                crate::effects::validate_particle_over_life(effect)
                    .map_err(|message| error("INVALID_EFFECT", &n.id, message))?;
                if effect.particle_appearance.is_some()
                    && !doc
                        .required_features
                        .iter()
                        .any(|feature| feature == "particle-appearance.v1")
                {
                    return Err(error(
                        "MISSING_FEATURE",
                        &n.id,
                        "particle appearance variation requires particle-appearance.v1",
                    ));
                }
                if effect.particle_over_life.is_some()
                    && !doc
                        .required_features
                        .iter()
                        .any(|feature| feature == "particle-over-life.v1")
                {
                    return Err(error(
                        "MISSING_FEATURE",
                        &n.id,
                        "particle over-life curves require particle-over-life.v1",
                    ));
                }
            }
            if n.effect.as_ref().is_some_and(|effect| {
                effect.curve_emitter.is_some() || effect.emitter_source.is_some()
            }) {
                return Err(error(
                    "UNSUPPORTED_FEATURE",
                    &n.id,
                    "Curve and alpha-weighted particle emitters require a layer source",
                ));
            }
            if n.kind == "composite" && crate::document::expanded_blend_mode(&n.mode) && !doc.required_features.iter().any(|f|f == crate::document::EXPANDED_BLEND_FEATURE) {
                return Err(error("MISSING_FEATURE", &n.id, "expanded-blend-modes.v1 required"));
            }
            if n.kind == "composite" && !crate::document::BLEND_MODES.contains(&n.mode.as_str()) {
                return Err(error("INVALID_GRAPH", &n.id, "invalid composite mode"));
            }
            if n.kind == "difference_matte"
                && !doc
                    .required_features
                    .iter()
                    .any(|f| f == "difference-matte-node.v1")
            {
                return Err(error(
                    "MISSING_FEATURE",
                    &n.id,
                    "Difference Matte requires difference-matte-node.v1",
                ));
            }
            if n.kind == "gradient_wipe"
                && !doc
                    .required_features
                    .iter()
                    .any(|f| f == "gradient-wipe-node.v1")
            {
                return Err(error(
                    "MISSING_FEATURE",
                    &n.id,
                    "Gradient Wipe requires gradient-wipe-node.v1",
                ));
            }
            if n.kind == "displacement_map"
                && !doc
                    .required_features
                    .iter()
                    .any(|f| f == "displacement-map-node.v1")
            {
                return Err(error(
                    "MISSING_FEATURE",
                    &n.id,
                    "Displacement Map requires displacement-map-node.v1",
                ));
            }
            if n.kind == "posterize_time"
                && !doc
                    .required_features
                    .iter()
                    .any(|f| f == "posterize-time-node.v1")
            {
                return Err(error(
                    "MISSING_FEATURE",
                    &n.id,
                    "Posterize Time requires posterize-time-node.v1",
                ));
            }
            if n.kind == "time_difference"
                && !doc
                    .required_features
                    .iter()
                    .any(|f| f == "time-difference-node.v1")
            {
                return Err(error(
                    "MISSING_FEATURE",
                    &n.id,
                    "Time Difference requires time-difference-node.v1",
                ));
            }
            if n.kind == "echo" && !doc.required_features.iter().any(|f| f == "echo-node.v1") {
                return Err(error(
                    "MISSING_FEATURE",
                    &n.id,
                    "Echo requires echo-node.v1",
                ));
            }
            if n.kind == "temporal_blend"
                && !doc
                    .required_features
                    .iter()
                    .any(|f| f == "temporal-blend-node.v1")
            {
                return Err(error(
                    "MISSING_FEATURE",
                    &n.id,
                    "Temporal Blend requires temporal-blend-node.v1",
                ));
            }
            if n.kind == "timewarp"
                && !doc
                    .required_features
                    .iter()
                    .any(|f| f == "timewarp-node.v1")
            {
                return Err(error(
                    "MISSING_FEATURE",
                    &n.id,
                    "Timewarp requires timewarp-node.v1",
                ));
            }
            if (n.kind == "timewarp") != n.timewarp.is_some()
                || n.timewarp.is_some_and(|settings| {
                    !settings.valid()
                        || n.effect.is_some()
                        || n.maps.is_some()
                        || n.layer.is_some()
                        || n.secondary.is_some()
                })
            {
                return Err(error("INVALID_GRAPH", &n.id, "invalid Timewarp settings"));
            }
            if (n.kind == "temporal_blend") != n.temporal_blend.is_some()
                || n.temporal_blend.is_some_and(|settings| {
                    settings.backward > 8
                        || settings.forward > 8
                        || n.effect.is_some()
                        || n.maps.is_some()
                        || n.layer.is_some()
                        || n.secondary.is_some()
                })
            {
                return Err(error(
                    "INVALID_GRAPH",
                    &n.id,
                    "invalid Temporal Blend settings",
                ));
            }
            if (n.kind == "echo") != n.echo.is_some()
                || n.echo.is_some_and(|settings| {
                    !settings.valid()
                        || n.effect.is_some()
                        || n.maps.is_some()
                        || n.layer.is_some()
                        || n.secondary.is_some()
                })
            {
                return Err(error("INVALID_GRAPH", &n.id, "invalid Echo settings"));
            }
            if (n.kind == "time_difference") != n.time_difference.is_some()
                || n.time_difference.is_some_and(|settings| {
                    !settings.valid() || n.effect.is_some() || n.maps.is_some() || n.layer.is_some()
                })
            {
                return Err(error(
                    "INVALID_GRAPH",
                    &n.id,
                    "invalid Time Difference settings",
                ));
            }
            if (n.kind == "posterize_time") != n.posterize_time.is_some()
                || n.posterize_time.is_some_and(|settings| {
                    !settings.valid()
                        || n.effect.is_some()
                        || n.maps.is_some()
                        || n.layer.is_some()
                        || n.secondary.is_some()
                })
            {
                return Err(error(
                    "INVALID_GRAPH",
                    &n.id,
                    "invalid Posterize Time settings",
                ));
            }
            if (n.kind == "displacement_map") != n.displacement_map.is_some()
                || n.displacement_map.is_some_and(|settings| {
                    !settings.valid() || n.effect.is_some() || n.maps.is_some() || n.layer.is_some()
                })
            {
                return Err(error(
                    "INVALID_GRAPH",
                    &n.id,
                    "invalid Displacement Map settings",
                ));
            }
            if n.kind == "blend_image"
                && !doc
                    .required_features
                    .iter()
                    .any(|f| f == "blend-image-node.v1")
            {
                return Err(error(
                    "MISSING_FEATURE",
                    &n.id,
                    "Blend requires blend-image-node.v1",
                ));
            }
            if n.kind == "compound_arithmetic"
                && !doc
                    .required_features
                    .iter()
                    .any(|f| f == "compound-arithmetic-node.v1")
            {
                return Err(error(
                    "MISSING_FEATURE",
                    &n.id,
                    "Compound Arithmetic requires compound-arithmetic-node.v1",
                ));
            }
            if n.kind == "calculations"
                && !doc
                    .required_features
                    .iter()
                    .any(|f| f == "calculations-node.v1")
            {
                return Err(error(
                    "MISSING_FEATURE",
                    &n.id,
                    "Calculations requires calculations-node.v1",
                ));
            }
            if n.kind == "stereo_views"
                && !doc
                    .required_features
                    .iter()
                    .any(|f| f == "stereo-views-node.v1")
            {
                return Err(error(
                    "MISSING_FEATURE",
                    &n.id,
                    "3D Glasses requires stereo-views-node.v1",
                ));
            }
            if n.kind == "compound_blur"
                && !doc
                    .required_features
                    .iter()
                    .any(|f| f == "compound-blur-node.v1")
            {
                return Err(error(
                    "MISSING_FEATURE",
                    &n.id,
                    "Compound Blur requires compound-blur-node.v1",
                ));
            }
            if n.kind == "color_link"
                && !doc
                    .required_features
                    .iter()
                    .any(|feature| feature == "color-link-node.v1")
            {
                return Err(error(
                    "MISSING_FEATURE",
                    &n.id,
                    "Color Link requires color-link-node.v1",
                ));
            }
            if (n.kind == "color_link") != n.color_link.is_some()
                || n.color_link.is_some_and(|settings| {
                    !settings.valid() || n.effect.is_some() || n.maps.is_some() || n.layer.is_some()
                })
            {
                return Err(error("INVALID_GRAPH", &n.id, "invalid Color Link settings"));
            }
            if n.kind == "environment_map"
                && !doc
                    .required_features
                    .iter()
                    .any(|feature| feature == "environment-map-node.v1")
            {
                return Err(error(
                    "MISSING_FEATURE",
                    &n.id,
                    "Environment Map requires environment-map-node.v1",
                ));
            }
            if (n.kind == "environment_map") != n.environment_map.is_some()
                || n.environment_map.is_some_and(|settings| {
                    !settings.valid() || n.effect.is_some() || n.maps.is_some() || n.layer.is_some()
                })
            {
                return Err(error(
                    "INVALID_GRAPH",
                    &n.id,
                    "invalid Environment Map settings",
                ));
            }
            if n.kind == "texturize"
                && !doc
                    .required_features
                    .iter()
                    .any(|feature| feature == "texturize-node.v1")
            {
                return Err(error(
                    "MISSING_FEATURE",
                    &n.id,
                    "Texturize requires texturize-node.v1",
                ));
            }
            if (n.kind == "texturize") != n.texturize.is_some()
                || n.texturize.is_some_and(|settings| {
                    !settings.valid() || n.effect.is_some() || n.maps.is_some() || n.layer.is_some()
                })
            {
                return Err(error("INVALID_GRAPH", &n.id, "invalid Texturize settings"));
            }
            if n.kind == "vector_blur"
                && !doc
                    .required_features
                    .iter()
                    .any(|f| f == "vector-blur-node.v1")
            {
                return Err(error(
                    "MISSING_FEATURE",
                    &n.id,
                    "Vector Blur requires vector-blur-node.v1",
                ));
            }
            if (n.kind == "vector_blur") != n.vector_blur.is_some()
                || n.vector_blur.is_some_and(|settings| {
                    !settings.valid() || n.effect.is_some() || n.maps.is_some() || n.layer.is_some()
                })
            {
                return Err(error(
                    "INVALID_GRAPH",
                    &n.id,
                    "invalid Vector Blur settings",
                ));
            }
            if (n.kind == "compound_blur") != n.compound_blur.is_some()
                || n.compound_blur.is_some_and(|settings| {
                    !(0.0..=128.0).contains(&settings.radius)
                        || n.effect.is_some()
                        || n.maps.is_some()
                        || n.layer.is_some()
                })
            {
                return Err(error(
                    "INVALID_GRAPH",
                    &n.id,
                    "invalid Compound Blur settings",
                ));
            }
            if (n.kind == "stereo_views") != n.stereo_views.is_some()
                || n.stereo_views.is_some_and(|settings| {
                    !settings.valid() || n.effect.is_some() || n.maps.is_some() || n.layer.is_some()
                })
            {
                return Err(error("INVALID_GRAPH", &n.id, "invalid 3D Glasses settings"));
            }
            if (n.kind == "calculations") != n.calculations.is_some()
                || n.calculations.is_some_and(|settings| {
                    !settings.valid() || n.effect.is_some() || n.maps.is_some() || n.layer.is_some()
                })
            {
                return Err(error(
                    "INVALID_GRAPH",
                    &n.id,
                    "invalid Calculations settings",
                ));
            }
            if (n.kind == "compound_arithmetic") != n.compound_arithmetic.is_some()
                || n.compound_arithmetic.is_some_and(|settings| {
                    !settings.valid() || n.effect.is_some() || n.maps.is_some() || n.layer.is_some()
                })
            {
                return Err(error(
                    "INVALID_GRAPH",
                    &n.id,
                    "invalid Compound Arithmetic settings",
                ));
            }
            if (n.kind == "blend_image") != n.blend_image.is_some()
                || n.blend_image.is_some_and(|settings| {
                    !settings.valid() || n.effect.is_some() || n.maps.is_some() || n.layer.is_some()
                })
            {
                return Err(error("INVALID_GRAPH", &n.id, "invalid Blend settings"));
            }
            if (n.kind == "gradient_wipe") != n.gradient_wipe.is_some()
                || n.gradient_wipe.is_some_and(|settings| {
                    !settings.valid() || n.effect.is_some() || n.maps.is_some() || n.layer.is_some()
                })
            {
                return Err(error(
                    "INVALID_GRAPH",
                    &n.id,
                    "invalid Gradient Wipe settings",
                ));
            }
            if (n.kind == "difference_matte") != n.difference_matte.is_some()
                || n.difference_matte.is_some_and(|settings| {
                    !settings.valid() || n.effect.is_some() || n.maps.is_some() || n.layer.is_some()
                })
            {
                return Err(error(
                    "INVALID_GRAPH",
                    &n.id,
                    "invalid Difference Matte settings",
                ));
            }
            if n.kind == "matte" && !crate::document::MATTE_MODES.contains(&n.mode.as_str()) {
                return Err(error("INVALID_GRAPH", &n.id, "invalid matte mode"));
            }
            visit(
                &graph,
                &n.id,
                &mut BTreeSet::new(),
                &mut BTreeSet::new(),
                false,
            )?;
        }
        for node in &graph.nodes {
            for binding in &node.layer_inputs {
                visit(
                    &graph,
                    &binding.node_id,
                    &mut BTreeSet::new(),
                    &mut BTreeSet::new(),
                    false,
                )?;
                let source_layer =
                    contribution_layer(&graph, &binding.node_id, &mut BTreeSet::new())?;
                if source_layer.as_deref() != Some(binding.layer_id.as_str()) {
                    return Err(error(
                        "INVALID_GRAPH",
                        &node.id,
                        "stack slot layer ID must match its Layer Input provenance",
                    ));
                }
            }
        }
        for node in &graph.nodes {
            if node.kind == "layer_input"
                || node.kind == "effect"
                || node.kind == "passthrough"
                || node.kind == "posterize_time"
                || node.kind == "echo"
                || node.kind == "temporal_blend"
                || node.kind == "timewarp"
                || node.kind == "composition_stack"
            {
                continue;
            }
            let allow_layer_source = matches!(
                node.kind.as_str(),
                "matte"
                    | "difference_matte"
                    | "gradient_wipe"
                    | "blend_image"
                    | "compound_arithmetic"
                    | "calculations"
                    | "compound_blur"
                    | "vector_blur"
                    | "texturize"
                    | "environment_map"
                    | "color_link"
                    | "displacement_map"
                    | "time_difference"
            );
            for input in [
                node.source.as_ref().filter(|_| !allow_layer_source),
                node.secondary.as_ref(),
            ]
            .into_iter()
            .flatten()
            {
                if contribution_layer(&graph, input, &mut BTreeSet::new())?.is_some() {
                    return Err(error(
                        "INVALID_GRAPH",
                        &node.id,
                        "layer contributions can flow through effects, passthrough, and the primary input of a matte node into Timeline Stack",
                    ));
                }
            }
        }
        if graph.enabled {
            let outputs: Vec<_> = graph.nodes.iter().filter(|n| n.kind == "output").collect();
            if outputs.len() != 1 {
                return Err(error(
                    "INVALID_GRAPH",
                    id,
                    "connect exactly one Viewer / Output",
                ));
            }
            visit(
                &graph,
                &outputs[0].id,
                &mut BTreeSet::new(),
                &mut BTreeSet::new(),
                true,
            )?;
        }
    }
    Ok(())
}

fn contribution_layer(
    graph: &Graph,
    node_id: &str,
    visiting: &mut BTreeSet<String>,
) -> Result<Option<String>> {
    if !visiting.insert(node_id.to_owned()) {
        return Err(error("GRAPH_CYCLE", node_id, "connection creates a cycle"));
    }
    let node = graph
        .nodes
        .iter()
        .find(|node| node.id == node_id)
        .ok_or_else(|| error("INVALID_REFERENCE", node_id, "node missing"))?;
    let result = match node.kind.as_str() {
        "layer_input" => node.layer.clone(),
        "effect"
        | "passthrough"
        | "posterize_time"
        | "echo"
        | "temporal_blend"
        | "timewarp"
        | "time_difference"
        | "matte"
        | "difference_matte"
        | "gradient_wipe"
        | "blend_image"
        | "compound_arithmetic"
        | "calculations"
        | "compound_blur"
        | "vector_blur"
        | "texturize"
        | "environment_map"
        | "color_link"
        | "displacement_map" => match node.source.as_deref() {
            Some(source) => contribution_layer(graph, source, visiting)?,
            None => None,
        },
        _ => None,
    };
    visiting.remove(node_id);
    Ok(result)
}

fn visit(
    graph: &Graph,
    id: &str,
    path: &mut BTreeSet<String>,
    done: &mut BTreeSet<String>,
    complete: bool,
) -> Result<()> {
    if done.contains(id) {
        return Ok(());
    }
    if !path.insert(id.into()) {
        return Err(error("GRAPH_CYCLE", id, "connection creates a cycle"));
    }
    let n = graph
        .nodes
        .iter()
        .find(|n| n.id == id)
        .ok_or_else(|| error("INVALID_REFERENCE", id, "node missing"))?;
    if complete
        && ((!(n.kind == "source" || n.kind == "layer_input" || n.kind == "composition_stack")
            && n.source.is_none())
            || ([
                "composite",
                "matte",
                "difference_matte",
                "gradient_wipe",
                "blend_image",
                "compound_arithmetic",
                "stereo_views",
                "displacement_map",
            ]
            .contains(&n.kind.as_str())
                && n.secondary.is_none()))
    {
        return Err(error("INCOMPLETE_GRAPH", id, "connect required inputs"));
    }
    for input in [&n.source, &n.secondary].into_iter().flatten() {
        visit(graph, input, path, done, complete)?;
    }
    for binding in &n.layer_inputs {
        visit(graph, &binding.node_id, path, done, complete)?;
    }
    path.remove(id);
    done.insert(id.into());
    Ok(())
}
pub fn new_node(graph: &Graph, kind: &str) -> Node {
    let mut i = 1;
    while graph.nodes.iter().any(|n| n.id == format!("node-{i}")) {
        i += 1;
    }
    Node {
        layer_inputs: vec![],
        maps: None,
        difference_matte: (kind == "difference_matte").then(DifferenceMatteSettings::default),
        gradient_wipe: (kind == "gradient_wipe").then(GradientWipeSettings::default),
        blend_image: (kind == "blend_image").then(BlendImageSettings::default),
        calculations: (kind == "calculations").then(CalculationsSettings::default),
        stereo_views: (kind == "stereo_views").then(StereoViewsSettings::default),
        compound_blur: (kind == "compound_blur").then(CompoundBlurSettings::default),
        vector_blur: (kind == "vector_blur").then(VectorBlurSettings::default),
        texturize: (kind == "texturize").then(TexturizeSettings::default),
        environment_map: (kind == "environment_map").then(EnvironmentMapSettings::default),
        color_link: (kind == "color_link").then(ColorLinkSettings::default),
        compound_arithmetic: (kind == "compound_arithmetic")
            .then(CompoundArithmeticSettings::default),
        displacement_map: (kind == "displacement_map").then(DisplacementMapSettings::default),
        posterize_time: (kind == "posterize_time").then(PosterizeTimeSettings::default),
        time_difference: (kind == "time_difference").then(TimeDifferenceSettings::default),
        echo: (kind == "echo").then(EchoSettings::default),
        temporal_blend: (kind == "temporal_blend").then(TemporalBlendSettings::default),
        timewarp: (kind == "timewarp").then(TimewarpSettings::default),
        id: format!("node-{i}"),
        name: match kind {
            "source" => "Object Input",
            "layer_input" => "Object Input · Layer Contribution",
            "composition_stack" => "Timeline Stack",
            "effect" => "Effect",
            "composite" => "Composite",
            "matte" => "Matte Layer",
            "difference_matte" => "Difference Matte",
            "gradient_wipe" => "Gradient Wipe",
            "blend_image" => "Blend",
            "compound_arithmetic" => "Compound Arithmetic",
            "calculations" => "Calculations",
            "stereo_views" => "3D Glasses",
            "compound_blur" => "Compound Blur",
            "vector_blur" => "Vector Blur",
            "texturize" => "Texturize",
            "environment_map" => "Environment Map",
            "color_link" => "Color Link",
            "displacement_map" => "Displacement Map",
            "posterize_time" => "Posterize Time",
            "time_difference" => "Time Difference",
            "echo" => "Echo",
            "temporal_blend" => "Temporal Blend",
            "timewarp" => "Timewarp",
            _ => "Viewer / Output",
        }
        .into(),
        kind: kind.into(),
        layer: None,
        effect: None,
        source: None,
        secondary: None,
        mode: if kind == "matte" { "alpha" } else { "normal" }.into(),
        position: [
            20. + (graph.nodes.len() % 4) as f32 * 190.,
            30. + (graph.nodes.len() / 4) as f32 * 130.,
        ],
    }
}
// Count connected nodes once even if several consumers share a cached input.
// Validation still checks the complete graph, including disconnected nodes.
fn cpu_reachable_node_count(graph: &Graph, root: &str) -> usize {
    let mut pending = vec![root];
    let mut seen = BTreeSet::new();
    while let Some(id) = pending.pop() {
        if !seen.insert(id) {
            continue;
        }
        if let Some(node) = graph.nodes.iter().find(|node| node.id == id) {
            pending.extend(node.source.as_deref());
            pending.extend(node.secondary.as_deref());
            pending.extend(node.layer_inputs.iter().map(|binding| binding.node_id.as_str()));
        }
    }
    seen.len()
}

pub(crate) fn render_cancelable(
    doc: &Document,
    time: Time,
    depth: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<Image> {
    render::check_cancelled(cancelled)?;
    let graph = get(doc).unwrap();
    let composition = doc.composition();
    // The CPU reference evaluator materializes a full Image for each cached
    // node reachable from this output, not for disconnected branches. Keep the
    // same historical pixel bound (and conservatively count all linked inputs)
    // so unused material map ports cannot consume an imaginary CPU allocation.
    let output = graph.nodes.iter().find(|n| n.kind == "output").unwrap();
    let cpu_working_pixels = (cpu_reachable_node_count(&graph, &output.id) as u128)
        .saturating_mul(composition.width as u128)
        .saturating_mul(composition.height as u128);
    if cpu_working_pixels > 16_777_216 {
        return Err(error(
            "LIMIT_EXCEEDED",
            &composition.id,
            "CPU reference graph image budget exceeded",
        ));
    }
    let mut cache = BTreeMap::new();
    let image = node(doc, &graph, &output.id, time, depth, &mut cache, cancelled)?;
    render::check_cancelled(cancelled)?;
    let NodeValue::Image(image) = image.as_ref() else {
        return Err(error(
            "INVALID_GRAPH",
            &output.id,
            "Layer Input must connect through processing into Timeline Stack",
        ));
    };
    Ok(Image {
        role: image.role,
        width: image.width,
        height: image.height,
        time,
        pixels: image.pixels.clone(),
    })
}

/// Evaluate an active image graph without materializing intermediate CPU
/// images. Graph nodes retain immutable GPU frames in the branch cache; only
/// the final display/export boundary may read pixels back.
pub(crate) fn render_gpu_cancelable(
    doc: &Document,
    time: Time,
    depth: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<crate::gpu_frame::GpuFrame> {
    render_gpu_target_cancelable(
        doc,
        time,
        depth,
        render::RenderTarget::full(doc.composition()),
        cancelled,
    )
}

pub(crate) fn render_gpu_target_cancelable(
    doc: &Document,
    time: Time,
    depth: usize,
    target: render::RenderTarget,
    cancelled: &dyn Fn() -> bool,
) -> Result<crate::gpu_frame::GpuFrame> {
    render_gpu_target_with_frame_cse(doc, time, depth, target, cancelled, true, None)
        .map(|(frame, _)| frame)
}

/// Render an exact, single-consumer shipped Wave output directly into its
/// already validated parent canvas. Returns false without mutation when the
/// graph shape is outside the narrow sink contract.
pub(crate) fn render_gpu_target_into_canvas_cancelable(
    doc: &Document,
    time: Time,
    depth: usize,
    target: render::RenderTarget,
    canvas: &mut crate::gpu_compositor::GpuCanvas,
    blend: &str,
    cancelled: &dyn Fn() -> bool,
) -> Result<bool> {
    doc.validate()?;
    let Some(graph) = get(doc).filter(|graph| graph.enabled) else {
        return Ok(false);
    };
    if !is_single_terminal_shipped_wave_graph(&graph) {
        return Ok(false);
    }
    let (_, consumed) = render_gpu_target_with_frame_cse(
        doc,
        time,
        depth,
        target,
        cancelled,
        true,
        Some(GraphTerminalTarget { canvas, blend }),
    )?;
    Ok(consumed)
}

fn is_single_terminal_shipped_wave_graph(graph: &Graph) -> bool {
    if graph.nodes.len() != 3 {
        return false;
    }
    let Some(output) = graph.nodes.iter().find(|node| node.kind == "output") else {
        return false;
    };
    let Some(wave_id) = output.source.as_deref() else {
        return false;
    };
    let Some(wave) = graph.nodes.iter().find(|node| node.id == wave_id) else {
        return false;
    };
    let Some(effect) = wave.effect.as_ref() else {
        return false;
    };
    if wave.kind != "effect"
        || !effect.enabled
        || !matches!(
            effect.kind.as_str(),
            "wave" | "com.aetherflow.builtin.wave-distort"
        )
        || wave.secondary.is_some()
        || wave.layer.is_some()
        || wave.mode != "normal"
        || !wave.layer_inputs.is_empty()
        || wave.maps.is_some()
    {
        return false;
    }
    let Some(source_id) = wave.source.as_deref() else {
        return false;
    };
    let Some(source) = graph.nodes.iter().find(|node| node.id == source_id) else {
        return false;
    };
    source.kind == "source"
        && source.layer.is_some()
        && source.source.is_none()
        && source.secondary.is_none()
        && source.effect.is_none()
        && source.mode == "normal"
        && source.layer_inputs.is_empty()
        && source.maps.is_none()
        && output.mode == "normal"
        && output.effect.is_none()
        && output.layer.is_none()
        && output.secondary.is_none()
        && output.layer_inputs.is_empty()
        && output.maps.is_none()
}

#[cfg(test)]
fn render_gpu_target_uncached_for_test(
    doc: &Document,
    time: Time,
    depth: usize,
    target: render::RenderTarget,
    cancelled: &dyn Fn() -> bool,
) -> Result<crate::gpu_frame::GpuFrame> {
    render_gpu_target_with_frame_cse(doc, time, depth, target, cancelled, false, None)
        .map(|(frame, _)| frame)
}

struct GraphTerminalTarget<'a> {
    canvas: &'a mut crate::gpu_compositor::GpuCanvas,
    blend: &'a str,
}

fn render_gpu_target_with_frame_cse<'a>(
    doc: &'a Document,
    time: Time,
    depth: usize,
    target: render::RenderTarget,
    cancelled: &'a dyn Fn() -> bool,
    enable_frame_cse: bool,
    terminal: Option<GraphTerminalTarget<'a>>,
) -> Result<(crate::gpu_frame::GpuFrame, bool)> {
    let (terminal_canvas, terminal_blend) = match terminal {
        Some(target) => (Some(target.canvas), target.blend),
        None => (None, "normal"),
    };
    #[cfg(test)]
    LAST_GRAPH_FRAME_CSE_HITS.with(|hits| hits.set(0));
    render::check_cancelled(cancelled)?;
    if depth >= 8 {
        return Err(error("LIMIT_EXCEEDED", "composition", "nesting limit"));
    }
    let graph = get(doc).filter(|graph| graph.enabled).ok_or_else(|| {
        error(
            "INVALID_GRAPH",
            &doc.composition().id,
            "active image graph is unavailable",
        )
    })?;
    let output = graph
        .nodes
        .iter()
        .find(|node| node.kind == "output")
        .ok_or_else(|| {
            error(
                "INVALID_GRAPH",
                &doc.composition().id,
                "graph has no Output",
            )
        })?;
    let mut cache = BTreeMap::new();
    let inputs = GpuNodeEvalInputs {
        doc,
        graph: &graph,
        time,
        depth,
        target,
        cancelled,
        enable_frame_cse,
        temporal_reserve: 0,
        terminal_canvas: RefCell::new(terminal_canvas),
        terminal_blend,
        terminal_consumed: std::cell::Cell::new(false),
        frame_cse: RefCell::new(crate::gpu_frame_cse::BoundedFrameCse::new_job_cache()),
    };
    let value = gpu_node(&output.id, &inputs, &mut cache)?;
    #[cfg(test)]
    LAST_GRAPH_FRAME_CSE_HITS.with(|hits| hits.set(inputs.frame_cse.borrow().hit_count()));
    render::check_cancelled(cancelled)?;
    match value.as_ref() {
        GpuNodeValue::Image(frame) if inputs.terminal_consumed.get() => Ok((frame.clone(), true)),
        GpuNodeValue::Image(frame) => Ok((frame.clone(), false)),
        GpuNodeValue::LayerContribution { layer_id, .. } => Err(error(
            "INVALID_GRAPH",
            layer_id,
            "Layer Input must connect through processing into Timeline Stack",
        )),
    }
}

/// Build a transient, immutable empty-stack graph for a document without an
/// authored graph. Its stack evaluator renders supported 2D layers through
/// their ordinary source/effect/matte paths at the requested extent. The
/// source document is never rewritten. 3D layers and modifier stacks remain
/// on the full-resolution path until their geometry stages accept a target.
pub(crate) fn canonical_preview_document(doc: &Document) -> Result<Option<Document>> {
    if active(doc)
        || doc
            .composition()
            .layers
            .iter()
            .any(|layer| layer.kind == "adjustment")
    {
        return Ok(None);
    }
    let visual_layers = doc
        .composition()
        .layers
        .iter()
        .filter(|layer| {
            layer.camera.is_none()
                && layer.light.is_none()
                && (layer.kind != "null" || crate::mograph3d::generator(layer))
                && source_output(doc, &layer.id).is_some()
        })
        .collect::<Vec<_>>();
    if visual_layers.iter().any(|layer| {
        layer.scene_3d
            || !layer.modifiers.is_empty()
            || layer.effects.iter().any(|effect| {
                if !effect.enabled {
                    return false;
                }
                effect.kind == "roto_brush"
                    || (!crate::gpu_effects::is_gpu_effect(&effect.kind)
                        && effect.kind!=crate::rain_glass::KIND && !render::is_gpu_particle_effect(&effect.kind))
                    || (render::is_gpu_particle_effect(&effect.kind)
                        && (effect.curve_emitter.is_some() || effect.emitter_source.is_some()))
            })
    }) {
        return Ok(None);
    }
    let mut scoped = doc.clone();
    let mut graph = Graph::default();
    let stack = new_node(&graph, "composition_stack");
    let stack_id = stack.id.clone();
    // Leave the canonical Timeline Stack unbound. Its target-aware evaluator
    // calls the ordinary layer source path directly, preserving source clocks,
    // effect/matte ordering, stable effect identities, blend modes and the
    // authored layer order without manufacturing replacement Effect nodes.
    graph.nodes.push(stack);
    let mut output = new_node(&graph, "output");
    output.source = Some(stack_id);
    graph.nodes.push(output);
    graph.enabled = true;
    store(&mut scoped, &graph);
    scoped.validate()?;
    Ok(Some(scoped))
}

fn target_can_render_unbound_stack(doc: &Document) -> bool {
    if doc.composition().layers.iter().any(crate::mograph3d::generator){return false;}
    if crate::motion_blur::active(doc) {
        return false;
    }
    doc.composition().layers.iter().all(|layer| {
        if layer.camera.is_some()
            || layer.light.is_some()
            || layer.kind == "null"
            || source_output(doc, &layer.id).is_none()
        {
            return true;
        }
        !layer.scene_3d
            && layer.modifiers.is_empty()
            && layer.effects.iter().all(|effect| {
                if !effect.enabled {
                    return true;
                }
                effect.kind != "roto_brush"
                    && (crate::gpu_effects::is_gpu_effect(&effect.kind)
                        || effect.kind==crate::rain_glass::KIND || (render::is_gpu_particle_effect(&effect.kind)
                            && effect.curve_emitter.is_none()
                            && effect.emitter_source.is_none()))
            })
    })
}

#[derive(Clone)]
enum GpuNodeValue {
    Image(crate::gpu_frame::GpuFrame),
    LayerContribution {
        composition_id: String,
        layer_id: String,
        frame: crate::gpu_frame::GpuFrame,
    },
}

struct GpuNodeEvalInputs<'a> {
    doc: &'a Document,
    graph: &'a Graph,
    time: Time,
    depth: usize,
    target: render::RenderTarget,
    cancelled: &'a dyn Fn() -> bool,
    enable_frame_cse: bool,
    temporal_reserve: u64,
    terminal_canvas: RefCell<Option<&'a mut crate::gpu_compositor::GpuCanvas>>,
    terminal_blend: &'a str,
    terminal_consumed: std::cell::Cell<bool>,
    /// This cache is scoped to one graph evaluation. It never crosses a
    /// render call, timeline request, or project revision.
    frame_cse: RefCell<crate::gpu_frame_cse::BoundedFrameCse<crate::gpu_frame::GpuFrame>>,
}

// CSE retains both the input lease and output frame. Effects preserve the
// frame extent and RGBA32F storage, so this checked lower bound is enough to
// skip cache-key preparation when even that pair cannot fit the job budget.
// Full effect validation and dispatch still run on the opt-out path.
fn cse_minimum_pair_fits(input_resident_bytes: u64) -> bool {
    input_resident_bytes
        .checked_mul(2)
        .is_some_and(|minimum_pair| minimum_pair <= crate::gpu_frame_cse::JOB_FRAME_CSE_BYTE_LIMIT)
}

fn turbulence_domain_cse_words(domain: &crate::gpu_effects::TurbulenceDomain) -> Vec<u64> {
    domain.cse_words()
}

fn apply_gpu_chain_with_job_cse(
    frame: &crate::gpu_frame::GpuFrame,
    effects: &[Effect],
    inputs: &GpuNodeEvalInputs<'_>,
    node_cache: &BTreeMap<String, std::sync::Arc<GpuNodeValue>>,
    turbulence_domain: Option<&crate::gpu_effects::TurbulenceDomain>,
) -> Result<crate::gpu_frame::GpuFrame> {
    let hdr = crate::precision::hdr(inputs.doc);
    let depth = crate::precision::depth(inputs.doc);
    let build_cache_key = inputs.enable_frame_cse && cse_minimum_pair_fits(frame.resident_bytes());
    let chain = if turbulence_domain.is_some() {
        crate::gpu_effects::resolve_validated_effect_chain_with_turbulence_domain(
            frame,
            effects,
            hdr,
            depth,
            turbulence_domain,
            inputs.cancelled,
            build_cache_key,
        )?
    } else {
        crate::gpu_effects::resolve_validated_effect_chain(
            frame,
            effects,
            hdr,
            depth,
            inputs.cancelled,
            build_cache_key,
        )?
    };
    let key = crate::gpu_frame_cse::FrameCseKey::from_validated_chain(
        &chain,
        crate::gpu_frame_cse::FrameCseMetadata {
            target: crate::gpu_frame_cse::TargetDomainKey {
                authored_extent: inputs.target.authored,
                output_extent: inputs.target.extent,
                divisor: inputs.target.divisor,
                // Layer-local turbulence depends on the exact local mapping
                // even when two layers produce identical source pixels.
                domain_words: turbulence_domain
                    .map(turbulence_domain_cse_words)
                    .unwrap_or_default(),
            },
            nesting_depth: inputs.depth.min(u8::MAX as usize) as u8,
        },
        frame,
    );
    let Some(key) = key else {
        return if turbulence_domain.is_some() {
            crate::gpu_effects::dispatch_resolved_effect_chain_with_turbulence_domain(
                frame,
                chain,
                turbulence_domain,
                inputs.cancelled,
            )
            .map(|(output, _)| output)
        } else {
            crate::gpu_effects::dispatch_resolved_effect_chain(frame, chain, inputs.cancelled)
                .map(|(output, _)| output)
        };
    };

    frame
        .context()
        .ensure_healthy()
        .map_err(|message| error("GPU_DEVICE_ERROR", "gpu-effects", &message))?;
    #[cfg(test)]
    CSE_PRELOOKUP_COUNT.with(|count| {
        let ordinal = count.get();
        count.set(ordinal.saturating_add(1));
        if CSE_PRELOOKUP_CANCEL_AT.with(|target| target.get()) == Some(ordinal) {
            CSE_PRELOOKUP_CANCEL_SIGNAL.with(|signal| signal.set(true));
        }
    });
    render::check_cancelled(inputs.cancelled)?;
    if let Some(output) = inputs.frame_cse.borrow_mut().get(&key) {
        frame
            .context()
            .ensure_healthy()
            .map_err(|message| error("GPU_DEVICE_ERROR", "gpu-effects", &message))?;
        render::check_cancelled(inputs.cancelled)?;
        return Ok(output.as_ref().clone());
    }

    let (output, _) = if turbulence_domain.is_some() {
        crate::gpu_effects::dispatch_resolved_effect_chain_with_turbulence_domain(
            frame,
            chain,
            turbulence_domain,
            inputs.cancelled,
        )?
    } else {
        crate::gpu_effects::dispatch_resolved_effect_chain(frame, chain, inputs.cancelled)?
    };
    frame
        .context()
        .ensure_healthy()
        .map_err(|message| error("GPU_DEVICE_ERROR", "gpu-effects", &message))?;
    render::check_cancelled(inputs.cancelled)?;
    let input_lease = std::sync::Arc::new(frame.clone());
    let output_lease = std::sync::Arc::new(output.clone());
    let mut frame_cse = inputs.frame_cse.borrow_mut();
    if frame_cse_retention_fits(node_cache, &frame_cse, frame, &output) {
        let _retained = frame_cse.insert(
            key,
            vec![crate::gpu_frame_cse::FrameCseInputLease {
                frame: input_lease,
                texture_identity: std::sync::Arc::as_ptr(&frame.texture_arc()) as usize,
                resident_bytes: frame.resident_bytes(),
            }],
            output_lease,
            std::sync::Arc::as_ptr(&output.texture_arc()) as usize,
            output.resident_bytes(),
        );
    }
    Ok(output)
}

fn frame_cse_retention_fits(
    node_cache: &BTreeMap<String, std::sync::Arc<GpuNodeValue>>,
    frame_cse: &crate::gpu_frame_cse::BoundedFrameCse<crate::gpu_frame::GpuFrame>,
    input: &crate::gpu_frame::GpuFrame,
    output: &crate::gpu_frame::GpuFrame,
) -> bool {
    let mut textures = BTreeMap::new();
    for value in node_cache.values() {
        add_gpu_node_textures(value, &mut textures);
    }
    frame_cse.for_each_frame(|frame| add_gpu_frame_texture(frame, &mut textures));
    add_gpu_frame_texture(input, &mut textures);
    add_gpu_frame_texture(output, &mut textures);
    let live = textures.values().copied().fold(0u64, u64::saturating_add);
    let largest = textures.values().copied().max().unwrap_or(0);
    live.saturating_add(largest.saturating_mul(GPU_NODE_TRANSIENT_SURFACES))
        <= GPU_NODE_CACHE_BUDGET_BYTES
}

fn gpu_node(
    id: &str,
    inputs: &GpuNodeEvalInputs<'_>,
    cache: &mut BTreeMap<String, std::sync::Arc<GpuNodeValue>>,
) -> Result<std::sync::Arc<GpuNodeValue>> {
    let GpuNodeEvalInputs {
        doc,
        graph,
        time,
        depth,
        target,
        cancelled,
        ..
    } = inputs;
    let (time, depth, target) = (*time, *depth, *target);
    render::check_cancelled(cancelled)?;
    if let Some(value) = cache.get(id) {
        return Ok(value.clone());
    }
    let node = graph
        .nodes
        .iter()
        .find(|node| node.id == id)
        .ok_or_else(|| error("INVALID_GRAPH", id, "graph link references no node"))?;
    let transient_surfaces = match node.kind.as_str() {
        "output" | "passthrough" | "posterize_time" => 0,
        "composition_stack" => 1,
        "composite"
        | "matte"
        | "difference_matte"
        | "gradient_wipe"
        | "blend_image"
        | "compound_arithmetic"
        | "displacement_map"
        | "texture_map" => 2,
        "calculations" | "stereo_views" | "vector_blur" | "texturize" | "environment_map"
        | "color_link" => 2,
        "echo" | "temporal_blend" | "timewarp" | "compound_blur" => 3,
        _ => GPU_NODE_TRANSIENT_SURFACES,
    };
    let has_unbound_stack_layer = node.kind == "composition_stack"
        && node.layer_inputs.len()
            < doc
                .composition()
                .layers
                .iter()
                .filter(|layer| {
                    layer.camera.is_none() && layer.light.is_none() && layer.kind != "null"
                })
                .count();
    let full_extent_source = target.divisor > 1
        && ((matches!(node.kind.as_str(), "source" | "layer_input")
            && node
                .layer
                .as_deref()
                .and_then(|layer_id| {
                    doc.composition()
                        .layers
                        .iter()
                        .find(|layer| layer.id == layer_id)
                })
                .is_some_and(|layer| render::layer_requires_authored_extent(doc, layer)))
            || has_unbound_stack_layer);
    {
        let mut frame_cse = inputs.frame_cse.borrow_mut();
        if let Err(failure) = check_gpu_node_admission(
            doc,
            cache,
            &frame_cse,
            id,
            target,
            (transient_surfaces, inputs.temporal_reserve),
            full_extent_source,
        ) {
            // CSE entries are optional and must never make an otherwise valid
            // graph fail its mandatory resident-memory admission.
            if failure.code != "LIMIT_EXCEEDED" || frame_cse.is_empty() {
                return Err(failure);
            }
            frame_cse.clear();
            check_gpu_node_admission(
                doc,
                cache,
                &frame_cse,
                id,
                target,
                (transient_surfaces, inputs.temporal_reserve),
                full_extent_source,
            )?;
        }
    }

    // Batch adjacent GPU effect nodes in evaluation order so they share one
    // resident texture chain and one immutable branch input.
    if node.kind == "effect"
        && node
            .effect
            .as_ref()
            .is_some_and(|effect| effect.enabled && crate::gpu_effects::is_gpu_effect(&effect.kind))
        && !node
            .effect
            .as_ref()
            .is_some_and(|effect| effect.enabled && render::is_gpu_particle_effect(&effect.kind))
    {
        let mut effects = Vec::new();
        let mut cursor = id;
        loop {
            let current = graph
                .nodes
                .iter()
                .find(|candidate| candidate.id == cursor)
                .ok_or_else(|| error("INVALID_GRAPH", cursor, "effect chain node is missing"))?;
            let Some(effect) = current.effect.as_ref().filter(|effect| {
                current.kind == "effect"
                    && effect.enabled
                    && crate::gpu_effects::is_gpu_effect(&effect.kind)
            }) else {
                break;
            };
            effects.push(effect.clone());
            cursor = current
                .source
                .as_deref()
                .ok_or_else(|| error("INVALID_GRAPH", &current.id, "GPU Effect has no input"))?;
        }
        let input = gpu_node(cursor, inputs, cache)?;
        let mut value = input.as_ref().clone();
        let domain_effect_time = match &value {
            GpuNodeValue::Image(_) => None,
            GpuNodeValue::LayerContribution {
                composition_id,
                layer_id,
                frame,
            } if effects.iter().any(render::effect_uses_layer_space) => {
                Some((composition_id.clone(), layer_id.clone(), frame.time()))
            }
            GpuNodeValue::LayerContribution { .. } => None,
        };
        let turbulence_domain = domain_effect_time
            .map(|(composition_id, layer_id, time)| {
                render::turbulence_domain_for_layer(doc, &composition_id, &layer_id, time, target)
            })
            .transpose()?
            .flatten();
        let frame = match &mut value {
            GpuNodeValue::Image(frame) => frame,
            GpuNodeValue::LayerContribution { frame, .. } => frame,
        };
        let effect_time = frame.time();
        let ordered = effects
            .into_iter()
            .rev()
            .map(|effect| {
                if turbulence_domain.is_some() && render::effect_uses_layer_space(&effect) {
                    crate::effects::animated(&effect, effect_time)
                } else {
                    scale_effect_to_target(effect, target, effect_time)
                }
            })
            .collect::<Vec<_>>();
        let terminal_canvas = inputs.terminal_canvas.borrow_mut().take();
        let terminal_wave = if let Some(canvas) = terminal_canvas {
            if ordered.len() == 1 && turbulence_domain.is_none() {
                if canvas
                    .apply_shipped_wave_terminal_chain(
                        frame,
                        &ordered,
                        inputs.terminal_blend,
                        inputs.cancelled,
                    )?
                    .is_some()
                {
                    inputs.terminal_consumed.set(true);
                    true
                } else {
                    *inputs.terminal_canvas.borrow_mut() = Some(canvas);
                    false
                }
            } else {
                *inputs.terminal_canvas.borrow_mut() = Some(canvas);
                false
            }
        } else {
            false
        };
        if !terminal_wave {
            let output = if ordered.len()<=crate::gpu_effects::MAX_NATIVE_EFFECT_BATCH {
                // Legacy paths retain the exact original dispatch.
                apply_gpu_chain_with_job_cse(frame,&ordered,inputs,cache,turbulence_domain.as_ref())?
            } else {
                // Keep the actual effect backend's existing batch limit.
                // The same resolved order, source clock, target and precision
                // are retained; no CPU image readback or extra quantization.
                let mut resident=frame.clone();
                for chunk in ordered.chunks(crate::gpu_effects::MAX_NATIVE_EFFECT_BATCH) {
                    render::check_cancelled(inputs.cancelled)?;
                    let fits=|cse:&crate::gpu_frame_cse::BoundedFrameCse<crate::gpu_frame::GpuFrame>|{
                        let mut textures=BTreeMap::new();
                        for value in cache.values(){add_gpu_node_textures(value,&mut textures);}
                        cse.for_each_frame(|f|add_gpu_frame_texture(f,&mut textures));
                        add_gpu_frame_texture(&resident,&mut textures);
                        let live=textures.values().copied().fold(0u64,u64::saturating_add);
                        let largest=textures.values().copied().max().unwrap_or(0);
                        live.saturating_add(largest.saturating_mul(GPU_NODE_TRANSIENT_SURFACES))<=GPU_NODE_CACHE_BUDGET_BYTES
                    };
                    {
                        let mut cse=inputs.frame_cse.borrow_mut();
                        if !fits(&cse){cse.clear();}
                        if !fits(&cse){return Err(error("LIMIT_EXCEEDED",id,"Long graph effect chain exceeds resident graph working-set budget"))}
                    }
                    crate::profile_capture::count("GPU expanded graph effect chunks",1);
                    resident=apply_gpu_chain_with_job_cse(&resident,chunk,inputs,cache,turbulence_domain.as_ref())?;
                }
                resident
            };
            match &mut value {
                GpuNodeValue::Image(frame) => *frame = output,
                GpuNodeValue::LayerContribution { frame, .. } => *frame = output,
            }
        }
        drop(input);
        release_gpu_node_if_last_use(cache, graph, cursor);
        let value = std::sync::Arc::new(value);
        if !terminal_wave {
            cache_gpu_node_value(cache, &mut inputs.frame_cse.borrow_mut(), id, value.clone())?;
        }
        return Ok(value);
    }

    let value = match node.kind.as_str() {
        "compound_blur" | "vector_blur" | "texturize" | "environment_map" | "color_link" => {
            let primary_id = node.source.as_deref().ok_or_else(|| {
                error("INCOMPLETE_GRAPH", &node.id, "Image source is unconnected")
            })?;
            let primary = gpu_node(primary_id, inputs, cache)?;
            let secondary = node
                .secondary
                .as_deref()
                .map(|id| gpu_node(id, inputs, cache))
                .transpose()?;
            let guide = match secondary.as_deref() {
                Some(GpuNodeValue::Image(frame)) => Some(frame),
                Some(_) => {
                    return Err(error(
                        "INVALID_GRAPH",
                        &node.id,
                        "Secondary input requires an Image",
                    ))
                }
                None => None,
            };
            let mut value = primary.as_ref().clone();
            let frame = match &mut value {
                GpuNodeValue::Image(frame) | GpuNodeValue::LayerContribution { frame, .. } => frame,
            };
            *frame = if let Some(settings) = node.color_link {
                crate::gpu_graph_ops::color_link(
                    frame,
                    guide.unwrap_or(frame),
                    settings,
                    cancelled,
                )?
            } else if let Some(settings) = node.environment_map {
                crate::gpu_graph_ops::environment_map(
                    frame,
                    guide.unwrap_or(frame),
                    settings,
                    cancelled,
                )?
            } else if let Some(settings) = node.texturize {
                match guide {
                    Some(texture) => {
                        crate::gpu_graph_ops::texturize(frame, texture, settings, cancelled)?
                    }
                    None => frame.clone(),
                }
            } else if let Some(settings) = node.vector_blur {
                crate::gpu_graph_ops::vector_blur(
                    frame,
                    guide.unwrap_or(frame),
                    settings,
                    target.pixel_control_scale(),
                    cancelled,
                )?
            } else {
                crate::gpu_graph_ops::compound_blur(
                    frame,
                    guide.unwrap_or(frame),
                    node.compound_blur.expect("validated Compound Blur node"),
                    target.axis_pixel_control_scale(),
                    cancelled,
                )?
            };
            drop(primary);
            drop(secondary);
            release_gpu_node_if_last_use(cache, graph, primary_id);
            if let Some(id) = node.secondary.as_deref() {
                release_gpu_node_if_last_use(cache, graph, id);
            }
            value
        }
        "calculations" => {
            let primary_id = node.source.as_deref().ok_or_else(|| {
                error(
                    "INCOMPLETE_GRAPH",
                    &node.id,
                    "Calculations source is unconnected",
                )
            })?;
            let primary = gpu_node(primary_id, inputs, cache)?;
            let secondary = node
                .secondary
                .as_deref()
                .map(|id| gpu_node(id, inputs, cache))
                .transpose()?;
            let guide = match secondary.as_deref() {
                Some(GpuNodeValue::Image(frame)) => Some(frame),
                Some(_) => {
                    return Err(error(
                        "INVALID_GRAPH",
                        &node.id,
                        "Calculations secondary input requires an Image",
                    ))
                }
                None => None,
            };
            let mut value = primary.as_ref().clone();
            let frame = match &mut value {
                GpuNodeValue::Image(frame) | GpuNodeValue::LayerContribution { frame, .. } => frame,
            };
            *frame = crate::gpu_graph_ops::calculations(
                frame,
                guide,
                node.calculations.expect("validated Calculations node"),
                cancelled,
            )?;
            drop(primary);
            drop(secondary);
            release_gpu_node_if_last_use(cache, graph, primary_id);
            if let Some(id) = node.secondary.as_deref() {
                release_gpu_node_if_last_use(cache, graph, id);
            }
            value
        }
        "timewarp" => {
            let id = node.source.as_deref().ok_or_else(|| {
                error(
                    "INCOMPLETE_GRAPH",
                    &node.id,
                    "Timewarp source is unconnected",
                )
            })?;
            let settings = node.timewarp.expect("validated Timewarp node");
            let (first, next) = settings.sample(time, doc.composition())?;
            let source = gpu_temporal_source(id, first, inputs, cache, 0)?;
            let mut value = source.as_ref().clone();
            let frame = match &mut value {
                GpuNodeValue::Image(frame) | GpuNodeValue::LayerContribution { frame, .. } => frame,
            };
            if !frame.role().is_color() {
                return Err(error(
                    "INVALID_GRAPH",
                    &node.id,
                    "Timewarp requires a color input",
                ));
            }
            *frame = frame.with_time(time)?;
            drop(source);
            if let Some((next, weight)) = next {
                let reserve = if first == time {
                    0
                } else {
                    frame.resident_bytes()
                };
                let sample = gpu_temporal_source(id, next, inputs, cache, reserve)?;
                let sample = match sample.as_ref() {
                    GpuNodeValue::Image(frame) | GpuNodeValue::LayerContribution { frame, .. } => {
                        frame
                    }
                };
                *frame = crate::gpu_graph_ops::mix_adjustment(sample, frame, weight, cancelled)?;
            }
            release_gpu_node_if_last_use(cache, graph, id);
            value
        }
        "echo" | "temporal_blend" => {
            let source_id = node.source.as_deref().ok_or_else(|| {
                error(
                    "INCOMPLETE_GRAPH",
                    &node.id,
                    "Temporal node source is unconnected",
                )
            })?;
            let comp = doc.composition();
            let mut samples = vec![(time, 1.0)];
            let operator = if let Some(settings) = node.echo {
                samples[0].1 = settings.intensity;
                for index in 1..=i32::from(settings.echoes) {
                    let sample = offset_sample_time(
                        time,
                        comp.fps,
                        index * i32::from(settings.offset_frames),
                    )?;
                    if sample.num < 0 || !sample.compare(comp.duration).is_lt() {
                        break;
                    }
                    samples.push((sample, settings.intensity * settings.decay.powi(index)));
                }
                settings.operator
            } else {
                let settings = node.temporal_blend.expect("validated Temporal Blend node");
                for offset in -i32::from(settings.backward)..=i32::from(settings.forward) {
                    if offset == 0 {
                        continue;
                    }
                    let sample = offset_sample_time(time, comp.fps, offset)?;
                    if sample.num >= 0 && sample.compare(comp.duration).is_lt() {
                        samples.push((sample, 1.0));
                    }
                }
                let weight = 1.0 / samples.len() as f32;
                samples.iter_mut().for_each(|(_, gain)| *gain = weight);
                0 // Weighted Add
            };
            let current = gpu_node(source_id, inputs, cache)?;
            let mut value = current.as_ref().clone();
            let frame = match &mut value {
                GpuNodeValue::Image(frame) | GpuNodeValue::LayerContribution { frame, .. } => frame,
            };
            let output_format = (frame.depth(), frame.hdr(), time);
            let sample_count = samples.len();
            let repeats_current = samples.get(1).is_some_and(|(sample, _)| *sample == time);
            *frame = crate::gpu_graph_ops::echo_sample(
                None,
                frame,
                (operator, samples[0].1, sample_count == 1),
                output_format,
                cancelled,
            )?;
            drop(current);
            if !repeats_current {
                release_gpu_node_if_last_use(cache, graph, source_id);
            }
            for (index, (sample_time, weight)) in samples.into_iter().enumerate().skip(1) {
                render::check_cancelled(cancelled)?;
                let sample = gpu_temporal_source(
                    source_id,
                    sample_time,
                    inputs,
                    cache,
                    frame.resident_bytes(),
                )?;
                let sample = match sample.as_ref() {
                    GpuNodeValue::Image(frame) | GpuNodeValue::LayerContribution { frame, .. } => {
                        frame
                    }
                };
                *frame = crate::gpu_graph_ops::echo_sample(
                    Some(frame),
                    sample,
                    (operator, weight, index + 1 == sample_count),
                    output_format,
                    cancelled,
                )?;
            }
            release_gpu_node_if_last_use(cache, graph, source_id);
            value
        }
        "time_difference" => {
            let source_id = node.source.as_deref().ok_or_else(|| {
                error(
                    "INCOMPLETE_GRAPH",
                    &node.id,
                    "Time Difference source is unconnected",
                )
            })?;
            let settings = node
                .time_difference
                .expect("validated Time Difference node");
            let reference_id = node.secondary.as_deref().unwrap_or(source_id);
            let reference_time = settings.reference_time(time, doc.composition())?;
            let current = gpu_node(source_id, inputs, cache)?;
            let reference = gpu_temporal_source(reference_id, reference_time, inputs, cache, 0)?;
            let reference_frame = match reference.as_ref() {
                GpuNodeValue::Image(frame) => frame,
                GpuNodeValue::LayerContribution { frame, .. } if reference_id == source_id => frame,
                _ => {
                    return Err(error(
                        "INVALID_GRAPH",
                        &node.id,
                        "Time Difference Reference must be an Image",
                    ))
                }
            };
            let mut value = current.as_ref().clone();
            let frame = match &mut value {
                GpuNodeValue::Image(frame) | GpuNodeValue::LayerContribution { frame, .. } => frame,
            };
            *frame =
                crate::gpu_graph_ops::time_difference(frame, reference_frame, settings, cancelled)?;
            drop(current);
            drop(reference);
            release_gpu_node_if_last_use(cache, graph, source_id);
            if reference_id != source_id {
                release_gpu_node_if_last_use(cache, graph, reference_id);
            }
            value
        }
        "posterize_time" => {
            let source_id = node.source.as_deref().ok_or_else(|| {
                error(
                    "INCOMPLETE_GRAPH",
                    &node.id,
                    "Posterize Time source is unconnected",
                )
            })?;
            let settings = node.posterize_time.expect("validated Posterize Time node");
            let held = settings.sample(time)?;
            let mut value = gpu_temporal_source(source_id, held, inputs, cache, 0)?
                .as_ref()
                .clone();
            if held == time {
                release_gpu_node_if_last_use(cache, graph, source_id);
            }
            let frame = match &mut value {
                GpuNodeValue::Image(frame) | GpuNodeValue::LayerContribution { frame, .. } => frame,
            };
            if !frame.role().is_color() {
                return Err(error(
                    "INVALID_GRAPH",
                    &node.id,
                    "Posterize Time requires a color input",
                ));
            }
            *frame = frame.with_time(time)?;
            value
        }
        "composition_stack" => {
            if node.layer_inputs.is_empty() {
                if target.divisor > 1 && target_can_render_unbound_stack(doc) {
                    let mut canvas = crate::gpu_compositor::GpuCanvas::new(
                        target.extent[0],
                        target.extent[1],
                        time,
                        crate::precision::depth(doc) as u8,
                        crate::precision::hdr(doc),
                    )?;
                    for layer_id in &doc.composition().layer_order {
                        render::check_cancelled(cancelled)?;
                        let layer = doc
                            .composition()
                            .layers
                            .iter()
                            .find(|layer| &layer.id == layer_id)
                            .ok_or_else(|| {
                                error(
                                    "INVALID_DOCUMENT",
                                    layer_id,
                                    "layer order references no layer",
                                )
                            })?;
                        if !crate::evaluate::layer_active(layer, time)
                            || !layer.visible
                            || layer.camera.is_some()
                            || layer.light.is_some()
                            || layer.kind == "null"
                            || source_output(doc, &layer.id).is_none()
                        {
                            continue;
                        }
                        let (frame, terminal_consumed) =
                            render::gpu_layer_frame_with_matte_target_depth_terminal(
                                doc,
                                layer,
                                time,
                                depth,
                                target,
                                &mut canvas,
                                cancelled,
                            )?;
                        if !terminal_consumed {
                            let frame = frame.ok_or_else(|| {
                                error(
                                    "GPU_UNSUPPORTED",
                                    &layer.id,
                                    "unbound Timeline Stack layer has no resident GPU stage",
                                )
                            })?;
                            let frame = resize_to_target(frame, target, cancelled)?;
                            canvas.blend_frame(&frame, &layer.blend, cancelled)?;
                        }
                    }
                    GpuNodeValue::Image(canvas.finish()?)
                } else {
                    let mut canonical = Document::clone(doc);
                    let composition_id = canonical.composition().id.clone();
                    remove_graph_for_composition(&mut canonical, &composition_id);
                    let frame =
                        render::at_time_gpu_depth_cancelable(&canonical, time, depth, cancelled)?;
                    GpuNodeValue::Image(resize_to_target(frame, target, cancelled)?)
                }
            } else {
                if doc.composition().layers.iter().any(|l|crate::mograph3d::generator(l) && crate::evaluate::layer_enabled(l,time)){
                    return Err(error("GPU_UNSUPPORTED",&node.id,"A shared 3D MoGraph scene requires an unbound Timeline Stack or a mesh Object Input"));
                }
                let mut contributions = BTreeMap::new();
                let mut consumed_nodes = Vec::with_capacity(node.layer_inputs.len());
                for binding in &node.layer_inputs {
                    let value = gpu_node(&binding.node_id, inputs, cache)?;
                    let GpuNodeValue::LayerContribution {
                        composition_id,
                        layer_id,
                        frame,
                    } = value.as_ref()
                    else {
                        return Err(error(
                            "INVALID_GRAPH",
                            &binding.node_id,
                            "Timeline Stack input must be a Layer Input or its effect chain",
                        ));
                    };
                    if composition_id != &doc.composition().id
                        || layer_id != &binding.layer_id
                        || frame.time() != time
                    {
                        return Err(error(
                            "INVALID_GRAPH",
                            &binding.node_id,
                            "Layer Input provenance or time does not match its Timeline Stack slot",
                        ));
                    }
                    if contributions
                        .insert(layer_id.clone(), frame.clone())
                        .is_some()
                    {
                        return Err(error(
                            "INVALID_GRAPH",
                            layer_id,
                            "Timeline Stack has duplicate Layer Input ownership",
                        ));
                    }
                    consumed_nodes.push(binding.node_id.clone());
                }
                let composition = doc.composition();
                let mut canvas = crate::gpu_compositor::GpuCanvas::new(
                    target.extent[0],
                    target.extent[1],
                    time,
                    crate::precision::depth(doc) as u8,
                    crate::precision::hdr(doc),
                )?;
                for layer_id in &composition.layer_order {
                    render::check_cancelled(cancelled)?;
                    let layer = composition
                        .layers
                        .iter()
                        .find(|layer| &layer.id == layer_id)
                        .ok_or_else(|| {
                            error(
                                "INVALID_DOCUMENT",
                                layer_id,
                                "layer order references no layer",
                            )
                        })?;
                    if !crate::evaluate::layer_active(layer, time)
                        || !layer.visible
                        || layer.camera.is_some()
                        || layer.light.is_some()
                        || layer.kind == "null"
                    {
                        continue;
                    }
                    let frame = if let Some(frame) = contributions.get(layer_id) {
                        frame.clone()
                    } else if crate::mograph::source(layer).is_some() {
                        // Resolve the complete generated group at its canonical stack slot.
                        render::at_time_gpu_layer_subset_prevalidated_cancelable(
                            doc, std::slice::from_ref(&layer.id), time, depth, cancelled,
                        )?
                    } else {
                        render::gpu_layer_frame_with_matte_target_depth(
                            doc, layer, time, depth, target, cancelled,
                        )?
                        .ok_or_else(|| {
                            error(
                                "GPU_UNSUPPORTED",
                                layer_id,
                                "unbound Timeline Stack layer has no resident GPU stage",
                            )
                        })?
                    };
                    let frame = resize_to_target(frame, target, cancelled)?;
                    canvas.blend_frame(&frame, &layer.blend, cancelled)?;
                }
                let output = canvas.finish()?;
                drop(contributions);
                for consumed in consumed_nodes {
                    release_gpu_node_if_last_use(cache, graph, &consumed);
                }
                GpuNodeValue::Image(output)
            }
        }
        "source" | "layer_input" => {
            let layer_id = node.layer.as_deref().ok_or_else(|| {
                error("INVALID_GRAPH", &node.id, "Object Input has no bound layer")
            })?;
            let layer = doc
                .composition()
                .layers
                .iter()
                .find(|layer| layer.id == layer_id)
                .ok_or_else(|| error("MISSING_OBJECT", layer_id, "input layer was removed"))?;
            if !crate::evaluate::layer_active(layer, time)
                && !(crate::mograph3d::generator(layer) && crate::evaluate::layer_enabled(layer,time)) {
                let frame = crate::gpu_compositor::GpuCanvas::new(
                    target.extent[0],
                    target.extent[1],
                    time,
                    crate::precision::depth(doc) as u8,
                    crate::precision::hdr(doc),
                )?
                .finish()?;
                if node.kind == "layer_input" {
                    GpuNodeValue::LayerContribution {
                        composition_id: doc.composition().id.clone(),
                        layer_id: layer_id.to_owned(),
                        frame,
                    }
                } else {
                    GpuNodeValue::Image(frame)
                }
            } else {
                let mut base_layer = layer.clone();
                if node.kind == "layer_input" {
                    // Layer Input is a pre-effect contribution; graph Effect
                    // nodes author its processing separately.
                    base_layer.effects.clear();
                }
                // A mesh Object Input is a resident 3D source, not a raster
                // layer. Render only its geometry while resolving camera and
                // lighting from the owning composition. This preserves the
                // graph's image-source contract without a CPU raster bridge.
                let rendered = if node.kind == "source" && crate::mograph::source(layer).is_some() {
                    // Only the resolved group crosses into the image graph.
                    render::at_time_gpu_layer_subset_prevalidated_cancelable(
                        doc, std::slice::from_ref(&layer.id), time, depth, cancelled,
                    ).map(Some)
                } else if node.kind == "source" && layer.scene_3d && layer.matte.is_none() {
                    crate::scene3d::render_gpu_frame_depth_cancelable(
                        doc,
                        &[layer],
                        time,
                        depth,
                        cancelled,
                    )
                    .map(Some)
                } else {
                    render::gpu_layer_frame_with_matte_target_depth(
                        doc,
                        &base_layer,
                        time,
                        depth,
                        target,
                        cancelled,
                    )
                };
                let frame = rendered?.ok_or_else(|| {
                    error(
                        "GPU_UNSUPPORTED",
                        layer_id,
                        "Object Input source has no resident GPU stage",
                    )
                })?;
                let frame = resize_to_target(frame, target, cancelled)?;
                if node.kind == "layer_input" {
                    GpuNodeValue::LayerContribution {
                        composition_id: doc.composition().id.clone(),
                        layer_id: layer_id.to_owned(),
                        frame,
                    }
                } else {
                    GpuNodeValue::Image(frame)
                }
            }
        }
        "effect"
        | "passthrough"
        | "output"
        | "matte"
        | "difference_matte"
        | "gradient_wipe"
        | "blend_image"
        | "compound_arithmetic"
        | "displacement_map"
        | "composite"
        | "texture_map"
        | "stereo_views" => {
            let source_id = node
                .source
                .as_deref()
                .ok_or_else(|| error("INCOMPLETE_GRAPH", &node.id, "node input is unconnected"))?;
            let input = gpu_node(source_id, inputs, cache)?;
            let mut value = if node.kind == "texture_map" {
                let GpuNodeValue::Image(input) = input.as_ref() else {
                    return Err(error(
                        "INVALID_GRAPH",
                        &node.id,
                        "Texture Map requires an Image input",
                    ));
                };
                let settings = node.maps.as_ref().ok_or_else(|| {
                    error(
                        "INVALID_GRAPH",
                        &node.id,
                        "Texture Map settings are missing",
                    )
                })?;
                GpuNodeValue::Image(crate::gpu_texture_map::derive(
                    input, settings, &node.mode, cancelled,
                )?)
            } else {
                input.as_ref().clone()
            };
            if node.kind == "effect" {
                let effect = node
                    .effect
                    .as_ref()
                    .ok_or_else(|| error("INVALID_GRAPH", &node.id, "Effect node has no effect"))?;
                render::reject_cpu_frame_worker(effect)?;
                if effect.enabled {
                    let target_effect = scale_effect_to_target(effect.clone(), target, time);
                    if effect.kind==crate::rain_glass::KIND{
                        let frame=match &mut value{GpuNodeValue::Image(f)=>f,GpuNodeValue::LayerContribution{frame,..}=>frame};
                        *frame=crate::rain_glass::render(doc,&target_effect,frame,time,target,inputs.depth,cancelled)?;
                    }else if render::is_gpu_particle_effect(&effect.kind) {
                        let shader =
                            render::gpu_particle_shader(&effect.kind)?.ok_or_else(|| {
                                error(
                                    "GPU_PARTICLE_UNAVAILABLE",
                                    &effect.kind,
                                    "the required GPU particle implementation is unavailable",
                                )
                            })?;
                        let frame = match &mut value {
                            GpuNodeValue::Image(frame) => frame,
                            GpuNodeValue::LayerContribution { frame, .. } => frame,
                        };
                        let sprite_inputs = effect
                            .sprite_source
                            .as_ref()
                            .map(|_| {
                                render::resolve_gpu_particle_sprite_inputs(
                                    doc,
                                    &node.id,
                                    &target_effect,
                                    [frame.width(), frame.height()],
                                    frame.time(),
                                    depth,
                                    cancelled,
                                )
                            })
                            .transpose()?;
                        *frame = render::render_gpu_particle_effect_frame(
                            doc,
                            &target_effect,
                            frame,
                            render::GpuParticleEffectFrameOptions {
                                shader: &shader.source,
                                supports_pixel_center_clip_v1: shader.supports_pixel_center_clip_v1,
                                resolved_samples: sprite_inputs
                                    .as_ref()
                                    .map(|inputs| inputs.samples.as_slice()),
                                sprite_atlas: sprite_inputs
                                    .as_ref()
                                    .and_then(|inputs| inputs.atlas.as_ref()),
                                sprite_frame_indices: sprite_inputs
                                    .as_ref()
                                    .and_then(|inputs| inputs.frame_indices.as_deref()),
                                sprite_size: sprite_inputs
                                    .as_ref()
                                    .and_then(|inputs| inputs.sprite_size),
                                cancelled,
                            },
                        )?;
                    } else if crate::gpu_effects::is_gpu_effect(&effect.kind) {
                        return Err(error(
                            "INVALID_GRAPH",
                            &node.id,
                            "GPU effect chain could not be formed",
                        ));
                    } else {
                        return Err(error(
                            "GPU_UNSUPPORTED",
                            &effect.kind,
                            "enabled effect has no GPU implementation",
                        ));
                    }
                }
            }
            if matches!(
                node.kind.as_str(),
                "matte"
                    | "difference_matte"
                    | "gradient_wipe"
                    | "blend_image"
                    | "compound_arithmetic"
                    | "calculations"
                    | "displacement_map"
                    | "stereo_views"
                    | "composite"
            ) {
                let second_id = node.secondary.as_deref().ok_or_else(|| {
                    error("INCOMPLETE_GRAPH", &node.id, "second input is unconnected")
                })?;
                let second_value = gpu_node(second_id, inputs, cache)?;
                let (first, second) = match (&mut value, second_value.as_ref()) {
                    (GpuNodeValue::Image(first), GpuNodeValue::Image(second)) => (first, second),
                    (
                        GpuNodeValue::LayerContribution { frame, .. },
                        GpuNodeValue::Image(second),
                    ) if matches!(
                        node.kind.as_str(),
                        "matte"
                            | "difference_matte"
                            | "gradient_wipe"
                            | "blend_image"
                            | "compound_arithmetic"
                            | "displacement_map"
                    ) =>
                    {
                        (frame, second)
                    }
                    _ => {
                        return Err(error(
                        "INVALID_GRAPH",
                        &node.id,
                        "Composite needs two images; matte nodes accept a Layer contribution on the primary input",
                    ));
                    }
                };
                *first = if node.kind == "composite" {
                    crate::gpu_graph_ops::composite(
                        first,
                        second,
                        &node.mode,
                        crate::precision::depth(doc) as u8,
                        crate::precision::hdr(doc),
                        cancelled,
                    )?
                } else if let Some(settings) = node.stereo_views {
                    crate::gpu_graph_ops::stereo_views(
                        first,
                        second,
                        settings,
                        target.axis_pixel_control_scale(),
                        cancelled,
                    )?
                } else if let Some(settings) = node.displacement_map {
                    crate::gpu_graph_ops::displacement_map(
                        first,
                        second,
                        settings,
                        target.axis_pixel_control_scale(),
                        cancelled,
                    )?
                } else if let Some(settings) = node.compound_arithmetic {
                    crate::gpu_graph_ops::compound_arithmetic(first, second, settings, cancelled)?
                } else if let Some(settings) = node.blend_image {
                    crate::gpu_graph_ops::blend_image(first, second, settings, cancelled)?
                } else if let Some(settings) = node.gradient_wipe {
                    crate::gpu_graph_ops::gradient_wipe(first, second, settings, cancelled)?
                } else if let Some(settings) = node.difference_matte {
                    crate::gpu_graph_ops::difference_matte(first, second, settings, cancelled)?
                } else {
                    crate::gpu_graph_ops::matte(
                        first,
                        second,
                        &node.mode,
                        crate::precision::depth(doc) as u8,
                        crate::precision::hdr(doc),
                        cancelled,
                    )?
                };
                drop(second_value);
                release_gpu_node_if_last_use(cache, graph, second_id);
            }
            drop(input);
            release_gpu_node_if_last_use(cache, graph, source_id);
            value
        }
        other => {
            return Err(error(
                "GPU_UNSUPPORTED",
                &node.id,
                &format!("graph node kind {other} has no resident GPU stage"),
            ));
        }
    };
    render::check_cancelled(cancelled)?;
    let value = std::sync::Arc::new(value);
    if !inputs.terminal_consumed.get() {
        cache_gpu_node_value(cache, &mut inputs.frame_cse.borrow_mut(), id, value.clone())?;
    }
    Ok(value)
}

fn gpu_temporal_source(
    id: &str,
    sample: Time,
    inputs: &GpuNodeEvalInputs<'_>,
    current_cache: &mut BTreeMap<String, std::sync::Arc<GpuNodeValue>>,
    sample_reserve: u64,
) -> Result<std::sync::Arc<GpuNodeValue>> {
    if sample == inputs.time {
        return gpu_node(id, inputs, current_cache);
    }
    let retained_bytes = graph_cache_live_bytes(current_cache, &inputs.frame_cse.borrow());
    let sampled = GpuNodeEvalInputs {
        time: sample,
        target: inputs.target,
        doc: inputs.doc,
        graph: inputs.graph,
        depth: inputs.depth,
        cancelled: inputs.cancelled,
        enable_frame_cse: false,
        terminal_canvas: RefCell::new(None),
        terminal_blend: "normal",
        terminal_consumed: std::cell::Cell::new(false),
        frame_cse: RefCell::new(crate::gpu_frame_cse::BoundedFrameCse::new_job_cache()),
        temporal_reserve: retained_bytes
            .saturating_add(inputs.temporal_reserve)
            .saturating_add(sample_reserve),
    };
    gpu_node(id, &sampled, &mut BTreeMap::new())
}

fn graph_cache_live_bytes(
    cache: &BTreeMap<String, std::sync::Arc<GpuNodeValue>>,
    frame_cse: &crate::gpu_frame_cse::BoundedFrameCse<crate::gpu_frame::GpuFrame>,
) -> u64 {
    let mut textures = BTreeMap::new();
    for value in cache.values() {
        add_gpu_node_textures(value, &mut textures);
    }
    frame_cse.for_each_frame(|frame| add_gpu_frame_texture(frame, &mut textures));
    textures.values().copied().sum()
}

fn check_gpu_node_admission(
    doc: &Document,
    cache: &BTreeMap<String, std::sync::Arc<GpuNodeValue>>,
    frame_cse: &crate::gpu_frame_cse::BoundedFrameCse<crate::gpu_frame::GpuFrame>,
    id: &str,
    target: render::RenderTarget,
    transient_surfaces: (u64, u64),
    full_extent_source: bool,
) -> Result<()> {
    let width = u64::from(target.extent[0]);
    let height = u64::from(target.extent[1]);
    let frame_bytes = width
        .checked_mul(height)
        .and_then(|pixels| pixels.checked_mul(16))
        .ok_or_else(|| error("LIMIT_EXCEEDED", id, "resident frame size overflow"))?;
    let live_bytes = graph_cache_live_bytes(cache, frame_cse);
    let full_frame_bytes = u64::from(doc.composition().width)
        .checked_mul(u64::from(doc.composition().height))
        .and_then(|pixels| pixels.checked_mul(16))
        .ok_or_else(|| error("LIMIT_EXCEEDED", id, "full source frame size overflow"))?;
    // Current source providers still render at authored resolution before the
    // graph resampler. Include that live full frame in admission alongside the
    // target-sized branch surfaces so reduced previews cannot undercount peak
    // temporary working memory.
    let requested = live_bytes
        .saturating_add(
            frame_bytes
                .saturating_mul(transient_surfaces.0)
                .saturating_add(transient_surfaces.1),
        )
        .saturating_add(if full_extent_source {
            full_frame_bytes
        } else {
            0
        });
    if requested > GPU_NODE_CACHE_BUDGET_BYTES {
        return Err(error(
            "LIMIT_EXCEEDED",
            id,
            &format!(
                "resident graph working set may need {requested} bytes; budget is {GPU_NODE_CACHE_BUDGET_BYTES}"
            ),
        ));
    }
    Ok(())
}

fn resize_to_target(
    frame: crate::gpu_frame::GpuFrame,
    target: render::RenderTarget,
    cancelled: &dyn Fn() -> bool,
) -> Result<crate::gpu_frame::GpuFrame> {
    if [frame.width(), frame.height()] == target.extent {
        return Ok(frame);
    }
    crate::gpu_resample::resize_box(&frame, target.extent[0], target.extent[1], cancelled)
}

/// Scale only effect controls whose declared units are authored pixels. The
/// project object remains immutable; axis-specific offsets use their exact
/// axis ratio and scalar radii use the target's documented geometric-mean
/// pixel spacing for odd extents.
/// Internal transport controls only, never valid in a saved project. Voronoi
/// validates authored pixel controls first, then scales for the render target.
pub(crate) const VORONOI_PREVIEW_SCALES: [&str;3] = [
    "__afs_voronoi_preview_scale", "__afs_voronoi_preview_scale_x", "__afs_voronoi_preview_scale_y",
];
/// Only these three shipped GPU distort packages share the certified scalar
/// pixel-control contract (amount and scale) and a shader-side positive scale
/// bound. Keep the authored schema values distinct from transient sampling.
pub(crate) const DISTORT_PREVIEW_SCALES: [&str;3] = [
    "__afs_distort_preview_scale", "__afs_distort_preview_scale_x", "__afs_distort_preview_scale_y",
];
pub(crate) fn is_stock_distort_preview_package(id: &str) -> bool {
    matches!(id,
        "com.aetherflow.builtin.turbulence-distort" |
        "com.aetherflow.builtin.fractal-distort" |
        "com.aetherflow.builtin.wave-distort")
}

pub(crate) fn scale_effect_to_target(
    effect: crate::document::Effect,
    target: render::RenderTarget,
    time: Time,
) -> crate::document::Effect {
    let needs_path = effect.kind == crate::effects::WRITE_ON_ID;
    let authored_animation = if needs_path {
        effect
            .animation
            .iter()
            .filter(|(key, _)| matches!(key.as_str(), "brush_x" | "brush_y"))
            .map(|(key, track)| (key.clone(), track.clone()))
            .collect()
    } else {
        Default::default()
    };
    let authored_expressions = if needs_path {
        effect
            .expressions
            .iter()
            .filter(|(key, _)| matches!(key.as_str(), "brush_x" | "brush_y"))
            .map(|(key, expression)| (key.clone(), expression.clone()))
            .collect()
    } else {
        Default::default()
    };
    let mut effect = crate::effects::animated(&effect, time);
    if needs_path {
        // Keep only the authored position history. Other controls are
        // sampled at the playhead before preview-size scaling.
        effect.animation = authored_animation;
        effect.expressions = authored_expressions;
    }
    if target.divisor == 1 {
        return effect;
    }
    let scale = target.pixel_control_scale();
    let axis_scale = target.axis_pixel_control_scale();
    let manifest_id = crate::plugin_api::external_replacement_for_legacy_effect(&effect.kind)
        .unwrap_or(&effect.kind);
    if manifest_id == "com.aetherflow.builtin.voronoi-noise"
        && crate::plugin_api::external_effect_is_enabled(manifest_id)
    {
        // Do not validate or clamp downsampled pixel values against authored
        // minima. The GPU validates the unchanged authored schema first.
        for (key,value) in VORONOI_PREVIEW_SCALES.into_iter().zip([scale,axis_scale[0],axis_scale[1]]) {
            effect.params.insert(key.into(),value);
        }
        return effect;
    }
    if is_stock_distort_preview_package(manifest_id)
        && crate::plugin_api::external_effect_plugin(manifest_id).is_some_and(|(plugin, enabled)| {
            enabled && crate::plugin_api::shipped_gpu_effect_manifest(manifest_id) == Some(&plugin.manifest)
        })
    {
        // Do not feed reduced pixel values back through the authored minimum.
        // The GPU worker will validate the original sampled schema and exact
        // shipped shader, then derive transient runtime uniforms. Full-size
        // dispatch and noncertified external plugins take the unchanged path.
        for (key,value) in DISTORT_PREVIEW_SCALES.into_iter().zip([scale,axis_scale[0],axis_scale[1]]) {
            effect.params.insert(key.into(),value);
        }
        return effect;
    }
    let manifest = crate::plugin_api::bundled_manifest(manifest_id)
        .cloned()
        .or_else(|| crate::plugin_api::external_effect_manifest(manifest_id))
        .or_else(|| crate::plugin_api::shipped_gpu_effect_manifest(&effect.kind).cloned())
        .or_else(|| crate::plugin_api::shipped_external_effect_manifest(manifest_id).cloned());
    let is_pixel_units = |units: &str| matches!(units, "pixel" | "pixels" | "pixel/s" | "pixels/s");
    if let Some(manifest) = manifest {
        for parameter in manifest.parameters {
            if !is_pixel_units(&parameter.units) {
                continue;
            }
            if parameter.id == "amount" {
                effect.amount *= scale;
            } else {
                let value = effect
                    .params
                    .get(&parameter.id)
                    .copied()
                    .or_else(|| parameter.default.as_f64())
                    .unwrap_or_else(|| crate::effects::parameter(&effect, &parameter.id));
                let axis = if parameter.id.ends_with("_x")
                    || (effect.kind == crate::effects::FILL_ID
                        && parameter.id == "horizontal_feather")
                {
                    axis_scale[0]
                } else if parameter.id.ends_with("_y")
                    || (effect.kind == crate::effects::FILL_ID
                        && parameter.id == "vertical_feather")
                {
                    axis_scale[1]
                } else {
                    scale
                };
                effect.params.insert(parameter.id, value * axis);
            }
        }
    } else {
        // The legacy built-in blur stores its pixel radius in `amount`.
        if effect.kind == "blur" {
            effect.amount *= scale;
        }
    }
    effect
}

fn release_gpu_node_if_last_use(
    cache: &mut BTreeMap<String, std::sync::Arc<GpuNodeValue>>,
    graph: &Graph,
    id: &str,
) {
    let consumers = graph
        .nodes
        .iter()
        .map(|node| {
            usize::from(node.source.as_deref() == Some(id))
                + usize::from(node.secondary.as_deref() == Some(id))
                + node
                    .layer_inputs
                    .iter()
                    .filter(|binding| binding.node_id == id)
                    .count()
        })
        .sum::<usize>();
    if consumers <= 1 {
        cache.remove(id);
    }
}

fn cache_gpu_node_value(
    cache: &mut BTreeMap<String, std::sync::Arc<GpuNodeValue>>,
    frame_cse: &mut crate::gpu_frame_cse::BoundedFrameCse<crate::gpu_frame::GpuFrame>,
    id: &str,
    value: std::sync::Arc<GpuNodeValue>,
) -> Result<()> {
    let mut textures = BTreeMap::new();
    for cached in cache.values() {
        add_gpu_node_textures(cached, &mut textures);
    }
    frame_cse.for_each_frame(|frame| add_gpu_frame_texture(frame, &mut textures));
    add_gpu_node_textures(&value, &mut textures);
    let requested = graph_node_cache_peak_bytes(&textures);
    if requested > GPU_NODE_CACHE_BUDGET_BYTES && !frame_cse.is_empty() {
        // Optional memoization may be discarded to preserve the graph's
        // original mandatory cache/admission behavior.
        frame_cse.clear();
        textures.clear();
        for cached in cache.values() {
            add_gpu_node_textures(cached, &mut textures);
        }
        add_gpu_node_textures(&value, &mut textures);
    }
    let requested = graph_node_cache_peak_bytes(&textures);
    if requested > GPU_NODE_CACHE_BUDGET_BYTES {
        return Err(error(
            "LIMIT_EXCEEDED",
            id,
            &format!(
                "resident graph live frames and transient passes need up to {requested} bytes; budget is {GPU_NODE_CACHE_BUDGET_BYTES}"
            ),
        ));
    }
    cache.insert(id.to_owned(), value);
    Ok(())
}

fn graph_node_cache_peak_bytes(textures: &BTreeMap<usize, u64>) -> u64 {
    let bytes = textures.values().copied().fold(0u64, u64::saturating_add);
    let max_frame_bytes = textures.values().copied().max().unwrap_or(0);
    bytes.saturating_add(max_frame_bytes.saturating_mul(2))
}

fn add_gpu_node_textures(value: &GpuNodeValue, textures: &mut BTreeMap<usize, u64>) {
    match value {
        GpuNodeValue::Image(frame) | GpuNodeValue::LayerContribution { frame, .. } => {
            add_gpu_frame_texture(frame, textures)
        }
    }
}

fn add_gpu_frame_texture(frame: &crate::gpu_frame::GpuFrame, textures: &mut BTreeMap<usize, u64>) {
    let texture = frame.texture_arc();
    let key = std::sync::Arc::as_ptr(&texture) as usize;
    textures
        .entry(key)
        .or_insert_with(|| frame.resident_bytes());
}

fn remove_graph_for_composition(doc: &mut Document, composition: &str) {
    let mut remove_extension = false;
    if let Some(graphs) = doc
        .extensions
        .get_mut(EXT)
        .and_then(serde_json::Value::as_object_mut)
    {
        graphs.remove(composition);
        remove_extension = graphs.is_empty();
    }
    if remove_extension {
        doc.extensions.remove(EXT);
    }
}

#[cfg(test)]
mod reduced_gpu_target_tests {
    use super::*;

    #[test]
    fn terminal_wave_graph_admission_rejects_shared_and_later_nodes() {
        let mut doc = crate::storage::parse_project(include_bytes!(
            "../fixtures/Firstmotionstudy-recovery.afp"
        ))
        .expect("Recovery fixture parses");
        doc.active_composition = Some("solid-3".into());
        let graph = get(&doc).expect("Recovery child graph exists");
        assert!(is_single_terminal_shipped_wave_graph(&graph));

        let mut shared = graph.clone();
        let mut branch = new_node(&shared, "passthrough");
        branch.id = "recovery-wave-shared-consumer".into();
        branch.source = Some("node-4".into());
        shared.nodes.push(branch);
        assert!(!is_single_terminal_shipped_wave_graph(&shared));

        let mut later = graph.clone();
        let mut invalid = new_node(&later, "effect");
        invalid.id = "recovery-wave-invalid-later-stage".into();
        invalid.source = Some("node-4".into());
        invalid.effect = Some(crate::effects::default_effect(
            "example.invalid.future-effect",
        ));
        let invalid_id = invalid.id.clone();
        later.nodes.push(invalid);
        later
            .nodes
            .iter_mut()
            .find(|node| node.kind == "output")
            .expect("output node exists")
            .source = Some(invalid_id);
        assert!(!is_single_terminal_shipped_wave_graph(&later));

        let mut unreachable = graph;
        let mut unsupported = new_node(&unreachable, "effect");
        unsupported.id = "recovery-wave-unreachable-invalid-stage".into();
        unsupported.effect = Some(crate::effects::default_effect(
            "example.invalid.future-effect",
        ));
        unreachable.nodes.push(unsupported);
        assert!(!is_single_terminal_shipped_wave_graph(&unreachable));
    }

    struct LevelsRegistryGuard {
        _guard: std::sync::MutexGuard<'static, ()>,
        reset_directory: std::path::PathBuf,
        registry_directory: std::path::PathBuf,
    }

    impl Drop for LevelsRegistryGuard {
        fn drop(&mut self) {
            let _ = crate::plugin_api::configure_external_effects(
                &self.registry_directory,
                std::collections::BTreeSet::new(),
            );
            let _ = std::fs::remove_dir_all(&self.reset_directory);
        }
    }

    fn stage_gpu_test_packages(
        reset_directory: &std::path::Path,
        packages: &[(&str, &str)],
    ) -> std::path::PathBuf {
        let registry_directory = reset_directory.join("packages");
        std::fs::create_dir_all(&registry_directory)
            .expect("create isolated GPU test package registry");
        let bundled_root =
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/plugins");
        for (package_name, shader_name) in packages {
            let source = bundled_root.join(package_name);
            let destination = registry_directory.join(package_name);
            std::fs::create_dir_all(&destination).expect("create isolated package directory");
            for file in ["aetherflow-effect.json", *shader_name] {
                std::fs::copy(source.join(file), destination.join(file))
                    .expect("copy only the declared GPU manifest and shader");
            }
        }
        registry_directory
    }

    fn enable_bundled_levels_for_native_test() -> LevelsRegistryGuard {
        let guard = crate::plugin_api::external_runtime_test_guard();
        let reset_directory = std::env::temp_dir().join(format!(
            "aetherflow-graph-cse-empty-registry-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system clock should be after the Unix epoch")
                .as_nanos()
        ));
        std::fs::create_dir_all(&reset_directory)
            .expect("create isolated registry root for test cleanup");
        let registry_directory =
            stage_gpu_test_packages(&reset_directory, &[("external-levels", "levels.wgsl")]);
        if let Err(failure) = crate::plugin_api::configure_external_effects(
            &registry_directory,
            ["studio.aetherflow.levels".to_owned()]
                .into_iter()
                .collect(),
        ) {
            let _ = std::fs::remove_dir_all(&reset_directory);
            panic!("isolated bundled Levels package should configure for this test: {failure}");
        }
        LevelsRegistryGuard {
            _guard: guard,
            reset_directory,
            registry_directory,
        }
    }

    #[test]
    fn cse_key_preparation_skips_frames_whose_minimum_pair_exceeds_budget() {
        let hd_rgba32f_bytes = 1920_u64 * 1080 * 16;
        let full_uhd_rgba32f_bytes = 3840_u64 * 2160 * 16;
        let limit = crate::gpu_frame_cse::JOB_FRAME_CSE_BYTE_LIMIT;

        assert!(cse_minimum_pair_fits(hd_rgba32f_bytes));
        assert!(!cse_minimum_pair_fits(full_uhd_rgba32f_bytes));
        assert!(cse_minimum_pair_fits(limit / 2));
        assert!(!cse_minimum_pair_fits(limit / 2 + 1));
        assert!(!cse_minimum_pair_fits(u64::MAX));
    }

    #[test]
    fn preview_effect_copy_scales_only_pixel_unit_controls() {
        let mut doc = crate::editor::blank();
        doc.composition_mut().width = 17;
        doc.composition_mut().height = 11;
        let target = crate::render::RenderTarget::for_composition(doc.composition(), 2).unwrap();
        let time = Time::new(0, 1).unwrap();
        let mut blur = crate::effects::default_effect("blur");
        blur.amount = 12.0;
        let scaled = scale_effect_to_target(blur.clone(), target, time);
        assert!((scaled.amount - 12.0 * target.pixel_control_scale()).abs() < 1.0e-10);
        assert_eq!(blur.amount, 12.0);

        let mut noise = crate::effects::default_effect("voronoi");
        noise.params.clear();
        noise.params.insert("offset_x".into(), 24.0);
        noise.params.insert("offset_y".into(), -12.0);
        noise.params.insert("phase".into(), 8.0);
        let scaled = scale_effect_to_target(noise, target, time);
        let spatial_scale = target.pixel_control_scale();
        assert!((scaled.params["scale"] - 70.0 * spatial_scale).abs() < 1.0e-10);
        let axis_scale = target.axis_pixel_control_scale();
        assert_eq!(scaled.params["offset_x"], 24.0 * axis_scale[0]);
        assert_eq!(scaled.params["offset_y"], -12.0 * axis_scale[1]);
        assert_eq!(scaled.params["phase"], 8.0);
    }

    #[test]
    #[ignore = "requires native GPU; invoked by GPU validation"]
    fn active_graph_renders_source_directly_at_half_and_quarter_targets() {
        let mut doc = crate::editor::blank();
        crate::precision::set(&mut doc, 32).unwrap();
        {
            let composition = doc.composition_mut();
            composition.width = 17;
            composition.height = 11;
            let layer = &mut composition.layers[0];
            layer.source = None;
            layer.size = [17.0, 11.0];
            layer.position = [0.0, 0.0];
            layer.color_linear = [0.7, 0.2, 0.35, 0.8];
            layer.tracks.clear();
            layer.effects.clear();
        }
        let layer_id = doc.composition().layers[0].id.clone();
        let mut graph = Graph::default();
        let mut source = new_node(&graph, "source");
        source.layer = Some(layer_id);
        let source_id = source.id.clone();
        graph.nodes.push(source);
        let mut output = new_node(&graph, "output");
        output.source = Some(source_id);
        graph.nodes.push(output);
        graph.enabled = true;
        store(&mut doc, &graph);
        doc.validate().unwrap();

        let before = doc.serialize().unwrap();
        let time = Time::new(3, 2).unwrap();
        let cpu = crate::render::at_time(&doc, time).unwrap();
        for (divisor, expected_extent) in [(2, [9, 6]), (4, [5, 3])] {
            crate::gpu_resample::clear_last_dispatch_extent();
            let target =
                crate::render::RenderTarget::for_composition(doc.composition(), divisor).unwrap();
            let actual = render_gpu_target_cancelable(&doc, time, 0, target, &|| false)
                .unwrap()
                .readback_image()
                .unwrap();
            assert_eq!([actual.width, actual.height], expected_extent);
            assert_eq!(
                crate::gpu_resample::last_dispatch_extent(),
                [0, 0],
                "solid layer source should render directly at target extent"
            );
            for ty in 0..actual.height {
                for tx in 0..actual.width {
                    let x0 = f64::from(tx) * f64::from(cpu.width) / f64::from(actual.width);
                    let x1 = f64::from(tx + 1) * f64::from(cpu.width) / f64::from(actual.width);
                    let y0 = f64::from(ty) * f64::from(cpu.height) / f64::from(actual.height);
                    let y1 = f64::from(ty + 1) * f64::from(cpu.height) / f64::from(actual.height);
                    let mut expected = [0.0_f64; 4];
                    let mut total = 0.0_f64;
                    for sy in y0.floor() as u32..y1.ceil() as u32 {
                        for sx in x0.floor() as u32..x1.ceil() as u32 {
                            let overlap_x =
                                (x1.min(f64::from(sx + 1)) - x0.max(f64::from(sx))).max(0.0);
                            let overlap_y =
                                (y1.min(f64::from(sy + 1)) - y0.max(f64::from(sy))).max(0.0);
                            let weight = overlap_x * overlap_y;
                            if weight == 0.0 {
                                continue;
                            }
                            let pixel = cpu.pixels[(sy * cpu.width + sx) as usize];
                            for channel in 0..4 {
                                expected[channel] += f64::from(pixel[channel]) * weight;
                            }
                            total += weight;
                        }
                    }
                    let pixel = actual.pixels[(ty * actual.width + tx) as usize];
                    for channel in 0..4 {
                        let expected = (expected[channel] / total) as f32;
                        assert!(
                            (pixel[channel] - expected).abs() < 2.0e-6,
                            "q={divisor}, ({tx},{ty}) channel {channel}: {} != {expected}",
                            pixel[channel]
                        );
                    }
                }
            }
            assert_eq!(doc.serialize().unwrap(), before);
        }

        // The Studio preview entry point should create an isolated canonical
        // layer graph for ordinary 2D compositions, so this path also avoids
        // full-resolution source-layer rendering when the project has no
        // authored graph extension.
        let mut canonical = doc.clone();
        let canonical_composition_id = canonical.composition().id.clone();
        remove_graph_for_composition(&mut canonical, &canonical_composition_id);
        canonical.validate().unwrap();
        let canonical_before = canonical.serialize().unwrap();
        for (divisor, expected_extent) in [(2, [9, 6]), (4, [5, 3])] {
            crate::gpu_resample::clear_last_dispatch_extent();
            let actual =
                crate::render::at_time_gpu_preview_cancelable(&canonical, time, divisor, &|| false)
                    .unwrap()
                    .readback_image()
                    .unwrap();
            assert_eq!([actual.width, actual.height], expected_extent);
            assert_eq!(
                crate::gpu_resample::last_dispatch_extent(),
                [0, 0],
                "canonical preview must render its solid source at target extent"
            );
            assert_eq!(canonical.serialize().unwrap(), canonical_before);
        }
    }

    #[test]
    #[ignore = "requires native GPU; proves render-job reuse for distinct identical effect branches"]
    fn native_graph_cse_reuses_identical_validated_effect_branch_only_with_same_source() {
        let _registry = enable_bundled_levels_for_native_test();
        fn document() -> Document {
            let mut doc = crate::editor::blank();
            crate::precision::set(&mut doc, 32).unwrap();
            crate::editor::feature(&mut doc, "color-effects.v1");
            {
                let composition = doc.composition_mut();
                composition.width = 24;
                composition.height = 16;
                let layer = &mut composition.layers[0];
                layer.source = None;
                layer.size = [20.0, 13.0];
                layer.position = [1.5, 0.5];
                layer.color_linear = [0.37, 0.21, 0.63, 1.0];
                layer.tracks.clear();
                layer.effects.clear();
            }
            let layer_id = doc.composition().layers[0].id.clone();
            let mut graph = Graph::default();
            let mut source = new_node(&graph, "layer_input");
            source.layer = Some(layer_id.clone());
            let source_id = source.id.clone();
            graph.nodes.push(source);

            let mut first = new_node(&graph, "effect");
            first.source = Some(source_id.clone());
            let mut first_effect = crate::effects::default_effect("studio.aetherflow.levels");
            first_effect.params.insert("rgbOutputBlack".into(), 0.05);
            first.effect = Some(first_effect);
            let first_id = first.id.clone();
            graph.nodes.push(first);

            let mut second = new_node(&graph, "effect");
            second.source = Some(source_id.clone());
            let mut second_effect = crate::effects::default_effect("studio.aetherflow.levels");
            second_effect.params.insert("rgbOutputBlack".into(), 0.05);
            second.effect = Some(second_effect);
            let second_id = second.id.clone();
            graph.nodes.push(second);

            let mut first_stack = new_node(&graph, "composition_stack");
            first_stack.layer_inputs.push(LayerInputBinding {
                layer_id: layer_id.clone(),
                node_id: first_id,
            });
            let first_stack_id = first_stack.id.clone();
            graph.nodes.push(first_stack);

            let mut second_stack = new_node(&graph, "composition_stack");
            second_stack.layer_inputs.push(LayerInputBinding {
                layer_id,
                node_id: second_id,
            });
            let second_stack_id = second_stack.id.clone();
            graph.nodes.push(second_stack);

            // The same effect result feeds two distinct downstream composite
            // operations after traveling through distinct Timeline Stack
            // consumers. This exercises LayerContribution routing as well as
            // ensuring a hit does not capture branch-specific blend metadata.
            let mut first_composite = new_node(&graph, "composite");
            first_composite.source = Some(first_stack_id.clone());
            first_composite.secondary = Some(second_stack_id.clone());
            first_composite.mode = "normal".into();
            let first_composite_id = first_composite.id.clone();
            graph.nodes.push(first_composite);

            let mut second_composite = new_node(&graph, "composite");
            second_composite.source = Some(second_stack_id.clone());
            second_composite.secondary = Some(first_stack_id);
            second_composite.mode = "multiply".into();
            let second_composite_id = second_composite.id.clone();
            graph.nodes.push(second_composite);

            let mut final_composite = new_node(&graph, "composite");
            final_composite.source = Some(first_composite_id);
            final_composite.secondary = Some(second_composite_id);
            final_composite.mode = "add".into();
            let output_id = final_composite.id.clone();
            graph.nodes.push(final_composite);
            let mut output = new_node(&graph, "output");
            output.source = Some(output_id);
            graph.nodes.push(output);
            graph.enabled = true;
            store(&mut doc, &graph);
            doc.validate().unwrap();
            doc
        }

        let time = Time::new(5, 4).unwrap();
        let duplicate = document();
        let before = duplicate.serialize().unwrap();
        crate::gpu_effects::clear_reports();
        let duplicate_image = render_gpu_target_cancelable(
            &duplicate,
            time,
            0,
            crate::render::RenderTarget::full(duplicate.composition()),
            &|| false,
        )
        .unwrap()
        .readback_image()
        .unwrap();
        let duplicate_reports = crate::gpu_effects::take_reports();
        assert_eq!(
            take_last_graph_frame_cse_hits(),
            1,
            "the second distinct effect node should reuse the validated first branch"
        );
        assert_eq!(
            duplicate_reports.len(),
            1,
            "only one effect dispatch should occur"
        );
        assert_eq!(
            duplicate_reports[0].effects,
            vec!["studio.aetherflow.levels".to_owned()],
            "the report preserves the caller's original effect kind"
        );
        assert_eq!(duplicate.serialize().unwrap(), before);
        crate::gpu_effects::clear_reports();
        let uncached_image = render_gpu_target_uncached_for_test(
            &duplicate,
            time,
            0,
            crate::render::RenderTarget::full(duplicate.composition()),
            &|| false,
        )
        .unwrap()
        .readback_image()
        .unwrap();
        assert_eq!(take_last_graph_frame_cse_hits(), 0);
        assert_eq!(crate::gpu_effects::take_reports().len(), 2);
        assert_eq!(
            [duplicate_image.width, duplicate_image.height],
            [uncached_image.width, uncached_image.height]
        );
        for (index, (duplicate, uncached)) in duplicate_image
            .pixels
            .iter()
            .zip(&uncached_image.pixels)
            .enumerate()
        {
            for channel in 0..4 {
                assert!(
                    (duplicate[channel] - uncached[channel]).abs() <= 3.0e-6,
                    "pixel {index} channel {channel}: {} != {}",
                    duplicate[channel],
                    uncached[channel]
                );
            }
        }

        crate::gpu_effects::clear_reports();
        let _second_render = render_gpu_target_cancelable(
            &duplicate,
            time,
            0,
            crate::render::RenderTarget::full(duplicate.composition()),
            &|| false,
        )
        .unwrap();
        assert_eq!(take_last_graph_frame_cse_hits(), 1);
        assert_eq!(
            crate::gpu_effects::take_reports().len(),
            1,
            "a new render job must miss once, then reuse only its own branch result"
        );

        crate::gpu_effects::clear_reports();
        let cancelled = render_gpu_target_cancelable(
            &duplicate,
            time,
            0,
            crate::render::RenderTarget::full(duplicate.composition()),
            &|| true,
        );
        let cancellation = match cancelled {
            Err(failure) => failure,
            Ok(_) => panic!("pre-cancelled CSE render unexpectedly succeeded"),
        };
        assert_eq!(cancellation.code, "RENDER_SUPERSEDED");
        assert_eq!(take_last_graph_frame_cse_hits(), 0);
        assert!(crate::gpu_effects::take_reports().is_empty());

        // Trigger the actual cancellation predicate immediately before the
        // second branch's lookup. The first valid branch must dispatch and
        // populate the job cache; the second lookup must be refused before
        // `get`, rather than counting a hit and then discarding its output.
        crate::gpu_effects::clear_reports();
        test_cse_cancel_on_prelookup(1);
        let _cancel_guard = TestCseCancelGuard;
        let cancelled_at_lookup = render_gpu_target_cancelable(
            &duplicate,
            time,
            0,
            crate::render::RenderTarget::full(duplicate.composition()),
            &test_cse_prelookup_cancelled,
        );
        let cancellation = match cancelled_at_lookup {
            Err(failure) => failure,
            Ok(_) => panic!("CSE cancellation at the second prelookup unexpectedly succeeded"),
        };
        assert_eq!(cancellation.code, "RENDER_SUPERSEDED");
        assert_eq!(test_cse_prelookup_count(), 2);
        assert!(test_cse_prelookup_cancelled());
        assert_eq!(take_last_graph_frame_cse_hits(), 0);
        assert_eq!(
            crate::gpu_effects::take_reports().len(),
            1,
            "the first branch dispatched; cancellation stopped the would-be cache hit"
        );
    }

    // Bounded source fixture for paired CSE acceptance. These are synthetic
    // animated solid rectangles, not decoded or resampled source images. HD
    // uses a 960x540 rectangle on a 1920x1080 canvas; UHD cases use a separate
    // 3840x2160 rectangle at quarter-preview and full-native target domains.
    fn cse_perf_document(
        canvas: [u32; 2],
        source_extent: [f64; 2],
        paired_branches: bool,
    ) -> Document {
        let mut doc = crate::editor::blank();
        crate::precision::set(&mut doc, 32).expect("RGBA32F benchmark document");
        crate::editor::feature(&mut doc, "color-effects.v1");
        if u64::from(canvas[0]) * u64::from(canvas[1]) > crate::document::MAX_PIXELS as u64 {
            crate::editor::feature(&mut doc, "gpu-large-canvas.v1");
        }
        {
            let composition = doc.composition_mut();
            composition.width = canvas[0];
            composition.height = canvas[1];
            let layer = &mut composition.layers[0];
            layer.source = None;
            layer.size = source_extent;
            layer.position = [0.0, 0.0];
            layer.color_linear = [0.34, 0.19, 0.57, 1.0];
            layer.tracks = vec![crate::document::Track {
                property: "opacity".into(),
                interpolation: "linear".into(),
                keys: vec![
                    crate::document::Key {
                        time: Time::new(0, 1).unwrap(),
                        value: serde_json::json!(0.25),
                        tangents: None,
                    },
                    crate::document::Key {
                        time: Time::new(1, 1).unwrap(),
                        value: serde_json::json!(0.85),
                        tangents: None,
                    },
                ],
            }];
            layer.effects.clear();
        }
        let layer_id = doc.composition().layers[0].id.clone();
        let mut graph = Graph::default();
        // Paired profiles need LayerContribution values for Timeline Stack;
        // the full-UHD single-chain control is an ordinary Image graph.
        let source_kind = if paired_branches {
            "layer_input"
        } else {
            "source"
        };
        let mut source = new_node(&graph, source_kind);
        source.layer = Some(layer_id.clone());
        let source_id = source.id.clone();
        graph.nodes.push(source);

        let make_chain = |graph: &mut Graph, source_id: &str| {
            let mut levels = new_node(graph, "effect");
            levels.source = Some(source_id.to_owned());
            let mut effect = crate::effects::default_effect("studio.aetherflow.levels");
            effect.params.insert("rgbInputBlack".into(), 0.025);
            effect.params.insert("rgbInputWhite".into(), 0.94);
            effect.params.insert("rgbGamma".into(), 1.18);
            effect.params.insert("rgbOutputBlack".into(), 0.015);
            levels.effect = Some(effect);
            let levels_id = levels.id.clone();
            graph.nodes.push(levels);

            let mut hue = new_node(graph, "effect");
            hue.source = Some(levels_id);
            let mut effect = crate::effects::default_effect("studio.aetherflow.hue-saturation");
            effect.amount = 17.0;
            effect.params.insert("saturation".into(), 13.0);
            hue.effect = Some(effect);
            let hue_id = hue.id.clone();
            graph.nodes.push(hue);
            hue_id
        };
        let first_id = make_chain(&mut graph, &source_id);
        if !paired_branches {
            let mut output = new_node(&graph, "output");
            output.source = Some(first_id);
            graph.nodes.push(output);
            graph.enabled = true;
            store(&mut doc, &graph);
            doc.validate()
                .expect("single-chain budget control validates");
            return doc;
        }
        let second_id = make_chain(&mut graph, &source_id);

        let mut first_stack = new_node(&graph, "composition_stack");
        first_stack.layer_inputs.push(LayerInputBinding {
            layer_id: layer_id.clone(),
            node_id: first_id,
        });
        let first_stack_id = first_stack.id.clone();
        graph.nodes.push(first_stack);
        let mut second_stack = new_node(&graph, "composition_stack");
        second_stack.layer_inputs.push(LayerInputBinding {
            layer_id,
            node_id: second_id,
        });
        let second_stack_id = second_stack.id.clone();
        graph.nodes.push(second_stack);

        // Distinct downstream compositing routes ensure a reused effect result
        // does not reuse branch-specific contribution or composite metadata.
        let mut first_composite = new_node(&graph, "composite");
        first_composite.source = Some(first_stack_id.clone());
        first_composite.secondary = Some(second_stack_id.clone());
        first_composite.mode = "normal".into();
        let first_composite_id = first_composite.id.clone();
        graph.nodes.push(first_composite);
        let mut second_composite = new_node(&graph, "composite");
        second_composite.source = Some(second_stack_id);
        second_composite.secondary = Some(first_stack_id);
        second_composite.mode = "multiply".into();
        let second_composite_id = second_composite.id.clone();
        graph.nodes.push(second_composite);
        let mut output_composite = new_node(&graph, "composite");
        output_composite.source = Some(first_composite_id);
        output_composite.secondary = Some(second_composite_id);
        output_composite.mode = "add".into();
        let output_composite_id = output_composite.id.clone();
        graph.nodes.push(output_composite);
        let mut output = new_node(&graph, "output");
        output.source = Some(output_composite_id);
        graph.nodes.push(output);
        graph.enabled = true;
        store(&mut doc, &graph);
        doc.validate()
            .expect("benchmark graph validates before GPU setup");
        doc
    }

    fn enable_levels_and_hue_for_cse_benchmark() -> LevelsRegistryGuard {
        let guard = crate::plugin_api::external_runtime_test_guard();
        let reset_directory = std::env::temp_dir().join(format!(
            "aetherflow-graph-cse-benchmark-reset-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system clock should be after the Unix epoch")
                .as_nanos()
        ));
        std::fs::create_dir_all(&reset_directory).expect("create registry reset directory");
        let registry_directory = stage_gpu_test_packages(
            &reset_directory,
            &[
                ("external-levels", "levels.wgsl"),
                ("external-hue-saturation", "hue_saturation.wgsl"),
            ],
        );
        let enabled = [
            "studio.aetherflow.levels".to_owned(),
            "studio.aetherflow.hue-saturation".to_owned(),
        ]
        .into_iter()
        .collect();
        if let Err(failure) =
            crate::plugin_api::configure_external_effects(&registry_directory, enabled)
        {
            let _ = std::fs::remove_dir_all(&reset_directory);
            panic!("isolated Levels/Hue-Saturation packages should configure: {failure}");
        }
        LevelsRegistryGuard {
            _guard: guard,
            reset_directory,
            registry_directory,
        }
    }

    #[test]
    #[ignore = "bounded native CSE HD/UHD acceptance; records paired cached/uncached timings"]
    fn native_graph_cse_hd_uhd_fixture_cached_vs_uncached() {
        let _registry = enable_levels_and_hue_for_cse_benchmark();
        let context_acquire_started = std::time::Instant::now();
        let context = crate::gpu_context::shared().expect("native GPU context");
        let context_acquire_ms = context_acquire_started.elapsed().as_secs_f64() * 1000.0;
        let time = Time::new(5, 24).expect("stable rational frame time");
        let profiles = [
            (
                "hd-1920x1080-960x540-synthetic-rectangle-paired",
                [1920, 1080],
                [960.0, 540.0],
                1,
                true,
                1,
                1,
                2,
            ),
            (
                "uhd-3840x2160-synthetic-rectangle-half-resolution-preview-paired",
                [3840, 2160],
                [3840.0, 2160.0],
                2,
                true,
                1,
                1,
                2,
            ),
            // Full UHD cannot retain two RGBA32F CSE frames (input+output
            // alone exceed 128 MiB), and the duplicate graph would exceed the
            // existing 512 MiB node admission while holding branch outputs.
            // Keep a single-chain native-UHD workload control instead.
            (
                "uhd-3840x2160-synthetic-rectangle-full-native-single-chain-control",
                [3840, 2160],
                [3840.0, 2160.0],
                1,
                false,
                0,
                1,
                1,
            ),
        ];
        let raster_hash = |pixels: &[[f32; 4]]| {
            let mut hash = 0xcbf29ce484222325u64;
            for value in pixels {
                for channel in value {
                    for byte in channel.to_bits().to_le_bytes() {
                        hash ^= u64::from(byte);
                        hash = hash.wrapping_mul(0x100000001b3);
                    }
                }
            }
            hash
        };
        for (
            profile,
            canvas,
            source_extent,
            divisor,
            paired_branches,
            expected_cached_hits,
            expected_cached_dispatches,
            expected_uncached_dispatches,
        ) in profiles
        {
            let doc = cse_perf_document(canvas, source_extent, paired_branches);
            let before = doc.serialize().expect("serialize fixture before rendering");
            let target = crate::render::RenderTarget::for_composition(doc.composition(), divisor)
                .expect("preview target domain");

            // Prime persistent GPU runtime/pipeline setup once before taking
            // the per-job memory baseline. This sample is reported separately.
            crate::gpu_effects::clear_reports();
            let setup_started = std::time::Instant::now();
            let primed = render_gpu_target_cancelable(&doc, time, 0, target, &|| false)
                .expect("setup graph render");
            primed
                .wait_for_gpu_completion()
                .expect("setup queue completion");
            let first_graph_request_ms = setup_started.elapsed().as_secs_f64() * 1000.0;
            let prime_reports = crate::gpu_effects::take_reports();
            let prime_hits = take_last_graph_frame_cse_hits();
            assert_eq!(prime_reports.len(), expected_cached_dispatches);
            assert_eq!(prime_hits, expected_cached_hits);
            let prime_image = primed.readback_image().expect("setup reference readback");
            assert_eq!([prime_image.width, prime_image.height], target.extent);
            let reference_hash = raster_hash(&prime_image.pixels);
            let reference_pixels = prime_image.pixels;
            drop(primed);
            let setup_usage = context
                .gpu_resource_usage()
                .expect("post-setup resource baseline");

            for uncached in [false, true] {
                let mode = if uncached { "uncached" } else { "cached" };
                let baseline = context
                    .reset_gpu_resource_high_water()
                    .expect("resource baseline");
                let mut warmup_ms = Vec::new();
                let mut measured_ms = Vec::new();
                let mut completion_wait_ms = Vec::new();
                let mut report_counts = Vec::new();
                let mut hit_counts = Vec::new();
                let mut final_usage = None;
                for request in 0..8 {
                    crate::gpu_effects::clear_reports();
                    let started = std::time::Instant::now();
                    let rendered = if uncached {
                        render_gpu_target_uncached_for_test(&doc, time, 0, target, &|| false)
                    } else {
                        render_gpu_target_cancelable(&doc, time, 0, target, &|| false)
                    }
                    .expect("fixture render succeeds");
                    let submit_ms = started.elapsed().as_secs_f64() * 1000.0;
                    let wait_started = std::time::Instant::now();
                    rendered
                        .wait_for_gpu_completion()
                        .expect("GPU queue completion");
                    let wait_ms = wait_started.elapsed().as_secs_f64() * 1000.0;
                    let elapsed_ms = submit_ms + wait_ms;
                    let reports = crate::gpu_effects::take_reports();
                    report_counts.push(reports.len());
                    hit_counts.push(take_last_graph_frame_cse_hits());
                    let image = rendered.readback_image().expect("oracle readback");
                    assert_eq!([image.width, image.height], target.extent);
                    assert_eq!(
                        image.pixels.as_slice(),
                        reference_pixels.as_slice(),
                        "{profile} {mode} exact output pixels differ from setup raster"
                    );
                    assert_eq!(raster_hash(&image.pixels), reference_hash);
                    drop(image);
                    drop(rendered);
                    let usage = context.gpu_resource_usage().expect("resource counters");
                    final_usage = Some((
                        usage.tracked_textures.current_bytes,
                        usage.tracked_textures.peak_bytes,
                        usage.transient_reservations.current_bytes,
                        usage.transient_reservations.peak_bytes,
                    ));
                    if request < 3 {
                        warmup_ms.push(elapsed_ms);
                    } else {
                        measured_ms.push(elapsed_ms);
                        completion_wait_ms.push(wait_ms);
                    }
                }
                assert_eq!(warmup_ms.len(), 3);
                assert_eq!(measured_ms.len(), 5);
                assert_eq!(completion_wait_ms.len(), 5);
                let usage = context
                    .gpu_resource_usage()
                    .expect("final resource counters");
                assert_eq!(
                    usage.tracked_textures.current_bytes, baseline.tracked_textures.current_bytes,
                    "{profile} {mode} leaked tracked textures"
                );
                assert_eq!(
                    usage.transient_reservations.current_bytes,
                    baseline.transient_reservations.current_bytes,
                    "{profile} {mode} leaked transient reservations"
                );
                assert_eq!(
                    doc.serialize().unwrap(),
                    before,
                    "fixture document is immutable"
                );
                eprintln!(
                    "GRAPH_CSE_PERF profile={profile} mode={mode} canvas={}x{} target={}x{} geometry={}x{} source_kind=animated_synthetic_solid_rectangle divisor={divisor} time=5/24 context_acquire_ms={context_acquire_ms:.3} first_graph_request_setup_ms={first_graph_request_ms:.3} warmups_submit_plus_completion_ms={warmup_ms:?} samples_submit_plus_completion_ms={measured_ms:?} measured_completion_wait_ms={completion_wait_ms:?} raster_fnv64={reference_hash:016x} dispatch_reports={report_counts:?} hits={hit_counts:?} setup_usage=({},{},{},{}) usage={final_usage:?} baseline=({},{}) high_water=({},{})",
                    canvas[0], canvas[1], target.extent[0], target.extent[1], source_extent[0], source_extent[1],
                    setup_usage.tracked_textures.current_bytes, setup_usage.tracked_textures.peak_bytes,
                    setup_usage.transient_reservations.current_bytes, setup_usage.transient_reservations.peak_bytes,
                    baseline.tracked_textures.current_bytes, baseline.transient_reservations.current_bytes,
                    usage.tracked_textures.peak_bytes, usage.transient_reservations.peak_bytes
                );
                if uncached {
                    assert!(report_counts
                        .iter()
                        .all(|count| *count == expected_uncached_dispatches));
                    assert!(hit_counts.iter().all(|count| *count == 0));
                } else {
                    assert!(report_counts
                        .iter()
                        .all(|count| *count == expected_cached_dispatches));
                    assert!(hit_counts
                        .iter()
                        .all(|count| *count == expected_cached_hits));
                }
            }
        }
    }

    #[test]
    #[ignore = "requires native GPU; verifies full-chain validation precedes memo lookup and dispatch"]
    fn native_graph_cse_does_not_bypass_invalid_later_effect() {
        let _registry = enable_bundled_levels_for_native_test();
        let mut doc = crate::editor::blank();
        crate::precision::set(&mut doc, 32).unwrap();
        crate::editor::feature(&mut doc, "color-effects.v1");
        {
            let composition = doc.composition_mut();
            composition.width = 24;
            composition.height = 16;
            let layer = &mut composition.layers[0];
            layer.source = None;
            layer.size = [24.0, 16.0];
            layer.position = [0.0, 0.0];
            layer.color_linear = [0.37, 0.21, 0.63, 1.0];
            layer.tracks.clear();
            layer.effects.clear();
        }
        let mut graph = Graph::default();
        let mut source = new_node(&graph, "source");
        source.layer = Some(doc.composition().layers[0].id.clone());
        let source_id = source.id.clone();
        graph.nodes.push(source);
        let mut valid = new_node(&graph, "effect");
        valid.source = Some(source_id.clone());
        let mut valid_effect = crate::effects::default_effect("studio.aetherflow.levels");
        valid_effect.params.insert("rgbOutputBlack".into(), 0.05);
        valid.effect = Some(valid_effect);
        let valid_id = valid.id.clone();
        graph.nodes.push(valid);
        let mut matching_prefix = new_node(&graph, "effect");
        matching_prefix.source = Some(source_id);
        let mut prefix_effect = crate::effects::default_effect("studio.aetherflow.levels");
        prefix_effect.params.insert("rgbOutputBlack".into(), 0.05);
        matching_prefix.effect = Some(prefix_effect);
        let prefix_id = matching_prefix.id.clone();
        graph.nodes.push(matching_prefix);
        let mut invalid = new_node(&graph, "effect");
        invalid.source = Some(prefix_id);
        let mut effect = crate::effects::default_effect("studio.aetherflow.levels");
        effect
            .params
            .insert("unknown_after_valid_prefix".into(), 0.25);
        invalid.effect = Some(effect);
        let invalid_id = invalid.id.clone();
        graph.nodes.push(invalid);
        let mut composite = new_node(&graph, "composite");
        composite.source = Some(valid_id);
        composite.secondary = Some(invalid_id);
        let composite_id = composite.id.clone();
        graph.nodes.push(composite);
        let mut output = new_node(&graph, "output");
        output.source = Some(composite_id);
        graph.nodes.push(output);
        graph.enabled = true;
        // Validate the document before injecting the malformed graph payload;
        // this exercises the GPU resolver's full-chain validation rather than
        // being rejected by the document-level validator first.
        doc.validate().unwrap();
        store(&mut doc, &graph);

        crate::gpu_effects::clear_reports();
        let result = render_gpu_target_cancelable(
            &doc,
            Time::new(0, 1).unwrap(),
            0,
            crate::render::RenderTarget::full(doc.composition()),
            &|| false,
        );
        let failure = match result {
            Err(failure) => failure,
            Ok(_) => panic!("invalid later GPU effect unexpectedly rendered"),
        };
        assert_eq!(failure.code, "INVALID_VALUE");
        assert_eq!(
            crate::gpu_effects::take_reports().len(),
            1,
            "the valid sibling populates a prefix entry before the invalid chain is visited"
        );
        assert_eq!(take_last_graph_frame_cse_hits(), 0);
    }

    #[test]
    #[ignore = "requires native GPU; compares Object Input transmission against isolated CPU scene output"]
    fn native_scene_object_input_transmission_uses_transparent_gpu_background() -> crate::Result<()>
    {
        let mut doc = crate::editor::blank();
        crate::precision::set(&mut doc, 32)?;
        doc.composition_mut().width = 40;
        doc.composition_mut().height = 32;
        let (mut doc, layer_id) = crate::primitives::add(&doc, "cube")?;
        doc = crate::scene3d::add_camera(&doc)?.0;
        let mut surface = crate::lighting::surface(&doc, &layer_id)
            .ok_or_else(|| error("INVALID_DOCUMENT", &layer_id, "cube has no material"))?;
        surface.enabled = true;
        surface.transmission = 0.9;
        surface.ior = 2.7;
        crate::lighting::set(&mut doc, &layer_id, surface, Default::default())?;
        crate::editor::feature(&mut doc, "screen-refraction.v1");

        let mut graph = Graph::default();
        let mut source = new_node(&graph, "source");
        source.layer = Some(layer_id.clone());
        let source_id = source.id.clone();
        graph.nodes.push(source);
        let mut output = new_node(&graph, "output");
        output.source = Some(source_id);
        graph.nodes.push(output);
        graph.enabled = true;
        store(&mut doc, &graph);
        doc.validate()?;
        let original_json = doc.serialize()?;
        let time = Time::new(0, 1)?;

        let render_source = |candidate: &Document| -> crate::Result<crate::render::Image> {
            render_gpu_target_cancelable(
                candidate,
                time,
                0,
                crate::render::RenderTarget::full(candidate.composition()),
                &|| false,
            )?
            .readback_image()
        };
        let cpu_source = |candidate: &Document| -> crate::Result<Vec<[f32; 4]>> {
            let layer = candidate
                .composition()
                .layers
                .iter()
                .find(|layer| layer.id == layer_id)
                .ok_or_else(|| error("INVALID_DOCUMENT", &layer_id, "missing mesh source"))?;
            let mut pixels = vec![
                [0.0; 4];
                candidate.composition().width as usize
                    * candidate.composition().height as usize
            ];
            crate::scene3d::composite_cpu(candidate, &[layer], time, &mut pixels, 0)?;
            Ok(pixels)
        };

        let cpu_on = cpu_source(&doc)?;
        assert_eq!(
            crate::scene3d::take_cpu_transmission_background_pixels(),
            40 * 32,
            "independent CPU oracle should sample its transparent isolated background"
        );
        let gpu_on = render_source(&doc)?;
        assert_eq!(crate::scene3d::take_cpu_transmission_background_pixels(), 0);
        assert_eq!(doc.serialize()?, original_json);
        assert!(gpu_on.pixels.iter().any(|pixel| pixel[3] > 0.0));
        let mut max_on_delta = 0.0_f32;
        for (index, (gpu, cpu)) in gpu_on.pixels.iter().zip(&cpu_on).enumerate() {
            for channel in 0..4 {
                max_on_delta = max_on_delta.max((gpu[channel] - cpu[channel]).abs());
            }
            assert!(
                gpu.iter().all(|channel| channel.is_finite()),
                "feature-on pixel {index} contains a non-finite channel"
            );
        }
        assert!(
            max_on_delta <= 3e-6,
            "feature-on Object Input delta {max_on_delta}"
        );

        let mut feature_off_doc = doc.clone();
        feature_off_doc
            .required_features
            .retain(|feature| feature != "screen-refraction.v1");
        feature_off_doc.validate()?;
        let cpu_off = cpu_source(&feature_off_doc)?;
        assert_eq!(
            crate::scene3d::take_cpu_transmission_background_pixels(),
            40 * 32,
            "independent feature-off CPU oracle should also sample transparent background"
        );
        let gpu_off = render_source(&feature_off_doc)?;
        assert_eq!(crate::scene3d::take_cpu_transmission_background_pixels(), 0);
        let feature_ab_delta = gpu_on
            .pixels
            .iter()
            .zip(&gpu_off.pixels)
            .flat_map(|(on, off)| on.iter().zip(off).map(|(on, off)| (on - off).abs()))
            .fold(0.0_f32, f32::max);
        let max_off_delta = gpu_off
            .pixels
            .iter()
            .zip(&cpu_off)
            .flat_map(|(gpu, cpu)| gpu.iter().zip(cpu).map(|(gpu, cpu)| (gpu - cpu).abs()))
            .fold(0.0_f32, f32::max);
        eprintln!(
            "scene-object-input-transmission feature_on_max={max_on_delta} feature_off_max={max_off_delta} feature_ab_max={feature_ab_delta}"
        );
        assert!(
            max_off_delta <= 3e-6,
            "feature-off Object Input delta {max_off_delta}"
        );
        assert!(
            feature_ab_delta <= 3e-6,
            "screen-refraction changed an isolated transparent-background source by {feature_ab_delta}"
        );
        assert_eq!(doc.serialize()?, original_json);

        let cancelled = render_gpu_target_cancelable(
            &doc,
            time,
            0,
            crate::render::RenderTarget::full(doc.composition()),
            &|| true,
        );
        assert!(
            cancelled.is_err(),
            "pre-cancelled Object Input render must stop"
        );
        assert_eq!(doc.serialize()?, original_json);
        Ok(())
    }
}

/// Render the image branch feeding an effect node without applying that node
/// or any downstream nodes. The graph is supplied by the caller so an
/// Inspector can use its current immutable snapshot rather than a later graph
/// stored in the document extension.
pub fn effect_input(
    doc: &Document,
    graph: &Graph,
    effect_node_id: &str,
    time: crate::document::Time,
) -> Result<Image> {
    effect_input_cancelable(doc, graph, effect_node_id, time, &|| false)
}

pub fn effect_input_cancelable(
    doc: &Document,
    graph: &Graph,
    effect_node_id: &str,
    time: crate::document::Time,
    cancelled: &dyn Fn() -> bool,
) -> Result<Image> {
    render::check_cancelled(cancelled)?;
    let effect = graph
        .nodes
        .iter()
        .find(|node| node.id == effect_node_id && node.kind == "effect")
        .ok_or_else(|| error("MISSING_OBJECT", effect_node_id, "effect node not found"))?;
    let source_id = effect.source.as_deref().ok_or_else(|| {
        error(
            "INCOMPLETE_GRAPH",
            effect_node_id,
            "effect input is unconnected",
        )
    })?;
    let mut cache = BTreeMap::new();
    let value = node(doc, graph, source_id, time, 0, &mut cache, cancelled)?;
    render::check_cancelled(cancelled)?;
    let image = match value.as_ref() {
        NodeValue::Image(image) => image,
        NodeValue::LayerContribution(contribution) => &contribution.image,
    };
    if !image.role.is_color() {
        return Err(error(
            "INVALID_GRAPH",
            effect_node_id,
            "Effect input is not a color image",
        ));
    }
    Ok(Image {
        role: image.role,
        width: image.width,
        height: image.height,
        time,
        pixels: image.pixels.clone(),
    })
}

/// Evaluate the image branch feeding an effect node without reading pixels
/// back to the CPU. This is used by revision-scoped analysis tools such as the
/// Levels input histogram.
pub fn effect_input_gpu_cancelable(
    doc: &Document,
    graph: &Graph,
    effect_node_id: &str,
    time: crate::document::Time,
    cancelled: &dyn Fn() -> bool,
) -> Result<crate::gpu_frame::GpuFrame> {
    #[cfg(test)]
    LAST_GRAPH_FRAME_CSE_HITS.with(|hits| hits.set(0));
    render::check_cancelled(cancelled)?;
    let effect = graph
        .nodes
        .iter()
        .find(|node| node.id == effect_node_id && node.kind == "effect")
        .ok_or_else(|| error("MISSING_OBJECT", effect_node_id, "effect node not found"))?;
    let source_id = effect.source.as_deref().ok_or_else(|| {
        error(
            "INCOMPLETE_GRAPH",
            effect_node_id,
            "effect input is unconnected",
        )
    })?;
    let mut cache = BTreeMap::new();
    let inputs = GpuNodeEvalInputs {
        doc,
        graph,
        time,
        depth: 0,
        target: render::RenderTarget::full(doc.composition()),
        cancelled,
        enable_frame_cse: true,
        temporal_reserve: 0,
        terminal_canvas: RefCell::new(None),
        terminal_blend: "normal",
        terminal_consumed: std::cell::Cell::new(false),
        frame_cse: RefCell::new(crate::gpu_frame_cse::BoundedFrameCse::new_job_cache()),
    };
    let value = gpu_node(source_id, &inputs, &mut cache)?;
    #[cfg(test)]
    LAST_GRAPH_FRAME_CSE_HITS.with(|hits| hits.set(inputs.frame_cse.borrow().hit_count()));
    render::check_cancelled(cancelled)?;
    let frame = match value.as_ref() {
        GpuNodeValue::Image(frame) | GpuNodeValue::LayerContribution { frame, .. } => frame,
    };
    if !frame.role().is_color() {
        return Err(error(
            "INVALID_GRAPH",
            effect_node_id,
            "Effect input is not a color image",
        ));
    }
    Ok(frame.clone())
}

#[derive(Clone)]
enum NodeValue<'doc> {
    Image(Image),
    LayerContribution(render::LayerContribution<'doc>),
}

fn node<'doc>(
    doc: &'doc Document,
    g: &Graph,
    id: &str,
    time: Time,
    depth: usize,
    cache: &mut BTreeMap<String, std::sync::Arc<NodeValue<'doc>>>,
    cancelled: &dyn Fn() -> bool,
) -> Result<std::sync::Arc<NodeValue<'doc>>> {
    render::check_cancelled(cancelled)?;
    if let Some(image) = cache.get(id) {
        return Ok(image.clone());
    }
    let n = g.nodes.iter().find(|n| n.id == id).unwrap();
    if n.kind == "effect"
        && n.effect
            .as_ref()
            .is_some_and(|effect| effect.enabled && crate::gpu_effects::is_gpu_effect(&effect.kind))
    {
        let mut chain_effects = Vec::new();
        let mut cursor = id;
        loop {
            let current = g.nodes.iter().find(|node| node.id == cursor).unwrap();
            let Some(effect) = current.effect.as_ref().filter(|effect| {
                current.kind == "effect"
                    && effect.enabled
                    && crate::gpu_effects::is_gpu_effect(&effect.kind)
            }) else {
                break;
            };
            chain_effects.push(effect.clone());
            let Some(source_id) = current.source.as_deref() else {
                return Err(error(
                    "INVALID_GRAPH",
                    &current.id,
                    "GPU Effect has no input",
                ));
            };
            cursor = source_id;
        }
        let source = node(doc, g, cursor, time, depth, cache, cancelled)?;
        let mut value = source.as_ref().clone();
        let image = match &mut value {
            NodeValue::Image(image) => image,
            NodeValue::LayerContribution(contribution) => &mut contribution.image,
        };
        let ordered_effects = chain_effects.iter().rev().cloned().collect::<Vec<_>>();
        crate::effects::try_apply_precision(image, &ordered_effects, crate::precision::hdr(doc))
            .map_err(|failure| {
                error(
                    "CPU_REFERENCE_EFFECT_FAILED",
                    &chain_effects.last().unwrap().kind,
                    &failure.to_string(),
                )
            })?;
        render::check_cancelled(cancelled)?;
        let value = std::sync::Arc::new(value);
        cache.insert(id.to_owned(), value.clone());
        return Ok(value);
    }
    let mut value = if n.kind == "composition_stack" {
        if !n.layer_inputs.is_empty() {
            let mut retained_values = Vec::with_capacity(n.layer_inputs.len());
            for binding in &n.layer_inputs {
                let value = node(doc, g, &binding.node_id, time, depth, cache, cancelled)?;
                let NodeValue::LayerContribution(contribution) = value.as_ref() else {
                    return Err(error(
                        "INVALID_GRAPH",
                        &binding.node_id,
                        "Timeline Stack input must be a Layer Input or its effect chain",
                    ));
                };
                if contribution.layer_id != binding.layer_id
                    || contribution.composition_id != doc.composition().id
                {
                    return Err(error(
                        "INVALID_GRAPH",
                        &binding.node_id,
                        "Layer Input provenance does not match its Timeline Stack slot",
                    ));
                }
                retained_values.push(value);
            }
            let contributions = retained_values
                .iter()
                .map(|value| match value.as_ref() {
                    NodeValue::LayerContribution(contribution) => contribution,
                    NodeValue::Image(_) => unreachable!(),
                })
                .collect::<Vec<_>>();
            NodeValue::Image(render::composite_layer_contributions_at_depth_cancelable(
                doc,
                time,
                &contributions,
                depth,
                cancelled,
            )?)
        } else {
            // This source bypasses only the active composition's graph. The
            // canonical renderer retains ownership of layer order, timing,
            // transforms, effects, mattes, blend modes, and grouped 3D rendering.
            let mut canonical = doc.clone();
            let composition_id = canonical.composition().id.clone();
            let mut remove_extension = false;
            if let Some(graphs) = canonical
                .extensions
                .get_mut(EXT)
                .and_then(serde_json::Value::as_object_mut)
            {
                graphs.remove(&composition_id);
                remove_extension = graphs.is_empty();
            }
            if remove_extension {
                canonical.extensions.remove(EXT);
            }
            NodeValue::Image(render::at_time_inner_cancelable(
                &canonical, time, depth, cancelled,
            )?)
        }
    } else if n.kind == "layer_input" {
        let layer = n.layer.as_deref().ok_or_else(|| {
            error(
                "INVALID_GRAPH",
                &n.id,
                "Layer Input has no canonical layer binding",
            )
        })?;
        NodeValue::LayerContribution(render::render_layer_contribution_at_depth_cancelable(
            doc,
            &doc.composition().id,
            layer,
            time,
            depth,
            cancelled,
        )?)
    } else if n.kind == "source" {
        let layer = n.layer.as_deref().ok_or_else(|| {
            error(
                "MISSING_OBJECT",
                &n.id,
                "Object Input has no bound composition layer",
            )
        })?;
        if !source_layer_exists(doc, layer) {
            return Err(error(
                "MISSING_OBJECT",
                layer,
                "Object Input layer was removed; choose another layer",
            ));
        }
        let mut isolated = doc.clone();
        let cid = isolated.composition().id.clone();
        isolated
            .extensions
            .get_mut(EXT)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove(&cid);
        isolated.composition_mut().layer_order = vec![layer.to_owned()];
        NodeValue::Image(render::at_time_inner_cancelable(
            &isolated, time, depth, cancelled,
        )?)
    } else {
        let mut held_cache = BTreeMap::new();
        let held_time = n
            .posterize_time
            .map_or(Ok(time), |settings| settings.sample(time))?;
        let source = node(
            doc,
            g,
            n.source.as_ref().unwrap(),
            held_time,
            depth,
            if held_time == time {
                cache
            } else {
                &mut held_cache
            },
            cancelled,
        )?;
        source.as_ref().clone()
    };
    if let NodeValue::Image(image) = &value {
        if !image.role.is_color() && !["output", "passthrough"].contains(&n.kind.as_str()) {
            return Err(error(
                "INVALID_GRAPH",
                &n.id,
                "Texture data requires an explicit compatible consumer",
            ));
        }
    }
    match n.kind.as_str() {
        "posterize_time" => {
            let image = match &mut value {
                NodeValue::Image(image) => image,
                NodeValue::LayerContribution(contribution) => &mut contribution.image,
            };
            image.time = time;
        }
        "texture_map" => {
            let NodeValue::Image(image) = &mut value else {
                return Err(error(
                    "INVALID_GRAPH",
                    &n.id,
                    "Texture map needs an Image input",
                ));
            };
            *image = crate::texture_maps::derive(image, n.maps.as_ref().unwrap(), &n.mode)?;
            render::check_cancelled(cancelled)?;
        }
        "effect" => {
            let image = match &mut value {
                NodeValue::Image(image) => image,
                NodeValue::LayerContribution(contribution) => &mut contribution.image,
            };
            let effect = n.effect.as_ref().unwrap();
            render::reject_cpu_frame_worker(effect)?;
            // This evaluator belongs to the explicit CPU reference renderer.
            // Keep the particle CPU oracle here; production GPU graph traversal
            // dispatches the registered particle shader in `gpu_node`.
            crate::effects::try_apply_precision(
                image,
                std::slice::from_ref(effect),
                crate::precision::hdr(doc),
            )
            .map_err(|failure| {
                let message = failure.to_string();
                error("EFFECT_PLUGIN_FAILED", &n.id, &message)
            })?;
        }
        "displacement_map"
        | "calculations"
        | "compound_blur"
        | "vector_blur"
        | "texturize"
        | "environment_map"
        | "color_link"
        | "stereo_views"
        | "blend_image"
        | "compound_arithmetic"
        | "time_difference"
        | "echo"
        | "temporal_blend"
        | "timewarp" => {
            return Err(error(
                "GPU_REQUIRED",
                &n.id,
                "This operation uses the resident GPU renderer",
            ));
        }
        "composite" | "matte" | "difference_matte" | "gradient_wipe" => {
            let image = match &mut value {
                NodeValue::Image(image) => image,
                NodeValue::LayerContribution(contribution)
                    if matches!(
                        n.kind.as_str(),
                        "matte" | "difference_matte" | "gradient_wipe"
                    ) =>
                {
                    &mut contribution.image
                }
                _ => {
                    return Err(error(
                        "INVALID_GRAPH",
                        &n.id,
                        "Composite needs Image inputs",
                    ))
                }
            };
            let second = node(
                doc,
                g,
                n.secondary.as_ref().unwrap(),
                time,
                depth,
                cache,
                cancelled,
            )?;
            let NodeValue::Image(second) = second.as_ref() else {
                return Err(error(
                    "INVALID_GRAPH",
                    &n.id,
                    "Image composite needs Image inputs",
                ));
            };
            if !second.role.is_color() {
                return Err(error(
                    "INVALID_GRAPH",
                    &n.id,
                    "Texture data requires an explicit compatible consumer",
                ));
            }
            if n.kind == "composite" && crate::gpu_context::shared().is_ok() {
                *image = crate::gpu_compositor::composite_images(
                    image,
                    second,
                    &n.mode,
                    crate::precision::depth(doc) as u8,
                    crate::precision::hdr(doc),
                    cancelled,
                )?;
            } else {
                for (index, (p, q)) in image.pixels.iter_mut().zip(&second.pixels).enumerate() {
                    if index.is_multiple_of(16_384) {
                        render::check_cancelled(cancelled)?;
                    }
                    if n.kind == "composite" {
                        render::blend_pixel(p, *q, &n.mode);
                    } else if let Some(settings) = n.gradient_wipe {
                        let fraction = settings.completion / 100.0;
                        let luma = if q[3] > 0.0 {
                            ((q[0] * 0.2126 + q[1] * 0.7152 + q[2] * 0.0722) / q[3]).clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        let level = if settings.invert { 1.0 - luma } else { luma };
                        let width = settings.softness / 100.0;
                        let coverage = if fraction == 0.0 {
                            1.0
                        } else if fraction == 1.0 {
                            0.0
                        } else if width == 0.0 {
                            if level >= fraction {
                                1.0
                            } else {
                                0.0
                            }
                        } else {
                            ((level - (fraction * (1.0 + width) - width)) / width).clamp(0.0, 1.0)
                        };
                        for value in p {
                            *value *= coverage;
                        }
                    } else if let Some(settings) = n.difference_matte {
                        // The host image evaluator is an independent reference for Metal.
                        let unpremultiply = |v: f32, a: f32| if a > 0.0 { v / a } else { v };
                        let distance = (0..3)
                            .map(|c| (unpremultiply(p[c], p[3]) - unpremultiply(q[c], q[3])).abs())
                            .fold((p[3] - q[3]).abs(), f32::max);
                        let excess = distance - settings.tolerance / 100.0;
                        let coverage = if settings.softness == 0.0 {
                            if excess > 0.0 {
                                1.0
                            } else {
                                0.0
                            }
                        } else {
                            (100.0 * excess / settings.softness).clamp(0.0, 1.0)
                        };
                        match settings.view {
                            DifferenceMatteView::Final => p.iter_mut().for_each(|v| *v *= coverage),
                            DifferenceMatteView::Source => (),
                            DifferenceMatteView::Matte => {
                                let grey = p[3] * coverage;
                                p[..3].fill(grey);
                            }
                        }
                    } else {
                        let factor = if n.mode.starts_with("luma") {
                            q[0] * 0.2126 + q[1] * 0.7152 + q[2] * 0.0722
                        } else {
                            q[3]
                        };
                        let factor = if n.mode.ends_with("inverted") {
                            1. - factor
                        } else {
                            factor
                        };
                        for v in p {
                            *v *= factor;
                        }
                    }
                }
            }
        }
        _ => (),
    }
    render::check_cancelled(cancelled)?;
    match &mut value {
        NodeValue::Image(image) => crate::precision::image(doc, image),
        NodeValue::LayerContribution(contribution) => {
            crate::precision::image(doc, &mut contribution.image)
        }
    }
    let value = std::sync::Arc::new(value);
    cache.insert(id.into(), value.clone());
    Ok(value)
}

#[cfg(test)]
mod turbulence_domain_cse_tests {
    use super::turbulence_domain_cse_words;
    use crate::gpu_effects::TurbulenceDomain;

    #[test]
    fn cse_domain_words_include_mapping_and_normalize_signed_zero() {
        let identity = TurbulenceDomain {
            local_from_target: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            local_extent: [12.0, 8.0],
        };
        let signed_zero = TurbulenceDomain {
            local_from_target: [1.0, -0.0, 0.0, 1.0, -0.0, 0.0],
            local_extent: [12.0, 8.0],
        };
        let translated = TurbulenceDomain {
            local_from_target: [1.0, 0.0, 0.0, 1.0, 1.0, 0.0],
            local_extent: [12.0, 8.0],
        };
        let same_mapping_different_extent = TurbulenceDomain {
            local_from_target: identity.local_from_target,
            local_extent: [12.0, 9.0],
        };
        assert_eq!(
            turbulence_domain_cse_words(&identity),
            turbulence_domain_cse_words(&signed_zero),
        );
        assert_ne!(
            turbulence_domain_cse_words(&identity),
            turbulence_domain_cse_words(&translated),
        );
        assert_ne!(
            turbulence_domain_cse_words(&identity),
            turbulence_domain_cse_words(&same_mapping_different_extent),
        );
    }
}
