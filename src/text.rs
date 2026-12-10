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
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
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

fn xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
pub fn outlined_text(
    draft: &TextSource,
    width: u32,
    height: u32,
) -> std::result::Result<String, String> {
    if draft.content.trim().is_empty() {
        return Ok(format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"1\" height=\"{}\"/>",
            draft.size.ceil().max(1.)
        ));
    }
    if draft.content.len() > 16384 {
        return Err("Enter 1–16,384 bytes of text".into());
    }
    let mut options = resvg::usvg::Options::default();
    options.fontdb_mut().load_font_data(
        std::fs::read(&draft.font).map_err(|e| format!("Choose a readable font: {e}"))?,
    );
    let detected_family = options
        .fontdb
        .faces()
        .next()
        .and_then(|f| f.families.first())
        .map(|(name, _)| name.clone())
        .ok_or("No usable font in this file")?;
    let family = if draft.family.is_empty() {
        detected_family
    } else {
        draft.family.clone()
    };
    let x = match draft.alignment.as_str() {
        "middle" => width as f64 / 2.,
        "end" => width as f64,
        _ => 0.,
    };
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\"><g font-family=\"{}\" font-size=\"{}\" letter-spacing=\"{}\" fill=\"#{:02x}{:02x}{:02x}\" fill-opacity=\"{}\" text-anchor=\"{}\">",
        xml(&family),
        draft.size,
        draft.spacing,
        draft.color[0],
        draft.color[1],
        draft.color[2],
        draft.color[3] as f64 / 255.,
        draft.alignment
    );
    for (i, line) in draft.content.lines().enumerate() {
        svg.push_str(&format!(
            "<text x=\"{x}\" y=\"{}\">{}</text>",
            draft.size * (1. + i as f64 * 1.2),
            xml(line)
        ));
    }
    svg.push_str("</g></svg>");
    svg = svg.replacen(
        "<g ",
        &format!(
            "<g font-weight=\"{}\" font-style=\"{}\" ",
            draft.weight,
            xml(&draft.font_style)
        ),
        1,
    );
    svg=svg.replacen("<g ",&format!("<g stroke=\"#{:02x}{:02x}{:02x}\" stroke-opacity=\"{}\" stroke-width=\"{}\" paint-order=\"stroke fill\" ",draft.stroke[0],draft.stroke[1],draft.stroke[2],draft.stroke[3] as f64/255.,draft.stroke_width),1);
    let tree =
        resvg::usvg::Tree::from_data_nested(svg.as_bytes(), &options).map_err(|e| e.to_string())?;
    let bounds = tree.root().abs_stroke_bounding_box();
    let w = bounds.width().ceil().max(1.);
    let h = bounds.height().ceil().max(1.);
    if w > 1920. || h > 1080. {
        return Err(
            "Text bounds exceed the current 1920 × 1080 source limit; reduce size or wrap the text"
                .into(),
        );
    }
    let outlined = tree.to_string(&resvg::usvg::WriteOptions::default());
    let start = outlined.find('>').ok_or("Invalid SVG")? + 1;
    let end = outlined.rfind("</svg>").ok_or("Invalid SVG")?;
    Ok(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"{} {} {w} {h}\">{}</svg>",
        bounds.x(),
        bounds.y(),
        &outlined[start..end]
    ))
}
