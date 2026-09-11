//! Editable text source metadata, with portable outlined rendering material.
fn normal() -> String {
    "normal".into()
}
fn regular() -> u16 {
    400
}
pub const EXT: &str = "org.aetherflow.text";
fn default_stroke() -> [u8; 4] {
    [0, 0, 0, 255]
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct TextSource {
    pub source: Option<String>,
    pub content: String,
    pub font: String,
    pub size: f64,
    pub spacing: f64,
    pub color: [u8; 4],
    pub alignment: String,
    #[serde(default)]
    pub family: String,
    #[serde(default = "regular")]
    pub weight: u16,
    #[serde(default = "normal")]
    pub font_style: String,
    #[serde(default)]
    pub stroke_width: f64,
    #[serde(default = "default_stroke")]
    pub stroke: [u8; 4],
}
impl Default for TextSource {
    fn default() -> Self {
        Self {
            source: None,
            content: "Your text".into(),
            font: "/System/Library/Fonts/Supplemental/Arial.ttf".into(),
            size: 72.,
            spacing: 0.,
            color: [255; 4],
            alignment: "start".into(),
            family: String::new(),
            weight: 400,
            font_style: "normal".into(),
            stroke_width: 0.,
            stroke: [0, 0, 0, 255],
        }
    }
}

pub fn source(doc: &crate::document::Document, id: &str) -> Option<TextSource> {
    doc.extensions
        .get(EXT)?
        .get(id)
        .and_then(|v| serde_json::from_value(v.clone()).ok())
}
