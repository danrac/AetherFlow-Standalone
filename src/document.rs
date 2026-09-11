use crate::{error, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};

pub const MAX_JSON_BYTES: usize = 1_048_576;
pub const MAX_PIXELS: usize = 2_073_600;
pub const MAX_LAYERS: usize = 256;
pub const MAX_KEYS: usize = 4096;
pub const MAX_INTEGER: i64 = 9_007_199_254_740_991;
pub const BLEND_MODES: [&str; 9] = [
    "normal",
    "multiply",
    "screen",
    "overlay",
    "add",
    "subtract",
    "difference",
    "darken",
    "lighten",
];
pub const MATTE_MODES: [&str; 4] = ["alpha", "alpha-inverted", "luma", "luma-inverted"];
pub const FEATURES: [&str; 24] = [
    "camera-layers.v1",
    "image-effects.v1",
    "weighted-tangents.v1",
    "bezier-paths.v1",
    "live-text.v1",
    "layer-parenting.v1",
    "project-folders.v2",
    "blend-mattes.v1",
    "composition.v1",
    "solid.v1",
    "linear-tracks.v1",
    "eased-tracks.v1",
    "normal-over.v1",
    "project-items.v1",
    "composition-instances.v1",
    "transform-2d.v1",
    "color-effects.v1",
    "media-sources.v1",
    "layer-timing.v1",
    "object-transform-3d.v1",
    "animated-3d.v1",
    "shape-masks.v1",
    "project-shapes.v1",
    "scene-3d.v1",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Time {
    pub num: i64,
    pub den: i64,
}
impl Time {
    pub fn new(num: i64, den: i64) -> Result<Self> {
        Self::wide(num as i128, den as i128)
    }
    pub fn wide(num: i128, den: i128) -> Result<Self> {
        if den <= 0 {
            return Err(error(
                "INVALID_TIME",
                "time.den",
                "denominator must be positive",
            ));
        }
        let (mut a, mut b) = (num.unsigned_abs(), den as u128);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        let divisor = a as i128;
        let (n, d) = (num / divisor, den / divisor);
        if n.unsigned_abs() > MAX_INTEGER as u128 || d > MAX_INTEGER as i128 {
            return Err(error(
                "TIME_OVERFLOW",
                "time",
                "normalized rational exceeds JSON exact integer range",
            ));
        }
        Ok(Self {
            num: n as i64,
            den: d as i64,
        })
    }
    pub fn validated(self) -> Result<Self> {
        if self.num.unsigned_abs() > MAX_INTEGER as u64 || self.den > MAX_INTEGER {
            return Err(error(
                "TIME_OVERFLOW",
                "time",
                "serialized integer exceeds exact range",
            ));
        }
        Self::new(self.num, self.den)
    }
    pub fn compare(self, rhs: Self) -> std::cmp::Ordering {
        // Products fit i128 for every admitted i64 component.
        ((self.num as i128) * rhs.den as i128).cmp(&((rhs.num as i128) * self.den as i128))
    }
    pub fn seconds(self) -> f64 {
        self.num as f64 / self.den as f64
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Document {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_composition: Option<String>,
    pub format: String,
    pub schema_version: u32,
    pub required_features: Vec<String>,
    pub document_id: String,
    pub assets: Vec<ProjectItem>,
    pub compositions: Vec<Composition>,
    #[serde(default)]
    pub extensions: BTreeMap<String, Value>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Composition {
    pub id: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub fps: Time,
    pub duration: Time,
    pub working_space: String,
    pub coverage: String,
    pub layer_order: Vec<String>,
    pub layers: Vec<Layer>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ProjectItem {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<Shape>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub size: [f64; 2],
    pub color_linear: [f64; 4],
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Transform {
    pub rotation: f64,
    pub scale: [f64; 2],
    pub anchor: [f64; 2],
}
impl Default for Transform {
    fn default() -> Self {
        Self {
            rotation: 0.,
            scale: [1., 1.],
            anchor: [0., 0.],
        }
    }
}
impl Transform {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Effect {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, f64>,
    pub kind: String,
    pub enabled: bool,
    pub amount: f64,
}
pub const OBJECT_PROPERTIES: [&str; 9] = [
    "objectPositionX",
    "objectPositionY",
    "objectPositionZ",
    "objectRotationX",
    "objectRotationY",
    "objectRotationZ",
    "objectScaleX",
    "objectScaleY",
    "objectScaleZ",
];
pub fn object_property(property: &str) -> Option<(usize, usize)> {
    OBJECT_PROPERTIES
        .iter()
        .position(|p| *p == property)
        .map(|i| (i / 3, i % 3))
}
pub const PROPERTIES: [&str; 5] = ["position", "anchor", "scale", "rotation", "opacity"];
pub fn property_value(property: &str, value: &Value) -> Result<()> {
    if let Some((group, _)) = object_property(property) {
        let v = value.as_f64().unwrap_or(f64::NAN);
        return require(
            v.is_finite()
                && if group == 2 {
                    (0.000001..=1000.).contains(&v)
                } else {
                    v.abs() <= 1e6
                },
            "INVALID_VALUE",
            property,
            "invalid 3D property",
        );
    }
    match property {
        "position" | "anchor" => {
            position(value)?;
        }
        "scale" => {
            let v = position(value)?;
            require(
                v.iter().all(|v| *v >= 0.000001 && *v <= 1000.),
                "INVALID_VALUE",
                property,
                "scale magnitude must be 0.000001..1000",
            )?;
        }
        "rotation" => {
            let v = value.as_f64().unwrap_or(f64::NAN);
            require(
                v.is_finite() && v.abs() <= 1e9,
                "INVALID_VALUE",
                property,
                "rotation must be finite with magnitude <= 1e9",
            )?;
        }
        "opacity" => {
            opacity(value)?;
        }
        _ => return Err(error("UNSUPPORTED_PROPERTY", property, "unknown property")),
    }
    Ok(())
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Camera {
    pub zoom: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Layer {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<Camera>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matte: Option<TrackMatte>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<Shape>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub masks: Vec<Mask>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub scene_3d: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timing: Option<LayerTiming>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub object_transform: Option<ObjectTransform>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Transform::is_default")]
    pub transform: Transform,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<Effect>,
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub name: String,
    pub size: [f64; 2],
    pub color_linear: [f64; 4],
    pub position: [f64; 2],
    pub opacity: f64,
    pub visible: bool,
    pub blend: String,
    pub tracks: Vec<Track>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shape {
    pub kind: String,
    pub points: Vec<[f64; 2]>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mask {
    pub shape: Shape,
    pub inverted: bool,
    pub enabled: bool,
}
fn validate_shape(shape: &Shape) -> Result<()> {
    require(
        ["rectangle", "ellipse", "polygon", "bezier"].contains(&shape.kind.as_str())
            && (if shape.kind == "bezier" {
                shape.points.len() >= 6 && shape.points.len().is_multiple_of(3)
            } else if shape.kind == "polygon" {
                shape.points.len() >= 3
            } else {
                shape.points.len() == 2
            })
            && shape.points.len() <= if shape.kind == "bezier" { 768 } else { 256 }
            && shape
                .points
                .iter()
                .flatten()
                .all(|v| v.is_finite() && v.abs() <= 1e6),
        "INVALID_VALUE",
        "shape",
        "invalid shape geometry",
    )
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct LayerTiming {
    pub start: Time,
    pub in_point: Time,
    pub out_point: Time,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrackMatte {
    pub layer: String,
    pub mode: String,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ObjectTransform {
    pub position: [f64; 3],
    pub rotation: [f64; 3],
    pub scale: [f64; 3],
}
impl Default for ObjectTransform {
    fn default() -> Self {
        Self {
            position: [0.; 3],
            rotation: [0.; 3],
            scale: [1.; 3],
        }
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Track {
    pub property: String,
    pub interpolation: String,
    pub keys: Vec<Key>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Key {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tangents: Option<TemporalTangents>,
    pub time: Time,
    pub value: Value,
}

/// Normalized time/value distances from a key toward its neighbor.
/// Both axes stay in [0,1], keeping interpolation inside endpoint bounds.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemporalTangents {
    pub incoming: [f64; 2],
    pub outgoing: [f64; 2],
}
impl Default for TemporalTangents {
    fn default() -> Self {
        Self {
            incoming: [1. / 3., 0.],
            outgoing: [1. / 3., 0.],
        }
    }
}

fn require(ok: bool, code: &str, path: &str, message: &str) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(error(code, path, message))
    }
}
fn id(ids: &mut HashSet<String>, value: &str, path: &str) -> Result<()> {
    require(
        !value.is_empty()
            && value.len() <= 128
            && value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)),
        "INVALID_ID",
        path,
        "expected 1..128 ASCII identifier characters",
    )?;
    require(
        ids.insert(value.into()),
        "DUPLICATE_ID",
        path,
        "ID is already in use",
    )
}
pub fn position(value: &Value) -> Result<[f64; 2]> {
    let v: [f64; 2] = serde_json::from_value(value.clone())
        .map_err(|_| error("INVALID_VALUE", "position", "expected two finite numbers"))?;
    require(
        v.iter().all(|x| x.is_finite() && x.abs() <= 1e9),
        "INVALID_VALUE",
        "position",
        "position magnitude limit is 1e9",
    )?;
    Ok(v)
}
pub fn opacity(value: &Value) -> Result<f64> {
    let x = value
        .as_f64()
        .ok_or_else(|| error("INVALID_VALUE", "opacity", "expected number"))?;
    require(
        x.is_finite() && (0.0..=1.0).contains(&x),
        "INVALID_VALUE",
        "opacity",
        "expected value in [0,1]",
    )?;
    Ok(x)
}
impl Document {
    pub fn composition(&self) -> &Composition {
        self.compositions
            .iter()
            .find(|c| self.active_composition.as_ref() == Some(&c.id))
            .unwrap_or(&self.compositions[0])
    }
    pub fn composition_mut(&mut self) -> &mut Composition {
        let index = self
            .compositions
            .iter()
            .position(|c| self.active_composition.as_ref() == Some(&c.id))
            .unwrap_or(0);
        &mut self.compositions[index]
    }
    fn validate_composition_graph(&self) -> Result<()> {
        fn visit(
            doc: &Document,
            id: &str,
            stack: &mut Vec<String>,
            count: &mut usize,
        ) -> Result<()> {
            require(
                stack.len() < 8 && !stack.iter().any(|s| s == id),
                "COMPOSITION_CYCLE",
                id,
                "composition nesting must be acyclic and at most 8 levels",
            )?;
            stack.push(id.into());
            let c = doc.compositions.iter().find(|c| c.id == id).unwrap();
            *count += c.layers.len();
            require(
                *count <= 4096,
                "LIMIT_EXCEEDED",
                id,
                "expanded composition exceeds 4096 layers",
            )?;
            for layer in &c.layers {
                if let Some(source) = &layer.source {
                    if doc.compositions.iter().any(|c| &c.id == source) {
                        require(
                            doc.required_features
                                .iter()
                                .any(|f| f == "composition-instances.v1"),
                            "MISSING_FEATURE",
                            source,
                            "composition sources require composition-instances.v1",
                        )?;
                        visit(doc, source, stack, count)?;
                    }
                }
            }
            stack.pop();
            Ok(())
        }
        for c in &self.compositions {
            visit(self, &c.id, &mut vec![], &mut 0)?;
        }
        Ok(())
    }

    pub fn parse(bytes: &[u8]) -> Result<Self> {
        require(
            bytes.len() <= MAX_JSON_BYTES,
            "LIMIT_EXCEEDED",
            "document",
            "JSON input exceeds 1 MiB",
        )?;
        let mut d: Self = serde_json::from_slice(bytes)
            .map_err(|e| error("INVALID_DOCUMENT", "document", &e.to_string()))?;
        d.validate()?;
        for c in &mut d.compositions {
            c.fps = c.fps.validated()?;
            c.duration = c.duration.validated()?;
            for l in &mut c.layers {
                if let Some(timing) = &mut l.timing {
                    timing.start = timing.start.validated()?;
                    timing.in_point = timing.in_point.validated()?;
                    timing.out_point = timing.out_point.validated()?;
                }
                for t in &mut l.tracks {
                    for k in &mut t.keys {
                        k.time = k.time.validated()?;
                    }
                }
            }
        }
        Ok(d)
    }
    pub fn validate(&self) -> Result<()> {
        crate::parenting::validate(self)?;
        let curved = self
            .assets
            .iter()
            .filter_map(|a| a.shape.as_ref())
            .chain(self.compositions.iter().flat_map(|c| {
                c.layers
                    .iter()
                    .flat_map(|l| l.shape.iter().chain(l.masks.iter().map(|m| &m.shape)))
            }))
            .any(|s| s.kind == "bezier");
        require(
            !curved
                || self
                    .required_features
                    .iter()
                    .any(|f| f == "bezier-paths.v1"),
            "UNSUPPORTED_FEATURE",
            "shape",
            "Bezier paths require bezier-paths.v1",
        )?;
        for item in &self.assets {
            if item.kind == "text" {
                let text = crate::text::source(self, &item.id).ok_or_else(|| {
                    error("INVALID_TEXT", &item.id, "Editable text metadata missing")
                })?;
                require(
                    self.required_features.iter().any(|f| f == "live-text.v1")
                        && text.size.is_finite()
                        && text.size > 0.
                        && text.size <= 512.
                        && text.spacing.is_finite()
                        && text.spacing.abs() <= 100.
                        && text.stroke_width.is_finite()
                        && (0.0..=100.).contains(&text.stroke_width)
                        && text.content.len() <= 16384
                        && (1..=1000).contains(&text.weight)
                        && ["normal", "italic", "oblique"].contains(&text.font_style.as_str())
                        && ["start", "middle", "end"].contains(&text.alignment.as_str()),
                    "INVALID_TEXT",
                    &item.id,
                    "Invalid text properties or missing live-text.v1 feature",
                )?;
            }
        }
        require(
            self.format == "aetherflow.project" && self.schema_version == 1,
            "UNSUPPORTED_FORMAT",
            "schemaVersion",
            "only aetherflow.project schema 1 is supported",
        )?;
        require(
            self.required_features
                .iter()
                .all(|f| FEATURES.contains(&f.as_str())),
            "UNSUPPORTED_FEATURE",
            "requiredFeatures",
            "unknown required feature",
        )?;
        require(
            self.assets.len() <= 256
                && !self.compositions.is_empty()
                && self.compositions.len() <= 32,
            "UNSUPPORTED_FEATURE",
            "compositions/assets",
            "1..32 compositions and up to 256 project items supported",
        )?;
        require(
            self.extensions
                .keys()
                .all(|s| s.contains('.') && s.len() <= 256),
            "INVALID_EXTENSION",
            "extensions",
            "extension keys must be namespaced",
        )?;
        let mut ids = HashSet::new();
        id(&mut ids, &self.document_id, "documentId")?;
        if !self.assets.is_empty() {
            require(
                self.required_features
                    .iter()
                    .any(|f| f == "project-items.v1"),
                "MISSING_FEATURE",
                "assets",
                "project items require project-items.v1",
            )?;
        }
        for item in &self.assets {
            if let Some(shape) = &item.shape {
                require(
                    item.kind == "solid"
                        && self
                            .required_features
                            .iter()
                            .any(|f| f == "project-shapes.v1"),
                    "MISSING_FEATURE",
                    &item.id,
                    "shape sources require project-shapes.v1 and solid material",
                )?;
                validate_shape(shape)?;
            }
            id(&mut ids, &item.id, "item.id")?;
            require(
                ["solid", "image", "video", "audio", "vector", "mesh", "text"]
                    .contains(&item.kind.as_str()),
                "UNSUPPORTED_FEATURE",
                &item.id,
                "unsupported project item type",
            )?;
            if item.kind != "solid" {
                require(
                    self.required_features
                        .iter()
                        .any(|f| f == "media-sources.v1")
                        && item
                            .path
                            .as_ref()
                            .is_some_and(|p| !p.is_empty() && p.len() <= 4096 && !p.contains('\0')),
                    "INVALID_SOURCE",
                    &item.id,
                    "media requires a file path and media-sources.v1",
                )?;
            }
            require(
                item.duration
                    .is_none_or(|d| d.is_finite() && d > 0. && d <= 86400.),
                "INVALID_VALUE",
                &item.id,
                "source duration must be within one day",
            )?;
            require(
                item.size
                    .iter()
                    .all(|x| x.is_finite() && *x > 0. && *x <= 1e9)
                    && item
                        .color_linear
                        .iter()
                        .all(|x| x.is_finite() && (0.0..=1.).contains(x)),
                "INVALID_VALUE",
                &item.id,
                "invalid source dimensions or color",
            )?;
        }
        for c in &self.compositions {
            id(&mut ids, &c.id, "composition.id")?;
        }
        require(
            self.active_composition
                .as_ref()
                .is_none_or(|id| self.compositions.iter().any(|c| &c.id == id)),
            "INVALID_REFERENCE",
            "activeComposition",
            "composition missing",
        )?;
        require(
            self.compositions.len() == 1
                || self
                    .required_features
                    .iter()
                    .any(|f| f == "composition-instances.v1"),
            "MISSING_FEATURE",
            "compositions",
            "multiple compositions require composition-instances.v1",
        )?;
        let mut key_count = 0;
        for c in &self.compositions {
            require(
                c.width > 0
                    && c.height > 0
                    && (c.width as u64) * (c.height as u64) <= MAX_PIXELS as u64,
                "LIMIT_EXCEEDED",
                "dimensions",
                "dimensions must be positive and total pixels <= 2073600",
            )?;
            require(
                c.fps.validated()?.num > 0 && c.duration.validated()?.num > 0,
                "INVALID_TIME",
                "fps/duration",
                "rate and duration must be positive",
            )?;
            require(
                c.working_space == "linear-srgb" && c.coverage == "pixel-center-point-v1",
                "UNSUPPORTED_FEATURE",
                "color/coverage",
                "only linear-sRGB point coverage supported",
            )?;
            require(
                !c.layers.is_empty() && c.layers.len() <= MAX_LAYERS,
                "LIMIT_EXCEEDED",
                "layers",
                "expected 1..256 layers",
            )?;
            require(
                c.layer_order.len() == c.layers.len(),
                "INVALID_REFERENCE",
                "layerOrder",
                "every layer must be listed exactly once",
            )?;
            let order: HashSet<_> = c.layer_order.iter().collect();
            require(
                order.len() == c.layers.len(),
                "INVALID_REFERENCE",
                "layerOrder",
                "duplicate layer order ID",
            )?;

            for l in &c.layers {
                if l.blend != "normal" || l.matte.is_some() {
                    require(
                        self.required_features
                            .iter()
                            .any(|f| f == "blend-mattes.v1"),
                        "MISSING_FEATURE",
                        &l.id,
                        "blend modes and mattes require blend-mattes.v1",
                    )?;
                }
                let mut seen = HashSet::new();
                seen.insert(l.id.as_str());
                let mut current = l;
                while let Some(matte) = &current.matte {
                    require(
                        MATTE_MODES.contains(&matte.mode.as_str()),
                        "INVALID_VALUE",
                        &current.id,
                        "unknown matte mode",
                    )?;
                    require(
                        seen.insert(&matte.layer),
                        "INVALID_REFERENCE",
                        &l.id,
                        "matte connections cannot form a cycle",
                    )?;
                    require(
                        seen.len() <= 8,
                        "LIMIT_EXCEEDED",
                        &l.id,
                        "matte chain exceeds eight layers",
                    )?;
                    current = c
                        .layers
                        .iter()
                        .find(|source| source.id == matte.layer)
                        .ok_or_else(|| {
                            error(
                                "INVALID_REFERENCE",
                                &l.id,
                                "matte source must belong to this composition",
                            )
                        })?;
                }
                id(&mut ids, &l.id, "layer.id")?;
                require(
                    order.contains(&l.id),
                    "INVALID_REFERENCE",
                    "layerOrder",
                    "layer missing from order",
                )?;
                require(
                    ["solid", "camera"].contains(&l.kind.as_str())
                        && BLEND_MODES.contains(&l.blend.as_str()),
                    "UNSUPPORTED_FEATURE",
                    &l.id,
                    "unsupported layer type or blend mode",
                )?;
                require(
                    l.size.iter().all(|x| x.is_finite() && *x > 0. && *x <= 1e9),
                    "INVALID_VALUE",
                    &l.id,
                    "solid size must be positive and <= 1e9",
                )?;
                require(
                    l.position.iter().all(|x| x.is_finite() && x.abs() <= 1e9),
                    "INVALID_VALUE",
                    &l.id,
                    "position out of range",
                )?;
                require(
                    l.color_linear
                        .iter()
                        .all(|x| x.is_finite() && (0.0..=1.0).contains(x))
                        && l.opacity.is_finite()
                        && (0.0..=1.0).contains(&l.opacity),
                    "INVALID_VALUE",
                    &l.id,
                    "SDR colors/alpha/opacity must be in [0,1]",
                )?;
                if let Some(source) = &l.source {
                    require(
                        self.assets.iter().any(|a| &a.id == source)
                            || self.compositions.iter().any(|c| &c.id == source),
                        "INVALID_REFERENCE",
                        &l.id,
                        "missing project item",
                    )?;
                }
                if let Some(timing) = &l.timing {
                    let start = timing.start.validated()?;
                    let begin = timing.in_point.validated()?;
                    let end = timing.out_point.validated()?;
                    require(
                        start.seconds().abs() <= 86400.
                            && begin.num >= 0
                            && begin.compare(end).is_lt()
                            && !end.compare(c.duration).is_gt(),
                        "INVALID_TIME",
                        &l.id,
                        "layer timing needs 0 <= in < out <= duration and a bounded source start",
                    )?;
                    require(
                        self.required_features
                            .iter()
                            .any(|f| f == "layer-timing.v1"),
                        "MISSING_FEATURE",
                        &l.id,
                        "timing requires layer-timing.v1",
                    )?;
                }
                if let Some(shape) = &l.shape {
                    validate_shape(shape)?;
                }
                require(
                    l.masks.len() <= 32,
                    "LIMIT_EXCEEDED",
                    &l.id,
                    "mask limit is 32",
                )?;
                for mask in &l.masks {
                    validate_shape(&mask.shape)?;
                }
                require(
                    (l.shape.is_none() && l.masks.is_empty())
                        || self.required_features.iter().any(|f| f == "shape-masks.v1"),
                    "MISSING_FEATURE",
                    &l.id,
                    "shapes and masks require shape-masks.v1",
                )?;
                require(
                    !l.scene_3d
                        || (l.object_transform.is_some()
                            && self.required_features.iter().any(|f| f == "scene-3d.v1")),
                    "MISSING_FEATURE",
                    &l.id,
                    "3D scene layer requires object transform and scene-3d.v1",
                )?;
                require(
                    (l.kind == "camera") == l.camera.is_some(),
                    "INVALID_VALUE",
                    &l.id,
                    "camera layer requires camera settings",
                )?;
                if let Some(camera) = &l.camera {
                    require(
                        l.scene_3d
                            && l.source.is_none()
                            && camera.zoom.is_finite()
                            && (1.0..=100000.).contains(&camera.zoom)
                            && self
                                .required_features
                                .iter()
                                .any(|f| f == "camera-layers.v1"),
                        "INVALID_VALUE",
                        &l.id,
                        "camera requires 3D space, bounded zoom and camera-layers.v1",
                    )?;
                    require(
                        c.layers.iter().filter(|l| l.camera.is_some()).count() == 1,
                        "LIMIT_EXCEEDED",
                        &l.id,
                        "one camera per composition in this alpha",
                    )?;
                }
                if let Some(object) = &l.object_transform {
                    require(
                        self.required_features
                            .iter()
                            .any(|f| f == "object-transform-3d.v1"),
                        "MISSING_FEATURE",
                        &l.id,
                        "3D transforms require object-transform-3d.v1",
                    )?;
                    require(
                        self.required_features.iter().any(|f| f == "scene-3d.v1")
                            || l.source.as_ref().is_some_and(|id| {
                                self.assets.iter().any(|a| &a.id == id && a.kind == "mesh")
                            }),
                        "INVALID_VALUE",
                        &l.id,
                        "3D controls require a scene layer or mesh source",
                    )?;
                    require(
                        object
                            .position
                            .iter()
                            .chain(&object.rotation)
                            .all(|v| v.is_finite() && v.abs() <= 1e6)
                            && object
                                .scale
                                .iter()
                                .all(|v| v.is_finite() && *v >= 0.000001 && *v <= 1000.),
                        "INVALID_VALUE",
                        &l.id,
                        "invalid 3D transform",
                    )?;
                }
                let transformed = !l.transform.is_default()
                    || l.tracks
                        .iter()
                        .any(|t| ["anchor", "scale", "rotation"].contains(&t.property.as_str()));
                require(
                    !transformed
                        || self
                            .required_features
                            .iter()
                            .any(|f| f == "transform-2d.v1"),
                    "MISSING_FEATURE",
                    &l.id,
                    "transform requires transform-2d.v1",
                )?;
                property_value("rotation", &serde_json::json!(l.transform.rotation))?;
                property_value("scale", &serde_json::json!(l.transform.scale))?;
                property_value("anchor", &serde_json::json!(l.transform.anchor))?;
                require(
                    l.effects.len() <= 16,
                    "LIMIT_EXCEEDED",
                    &l.id,
                    "at most 16 effects per layer",
                )?;
                require(
                    l.effects.is_empty()
                        || self
                            .required_features
                            .iter()
                            .any(|f| f == "color-effects.v1"),
                    "MISSING_FEATURE",
                    &l.id,
                    "effects require color-effects.v1",
                )?;
                for effect in &l.effects {
                    require(
                        !crate::effects::extended(effect)
                            || self
                                .required_features
                                .iter()
                                .any(|f| f == "image-effects.v1"),
                        "MISSING_FEATURE",
                        &l.id,
                        "image effects require image-effects.v1",
                    )?;
                    require(
                        crate::effects::valid(effect),
                        "INVALID_VALUE",
                        &l.id,
                        "invalid effect type or amount",
                    )?;
                }
                let mut properties = HashSet::new();
                for t in &l.tracks {
                    require(
                        object_property(&t.property).is_none()
                            || self.required_features.iter().any(|f| f == "animated-3d.v1"),
                        "MISSING_FEATURE",
                        &l.id,
                        "3D tracks require animated-3d.v1",
                    )?;
                    require(
                        (PROPERTIES.contains(&t.property.as_str())
                            || (object_property(&t.property).is_some()
                                && l.object_transform.is_some()))
                            && ["linear", "smooth", "hold", "weighted"]
                                .contains(&t.interpolation.as_str()),
                        "UNSUPPORTED_FEATURE",
                        &l.id,
                        "only linear, smooth, hold or weighted transform/opacity tracks",
                    )?;
                    require(
                        t.interpolation == "linear"
                            || self
                                .required_features
                                .iter()
                                .any(|f| f == "eased-tracks.v1"),
                        "MISSING_FEATURE",
                        &l.id,
                        "nonlinear tracks require eased-tracks.v1",
                    )?;
                    require(
                        properties.insert(&t.property) && !t.keys.is_empty(),
                        "INVALID_TRACK",
                        &l.id,
                        "one nonempty track per property",
                    )?;
                    key_count += t.keys.len();
                    require(
                        key_count <= MAX_KEYS,
                        "LIMIT_EXCEEDED",
                        "keys",
                        "total keys exceed 4096",
                    )?;
                    require(
                        (t.interpolation != "weighted"
                            && t.keys.iter().all(|k| k.tangents.is_none()))
                            || self
                                .required_features
                                .iter()
                                .any(|f| f == "weighted-tangents.v1"),
                        "MISSING_FEATURE",
                        &l.id,
                        "weighted tangents require weighted-tangents.v1",
                    )?;
                    let mut previous: Option<Time> = None;
                    for k in &t.keys {
                        if let Some(handles) = k.tangents {
                            require(
                                handles
                                    .incoming
                                    .into_iter()
                                    .chain(handles.outgoing)
                                    .all(|v| v.is_finite() && (0.0..=1.0).contains(&v)),
                                "INVALID_TANGENT",
                                &l.id,
                                "tangent time and value weights must be finite in [0,1]",
                            )?;
                        }
                        let time = k.time.validated()?;
                        require(
                            if l.timing.is_some() {
                                time.seconds().abs() <= 86400.
                            } else {
                                time.num >= 0 && !time.compare(c.duration).is_gt()
                            },
                            "INVALID_TIME",
                            &l.id,
                            "key must be in [0,duration]",
                        )?;
                        if let Some(p) = previous {
                            require(
                                time.compare(p).is_gt(),
                                "INVALID_TRACK",
                                &l.id,
                                "key times must strictly increase",
                            )?;
                        }
                        previous = Some(time);
                        property_value(&t.property, &k.value)?;
                    }
                }
            }
        }
        self.validate_composition_graph()?;
        let bytes = serde_json::to_vec(self)
            .map_err(|e| error("INVALID_DOCUMENT", "document", &e.to_string()))?;
        require(
            bytes.len() <= MAX_JSON_BYTES,
            "LIMIT_EXCEEDED",
            "document",
            "serialized document exceeds 1 MiB",
        )
    }
    pub fn serialize(&self) -> Result<Vec<u8>> {
        self.validate()?;
        let bytes = serde_json::to_vec(self)
            .map_err(|e| error("INVALID_DOCUMENT", "document", &e.to_string()))?;
        Ok(bytes)
    }
}
