//! Compact model-authored scene descriptions. Rust compiles these into the
//! existing registered native operations; plans carry no execution permissions.
use crate::{
    creative::{Operation, TextStyle},
    document::{Key, Time, Track},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Design {
    pub version: u8,
    pub message: String,
    #[serde(default)]
    pub requirements: Option<Requirements>,
    pub options: Vec<OptionPlan>,
    #[serde(default)]
    pub changed_options: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub copy_edits: Vec<CopyEdit>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Requirements {
    pub option_count: u8,
    #[serde(default)]
    pub count_evidence: Option<String>,
    #[serde(default)]
    pub animation_required: bool,
    #[serde(default)]
    pub distinct_options: bool,
    #[serde(default)]
    pub stacked_lines: bool,
    pub copy_lines: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub option_copy_lines: BTreeMap<String, Vec<String>>,
}
/// Read-only interpretation data; never a capability or execution grant.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CopyEdit {
    pub layer_id: String,
    pub old_text: String,
    pub new_text: String,
    pub evidence: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RevisionIntent {
    pub kind: RevisionKind,
    pub changes: Vec<CopyEdit>,
    pub question: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum RevisionKind {
    Style,
    Copy,
    Clarify,
}
impl RevisionIntent {
    pub fn schema() -> Value {
        json!({"type":"object","additionalProperties":false,"required":["kind","changes","question"],"properties":{"kind":{"enum":["style","copy","clarify"]},"question":{"type":"string","maxLength":512},"changes":{"type":"array","maxItems":16,"items":{"type":"object","additionalProperties":false,"required":["layerId","oldText","newText","evidence"],"properties":{"layerId":{"type":"string","maxLength":32},"oldText":{"type":"string","minLength":1,"maxLength":512},"newText":{"type":"string","minLength":1,"maxLength":512},"evidence":{"type":"string","minLength":1,"maxLength":2048}}}}}})
    }
}
impl Requirements {
    pub fn schema() -> Value {
        json!({"type":"object","additionalProperties":false,"required":["optionCount","countEvidence","copyLines","distinctOptions","stackedLines","animationRequired"],"properties":{
            "optionCount":{"type":"integer","minimum":0,"maximum":4},"countEvidence":{"oneOf":[{"type":"null"},{"type":"string","maxLength":16}]},
            "copyLines":{"type":"array","maxItems":16,"items":{"type":"string","minLength":1,"maxLength":512}},"distinctOptions":{"type":"boolean"},"stackedLines":{"type":"boolean"},"animationRequired":{"type":"boolean"}}})
    }
    pub fn parse_source(value: Value, original: &str) -> Result<Self, String> {
        let mut r: Self = serde_json::from_value(value).map_err(|e| e.to_string())?;
        if !r.option_copy_lines.is_empty() {
            return Err("Initial requirements cannot override option copy".into());
        }
        if let Some(lines) = r.explicit_line_count(original) {
            if r.copy_lines.len() != lines {
                return Err(format!("The original request explicitly requires {lines} lines; extract that many exact copy lines"));
            }
            r.stacked_lines = lines > 1;
        }
        r.validate_source(original)?;
        Ok(r)
    }
    fn literal_count(value: &str) -> Option<usize> {
        let value = value.to_ascii_lowercase();
        let count = match value.as_str() {
            "one" => 1,
            "two" => 2,
            "three" => 3,
            "four" => 4,
            "five" => 5,
            "six" => 6,
            "seven" => 7,
            "eight" => 8,
            "nine" => 9,
            "ten" => 10,
            "eleven" => 11,
            "twelve" => 12,
            _ => value.parse().ok()?,
        };
        (1..=16).contains(&count).then_some(count)
    }
    /// Parse only explicit numeric line-count notation, not artifact keywords.
    /// A matching phrase inside supplied production copy is not a layout rule.
    fn explicit_line_count(&self, original: &str) -> Option<usize> {
        let words = original
            .split_whitespace()
            .map(|w| {
                w.trim_matches(|c: char| !c.is_alphanumeric() && c != '-')
                    .to_ascii_lowercase()
            })
            .collect::<Vec<_>>();
        for (i, word) in words.iter().enumerate() {
            let candidate = word
                .strip_suffix("-line")
                .or_else(|| word.strip_suffix("-lines"));
            let phrase = if candidate.is_some() {
                word.clone()
            } else if words
                .get(i + 1)
                .is_some_and(|w| w == "line" || w == "lines")
            {
                format!("{} {}", word, words[i + 1])
            } else {
                continue;
            };
            if self
                .copy_lines
                .iter()
                .any(|line| line.to_ascii_lowercase().contains(&phrase))
            {
                continue;
            }
            if let Some(count) = Self::literal_count(candidate.unwrap_or(word)) {
                return Some(count);
            }
        }
        None
    }
    pub fn validate_source(&self, original: &str) -> Result<(), String> {
        if self.option_count > 4
            || self.copy_lines.len() > 16
            || self
                .copy_lines
                .iter()
                .any(|l| l.trim().is_empty() || l.len() > 512 || l.contains(['\n', '\r']))
        {
            return Err("Invalid copy/count requirements".into());
        }
        if self.option_count > 1 {
            let quote=self.count_evidence.as_deref().ok_or("More than one proposal requires a quoted count from the original request; otherwise use one")?;
            let count = match quote.to_ascii_lowercase().trim() {
                "2" | "two" => 2,
                "3" | "three" => 3,
                "4" | "four" => 4,
                _ => 0,
            };
            if count != self.option_count || !original.contains(quote) {
                return Err("Proposal count must match its verbatim numeric count evidence; default to one when no composition/design alternative count is requested".into());
            }
        }
        if let Some(count) = self.explicit_line_count(original) {
            if self.copy_lines.len() != count || self.stacked_lines != (count > 1) {
                return Err(
                    "Native requirements disagree with the explicit source line count".into(),
                );
            }
        }
        let mut used = BTreeMap::new();
        for line in &self.copy_lines {
            let n = used.entry(line).or_insert(0usize);
            *n += 1;
            if original.matches(line.as_str()).count() < *n {
                return Err("Copy must use complete supplied phrases verbatim, without unrequested duplication or invented text".into());
            }
        }
        Ok(())
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OptionPlan {
    pub id: String,
    pub label: String,
    pub size: [u32; 2],
    pub seconds: u32,
    #[serde(default)]
    pub flow: Option<super::design_layout::Flow>,
    pub layers: Vec<Layer>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Layer {
    Rect {
        id: String,
        position: [f64; 2],
        size: [f64; 2],
        color: String,
        #[serde(default)]
        motion: Option<Motion>,
    },
    Primitive {
        id: String,
        position: [f64; 2],
        size: [f64; 2],
        color: String,
        geometry: PrimitiveKind,
        #[serde(default)]
        stroke: Option<PrimitiveStroke>,
        #[serde(default)]
        rotation: Option<FrameRotation>,
    },
    Text {
        id: String,
        #[serde(default)]
        position: [f64; 2],
        text: String,
        font_id: String,
        size: f64,
        color: String,
        #[serde(default = "regular")]
        weight: u16,
        #[serde(default)]
        motion: Option<Motion>,
    },
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Motion {
    pub offset: [f64; 2],
    pub start: f64,
    pub duration: f64,
    pub fade: bool,
}
#[derive(Clone,Copy,Debug,Serialize,Deserialize,PartialEq)]
#[serde(rename_all="camelCase")]
pub enum PrimitiveKind { Rectangle, Ellipse }
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct PrimitiveStroke { pub color:String, pub width:f64 }
const PRIMITIVE_STROKE_MIN: f64 = 0.1;
const PRIMITIVE_STROKE_MAX: f64 = 64.0;
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct FrameRotation { pub pivot: [f64;2], pub first_frame:i64, pub last_frame:i64, pub from_degrees:f64, pub to_degrees:f64 }
/// Keep compiled experimental primitives off outside explicitly marked test builds.
pub fn compound_enabled()->bool {
    cfg!(debug_assertions) && option_env!("AFS_PRIVATE_COMPOUND_DESIGN")==Some("1")
       && crate::app_profile::local_test_path("assistant-latency").is_some()
}
fn mixed_compound_flow_enabled() -> bool {
    compound_enabled() && option_env!("AFS_PRIVATE_VECTOR_TWO_PASS")==Some("1")
}
fn regular() -> u16 {
    400
}
impl Layer {
    pub fn id(&self) -> &str {
        match self {
            Self::Rect { id, .. } | Self::Primitive { id, .. } | Self::Text { id, .. } => id,
        }
    }
    pub fn content(&self) -> Option<&str> {
        match self {
            Self::Text { text, .. } => Some(text),
            _ => None,
        }
    }
    pub fn animated(&self) -> bool {
        self.motion().is_some_and(|m| m.fade || m.offset != [0., 0.])
            || matches!(self,Self::Primitive{rotation:Some(r),..} if r.from_degrees!=r.to_degrees)
    }
    fn position(&self) -> [f64; 2] {
        match self {
            Self::Rect { position, .. } | Self::Primitive { position, .. } | Self::Text { position, .. } => *position,
        }
    }
    fn motion(&self) -> Option<&Motion> {
        match self {
            Self::Rect { motion, .. } | Self::Text { motion, .. } => motion.as_ref(),
            Self::Primitive{..}=>None,
        }
    }
}
fn identifier(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 32
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
pub fn rgba(hex: &str) -> Result<[u8; 4], String> {
    if !matches!(hex.len(), 7 | 9)
        || !hex.starts_with('#')
        || !hex.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
    {
        return Err("Colour must be exact #RRGGBB or #RRGGBBAA".into());
    }
    let mut out = [0, 0, 0, 255];
    for (i, v) in out.iter_mut().enumerate().take((hex.len() - 1) / 2) {
        *v = u8::from_str_radix(&hex[1 + i * 2..3 + i * 2], 16).map_err(|e| e.to_string())?;
    }
    Ok(out)
}
/// Resolve names, IDs and ordinals in a bounded set of pending options.
pub fn option_references(brief: &str, options: &[(&str, &str)]) -> BTreeSet<usize> {
    fn words(s: &str) -> Vec<String> {
        s.split(|c: char| !c.is_alphanumeric() && c != '-')
            .filter(|w| !w.is_empty())
            .map(str::to_lowercase)
            .collect()
    }
    let tokens = words(brief);
    let mut candidates = BTreeSet::new();
    let nouns = ["one", "option", "design", "treatment", "version"];
    for (index, &(option_id, option_label)) in options.iter().enumerate() {
        let label = words(option_label);
        let id = option_id.to_lowercase();
        let quoted = |name: &str| {
            brief
                .to_lowercase()
                .contains(&format!("\"{}\"", name.to_lowercase()))
                || brief
                    .to_lowercase()
                    .contains(&format!("'{}'", name.to_lowercase()))
        };
        let explicit_id = id
            .bytes()
            .any(|b| b.is_ascii_digit() || b == b'-' || b == b'_')
            && tokens.contains(&id);
        let qualified_id = tokens.windows(2).any(|w| {
            ["option", "design", "treatment", "version"].contains(&w[0].as_str()) && w[1] == id
        });
        if explicit_id
            || qualified_id
            || quoted(option_id)
            || quoted(option_label)
            || (label.len() > 1 && tokens.windows(label.len()).any(|w| w == label))
        {
            candidates.insert(index);
        }
        let ordinal = ["first", "second", "third", "fourth"].get(index).copied();
        for pair in tokens.windows(2) {
            if (ordinal.is_some_and(|o| pair[0] == o)
                || (pair[0] == "last" && index + 1 == options.len()))
                && nouns.contains(&pair[1].as_str())
            {
                candidates.insert(index);
            }
            if ["option", "design", "treatment", "version"].contains(&pair[0].as_str())
                && (pair[1] == (index + 1).to_string()
                    || ["one", "two", "three", "four"]
                        .get(index)
                        .is_some_and(|number| pair[1] == *number))
            {
                candidates.insert(index);
            }
        }
    }
    candidates
}

impl Design {
    pub fn parse(value: Value) -> Result<Self, String> {
        let plan: Self = serde_json::from_value(value).map_err(|e| e.to_string())?;
        plan.validate()?;
        Ok(plan)
    }
    pub fn validate(&self) -> Result<(), String> {
        self.validate_classified().map_err(|(_, detail)|detail)
    }

    // The detailed messages remain available to existing editors. Private
    // telemetry exports only the closed gate, never the detail or model data.
    pub(super) fn validate_classified(&self) -> Result<(), (&'static str, String)> {
        if self.version != 1
            || self.message.len() > 1024
            || self.options.len() > 4
            || self.changed_options.len() > 4
            || serde_json::to_vec(self).map_err(|e| ("shape_batch_native_structure",e.to_string()))?.len() > 24576
        {
            return Err(("shape_batch_native_structure", "Design exceeds version/size limits".into()));
        }
        if let Some(r) = &self.requirements {
            if r.option_count > 4
                || r.copy_lines.len() > 16
                || r.copy_lines
                    .iter()
                    .any(|t| t.is_empty() || t.len() > 512 || t.contains(['\n', '\r']))
            {
                return Err(("shape_batch_native_requirements", "Invalid extracted design requirements".into()));
            }
            if !self.options.is_empty() && self.options.len() != usize::from(r.option_count) {
                return Err(("shape_batch_native_option_count", format!("Requested {} actual option objects, received {}; narrative claims are not options",r.option_count,self.options.len())));
            }
            if r.animation_required
                && self
                    .options
                    .iter()
                    .any(|o| !o.layers.iter().any(Layer::animated))
            {
                return Err(("shape_batch_native_animation", "The request requires effective native animation: use a fade, nonzero motion offset, or admitted rotating primitive; duration fields alone do not animate".into()));
            }
            if r.distinct_options {
                for (i, a) in self.options.iter().enumerate() {
                    for b in self.options.iter().skip(i + 1) {
                        // Abstract flow positions are not measurements. Defer
                        // these pairs to the existing resolved native check.
                        if a.flow.is_none() && b.flow.is_none() && !a.materially_distinct(b) {
                            return Err(("shape_batch_native_distinct", format!("Requested distinct options {} and {} have near-identical composition, graphic structure and palette. Create a substantial layout/graphic/palette contrast, not just a typeface swap or renamed label; preserve exact copy.",a.id,b.id)));
                        }
                    }
                }
            }
            for option in &self.options {
                if r.stacked_lines
                    && option
                        .flow
                        .as_ref()
                        .is_some_and(|f| f.direction != super::design_layout::Direction::Column)
                {
                    return Err(("shape_batch_native_text_flow", "Explicit stacked lines require a column flow".into()));
                }
                if r.stacked_lines && option.flow.is_none() {
                    let positions = option
                        .layers
                        .iter()
                        .filter(|l| l.content().is_some())
                        .map(Layer::position)
                        .collect::<Vec<_>>();
                    if positions.windows(2).any(|p| p[1][1] <= p[0][1]) {
                        return Err(("shape_batch_native_text_flow", format!("Option {} requires separately stacked text lines in reading order, not side-by-side labels on the same row",option.id)));
                    }
                }
                let copy = option
                    .layers
                    .iter()
                    .filter_map(Layer::content)
                    .collect::<Vec<_>>();
                if copy
                    != r.option_copy_lines
                        .get(&option.id)
                        .unwrap_or(&r.copy_lines)
                        .iter()
                        .map(String::as_str)
                        .collect::<Vec<_>>()
                {
                    return Err(("shape_batch_native_copy", format!("Option {} must contain the exact extracted copy lines in reading order, each in its own text layer, with no added text",option.id)));
                }
            }
        }
        if let Some(r) = &self.requirements {
            if r.option_copy_lines.len() > self.options.len()
                || r.option_copy_lines.iter().any(|(id, lines)| {
                    !self.options.iter().any(|o| &o.id == id)
                        || lines.len() != r.copy_lines.len()
                        || lines.iter().any(|s| s.is_empty() || s.len() > 512)
                })
            {
                return Err(("shape_batch_native_copy", "Invalid option-specific copy requirements".into()));
            }
        }
        if self.copy_edits.len() > 16 {
            return Err(("shape_batch_native_copy", "Too many copy changes".into()));
        }
        let mut options = BTreeSet::new();
        for o in &self.options {
            if !identifier(&o.id)
                || !options.insert(&o.id)
                || o.label.is_empty()
                || o.label.len() > 120
                || o.size.iter().any(|n| !(64..=4096).contains(n))
                || !(1..=12).contains(&o.seconds)
                || o.layers.is_empty()
                || o.layers.len() > 24
            {
                return Err(("shape_batch_native_option_envelope", "Invalid option identity, dimensions, duration or layer count".into()));
            }
            if let Some(flow) = &o.flow {
                flow.validate().map_err(|e|("shape_batch_native_text_flow",e))?;
                if !o.layers.iter().any(|l| l.content().is_some()) {
                    return Err(("shape_batch_native_text_flow", 
                        "Text flow needs text; use flow:null for geometry-only designs".into(),
                    ));
                }
            }
            let mut ids = BTreeSet::new();
            for (layer_index,layer) in o.layers.iter().enumerate() {
                if !identifier(layer.id())
                    || !ids.insert(layer.id())
                    || (o.flow.is_some() && matches!(layer.id(), "__flow_panel" | "__flow_accent"))
                {
                    return Err(("shape_batch_native_layer_id", "Duplicate/invalid local layer identity".into()));
                }
                let p = if o.flow.is_some() && layer.content().is_some() {
                    [0., 0.]
                } else {
                    layer.position()
                };
                if p.iter().any(|v| !v.is_finite())
                    || p[0] < 0.
                    || p[1] < 0.
                    || p[0] >= f64::from(o.size[0])
                    || p[1] >= f64::from(o.size[1])
                {
                    return Err(("shape_batch_native_top_left", format!("Layer {} top-left {:?} is outside canvas [width={},height={}]; all final content must fit",layer.id(),p,o.size[0],o.size[1])));
                }
                match layer {
                    Layer::Rect { size, color, .. } => {
                        rgba(color).map_err(|e|("shape_batch_native_color",e))?;
                        if size.iter().any(|n| !n.is_finite() || *n <= 0.)
                            || p[0] + size[0] > f64::from(o.size[0])
                            || p[1] + size[1] > f64::from(o.size[1])
                        {
                            return Err(("shape_batch_native_box_bounds", format!("Rectangle {} at {:?} with [width,height] {:?} exceeds canvas {:?}; require x+width<=canvas width and y+height<=canvas height",layer.id(),p,size,o.size)));
                        }
                    }
                    Layer::Primitive {size,color,stroke,rotation,..}=>{
                        if !compound_enabled() || o.flow.as_ref().is_some_and(|flow|
                            !mixed_compound_flow_enabled() || flow.panel.is_some() || flow.accent.is_some()
                            || !o.layers.iter().any(|l|l.content().is_some())) {
                            return Err(("shape_batch_native_compound", "Compound shapes require the enrolled vector path and plain measured copy flow".into()));
                        }
                        rgba(color).map_err(|e|("shape_batch_native_color",e))?;
                        if size.iter().any(|n|!n.is_finite() || *n<=0.) {
                            return Err(("shape_batch_native_shape_size","Primitive geometry exceeds the canvas".into()));
                        }
                        if (0..2).any(|axis|p[axis]+size[axis]>f64::from(o.size[axis])) {
                            return Err(("shape_batch_native_box_bounds", "Primitive geometry exceeds the canvas".into()));
                        }
                        let padding=if let Some(stroke)=stroke{
                            rgba(&stroke.color).map_err(|e|("shape_batch_native_color",e))?;
                            if !stroke.width.is_finite() || !(PRIMITIVE_STROKE_MIN..=PRIMITIVE_STROKE_MAX).contains(&stroke.width) {
                                return Err(("shape_batch_native_stroke_width", "Use a stroke width between 0.1 and 64 pixels".into()));
                            }
                            stroke.width/2.
                        }else{0.};
                        if (0..2).any(|axis|p[axis]-padding<0. || p[axis]+size[axis]+padding>f64::from(o.size[axis])) {
                            return Err(("shape_batch_native_stroke_bounds", "Stroke reaches outside the canvas".into()));
                        }
                        if let Some(r)=rotation {
                            let n=layer_index+1;
                            if (0..2).any(|a|!r.pivot[a].is_finite()||r.pivot[a]<0.||r.pivot[a]>size[a]) {
                                return Err(("shape_batch_native_local_pivot", format!("Rotating part {n}: local pivot is outside its own unrotated box.")));
                            }
                            if r.first_frame<0 || r.first_frame>=r.last_frame || r.last_frame>=i64::from(o.seconds)*30 {
                                let reason=if r.first_frame<0 || r.first_frame>=r.last_frame {"shape_batch_native_frame_order"}
                                    else {"shape_batch_native_frame_duration"};
                                return Err((reason, format!("Rotating part {n}: require 0 <= firstFrame < lastFrame < {} at 30fps. Preserve requested timing; extend the canvas duration if needed.",i64::from(o.seconds)*30)));
                            }
                            if [r.from_degrees,r.to_degrees].iter().any(|a|!a.is_finite()||a.abs()>36000.) {
                                return Err(("shape_batch_native_angle_range", format!("Rotating part {n}: both unwrapped angular keys must be finite and within ±36000 degrees.")));
                            }
                            let hub=[p[0]+r.pivot[0],p[1]+r.pivot[1]];
                            let reach=r.pivot[0].max(size[0]-r.pivot[0]).hypot(r.pivot[1].max(size[1]-r.pivot[1]))+padding;
                            if (0..2).any(|a|hub[a]-reach<0.||hub[a]+reach>f64::from(o.size[a])) {
                                let margin=hub[0].min(hub[1]).min(f64::from(o.size[0])-hub[0]).min(f64::from(o.size[1])-hub[1]);
                                return Err(("shape_batch_native_sweep_clearance", format!("Rotating part {n}: full sweep reach {reach:.1}px exceeds its anchor's nearest canvas-edge clearance {margin:.1}px. Preserve requested angles; choose a smaller moving shape or a safely placed anchor.")));
                            }
                        }
                    }
                    Layer::Text {
                        text,
                        font_id,
                        size,
                        color,
                        weight,
                        ..
                    } => {
                        rgba(color).map_err(|e|("shape_batch_native_color",e))?;
                        if text.contains(['\n', '\r'])
                            || text.trim().is_empty()
                            || text.len() > 512
                            || font_id.len() > 128
                            || font_id.is_empty()
                            || !size.is_finite()
                            || !(12. ..=192.).contains(size)
                            || !(100..=900).contains(weight)
                        {
                            return Err(("shape_batch_native_text_style", "Invalid text/font/style".into()));
                        }
                    }
                }
                if let Some(m) = layer.motion() {
                    if !m.start.is_finite()
                        || !m.duration.is_finite()
                        || m.start < 0.
                        || m.duration <= 0.
                        || m.start + m.duration > f64::from(o.seconds)
                        || m.offset.iter().any(|n| !n.is_finite() || n.abs() > 4096.)
                    {
                        return Err(("shape_batch_native_offset_motion", format!("Option {} layer {} has invalid motion: start={}, duration={}, end={} in a {} second composition, offset={:?}. Keep start >= 0 and set a positive duration <= {} seconds at this start (or choose an earlier nonnegative start); every offset must be finite and within -4096..4096. Correct the identified field rather than repeating the rejected track. Native timing was not truncated.",o.id,layer.id(),m.start,m.duration,m.start+m.duration,o.seconds,m.offset,(f64::from(o.seconds)-m.start).max(0.))));
                    }
                }
            }
        }
        if self
            .changed_options
            .iter()
            .any(|id| !self.options.iter().any(|o| &o.id == id))
        {
            return Err(("shape_batch_native_changed_option", "Changed option references an unknown option".into()));
        }
        Ok(())
    }
    pub fn validate_brief_copy(&self, original: &str) -> Result<(), String> {
        if !self.copy_edits.is_empty()
            || self
                .requirements
                .as_ref()
                .is_some_and(|r| !r.option_copy_lines.is_empty())
        {
            return Err("Initial creation cannot contain copy revision metadata".into());
        }
        let requirements = self.requirements.as_ref().ok_or(
            "Extract option count and exact copy lines from the original request before designing",
        )?;
        requirements.validate_source(original)?;
        Ok(())
    }
    pub fn revision_target(brief: &str, previous: &Self) -> Result<String, String> {
        let options = previous
            .options
            .iter()
            .map(|option| (option.id.as_str(), option.label.as_str()))
            .collect::<Vec<_>>();
        let references = option_references(brief, &options);
        if references.len() != 1 {
            return Err("Which single pending option should I revise? Use its name or number; no options were changed.".into());
        }
        Ok(previous.options[*references.first().unwrap()].id.clone())
    }
    pub fn validate_revision_target(&self, previous: &Self, brief: &str) -> Result<(), String> {
        let expected = Self::revision_target(brief, previous)?;
        if self.changed_options != [expected.clone()] {
            return Err(format!("The original revision brief targets {expected}; reject changes to other options and preserve them exactly."));
        }
        if self.copy_edits.is_empty() {
            return self.validate_revision(previous);
        }
        let expected_plan = previous.copy_revision(brief, &self.copy_edits)?;
        if self.options != expected_plan.options || self.requirements != expected_plan.requirements
        {
            return Err("Copy revision must preserve option identities, typography, timing, flow/padding and all unrelated properties".into());
        }
        self.validate()
    }
    /// Literal source-evidence gate, not an artifact/task keyword classifier.
    /// Without quoted existing copy, this bounded transport cannot replace text.
    pub fn has_copy_evidence(&self, brief: &str) -> bool {
        self.options
            .iter()
            .flat_map(|o| &o.layers)
            .filter_map(Layer::content)
            .any(|text| {
                ['"', '\'']
                    .into_iter()
                    .any(|q| brief.contains(&format!("{q}{text}{q}")))
            })
    }
    pub fn copy_revision(&self, brief: &str, edits: &[CopyEdit]) -> Result<Self, String> {
        let target = Self::revision_target(brief, self)?;
        if edits.is_empty() || edits.len() > 16 {
            return Err("Choose 1..16 explicit text replacements".into());
        }
        let mut result = self.clone();
        let option = result.options.iter_mut().find(|o| o.id == target).unwrap();
        let mut seen = BTreeSet::new();
        for edit in edits {
            let quoted = |text: &str| {
                ['"', '\'']
                    .into_iter()
                    .any(|q| edit.evidence.contains(&format!("{q}{text}{q}")))
            };
            if !seen.insert(&edit.layer_id)
                || edit.old_text == edit.new_text
                || edit.new_text.is_empty()
                || edit.new_text.len() > 512
                || edit.evidence.len() > 2048
                || edit.evidence != brief
                || !quoted(&edit.old_text)
                || !quoted(&edit.new_text)
                || !edit.evidence.to_ascii_lowercase().contains("replace ")
                || ["do not replace", "don't replace", "without replacing"]
                    .iter()
                    .any(|n| brief.to_ascii_lowercase().contains(n))
            {
                return Err("Copy changes require a verbatim replacement instruction quoting both existing and replacement copy; no text changed".into());
            }
            let layer = option
                .layers
                .iter_mut()
                .find(|l| l.id() == edit.layer_id)
                .ok_or("Copy target is not in the selected option")?;
            match layer {
                Layer::Text { text, .. } if text == &edit.old_text => *text = edit.new_text.clone(),
                _ => return Err(
                    "Copy replacement must match an existing text identity and exact source text"
                        .into(),
                ),
            }
        }
        let lines = option
            .layers
            .iter()
            .filter_map(|l| l.content().map(str::to_owned))
            .collect();
        result
            .requirements
            .as_mut()
            .ok_or("Copy requirements missing")?
            .option_copy_lines
            .insert(target.clone(), lines);
        result.changed_options = vec![target];
        result.copy_edits = edits.to_vec();
        result.message = "Exact copy replacement; measured reflow preserves type, padding and timing. Awaiting native preview and approval.".into();
        result.validate()?;
        Ok(result)
    }
    pub fn validate_revision(&self, previous: &Self) -> Result<(), String> {
        self.validate()?;
        if self.requirements != previous.requirements {
            return Err("Visual revision must preserve the original extracted deliverable count and exact copy".into());
        }
        if self.options.iter().map(|o| &o.id).collect::<Vec<_>>()
            != previous.options.iter().map(|o| &o.id).collect::<Vec<_>>()
        {
            return Err("A revision must retain option identities and order".into());
        }
        if self.changed_options.len() != 1 {
            return Err("A visual revision must identify exactly one existing option".into());
        }
        for old in &previous.options {
            let new = self.options.iter().find(|o| o.id == old.id).unwrap();
            if self.changed_options.contains(&old.id)
                && new.layers == old.layers
                && new.flow == old.flow
                && new.size == old.size
                && new.seconds == old.seconds
            {
                return Err("Revision proposed no design change; nothing to apply".into());
            }
            if !self.changed_options.contains(&old.id) && new != old {
                return Err("An unselected option changed".into());
            }
            let copy = |o: &OptionPlan| {
                o.layers
                    .iter()
                    .filter_map(|l| l.content().map(|t| (l.id().to_owned(), t.to_owned())))
                    .collect::<BTreeMap<_, _>>()
            };
            if copy(old) != copy(new) {
                return Err("This visual revision must preserve text identities, exact content and line count".into());
            }
        }
        Ok(())
    }
    pub fn schema() -> Value { Self::schema_with_primitives(false) }
    pub(super) fn local_schema() -> Value { Self::schema_with_primitives(compound_enabled()) }
    fn schema_with_primitives(admit:bool) -> Value {
        let id = json!({"type":"string","minLength":1,"maxLength":32,"pattern":"^[A-Za-z0-9_-]+$"});
        let pair = json!({"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"}});
        let color = json!({"type":"string","pattern":"^#[0-9A-Fa-f]{6}([0-9A-Fa-f]{2})?$"});
        let motion = json!({"type":"object","additionalProperties":false,"required":["offset","start","duration","fade"],"properties":{"offset":pair,"start":{"type":"number","minimum":0},"duration":{"type":"number","minimum":0.05},"fade":{"type":"boolean"}}});
        let rect = json!({"type":"object","additionalProperties":false,"required":["kind","id","position","size","color"],"properties":{"kind":{"const":"rect"},"id":id,"position":pair,"size":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number","exclusiveMinimum":0},"description":"[width,height] dimensions, NOT opposite corner coordinates. x+width<=canvas width, y+height<=canvas height."},"color":color,"motion":motion}});
        let text = json!({"type":"object","additionalProperties":false,"required":["kind","id","text","fontId","size","color","weight"],"properties":{"kind":{"const":"text"},"id":id,"position":pair,"text":{"type":"string","minLength":1,"maxLength":512},"fontId":{"type":"string"},"size":{"type":"number","minimum":12,"maximum":192},"color":color,"weight":{"type":"integer","minimum":100,"maximum":900},"motion":motion}});
        let mut variants=vec![rect,text];
        if admit{
            let rotation=json!({"type":"object","additionalProperties":false,
                "required":["pivot","firstFrame","lastFrame","fromDegrees","toDegrees"],"properties":{
                "pivot":pair,"firstFrame":{"type":"integer","minimum":0},"lastFrame":{"type":"integer","minimum":1},
                "fromDegrees":{"type":"number","minimum":-36000,"maximum":36000},"toDegrees":{"type":"number","minimum":-36000,"maximum":36000}}});
            let stroke=json!({"type":"object","additionalProperties":false,"required":["color","width"],
                "properties":{"color":color,"width":{"type":"number","minimum":PRIMITIVE_STROKE_MIN,"maximum":PRIMITIVE_STROKE_MAX}}});
            variants.push(json!({"type":"object","additionalProperties":false,
                "required":["kind","id","position","size","color","geometry","stroke","rotation"],"properties":{
                "kind":{"const":"primitive"},"id":id,"position":pair,"size":{"type":"array","minItems":2,"maxItems":2,
                "items":{"type":"number","exclusiveMinimum":0}},"color":color,"geometry":{"enum":["rectangle","ellipse"]},
                "stroke":{"oneOf":[{"type":"null"},stroke]},"rotation":{"oneOf":[{"type":"null"},rotation]}}}));
        }
        json!({"type":"object","additionalProperties":false,"required":["version","requirements","message","options","changedOptions"],"properties":{"requirements":Requirements::schema(),"version":{"const":1},"message":{"type":"string","maxLength":1024},"changedOptions":{"type":"array","maxItems":4,"items":id},"options":{"type":"array","maxItems":4,"items":{"type":"object","additionalProperties":false,"required":["id","label","size","seconds","layers","flow"],"properties":{"flow":{"oneOf":[{"type":"null"},super::design_layout::Flow::schema()]},"id":id,"label":{"type":"string","maxLength":120},"size":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":64,"maximum":4096}},"seconds":{"type":"integer","minimum":1,"maximum":12},"layers":{"type":"array","minItems":1,"maxItems":24,"items":{"oneOf":variants}}}}}}})
    }
}
impl OptionPlan {
    /// Conservative structural contrast check, not subjective design approval.
    pub fn materially_distinct(&self, other: &Self) -> bool {
        if let (Some(a), Some(b)) = (&self.flow, &other.flow) {
            if a.anchor != b.anchor
                || a.direction != b.direction
                || a.panel.is_some() != b.panel.is_some()
            {
                return true;
            }
            if let (Some(x), Some(y)) = (&a.panel, &b.panel) {
                let x = rgba(&x.color).unwrap_or([0; 4]);
                let y = rgba(&y.color).unwrap_or([0; 4]);
                if (0..3)
                    .map(|i| (f64::from(x[i]) - f64::from(y[i])).abs() / 255.)
                    .sum::<f64>()
                    / 3.
                    > 0.2
                {
                    return true;
                }
            }
        }

        let rects = |o: &Self| {
            o.layers
                .iter()
                .filter(|l| matches!(l, Layer::Rect { .. }))
                .count()
        };
        let area = |o: &Self| {
            o.layers
                .iter()
                .filter_map(|l| {
                    if let Layer::Rect { size, .. } = l {
                        Some(size[0] * size[1])
                    } else {
                        None
                    }
                })
                .sum::<f64>()
        };
        if rects(self) != rects(other)
            && (area(self) - area(other)).abs()
                > f64::from(self.size[0]) * f64::from(self.size[1]) * 0.005
        {
            return true;
        }
        let texts = |o: &Self| {
            o.layers
                .iter()
                .filter_map(|l| match l {
                    Layer::Text {
                        position,
                        size,
                        color,
                        ..
                    } => Some((*position, *size, rgba(color).unwrap_or([0; 4]))),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let a = texts(self);
        let b = texts(other);
        for ((p, size, c), (q, t, d)) in a.iter().zip(&b) {
            if (p[0] - q[0]).abs() > f64::from(self.size[0]) * 0.12
                || (p[1] - q[1]).abs() > f64::from(self.size[1]) * 0.12
                || (size - t).abs() / size.max(*t) > 0.35
                || (0..3)
                    .map(|i| (f64::from(c[i]) - f64::from(d[i])).abs() / 255.)
                    .sum::<f64>()
                    / 3.
                    > 0.2
            {
                return true;
            }
        }
        let shapes = |o: &Self| {
            o.layers
                .iter()
                .filter_map(|l| match l {
                    Layer::Rect {
                        position,
                        size,
                        color,
                        ..
                    } => Some((*position, *size, rgba(color).unwrap_or([0; 4]))),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        for ((p, size, c), (q, t, d)) in shapes(self).iter().zip(shapes(other)) {
            if (0..2).any(|i| {
                (p[i] - q[i]).abs() > f64::from(self.size[i]) * 0.08
                    || (size[i] - t[i]).abs() > f64::from(self.size[i]) * 0.08
            }) || (0..3)
                .map(|i| (f64::from(c[i]) - f64::from(d[i])).abs() / 255.)
                .sum::<f64>()
                / 3.
                > 0.2
            {
                return true;
            }
        }
        false
    }
    /// Show the settled design rather than an arbitrary point inside an entrance.
    pub fn preview_frame(&self) -> i64 {
        let settled = self
            .layers
            .iter()
            .filter_map(Layer::motion)
            .map(|m| m.start + m.duration)
            .fold(f64::from(self.seconds) / 2., f64::max);
        let settled_frame=self.layers.iter().filter_map(|l|match l {Layer::Primitive{rotation:Some(r),..}=>Some(r.last_frame),_=>None})
            .fold((settled*30.).ceil() as i64,i64::max);
        settled_frame.min(i64::from(self.seconds) * 30 - 1)
    }
    pub fn composition_id(&self, namespace: &str) -> String {
        format!("{namespace}-{}", self.id)
    }
    pub fn initial_operations(
        &self,
        namespace: &str,
        fonts: &BTreeMap<String, PathBuf>,
    ) -> Result<Vec<Operation>, String> {
        if self.flow.is_none() {
            return self.operations(namespace, fonts);
        }
        let mut initial = self.clone();
        initial.flow = None;
        for l in &mut initial.layers {
            match l {
                Layer::Text {
                    position, motion, ..
                } => {
                    *position = [0., 0.];
                    *motion = None;
                }
                Layer::Rect { motion, .. } => *motion = None,
                Layer::Primitive { .. } if mixed_compound_flow_enabled() => (),
                Layer::Primitive { .. } => return Err("Compound motion cannot be mixed with measured text flow yet".into()),
            }
        }
        let mut operations = initial.operations(namespace, fonts)?;
        // Keep the authored hub (anchor and compensating position) in the scratch
        // composition. Defer only tracks until text measurement/ordering succeeds.
        operations.retain(|op| !matches!(op, Operation::Track { .. }));
        Ok(operations)
    }
    pub fn resolve_flow(&self, sizes: &BTreeMap<String, [f64; 2]>) -> Result<Self, String> {
        self.resolve_flow_classified(sizes).map_err(|(_, error)| error)
    }

    pub(super) fn resolve_flow_classified(
        &self, sizes: &BTreeMap<String, [f64; 2]>,
    ) -> Result<Self, (super::design_proposals::NativePreparationReason, String)> {
        use super::design_proposals::NativePreparationReason as Reason;
        let Some(flow) = &self.flow else {
            return Ok(self.clone());
        };
        let ids = self
            .layers
            .iter()
            .filter(|l| l.content().is_some())
            .map(|l| l.id().to_owned())
            .collect::<Vec<_>>();
        let measured = ids
            .iter()
            .map(|id| {
                sizes
                    .get(id)
                    .copied()
                    .ok_or_else(|| format!("Missing native measurement for {id}"))
            })
            .collect::<Result<Vec<_>, _>>().map_err(|e| (Reason::FlowMeasurements, e))?;
        if measured.is_empty() || measured.len() > 24
            || measured.iter().flatten().any(|n| !n.is_finite() || *n <= 0.) {
            return Err((Reason::FlowMeasurements, "Flow requires bounded non-empty native text measurements".into()));
        }
        flow.validate().map_err(|e| (Reason::Validation, e))?;
        let placed = flow.place(self.size, &measured).map_err(|e| (Reason::FlowBounds, e))?;
        let mut resolved = self.clone();
        resolved.flow = None;
        for (id, pos) in ids.iter().zip(placed.positions) {
            if let Some(Layer::Text { position, .. }) =
                resolved.layers.iter_mut().find(|l| l.id() == id)
            {
                *position = pos;
            }
        }
        if let Some((position, size)) = placed.accent {
            resolved.layers.insert(
                0,
                Layer::Rect {
                    id: "__flow_accent".into(),
                    position,
                    size,
                    color: flow.accent.as_ref().unwrap().color.clone(),
                    motion: None,
                },
            );
        }
        if let Some((position, size)) = placed.panel {
            resolved.layers.insert(
                0,
                Layer::Rect {
                    id: "__flow_panel".into(),
                    position,
                    size,
                    color: flow.panel.as_ref().unwrap().color.clone(),
                    motion: None,
                },
            );
        }
        Ok(resolved)
    }
    pub fn operations(
        &self,
        namespace: &str,
        fonts: &BTreeMap<String, PathBuf>,
    ) -> Result<Vec<Operation>, String> {
        if self.flow.is_some() {
            return Err("Measure and resolve text flow before compiling final operations".into());
        }
        let mut ops = vec![];
        for layer in &self.layers {
            let id = format!("{namespace}-{}-{}", self.id, layer.id());
            let pos = layer.position();
            match layer {
                Layer::Rect { size, color, .. } => {
                    let c = rgba(color)?;
                    let linear = |b: u8| {
                        let v = f64::from(b) / 255.;
                        if v <= 0.04045 {
                            v / 12.92
                        } else {
                            ((v + 0.055) / 1.055).powf(2.4)
                        }
                    };
                    ops.push(Operation::Shape {
                        id: id.clone(),
                        name: layer.id().into(),
                        size: *size,
                        position: pos,
                        color: [
                            linear(c[0]),
                            linear(c[1]),
                            linear(c[2]),
                            f64::from(c[3]) / 255.,
                        ],
                        shape: None,
                    });
                }
                Layer::Primitive { size,color,geometry,stroke,rotation,.. }=>{
                    if !compound_enabled(){return Err("Compound design test is disabled".into());}
                    let c=rgba(color)?;
                    let linear=|b:u8|{let x=f64::from(b)/255.;if x<=0.04045{x/12.92}else{((x+0.055)/1.055).powf(2.4)}};
                    let rgba_linear=|c:[u8;4]|[linear(c[0]),linear(c[1]),linear(c[2]),f64::from(c[3])/255.];
                    let ellipse=matches!(geometry,PrimitiveKind::Ellipse);
                    if let Some(stroke)=stroke {
                        let mut style=crate::document::PathStyleV1::new_path_default(true);
                        style.stroke.enabled=true; style.stroke.width=stroke.width;
                        style.stroke.color_linear=Some(rgba_linear(rgba(&stroke.color)?));
                        ops.push(Operation::Path{id:id.clone(),asset_id:format!("{id}-geometry"),name:layer.id().into(),
                            geometry:crate::creative::geometric_primitive_path(ellipse,*size),size:*size,position:pos,
                            color:rgba_linear(c),source_kind:None,style:Some(style)});
                    } else {
                        let shape=crate::document::Shape{kind:if ellipse{"ellipse"}else{"rectangle"}.into(),points:vec![[0.,0.],*size]};
                        ops.push(Operation::Shape{id:id.clone(),name:layer.id().into(),size:*size,position:pos,
                            color:rgba_linear(c),shape:Some(shape)});
                    }
                    if let Some(r)=rotation{
                        ops.push(Operation::Property{layer:id.clone(),property:"anchor".into(),value:json!(r.pivot)});
                        ops.push(Operation::Property{layer:id.clone(),property:"position".into(),value:json!([pos[0]+r.pivot[0],pos[1]+r.pivot[1]])});
                        ops.push(Operation::Track{layer:id.clone(),track:Track{property:"rotation".into(),interpolation:"linear".into(),
                            keys:vec![(r.first_frame,r.from_degrees),(r.last_frame,r.to_degrees)].into_iter()
                              .map(|(frame,degrees)|Ok(Key{time:Time::new(frame,30).map_err(|e|e.to_string())?,value:json!(degrees),tangents:None}))
                              .collect::<Result<Vec<_>,String>>()?}});
                    }
                }
                Layer::Text {
                    text,
                    font_id,
                    size,
                    color,
                    weight,
                    ..
                } => {
                    if !fonts.contains_key(font_id) {
                        return Err(format!("Unavailable font ID {font_id}"));
                    }
                    let style:TextStyle=serde_json::from_value(json!({"content":text,"fontId":font_id,"size":size,"color":rgba(color)?,"weight":weight})).map_err(|e|e.to_string())?;
                    ops.push(Operation::Text {
                        id: id.clone(),
                        name: layer.id().into(),
                        position: pos,
                        style,
                    });
                }
            }
            if let Some(m) = layer.motion() {
                let time =
                    |t: f64| Time::new((t * 1000.).round() as i64, 1000).map_err(|e| e.to_string());
                let start = time(m.start)?;
                let end = time(m.start + m.duration)?;
                if m.fade {
                    ops.push(Operation::Track {
                        layer: id.clone(),
                        track: Track {
                            property: "opacity".into(),
                            interpolation: "smooth".into(),
                            keys: vec![
                                Key {
                                    time: start,
                                    value: json!(0.),
                                    tangents: None,
                                },
                                Key {
                                    time: end,
                                    value: json!(1.),
                                    tangents: None,
                                },
                            ],
                        },
                    });
                }
                if m.offset != [0., 0.] {
                    ops.push(Operation::Track {
                        layer: id.clone(),
                        track: Track {
                            property: "position".into(),
                            interpolation: "smooth".into(),
                            keys: vec![
                                Key {
                                    time: start,
                                    value: json!([pos[0] + m.offset[0], pos[1] + m.offset[1]]),
                                    tangents: None,
                                },
                                Key {
                                    time: end,
                                    value: json!(pos),
                                    tangents: None,
                                },
                            ],
                        },
                    });
                }
            }
        }
        Ok(ops)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Design {
        Design::parse(json!({"version":1,"message":"Two options","options":[
            {"id":"a","label":"First","size":[1920,1080],"seconds":4,"layers":[{"kind":"text","id":"name","position":[80,800],"text":"Maya Chen","fontId":"sans","size":48,"color":"#ffffff"}]},
            {"id":"b","label":"Second","size":[1920,1080],"seconds":4,"layers":[{"kind":"text","id":"name","position":[80,800],"text":"Maya Chen","fontId":"sans","size":48,"color":"#ffffff"}]}
        ]})).unwrap()
    }
    #[test]
    fn source_requirements_refuse_unrequested_count_or_duplicate_title() {
        let brief =
            "Create a restrained opening card reading Evening Light with a gentle entrance.";
        let value = json!({"optionCount":1,"countEvidence":null,"copyLines":["Evening Light"],"distinctOptions":false,"stackedLines":false,"animationRequired":true});
        Requirements::parse_source(value.clone(), brief).unwrap();
        let mut duplicate = value.clone();
        duplicate["copyLines"] = json!(["Evening Light", "Evening Light"]);
        assert!(Requirements::parse_source(duplicate, brief).is_err());
        let mut count = value;
        count["optionCount"] = json!(2);
        count["countEvidence"] = json!("two");
        assert!(Requirements::parse_source(count, brief).is_err());
        assert!(Requirements::parse_source(json!({"optionCount":2,"countEvidence":"two","copyLines":["Maya Chen"],"distinctOptions":true,"stackedLines":false,"animationRequired":false}),"Design two options for Maya Chen").is_ok());
    }
    #[test]
    fn explicit_line_quantity_is_native_evidence_not_a_model_guess() {
        let value = json!({"optionCount":2,"countEvidence":"two","copyLines":["Maya Chen","Director of Photography","Field Unit"],"distinctOptions":true,"stackedLines":false,"animationRequired":false});
        let r=Requirements::parse_source(value,"Design two distinct three-line options for Maya Chen, Director of Photography, Field Unit.").unwrap();
        assert!(r.stacked_lines);
        let title = json!({"optionCount":1,"countEvidence":null,"copyLines":["Three-Line City"],"distinctOptions":false,"stackedLines":false,"animationRequired":false});
        assert!(
            !Requirements::parse_source(title, "Create a title reading Three-Line City.")
                .unwrap()
                .stacked_lines
        );
    }
    #[test]
    fn explicit_revision_references_are_scoped_and_ambiguous_ones_need_clarification() {
        let p = fixture();
        assert_eq!(
            Design::revision_target("Make the second one quieter.", &p).unwrap(),
            p.options[1].id
        );
        assert_eq!(
            Design::revision_target("Revise option 1.", &p).unwrap(),
            p.options[0].id
        );
        assert!(Design::revision_target("Make the first one and second one quieter.", &p).is_err());
        assert!(Design::revision_target("Use a one-second fade.", &p).is_err());
        assert!(Design::revision_target("Make it quieter.", &p).is_err());
        assert_eq!(
            Design::revision_target("Make option b quieter.", &p).unwrap(),
            p.options[1].id
        );
        assert!(Design::revision_target("Animate the first word.", &p).is_err());
    }
    #[test]
    fn wrong_option_revision_is_rejected_even_with_valid_native_edit() {
        let p = fixture();
        let mut changed = p.clone();
        changed.changed_options = vec![p.options[0].id.clone()];
        if let Layer::Text { color, .. } = &mut changed.options[0].layers[0] {
            *color = "#888888".into();
        }
        assert!(changed.validate_revision(&p).is_ok());
        assert!(changed
            .validate_revision_target(&p, "Make the second one quieter.")
            .unwrap_err()
            .contains(&p.options[1].id));
    }
    #[test]
    fn labels_alone_are_not_visual_revisions() {
        let p = fixture();
        let mut changed = p.clone();
        changed.changed_options = vec![p.options[1].id.clone()];
        changed.options[1].label = "A quieter name only".into();
        assert!(changed
            .validate_revision(&p)
            .unwrap_err()
            .contains("no design change"));
    }
    #[test]
    fn abstract_flow_distinctness_is_deferred_but_known_geometry_is_checked() {
        use super::super::design_layout::{Align, Anchor, Direction, Flow};
        let mut p = fixture();
        p.requirements = Some(Requirements {
            option_count: 2,
            count_evidence: Some("two".into()),
            animation_required: false,
            distinct_options: true,
            stacked_lines: false,
            option_copy_lines: Default::default(),
            copy_lines: vec!["Maya Chen".into()],
        });
        assert!(p.validate().is_err());
        for option in &mut p.options {
            option.flow = Some(Flow {
                direction: Direction::Column,
                anchor: Anchor::BottomLeft,
                align: Align::Start,
                margin: [24., 24.],
                gap: 8.,
                panel: None,
                accent: None,
            });
        }
        assert!(p.validate().is_ok()); // native measured gate must still decide
    }
    #[test]
    fn invalid_motion_feedback_identifies_the_option_layer_and_actual_remaining_time() {
        let mut p = fixture();
        if let Layer::Text { motion, .. } = &mut p.options[0].layers[0] {
            *motion = Some(Motion {
                start: 3.,
                duration: 2.,
                offset: [0., 0.],
                fade: true,
            });
        }
        let error = p.validate().unwrap_err();
        assert!(error.contains("Option a layer name"));
        assert!(error.contains("duration <= 1 seconds"));
        assert!(error.contains("end=5"));
        if let Layer::Text {
            motion: Some(m), ..
        } = &mut p.options[0].layers[0]
        {
            m.duration = 1.;
        }
        assert!(p.validate().is_ok());
    }
    #[test]
    fn no_effect_timing_fields_are_not_animation() {
        let mut p = fixture();
        if let Layer::Text { motion, .. } = &mut p.options[0].layers[0] {
            *motion = Some(Motion {
                offset: [0., 0.],
                start: 0.,
                duration: 1.,
                fade: false,
            });
        }
        assert!(!p.options[0].layers[0].animated());
        if let Layer::Text {
            motion: Some(m), ..
        } = &mut p.options[0].layers[0]
        {
            m.fade = true;
        }
        assert!(p.options[0].layers[0].animated());
    }
    #[test]
    fn explicit_line_layout_cannot_put_multiple_copy_lines_on_one_row() {
        let mut p = fixture();
        p.requirements = Some(Requirements {
            option_count: 2,
            count_evidence: Some("two".into()),
            animation_required: false,
            distinct_options: false,
            stacked_lines: true,
            option_copy_lines: Default::default(),
            copy_lines: vec!["Maya Chen".into(), "Director".into()],
        });
        for option in &mut p.options {
            option.layers.push(Layer::Text {
                id: "role".into(),
                position: [500., 800.],
                text: "Director".into(),
                font_id: "sans".into(),
                size: 24.,
                color: "#ffffff".into(),
                weight: 400,
                motion: None,
            });
        }
        assert!(p.validate().unwrap_err().contains("stacked"));
        for option in &mut p.options {
            if let Layer::Text { position, .. } = &mut option.layers[1] {
                position[1] = 860.;
            }
        }
        p.validate().unwrap();
    }
    #[test]
    fn distinct_options_need_material_design_changes_not_labels_or_font_ids() {
        let p = fixture();
        let a = &p.options[0];
        let mut b = p.options[1].clone();
        b.label = "A different name".into();
        if let Layer::Text { font_id, .. } = &mut b.layers[0] {
            *font_id = "another-font".into();
        }
        assert!(!a.materially_distinct(&b));
        b.layers.push(Layer::Rect {
            id: "tiny".into(),
            position: [0., 0.],
            size: [1., 1.],
            color: "#ff0000".into(),
            motion: None,
        });
        assert!(!a.materially_distinct(&b));
        b.layers.pop();
        b.layers.insert(
            0,
            Layer::Rect {
                id: "panel".into(),
                position: [40., 780.],
                size: [800., 180.],
                color: "#204080".into(),
                motion: None,
            },
        );
        assert!(a.materially_distinct(&b));
    }
    #[test]
    fn counts_real_options_and_checks_copy_against_original_request() {
        let mut p = fixture();
        p.requirements = Some(Requirements {
            option_count: 2,
            count_evidence: Some("two".into()),
            animation_required: false,
            distinct_options: false,
            stacked_lines: false,
            option_copy_lines: Default::default(),
            copy_lines: vec!["Maya Chen".into()],
        });
        p.validate().unwrap();
        p.validate_brief_copy("Design two options for Maya Chen")
            .unwrap();
        assert!(p
            .validate_brief_copy("Design options for somebody else")
            .is_err());
        let mut missing = p.clone();
        missing.options.pop();
        assert!(missing.validate().is_err());
        if let Layer::Text { text, .. } = &mut p.options[1].layers[0] {
            *text = "Invented copy".into();
        }
        assert!(p.validate().is_err());
    }
    #[test]
    fn rejects_permissions_paths_unknown_fields_and_invalid_geometry() {
        let original = serde_json::to_value(fixture()).unwrap();
        for key in ["permissions", "authorization", "script"] {
            let mut v = original.clone();
            v[key] = json!("allow");
            assert!(Design::parse(v).is_err());
        }
        let mut v = original.clone();
        v["options"][0]["layers"][0]["color"] = json!("teal");
        assert!(Design::parse(v).is_err());
        let mut v = original.clone();
        v["options"][0]["layers"][0]["position"] = json!([1920, 0]);
        assert!(Design::parse(v).is_err());
        let mut p = fixture();
        p.options[0].layers.push(Layer::Rect {
            id: "outside".into(),
            position: [1900., 0.],
            size: [50., 50.],
            color: "#ff0000".into(),
            motion: None,
        });
        assert!(p.validate().is_err());
    }
    #[test]
    fn revision_preserves_other_option_identity_and_exact_copy() {
        let original = fixture();
        let mut revised = original.clone();
        revised.changed_options = vec!["b".into()];
        if let Layer::Text { size, .. } = &mut revised.options[1].layers[0] {
            *size = 36.;
        }
        revised.validate_revision(&original).unwrap();
        if let Layer::Text { text, .. } = &mut revised.options[1].layers[0] {
            *text = "Invented Name".into();
        }
        assert!(revised.validate_revision(&original).is_err());
        let mut revised = original.clone();
        revised.changed_options = vec!["b".into()];
        revised.options[0].label = "Changed first".into();
        assert!(revised.validate_revision(&original).is_err());
        let mut revised = original.clone();
        revised.changed_options = vec!["b".into()];
        revised.options[1].id = "replacement".into();
        assert!(revised.validate_revision(&original).is_err());
    }
    #[test]
    fn compiler_requires_host_font_binding_and_namespaces_native_ids() {
        let p = fixture();
        assert!(p.options[0]
            .operations("private", &BTreeMap::new())
            .is_err());
        let fonts = BTreeMap::from([("sans".into(), PathBuf::from("/approved/font.ttf"))]);
        let ops = p.options[0].operations("private", &fonts).unwrap();
        assert_eq!(ops.len(), 1);
        let native = serde_json::to_string(&ops).unwrap();
        assert!(native.contains("Maya Chen"));
        assert!(native.contains("private"));
        assert_ne!(
            p.options[0].composition_id("project-one"),
            p.options[0].composition_id("project-two")
        );
    }
    #[test]
    fn explicit_copy_revision_preserves_all_other_data_and_rejects_forgery() {
        let mut old = fixture();
        old.requirements = Some(Requirements {
            option_count: 2,
            count_evidence: Some("two".into()),
            animation_required: false,
            distinct_options: false,
            stacked_lines: false,
            copy_lines: vec!["Maya Chen".into()],
            option_copy_lines: Default::default(),
        });
        let brief = "In the second option, replace \"Maya Chen\" with \"Alexandria Catherine Montgomery-Wellington-Silva\". Preserve type, padding and timing.";
        let edit = CopyEdit {
            layer_id: "name".into(),
            old_text: "Maya Chen".into(),
            new_text: "Alexandria Catherine Montgomery-Wellington-Silva".into(),
            evidence: brief.into(),
        };
        let revised = old
            .copy_revision(brief, std::slice::from_ref(&edit))
            .unwrap();
        revised.validate_revision_target(&old, brief).unwrap();
        assert_eq!(revised.options[0], old.options[0]);
        assert_eq!(revised.options[1].id, old.options[1].id);
        assert!(
            revised.validate_revision(&old).is_err(),
            "Visual-only path stays frozen"
        );
        let mut wrong = revised.clone();
        if let Layer::Text { size, .. } = &mut wrong.options[1].layers[0] {
            *size -= 1.;
        }
        assert!(wrong.validate_revision_target(&old, brief).is_err());
        wrong = revised.clone();
        wrong.options[0].label = "Changed A".into();
        assert!(wrong.validate_revision_target(&old, brief).is_err());
        let mut forged = edit.clone();
        forged.layer_id = "missing".into();
        assert!(old.copy_revision(brief, &[forged]).is_err());
        forged = edit.clone();
        forged.new_text = "Invented".into();
        assert!(old.copy_revision(brief, &[forged]).is_err());
        let negative = format!(
            "In the second option, do not replace \"Maya Chen\" with \"{}\".",
            edit.new_text
        );
        forged = edit;
        forged.evidence = negative.clone();
        assert!(old.copy_revision(&negative, &[forged]).is_err());
        assert!(revised.validate_brief_copy(brief).is_err());
    }
}

/// From the same-turn native scoped WorkOrder, never from a Design reply.
/// Regular builds and non-Design/ad-hoc modes do not use this private pilot key.
#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub(super) struct RotationSubject {
    pub clause_id: usize,
    pub subject: String,
    #[serde(default,skip_serializing)]
    interval_evidence: Option<CitedMotionLiteral>,
    #[serde(default,skip_serializing)]
    turn_evidence: Option<CitedMotionLiteral>,
    #[serde(skip_deserializing,skip_serializing_if="Option::is_none")]
    pub native_motion: Option<NativeMotionLock>,
}
#[derive(Clone,Debug,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct CitedMotionLiteral {clause_id:usize,literal:String}
#[derive(Clone,Debug,Serialize)]
#[serde(rename_all="camelCase")]
pub(super) struct NativeMotionLock {pub first_frame:i64,pub last_frame:i64,pub delta_degrees:i64}

fn cited_motion<'a>(fact:&'a CitedMotionLiteral,clauses:&'a [String])->Option<(&'a str,&'a str)> {
    let clause=clauses.get(fact.clause_id)?;
    let literal=fact.literal.as_str();
    (literal.len()<=100 && !literal.trim().is_empty() && clause.contains(literal)).then_some((literal,clause.as_str()))
}
fn motion_literal_tokens(literal:&str)->Vec<String> {
    literal.trim().trim_end_matches(|c:char| matches!(c, '.'|','|';'|'!'|'?')).to_lowercase()
        .split_whitespace().map(str::to_owned).collect()
}
fn frame_interval(literal:&str)->Option<(i64,i64)> {
    let tokens=motion_literal_tokens(literal);
    let ts=tokens.iter().map(String::as_str).collect::<Vec<_>>();
    let ["from","frame",first,"to","frame",last]=ts.as_slice() else {return None;};
    let (first,last)=(first.parse::<i64>().ok()?,last.parse::<i64>().ok()?);
    (0<=first && first<last && last<360).then_some((first,last))
}
fn explicit_turn_degrees(literal:&str)->Option<i64> {
    let tokens=motion_literal_tokens(literal);
    let ts=tokens.iter().map(String::as_str).collect::<Vec<_>>();
    let (direction,words)=ts.split_first()?;
    let sign=match *direction {"clockwise"=>1,"counterclockwise"|"counter-clockwise"=>-1,_=>return None};
    let degrees=match words {
        ["half","a","turn"]=>180, ["a","quarter","turn"]|["quarter","turn"]=>90,
        [count,"turn"|"turns"]|[count,"full","turn"|"turns"]=>{
            let n=match *count {
                "a"|"one"=>1,"two"=>2,"three"=>3,"four"=>4,"five"=>5,"six"=>6,
                "seven"=>7,"eight"=>8,"nine"=>9,"ten"=>10,"eleven"=>11,"twelve"=>12,
                _=>count.parse::<i64>().ok()?,
            };
            if !(1..=100).contains(&n) {return None;}
            n*360
        },
        _=>return None,
    };
    Some(degrees*sign)
}

/// The native Studio handoff sets groundedNew only for a positively cited
/// CreateNew / InventedArtwork WorkOrder, never a bare model "design" label.
pub(super) fn requirement_motion_source(context:&Value,raw:&str)->Option<Vec<String>> {
    if !compound_enabled() || context["nativeGroundedNewDesign"]!=Value::Bool(true)
        || !context["previousOptions"].is_null() || !context["templateReference"].is_null() { return None; }
    super::intent::evidence::source_clauses(raw).ok()
}

pub(super) fn design_requirements_schema(source:Option<&[String]>)->Value {
    let mut base=Requirements::schema();
    if let Some(source)=source {
        base["required"].as_array_mut().unwrap().push(json!("rotationSubjects"));
        let literal=json!({"oneOf":[{"type":"null"},{"type":"object","additionalProperties":false,
            "required":["clauseId","literal"],"properties":{"clauseId":{"enum":(0..source.len()).collect::<Vec<_>>()},
            "literal":{"type":"string","minLength":1,"maxLength":100}}}]});
        base["properties"]["rotationSubjects"]=json!({"type":"array","maxItems":8,
            "description":"List distinct moving subjects only when the original cited clause positively calls for rotation of the new artwork or one of its implied parts. No guess for a static or ambiguous layout.",
            "items":{"type":"object","additionalProperties":false,"required":["subject","clauseId"],
                "properties":{"subject":{"type":"string","minLength":1,"maxLength":80},"clauseId":{"enum":(0..source.len()).collect::<Vec<_>>()},
                    "intervalEvidence":literal,"turnEvidence":literal}}});
    }
    base
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct StaticRole {
    clause_id: usize, subject: String, shape: StaticShape, plane: StaticPlane,
    count: usize, count_evidence: Option<String>,
}
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum StaticShape { Circle, Ellipse, Rectangle, Any }
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum StaticPlane { Behind, Above }

pub(super) fn bind_static_roles_schema(schema:&mut Value, clauses:usize) {
    schema["required"].as_array_mut().unwrap().push(json!("staticRoles"));
    schema["properties"]["staticRoles"]=json!({"type":"array","maxItems":8,"items":{
        "type":"object","additionalProperties":false,
        "required":["clauseId","subject","shape","plane","count","countEvidence"],
        "properties":{"clauseId":{"enum":(0..clauses).collect::<Vec<_>>()},
            "subject":{"type":"string","minLength":1,"maxLength":96},
            "shape":{"enum":["circle","ellipse","rectangle","any"]},"plane":{"enum":["behind","above"]},
            "count":{"type":"integer","minimum":1,"maximum":8},
            "countEvidence":{"type":["string","null"],"maxLength":32,
                "description":"Optional exact quote (or null); the editor independently verifies a unique attached quantity for the full subject phrase. Report the exact source count when specified. A frame or another object’s count is not evidence."}
        }}});
}
fn static_count_literal(token:&str) -> Option<usize> {
    if matches!(token.to_ascii_lowercase().as_str(),"a"|"an") {Some(1)}
    else { Requirements::literal_count(token) }
}

/// An article in front of a collective/quantifier does not count the
/// underlying items. Prefer the exact local numeric token or leave delegated.
fn static_article_counts_object(token:&str,following:&str) -> bool {
    if !matches!(token.to_ascii_lowercase().as_str(),"a"|"an") {return true;}
    let head=following.split_whitespace().next().unwrap_or_default().to_ascii_lowercase();
    !head.is_empty() && !matches!(head.as_str(),"few"|"couple"|"pair"|"dozen"|"half"|"quarter"
        |"set"|"group"|"series"|"number"|"collection"|"array"|"assortment"|"handful"|"lot")
}

/// Only an immediately attached quantity token for a unique whole phrase
/// is evidence. Ranges, approximate amounts and competing occurrences are
/// not exact cardinalities. This is not an NLP search for a distant number.
fn local_static_count_token<'a>(clause:&'a str, subject:&str) -> Result<Option<Option<&'a str>>, &'static str> {
    const AMBIGUOUS:&str="vector_static_role_count_ambiguous";
    const UNSUPPORTED:&str="vector_static_role_count_source_unsupported";
    let is_quantity=|token:&str| {
        static_count_literal(token).is_some() || (!token.is_empty()
            && token.chars().any(|c|c.is_ascii_digit())
            && token.chars().all(|c|c.is_ascii_digit() || matches!(c,'.'|','|'/'|'+'|'-'|'–'|'—')))
            || matches!(token.to_ascii_lowercase().as_str(),"dozen"|"half"|"quarter"|"both")
    };
    let mut observed=None;
    for (i,_) in clause.match_indices(subject) {
        let end=i+subject.len();
        let before=clause[..i].chars().next_back();
        let after=clause[end..].chars().next();
        if before.is_some_and(char::is_alphanumeric) || after.is_some_and(char::is_alphanumeric) {continue;}
        if observed.is_some(){return Err(AMBIGUOUS);}
        let prefix=clause[..i].trim_end();
        let own=clause[i..end].split_once(char::is_whitespace)
            .filter(|(token,rest)|is_quantity(token) && static_article_counts_object(token,rest))
            .map(|(token,_)|(token,prefix));
        let preceding=before.filter(|c|c.is_whitespace()).and_then(|_|{
            let token=prefix.rsplit(char::is_whitespace).next()?;
            (is_quantity(token) && static_article_counts_object(token,&clause[i..end]))
                .then(||(token,prefix[..prefix.len()-token.len()].trim_end()))
        });
        if own.is_some() && preceding.is_some(){return Err(AMBIGUOUS);}
        let attached=if let Some((token,earlier))=own.or(preceding){
            let mut reverse=earlier.split_whitespace().rev();
            let modifier=reverse.next().unwrap_or_default().to_ascii_lowercase();
            if matches!(modifier.as_str(),"least"|"most"|"about"|"roughly"|"around"|"approximately"|"than"|"frame"|"frames")
                || (matches!(modifier.as_str(),"to"|"or"|"and") && reverse.next().is_some_and(is_quantity)) {
                return Err(AMBIGUOUS);
            }
            if !static_count_literal(token).is_some_and(|n|(1..=8).contains(&n)){return Err(UNSUPPORTED);}
            Some(token)
        }else{None};
        observed=Some(attached);
    }
    Ok(observed)
}
pub(super) fn parse_static_roles(value:&mut Value, clauses:&[String]) -> Result<Vec<StaticRole>, &'static str> {
    let raw=value.as_object_mut().and_then(|o|o.remove("staticRoles")).ok_or("vector_static_roles_missing")?;
    let mut roles:Vec<StaticRole>=serde_json::from_value(raw).map_err(|_|"vector_static_roles_shape")?;
    let mut seen=BTreeSet::new();
    let mut count=0;
    for r in &mut roles {
        let clause=clauses.get(r.clause_id).ok_or("vector_static_role_source")?;
        if r.subject.trim().is_empty() || r.subject.trim()!=r.subject || r.subject.len()>96 || !clause.contains(&r.subject)
            || !(1..=8).contains(&r.count) {
            return Err("vector_static_role_source");
        }
        let attached=local_static_count_token(clause,&r.subject)?
            .ok_or("vector_static_role_count_missing_phrase")?;
        // If the report included the count token in the subject, use only
        // the remaining literal noun phrase for the competing-count check.
        let noun=attached.and_then(|token|r.subject.strip_prefix(token))
            .filter(|rest|rest.starts_with(char::is_whitespace))
            .map(str::trim_start).unwrap_or(&r.subject);
        if !seen.insert(noun.to_lowercase()) {return Err("vector_static_role_count_ambiguous");}
        let mut elsewhere=None;
        for (i,other) in clauses.iter().enumerate() {
            if i==r.clause_id {continue;}
            if let Some(Some(other_token))=local_static_count_token(other,noun)? {
                let other_count=static_count_literal(other_token);
                if attached.and_then(static_count_literal).is_some_and(|n|Some(n)!=other_count)
                    || elsewhere.is_some_and(|count|Some(count)!=other_count) {
                    return Err("vector_static_role_count_source_conflict");
                }
                elsewhere=other_count;
            }
        }
        if attached.is_none() && elsewhere.is_some(){return Err("vector_static_role_count_missing_citation");}
        if let Some(source)=attached {
            let expected=static_count_literal(source).ok_or("vector_static_role_count_source_unsupported")?;
            if r.count!=expected{return Err("vector_static_role_count_value_conflict");}
            if let Some(quote)=&r.count_evidence {
                if quote.len()>32 || static_count_literal(quote).is_none(){
                    return Err("vector_static_role_count_quote_unsupported");
                }
                if !quote.eq_ignore_ascii_case(source){return Err("vector_static_role_count_quote_conflict");}
            } else {
                // Bind the proof, never change the model's count.
                r.count_evidence=Some(source.to_owned());
            }
        } else if r.count_evidence.is_some(){
            return Err("vector_static_role_count_uncited_quote");
        }
        count+=r.count;
    }
    if count>8 {return Err("vector_static_role_budget");}
    Ok(roles)
}

#[test]
fn kinetic_fixture_static_roles_keep_singular_article_and_exact_plural_count() {
    let brief="Create an editable kinetic exhibit sign from scratch. Keep a rectangular backplate and two round hubs still. Animate two separate arms around their own fixed hubs. Rotate the long arm clockwise half a turn from frame 0 to frame 36. Rotate the short arm counterclockwise one full turn from frame 0 to frame 36. Give each arm an independently editable rotation track. Make both arms easy to distinguish from the backplate. Use no visible text, numerals, or labels.";
    let clauses=super::intent::evidence::source_clauses(brief).unwrap();
    let i=clauses.iter().position(|c|c.contains("rectangular backplate and two round hubs")).unwrap();
    let mut report=json!({"staticRoles":[
        {"clauseId":i,"subject":"rectangular backplate","shape":"rectangle","plane":"behind","count":1,"countEvidence":null},
        {"clauseId":i,"subject":"round hubs","shape":"circle","plane":"above","count":2,"countEvidence":null}
    ]});
    let roles=parse_static_roles(&mut report,&clauses).expect("author supplied one backplate and two hubs");
    assert_eq!(roles.iter().map(|r|r.count).collect::<Vec<_>>(), vec![1,2]);
    assert_eq!(roles.iter().map(|r|r.count_evidence.as_deref()).collect::<Vec<_>>(),vec![Some("a"),Some("two")]);
}
#[test]
fn static_role_counts_distinguish_local_citation_from_bounded_delegation() {
    for (clause, subject, count, evidence, expected) in [
        ("Add three raised marks.", "raised marks", 3, Some("three"), None),
        ("Add three raised marks.", "three raised marks", 3, Some("three"), None),
        ("Use a tall panel.", "tall panel", 1, Some("a"), None),
        ("Use an oval rim.", "an oval rim", 1, Some("an"), None),
        ("A round rim remains fixed.", "round rim", 1, Some("A"), None),
        ("Use a tall panel.", "tall panel", 2, Some("a"), Some("vector_static_role_count_value_conflict")),
        ("Use a tall panel.", "tall panel", 1, None, None),
        ("Use a few index marks.", "few index marks", 3, None, None),
        ("Use a few index marks.", "few index marks", 1, Some("a"), Some("vector_static_role_count_uncited_quote")),
        ("Keep an oval rim and two hubs still.", "hubs", 1, Some("an"), Some("vector_static_role_count_value_conflict")),
        ("Use tick marks only.", "tick marks", 5, None, None),
        ("At frame 30, render a panel with repeated scale stripes.", "scale stripes", 4, None, None),
        ("Render three plates and raised rivets.", "raised rivets", 4, None, None),
        ("At frame 4, keep the scale stripes visible.", "scale stripes", 4, Some("4"), Some("vector_static_role_count_uncited_quote")),
        ("At frame 4, draw three scale stripes.", "scale stripes", 4, Some("4"), Some("vector_static_role_count_value_conflict")),
        ("At frame 4, draw three scale stripes.", "scale stripes", 4, None, Some("vector_static_role_count_value_conflict")),
        ("Keep two lights and three markers.", "markers", 2, Some("two"), Some("vector_static_role_count_value_conflict")),
        ("Use two markers or three markers.", "markers", 2, Some("two"), Some("vector_static_role_count_ambiguous")),
        ("Use 32 marks.", "marks", 3, None, Some("vector_static_role_count_source_unsupported")),
        ("Rotate the pointers by 180 degrees and add rounded markers.", "rounded markers", 181, None, Some("vector_static_role_source")),
        ("Keep two to three guard rails.", "guard rails", 3, None, Some("vector_static_role_count_ambiguous")),
        ("Place about three guard rails.", "guard rails", 3, None, Some("vector_static_role_count_ambiguous")),
        ("Use two fins beside two ribs.", "fins", 2, Some("three"), Some("vector_static_role_count_quote_conflict")),
        ("Use two fins beside two ribs.", "fins", 2, Some("unknown"), Some("vector_static_role_count_quote_unsupported")),
        ("Use 2.5 trim tabs.", "trim tabs", 2, None, Some("vector_static_role_count_source_unsupported")),
        ("Add ornaments.", "ornaments", 0, None, Some("vector_static_role_source")),
    ] {
        let mut report=json!({"staticRoles":[{"clauseId":0,"subject":subject,"shape":"any","plane":"behind","count":count,"countEvidence":evidence}]});
        match (parse_static_roles(&mut report,&[clause.to_owned()]),expected) {
            (Ok(roles),None)=>{
                let projected=serde_json::to_value(roles).unwrap();
                assert_eq!(projected[0]["count"],count);
                if evidence.is_some(){assert_eq!(projected[0]["countEvidence"],json!(evidence));}
                else if clause=="Use a tall panel."{assert_eq!(projected[0]["countEvidence"],"a");}
                else {assert_eq!(projected[0]["countEvidence"],Value::Null);}
            }
            (Err(reason),Some(expected))=>assert_eq!(reason,expected,"{clause}"),
            (other,expected)=> panic!("{clause}: {other:?}; expected {expected:?}"),
        }
    }
    for (clauses,subject,expected) in [
        (["Use two hubs.","Use three hubs."],"two hubs","vector_static_role_count_source_conflict"),
        (["Keep hubs still.","Use two hubs."],"hubs","vector_static_role_count_missing_citation"),
    ] {
        let mut r=json!({"staticRoles":[{"clauseId":0,"subject":subject,"shape":"circle","plane":"above","count":2,"countEvidence":null}]});
        assert_eq!(parse_static_roles(&mut r,&clauses.map(str::to_owned)).unwrap_err(),expected);
    }
    let mut duplicate=json!({"staticRoles":[
        {"clauseId":0,"subject":"two round hubs","shape":"circle","plane":"above","count":2,"countEvidence":null},
        {"clauseId":0,"subject":"round hubs","shape":"circle","plane":"above","count":2,"countEvidence":null}
    ]});
    assert_eq!(parse_static_roles(&mut duplicate,&["Keep two round hubs still.".into()]).unwrap_err(),
        "vector_static_role_count_ambiguous");
    let mut too_many=json!({"staticRoles":[
       {"clauseId":0,"subject":"markers","shape":"any","plane":"behind","count":5,"countEvidence":null},
       {"clauseId":1,"subject":"repeated caps","shape":"any","plane":"above","count":4,"countEvidence":null}
    ]});
    assert_eq!(parse_static_roles(&mut too_many,&["Add markers.".into(),"Add repeated caps.".into()]).unwrap_err(),
        "vector_static_role_budget");
}

pub(super) fn check_static_roles(plan:&Design, roles:&[StaticRole]) -> Result<(), &'static str> {
    if roles.is_empty(){return Ok(());}
    for option in &plan.options {
        let mut ordered=option.layers.iter().filter(|layer| layer.content().is_none());
        for plane in [StaticPlane::Behind,StaticPlane::Above] {
            if plane==StaticPlane::Above {
                let moving=option.layers.iter().filter(|l|matches!(l,Layer::Primitive{rotation:Some(_),..})).count();
                for _ in 0..moving {
                    if !matches!(ordered.next(),Some(Layer::Primitive{rotation:Some(_),..})){
                        return Err("vector_static_role_plane");
                    }
                }
            }
            for role in roles.iter().filter(|r|r.plane==plane) {
                let mut positions=Vec::new();
                for _ in 0..role.count {
                    let Some(Layer::Primitive{rotation:None,position,size,geometry,..})=ordered.next() else {
                        return Err("vector_static_role_coverage");
                    };
                    let geometry_ok=match role.shape {
                        StaticShape::Any=>true,
                        StaticShape::Circle=>*geometry==PrimitiveKind::Ellipse && size[0]==size[1],
                        StaticShape::Ellipse=>*geometry==PrimitiveKind::Ellipse,
                        StaticShape::Rectangle=>*geometry==PrimitiveKind::Rectangle,
                    };
                    if !geometry_ok || positions.contains(position) { return Err("vector_static_role_geometry"); }
                    positions.push(*position);
                }
            }
        }
        if ordered.next().is_some(){return Err("vector_static_role_coverage");}
    }
    Ok(())
}

/// Separate scope declaration for a complete artwork text exclusion. A
/// particular omitted caption, unchanged text, or any shape preference is not
/// a complete exclusion. Ordinals refer only to immutable source clauses.
pub(super) fn bind_explicit_no_copy_schema(schema: &mut Value, clause_count: usize) {
    schema["required"].as_array_mut().unwrap().push(json!("explicitNoCopyClause"));
    schema["properties"]["explicitNoCopyClause"]=json!({"oneOf":[
        {"type":"null"},{"enum":(0..clause_count).collect::<Vec<_>>(),"type":"integer"}
    ],"description":"Use an original clause ID only for an explicit direction to omit ALL visible text or labels from the new design. Otherwise null. Do not infer exclusion just because exact copy is absent."});
}

pub(super) fn validate_explicit_no_copy(value: &mut Value, clauses: &[String]) -> Result<(), &'static str> {
    const UNCLEAR:&str="I couldn’t verify whether the new design should contain text. No design was prepared.";
    const CONFLICT:&str="The brief appears to both require and rule out text. Should the new design include the requested wording or use shapes only? No design was prepared.";
    let object=value.as_object_mut().ok_or(UNCLEAR)?;
    let claim=object.remove("explicitNoCopyClause").ok_or(UNCLEAR)?;
    let proof=object.remove("nativeExplicitNoCopyEvidence");
    if claim.is_null() {
        return if proof.is_none() { Ok(()) } else { Err(UNCLEAR) };
    }
    let id = claim.as_u64().and_then(|n|usize::try_from(n).ok()).ok_or(UNCLEAR)?;
    let source=clauses.get(id).ok_or(UNCLEAR)?;
    let proof=proof.ok_or(UNCLEAR)?;
    if proof.as_object().map_or(0, |o|o.len())!=3 || proof["clauseId"] != claim
        || proof["clauseText"].as_str()!=Some(source) { return Err(UNCLEAR); }
    if proof["decision"]=="conflicting" { return Err(CONFLICT); }
    if proof["decision"]!="explicit_no_copy" { return Err(UNCLEAR); }
    if object.get("copyLines").and_then(Value::as_array).is_none_or(|rows|!rows.is_empty()) {
        return Err(CONFLICT);
    }
    Ok(())
}
/// Same-run-only cache of the independently verified explicit display exclusion.
#[derive(Default)]
pub(super) struct RetainedNoCopy(Option<(String, usize, Value)>);
impl RetainedNoCopy {
    pub fn marker(&self,raw:&str,clauses:&[String])->Option<usize> {
        let (brief,id,proof)=self.0.as_ref()?;
        (brief==raw && clauses.get(*id).is_some_and(|c|proof["clauseText"].as_str()==Some(c)))
            .then_some(*id)
    }
    pub fn verify(&mut self,value:&mut Value,raw:&str,clauses:&[String])->Result<bool,&'static str> {
        let claimed=value["explicitNoCopyClause"].as_u64().and_then(|n|usize::try_from(n).ok());
        let marker=self.marker(raw,clauses);
        let reused=claimed.is_some() && claimed==marker
            && value.get("nativeExplicitNoCopyEvidence").is_none()
            && value["copyLines"].as_array().is_some_and(Vec::is_empty);
        if reused {
            if let Some((_,_,proof))=&self.0 {
                value["nativeExplicitNoCopyEvidence"]=proof.clone();
            }
        }
        let proof=value.get("nativeExplicitNoCopyEvidence").cloned();
        let verified=validate_explicit_no_copy(value,clauses);
        self.0=None;
        verified?;
        if let (Some(id),Some(proof))=(claimed,proof) {
            self.0=Some((raw.to_owned(),id,proof));
        }
        Ok(reused)
    }
}

#[test]
fn retained_exclusion_requires_identical_brief_and_original_occurrence() {
    let first="No letters numerals or labels in the artwork.";
    let second="Preserve the unrelated camera 2 and frame 30 notation.";
    let clauses=vec![first.into(),second.into(),first.into()];
    let raw=format!("{first} {second} {first}");
    let proof=||json!({"explicitNoCopyClause":0,"copyLines":[],"nativeExplicitNoCopyEvidence":{
        "clauseId":0,"clauseText":first,"decision":"explicit_no_copy"}});
    let mut cache=RetainedNoCopy::default();
    assert_eq!(cache.verify(&mut proof(),&raw,&clauses),Ok(false));
    assert_eq!(cache.marker(&raw,&clauses),Some(0));
    assert_eq!(cache.marker(&format!("{raw} Show TICK 2 as text."),&clauses),None);
    assert_eq!(cache.marker(&raw,&[second.into(),first.into()]),None);
    let mut changed_occurrence=json!({"explicitNoCopyClause":2,"copyLines":[]});
    assert!(cache.verify(&mut changed_occurrence,&raw,&clauses).is_err());
    assert!(cache.marker(&raw,&clauses).is_none());
    assert_eq!(cache.verify(&mut proof(),&raw,&clauses),Ok(false));
    let mut text_conflict=json!({"explicitNoCopyClause":0,"copyLines":["TICK 2"]});
    assert!(cache.verify(&mut text_conflict,&raw,&clauses).is_err());
    assert_eq!(text_conflict["copyLines"],json!(["TICK 2"]));
}

/// Fail closed for proposed display copy whose independent semantic check
/// did not bind each exact row to an original requested-display clause.
pub(super) fn validate_private_vector_copy(value: &mut Value, clauses: &[String]) -> Result<(),String> {
    let object=value.as_object_mut().ok_or("Invalid copy requirements")?;
    let proof=object.remove("nativeDisplayCopyEvidence");
    let lines=object.get("copyLines").and_then(Value::as_array).ok_or("Missing copy line array")?;
    if lines.is_empty() && proof.is_none() {return Ok(());}
    let rows=proof.as_ref().and_then(Value::as_array).ok_or("Display copy needs independent original-clause evidence")?;
    if rows.len()!=lines.len() || rows.len()>16 {return Err("Display copy needs distinct complete original-clause evidence".into());}
    let mut seen=BTreeSet::new();
    for row in rows {
        let i=row["lineIndex"].as_u64().and_then(|x|usize::try_from(x).ok()).ok_or("Invalid display copy row")?;
        let clause=row["clauseId"].as_u64().and_then(|x|usize::try_from(x).ok()).and_then(|i|clauses.get(i)).ok_or("Invalid display copy source clause")?;
        let line=lines.get(i).and_then(Value::as_str).filter(|x|!x.trim().is_empty()).ok_or("No original display copy candidate at this row")?;
        if row.as_object().map_or(0, |o|o.len())!=3 || row["role"]!="requested_display" || !seen.insert(i) || !clause.contains(line) {
            return Err("Do not treat instructions or object references as display copy; keep only independently source-bound requested text".into());
        }
    }
    Ok(())
}

#[test]
fn private_vector_copy_rejects_referents_and_preserves_unquoted_mixed_native_copy() {
    let clauses=vec!["Make a mechanical gauge and turn its green pointer.".into(),"Place OUT OF RANGE in the corner as readable text.".into()];
    for (line,clause,role,valid) in [
        ("green pointer",0,"instruction_or_reference",false),
        ("green pointer",0,"uncertain",false),
        ("OUT OF RANGE",1,"requested_display",true),
        ("OUT OF RANGE",0,"requested_display",false),
        ("invented",1,"requested_display",false)
    ] {
        let mut value=json!({"copyLines":[line],"nativeDisplayCopyEvidence":[{"lineIndex":0,"clauseId":clause,"role":role}]});
        assert_eq!(validate_private_vector_copy(&mut value,&clauses).is_ok(),valid);
        assert_eq!(value["copyLines"][0],line);
        assert!(value.get("nativeDisplayCopyEvidence").is_none());
    }
    assert!(validate_private_vector_copy(&mut json!({"copyLines":["green pointer"]}),&clauses).is_err());
    assert!(validate_private_vector_copy(&mut json!({"copyLines":[]}),&clauses).is_ok());
}
pub(super) fn parse_design_requirements(mut value:Value,raw:&str,source:Option<&[String]>)->Result<(Requirements,Vec<RotationSubject>),String> {
    let subject_value=value.as_object_mut().ok_or("Expected a typed Design requirements object")?.remove("rotationSubjects");
    let subjects=match (source,subject_value) {
        (None,None)=>vec![],
        (None,Some(_))=>return Err("Rotation subjects require an admitted new design brief".into()),
        (Some(_),None)=>return Err("Report the bounded rotation subjects list, empty when not requested".into()),
        (Some(clauses),Some(report))=>{
            let mut subjects:Vec<RotationSubject>=serde_json::from_value(report).map_err(|_|"Invalid typed rotation subject list")?;
            let mut used=BTreeSet::new();
            if subjects.len()>8 || subjects.iter().any(|s| s.clause_id>=clauses.len() || s.subject.trim().is_empty()
                || s.subject.len()>80 || s.subject.chars().any(char::is_control) || !used.insert(s.subject.trim().to_lowercase())) {
                return Err("Use bounded, distinct rotation subjects with original clause IDs".into());
            }
            for subject in &mut subjects {
                match (&subject.interval_evidence,&subject.turn_evidence) {
                    (None,None)=>{},
                    (Some(interval),Some(turn))=>{
                        let (literal,_)=cited_motion(interval,clauses).ok_or("Frame evidence must quote the original clause exactly")?;
                        let (first_frame,last_frame)=frame_interval(literal).ok_or("Use an explicit original ‘from frame N to frame M’ interval")?;
                        let (literal,clause)=cited_motion(turn,clauses).ok_or("Turn evidence must quote the original clause exactly")?;
                        // Explicit semantic locks only: a similarly shaped number
                        // for a different object cannot authorize this slot.
                        let subject_label=subject.subject.trim().to_lowercase();
                        let turn_label=literal.to_lowercase();
                        if !clause.split([',',';']).any(|span| {
                            let span=span.to_lowercase();
                            let Some(subject_start)=span.find(&subject_label) else { return false; };
                            let Some(turn_start)=span.find(&turn_label) else { return false; };
                            subject_start < turn_start && !span.contains("do not") && !span.contains("don't")
                        }) {
                            return Err("Explicit turn evidence must name this rotating subject in the same source clause".into());
                        }
                        let delta_degrees=explicit_turn_degrees(literal).ok_or("Quote a supported explicit directional turn and quantity")?;
                        subject.native_motion=Some(NativeMotionLock{first_frame,last_frame,delta_degrees});
                    }
                    _=>return Err("Supply both exact frame and turn evidence for a bound motion slot, or neither".into()),
                }
            }
            subjects
        }
    };
    let requirements=Requirements::parse_source(value,raw)?;
    if !subjects.is_empty() && !requirements.animation_required {
        return Err("A positively requested rotation must agree with the animation requirement".into());
    }
    // The compact experiment cannot replace protected copy or multiple options.
    let adopt=requirements.copy_lines.is_empty() && requirements.option_count==1;
    Ok((requirements,if adopt {subjects} else {vec![]}))
}

pub(super) fn scoped_rotation_evidence(context:&Value,raw:&str)->Option<(Vec<usize>,Vec<String>)> {
    if !compound_enabled() { return None; }
    let ids=context["nativeScopedRotations"].as_array()?;
    if !(1..=8).contains(&ids.len()) {return None;}
    let original=super::intent::evidence::source_clauses(raw).ok()?;
    let ids=ids.iter().map(|id|id.as_u64().and_then(|n|usize::try_from(n).ok())
        .filter(|i|*i<original.len())).collect::<Option<Vec<_>>>()?;
    Some((ids,original))
}

pub fn check_scoped_rotations(plan:&Design, minimum:usize)->Result<(),String> {
    if minimum==0 || !compound_enabled() {return Ok(());}
    if plan.options.is_empty() || plan.options.iter().any(|option|option.layers.iter().filter(|layer|
        matches!(layer, Layer::Primitive{rotation:Some(r),..} if r.from_degrees!=r.to_degrees)).count()<minimum) {
        return Err(format!("Preserve the {minimum} independently editable rotating parts required by the original brief."));
    }
    Ok(())
}

pub(super) fn check_explicit_rotation_locks(plan:&Design, subjects:&[RotationSubject])->Result<(),String> {
    for (slot,subject) in subjects.iter().enumerate() {
        let Some(expected)=&subject.native_motion else {continue;};
        let id=format!("vector-motion-{slot}");
        for option in &plan.options {
            let found=option.layers.iter().find(|layer|layer.id()==id);
            let Some(Layer::Primitive{rotation:Some(m),..})=found else {
                return Err(format!("Missing the source-bound editable motion slot {slot}."));
            };
            if m.first_frame!=expected.first_frame || m.last_frame!=expected.last_frame
                || (m.to_degrees-m.from_degrees-(expected.delta_degrees as f64)).abs()>1e-8 {
                return Err(format!("Motion slot {slot} must preserve the source-bound frame interval and signed turns."));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn design_requirements_accept_cited_motion_slots_only_on_grounded_new_animation() {
    let brief="Create an animated clock on a wall. Animate the clock from 12 o’clock to 6 o’clock over 30 frames.";
    let clauses=super::intent::evidence::source_clauses(brief).unwrap();
    if compound_enabled() {
        let works=json!({"nativeGroundedNewDesign":true,"nativeScopedRotations":[]});
        assert_eq!(requirement_motion_source(&works,brief).unwrap(),clauses);
        for no_admission in [json!({}),json!({"nativeGroundedNewDesign":false}),
            json!({"nativeGroundedNewDesign":true,"previousOptions":{}}),json!({"nativeGroundedNewDesign":true,"templateReference":{}})] {
            assert!(requirement_motion_source(&no_admission,brief).is_none());
        }
    }
    let grounded=json!({"animationRequired":true,"optionCount":1,"countEvidence":null,"copyLines":[],"stackedLines":false,
        "distinctOptions":false,"rotationSubjects":[{"clauseId":1,"subject":"hour hand"},{"clauseId":1,"subject":"minute hand"}]});
    assert_eq!(parse_design_requirements(grounded.clone(),brief,Some(&clauses)).unwrap().1.iter().map(|s|s.clause_id).collect::<Vec<_>>(),vec![1,1]);
    assert!(parse_design_requirements(grounded.clone(),brief,None).is_err());
    for (key,wrong) in [
        ("rotationSubjects",json!([{"clauseId":99,"subject":"hour hand"}])),
        ("rotationSubjects",json!([{"clauseId":1,"subject":"same part"},{"clauseId":1,"subject":" Same Part "}])),
        ("rotationSubjects",json!([{"clauseId":1,"subject":"x","authority":"write"}])),
        ("rotationSubjects",json!(vec![json!({"clauseId":1,"subject":"x"});9])),
        ("animationRequired",json!(false)),
    ] {
        let mut bad=grounded.clone();bad[key]=wrong;
        assert!(parse_design_requirements(bad,brief,Some(&clauses)).is_err());
    }
    let mut missing=grounded.clone();missing.as_object_mut().unwrap().remove("rotationSubjects");
    assert!(parse_design_requirements(missing.clone(),brief,Some(&clauses)).is_err());
    assert!(parse_design_requirements(missing,brief,None).is_ok());
    let mut still=grounded.clone();still["rotationSubjects"]=json!([]);still["animationRequired"]=json!(false);
    assert!(parse_design_requirements(still,"Design a still editable badge.",Some(&["Design a still editable badge.".into()])).unwrap().1.is_empty());
    let both="Design two dial alternatives. Animate the moving needle.";
    let mut multiple=grounded;multiple["optionCount"]=json!(2);multiple["countEvidence"]=json!("two");
    assert!(parse_design_requirements(multiple,both,Some(&["Design two dial alternatives.".into(),"Animate the moving needle.".into()])).unwrap().1.is_empty());
}

#[cfg(test)]
#[test]
fn explicit_source_turn_locks_compile_unsigned_motion_without_a_clock_template() {
    let raw="Design a clock on a wall from scratch. Keep the wall and round face still. Start both hands together at 12 and animate from frame 0 to frame 30; hour hand clockwise half a turn, minute hand clockwise six full turns. Give them separate editable rotation tracks about the same fixed hub.";
    let clauses=super::intent::evidence::source_clauses(raw).unwrap();
    let frame=clauses.iter().position(|x|x.contains("from frame 0 to frame 30")).unwrap();
    let turns=clauses.iter().position(|x|x.contains("minute hand clockwise six full turns")).unwrap();
    let request=json!({"optionCount":1,"countEvidence":null,"copyLines":[],"animationRequired":true,"distinctOptions":false,"stackedLines":false,
        "rotationSubjects":[{"clauseId":turns,"subject":"hour hand","intervalEvidence":{"clauseId":frame,"literal":"from frame 0 to frame 30"},
            "turnEvidence":{"clauseId":turns,"literal":"clockwise half a turn"}},
            {"clauseId":turns,"subject":"minute hand","intervalEvidence":{"clauseId":frame,"literal":"from frame 0 to frame 30"},
            "turnEvidence":{"clauseId":turns,"literal":"clockwise six full turns"}}]});
    let (_,slots)=parse_design_requirements(request.clone(),raw,Some(&clauses)).unwrap();
    let exact=slots.iter().map(|s|s.native_motion.as_ref().map(|m|(m.first_frame,m.last_frame,m.delta_degrees))).collect::<Vec<_>>();
    assert_eq!(exact,vec![Some((0,30,180)),Some((0,30,2160))]);
    for wrong in ["clockwise three full turns","clockwise six full turns"] {
        let mut forged=request.clone();forged["rotationSubjects"][0]["turnEvidence"]["literal"]=json!(wrong);
        assert!(parse_design_requirements(forged,raw,Some(&clauses)).is_err());
    }
    let mut forge_time=request.clone();
    forge_time["rotationSubjects"][0]["intervalEvidence"]["literal"]=json!("from frame 0 to frame 29");
    assert!(parse_design_requirements(forge_time,raw,Some(&clauses)).is_err());
    assert_eq!(explicit_turn_degrees("counterclockwise two full turns"),Some(-720));
    assert_eq!(frame_interval("from frame 4 to frame 48"),Some((4,48)));
    if compound_enabled() {
        let native=json!({"version":1,"message":"Controlled vector proof","options":[{"id":"one","label":"Clock","size":[640,480],"seconds":2,"layers":[
          {"kind":"primitive","id":"vector-motion-0","position":[315,170],"size":[10,70],"color":"#112233","geometry":"rectangle",
            "rotation":{"pivot":[5,70],"firstFrame":0,"lastFrame":30,"fromDegrees":0,"toDegrees":180}},
          {"kind":"primitive","id":"vector-motion-1","position":[318,150],"size":[4,90],"color":"#112233","geometry":"rectangle",
            "rotation":{"pivot":[2,90],"firstFrame":0,"lastFrame":30,"fromDegrees":0,"toDegrees":2160}}
        ]}]});
        assert!(check_explicit_rotation_locks(&Design::parse(native.clone()).unwrap(),&slots).is_ok());
        let mut wrong=native;wrong["options"][0]["layers"][1]["rotation"]["toDegrees"]=json!(1080);
        assert!(check_explicit_rotation_locks(&Design::parse(wrong).unwrap(),&slots).is_err());
    }
}

#[test]
fn mixed_vector_native_measured_copy_preserves_editable_rotation() {
    if !mixed_compound_flow_enabled(){return;}
    let plan=json!({"version":1,"message":"Mixed design","requirements":{
        "optionCount":1,"countEvidence":null,"copyLines":["LOAD LIMIT"],"distinctOptions":false,"stackedLines":false,"animationRequired":true
    },"options":[{"id":"mixed","label":"Mixed scene","size":[640,480],"seconds":2,
      "flow":{"direction":"column","anchor":"topLeft","align":"start","margin":[20,20],"gap":8},
      "layers":[
        {"kind":"primitive","id":"vector-motion-0","position":[315,160],"size":[10,80],"color":"#FF1234","geometry":"rectangle",
          "rotation":{"pivot":[5,80],"firstFrame":0,"lastFrame":30,"fromDegrees":0,"toDegrees":180}},
        {"kind":"primitive","id":"vector-motion-1","position":[318,140],"size":[4,100],"color":"#123434","geometry":"rectangle",
          "rotation":{"pivot":[2,100],"firstFrame":0,"lastFrame":30,"fromDegrees":0,"toDegrees":-720}},
        {"kind":"text","id":"copy-1","text":"LOAD LIMIT","fontId":"registered","size":32,"color":"#F0F0F0","weight":400}
      ]}]});
    let design=Design::parse(plan.clone()).unwrap();
    design.validate_brief_copy("Put LOAD LIMIT at the top as readable copy. Rotate two markers.").unwrap();
    let option=&design.options[0];
    let fonts=BTreeMap::from([("registered".into(),PathBuf::from("/registered/font.ttf"))]);
    assert!(option.initial_operations("test",&BTreeMap::new()).is_err());
    let initial=option.initial_operations("test",&fonts).unwrap();
    assert!(!initial.iter().any(|op|matches!(op,Operation::Track{..})));
    assert!(option.resolve_flow(&BTreeMap::from([("copy-1".into(),[700.,40.])])).is_err());
    let final_option=option.resolve_flow(&BTreeMap::from([("copy-1".into(),[180.,34.])])).unwrap();
    let operations=final_option.operations("test",&fonts).unwrap();
    let rotations=operations.iter().filter_map(|op|match op {Operation::Track{track,..} if track.property=="rotation"=>Some(track),_=>None}).collect::<Vec<_>>();
    assert_eq!(rotations.len(),2);
    assert_eq!(rotations[0].keys[1].value,json!(180.));
    assert_eq!(rotations[1].keys[1].value,json!(-720.));
    assert_eq!(final_option.layers[2].content(),Some("LOAD LIMIT"));
    assert_eq!(final_option.layers[2].position(),[20.,20.]);
    let mut forbidden=plan;forbidden["options"][0]["flow"]["panel"]=json!({"color":"#FF1234","padding":[8,8]});
    assert!(Design::parse(forbidden).is_err());
}

#[cfg(test)]
#[test]
fn compound_native_scene_has_independent_unwrapped_pivoted_tracks_and_one_undo() {
    use crate::{creative, evaluate, session::{Command, Session}};
    if !compound_enabled() { return; }
    let payload=json!({"version":1,"message":"Controlled compound example","options":[{
        "id":"scene","label":"Controlled dial","size":[640,480],"seconds":2,"flow":null,"layers":[
        {"kind":"rect","id":"back","position":[0,0],"size":[640,480],"color":"#272522"},
        {"kind":"primitive","id":"disc","position":[200,120],"size":[240,240],"color":"#EDE4CD","geometry":"ellipse","rotation":null},
        {"kind":"primitive","id":"rim","position":[201,121],"size":[238,238],"color":"#00000000","geometry":"ellipse","stroke":{"width":3,"color":"#302416"},"rotation":null},
        {"kind":"primitive","id":"short-arm","position":[315,174],"size":[10,66],"color":"#34201A","geometry":"rectangle",
         "rotation":{"pivot":[5,66],"firstFrame":0,"lastFrame":30,"fromDegrees":0,"toDegrees":180}},
        {"kind":"primitive","id":"long-arm","position":[318,144],"size":[4,96],"color":"#492417","geometry":"rectangle",
         "rotation":{"pivot":[2,96],"firstFrame":0,"lastFrame":30,"fromDegrees":0,"toDegrees":2160}},
        {"kind":"primitive","id":"hub","position":[311,231],"size":[18,18],"color":"#CF2916","geometry":"ellipse","rotation":null}
    ]}]});
    let design=Design::parse(payload.clone()).unwrap();
    let option=&design.options[0];
    let mut invalid=payload;invalid["options"][0]["layers"][4]["rotation"]["pivot"]=json!([2,101]);
    assert!(Design::parse(invalid).unwrap_err().contains("Rotating part 5: local pivot"));
    let mut off_canvas=serde_json::to_value(&design).unwrap();
    // Intersections between wall, hands and hub are valid. A hand sweep
    // across the actual canvas edge is never valid.
    off_canvas["options"][0]["layers"][4]["position"]=json!([20,1]);
    assert!(Design::parse(off_canvas).unwrap_err().contains("Rotating part 5: full sweep reach"));
    let mut bad_time=serde_json::to_value(&design).unwrap();
    bad_time["options"][0]["seconds"]=json!(1);
    assert!(Design::parse(bad_time).unwrap_err().contains("lastFrame < 30"));
    let mut bad_angle=serde_json::to_value(&design).unwrap();
    bad_angle["options"][0]["layers"][4]["rotation"]["toDegrees"]=json!(36_001);
    assert!(Design::parse(bad_angle).unwrap_err().contains("±36000 degrees"));
    let mut session=Session::new(crate::editor::blank()).unwrap();
    let before=session.snapshot().document;
    let id=option.composition_id("synthetic");
    let make=Command::CreateComposition {id:id.clone(),name:option.label.clone(),width:640,height:480,
        fps:Time::new(30,1).unwrap(),duration:Time::new(2,1).unwrap()};
    let mut scratch=Session::new(before.clone()).unwrap();
    scratch.apply(scratch.revision(),std::slice::from_ref(&make)).unwrap();
    let assets=std::env::temp_dir().canonicalize().unwrap();
    let resources=creative::Resources::new(&assets,BTreeMap::new()).unwrap();
    let mut edits=vec![make];
    edits.extend(creative::commands(scratch.document(),&id,Operation::Batch{
        operations:option.operations("synthetic",&BTreeMap::new()).unwrap()
    },&resources).unwrap());
    session.apply(session.revision(),&edits).unwrap();
    let c=session.document().compositions.iter().find(|c|c.id==id).unwrap();
    let layer=|label:&str|c.layers.iter().find(|l|l.name==label).unwrap();
    assert_eq!(c.layers.len(),6);
    assert_eq!(c.layers.last().unwrap().name,"hub");
    assert_eq!(layer("rim").path_style.as_ref().unwrap().stroke.width,3.0);
    assert_eq!(layer("disc").shape.as_ref().unwrap().kind,"ellipse");
    for static_label in ["disc","back","hub"] {assert!(layer(static_label).tracks.is_empty());}
    for (frame,short,long) in [(0,0.,0.),(7,42.,504.),(15,90.,1080.),(30,180.,2160.)]{
        let time=Time::new(frame,30).unwrap();
        for (name,angle) in [("short-arm",short),("long-arm",long)] {
            let l=layer(name); let xf=evaluate::transform(l,time).unwrap();
            assert!((xf.rotation-angle).abs()<1e-9);
            let position=evaluate::layer_values(l,time).unwrap().0;
            assert_eq!(evaluate::world(xf.anchor,position,&xf),[320.,240.]);
            assert_eq!(l.tracks.len(),1);
        }
    }
    let mut view=session.snapshot().document;view.active_composition=Some(id);
    let start=crate::render::at_frame(&view,0).unwrap();
    let moving=crate::render::at_frame(&view,7).unwrap();
    assert_ne!(start.pixels,moving.pixels);
    assert_eq!(start.pixels[20*640+20],moving.pixels[20*640+20]);
    let hub=start.pixels[240*640+320];
    assert!(hub[0]>hub[1]+0.2 && hub[0]>hub[2]+0.2);
    assert_eq!(hub,moving.pixels[240*640+320]);
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document,before);
}
