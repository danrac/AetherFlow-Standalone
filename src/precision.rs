//! Versioned working precision. Integer modes round at composition/effect boundaries.
use crate::{document::Document, error, render::Image, Result};
pub const EXT: &str = "org.aetherflow.precision";
pub fn depth(doc: &Document) -> u32 {
    doc.extensions
        .get(EXT)
        .and_then(|v| v["bpc"].as_u64())
        .unwrap_or(32) as u32
}
pub fn explicit(doc: &Document) -> bool {
    doc.extensions.contains_key(EXT)
}
pub fn hdr(doc: &Document) -> bool {
    explicit(doc) && depth(doc) == 32
}
pub fn set(doc: &mut Document, bpc: u32) -> Result<()> {
    if ![8, 16, 32].contains(&bpc) {
        return Err(error("INVALID_VALUE", EXT, "Choose 8, 16 or 32 bpc"));
    }
    doc.extensions
        .insert(EXT.into(), serde_json::json!({"version":1,"bpc":bpc}));
    crate::editor::feature(doc, "working-precision.v1");
    Ok(())
}
pub fn validate(doc: &Document) -> Result<()> {
    if let Some(v) = doc.extensions.get(EXT) {
        if v["version"] != 1
            || ![8, 16, 32].iter().any(|b| v["bpc"] == *b)
            || !doc
                .required_features
                .iter()
                .any(|f| f == "working-precision.v1")
        {
            return Err(error(
                "INVALID_VALUE",
                EXT,
                "Invalid working precision or missing feature",
            ));
        }
    }
    Ok(())
}
pub fn pixel(doc: &Document, p: &mut [f32; 4]) {
    let bits = depth(doc);
    if bits == 32 {
        return;
    }
    let levels = if bits == 8 { 255. } else { 65535. };
    let old_alpha = p[3].clamp(0., 1.);
    let alpha = (old_alpha * levels).round() / levels;
    for c in &mut p[..3] {
        let straight = if old_alpha > 0. { *c / old_alpha } else { 0. };
        *c = (straight.clamp(0., 1.) * levels).round() / levels * alpha;
    }
    p[3] = alpha;
}
pub fn image(doc: &Document, image: &mut Image) {
    if depth(doc) != 32 {
        crate::render::record_cpu_precision_image();
        for p in &mut image.pixels {
            pixel(doc, p);
        }
    }
}
