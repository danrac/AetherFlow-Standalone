//! Phase-specific readable-title metric from actual native render pairs and
//! independent glyph-core alpha. This is not a universal aesthetic standard.
//! A low or unavailable reading is never promoted to an approval by a model.
use serde_json::{Value, json};

pub const MAX_TITLES: usize = 4;
pub const MAX_UNIQUE_FRAMES: usize = 3;
pub(crate) fn unavailable(id: &str, frame: i64, reason: &str) -> Value {
    json!({"layerId":id,"frame":frame,"status":"unavailable","reason":reason})
}

/// Inputs are identically sized PNGs: actual composite, composite with only
/// target omitted, and target's unmasked native glyph alpha on transparency.
/// Work in display sRGB relative luminance, include unchanged core pixels at
/// ratio 1, and reject insufficient opaque samples rather than assuming a
/// background color. Bounds and font names alone are not readability evidence.
pub(crate) fn measure(
    id: &str,
    frame: i64,
    threshold: f64,
    current: &[u8],
    background: &[u8],
    mask: &[u8],
) -> Value {
    let decode = |b: &[u8]| {
        image::load_from_memory_with_format(b, image::ImageFormat::Png).map(|i| i.to_rgba8())
    };
    let (Ok(current), Ok(background), Ok(mask)) =
        (decode(current), decode(background), decode(mask))
    else {
        return unavailable(id, frame, "Native contrast image decode failed");
    };
    if current.dimensions() != background.dimensions() || current.dimensions() != mask.dimensions()
    {
        return unavailable(id, frame, "Native contrast sample extents differ");
    }
    let linear = |v: u8| {
        let n = f64::from(v) / 255.;
        if n <= 0.04045 {
            n / 12.92
        } else {
            ((n + 0.055) / 1.055).powf(2.4)
        }
    };
    let lum =
        |v: &image::Rgba<u8>| 0.2126 * linear(v[0]) + 0.7152 * linear(v[1]) + 0.0722 * linear(v[2]);
    let mut glyph_core = 0usize;
    let mut changed = 0usize;
    let mut strong = 0usize;
    let mut ratios = Vec::new();
    for ((px, bg), glyph) in current.pixels().zip(background.pixels()).zip(mask.pixels()) {
        // Ignore antialias fringe; actual native glyph coverage, not a nominal
        // bounding rectangle. Unchanged pixels inside core reduce coverage.
        if glyph[3] < 217 {
            continue;
        }
        glyph_core += 1;
        if px[3] < 250 || bg[3] < 250 {
            continue;
        } // unknown display behind transparency
        let a = lum(px);
        let b = lum(bg);
        let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
        ratios.push(ratio);
        if (0..3).any(|i| px[i].abs_diff(bg[i]) >= 2) {
            changed += 1;
        }
        if ratio >= threshold {
            strong += 1;
        }
    }
    if glyph_core < 24 || ratios.len() * 5 < glyph_core * 4 {
        return unavailable(
            id,
            frame,
            "Insufficient opaque native glyph-core coverage to measure contrast",
        );
    }
    ratios.sort_by(f64::total_cmp);
    let median = if ratios.len() % 2 == 0 {
        (ratios[ratios.len() / 2 - 1] + ratios[ratios.len() / 2]) / 2.
    } else {
        ratios[ratios.len() / 2]
    };
    let coverage = changed as f64 / glyph_core as f64;
    let threshold_fraction = strong as f64 / glyph_core as f64;
    let pass = median >= threshold && coverage >= 0.70 && threshold_fraction >= 0.50;
    json!({"layerId":id,"frame":frame,"status":if pass{"pass"}else{"fail"},"medianContrast":median,"minimumContrast":threshold,"glyphCorePixels":glyph_core,"opaquePairPixels":ratios.len(),"changedCoverage":coverage,"thresholdCoverage":threshold_fraction,"minimumChangedCoverage":0.70,"minimumThresholdCoverage":0.50,"meaning":"Native paired contrast and glyph core coverage; not OCR or a guarantee of readable typography. Provisional title only."})
}

pub(crate) fn report(records: Vec<Value>) -> Value {
    let status = if records.iter().any(|v| v["status"] == "fail") {
        "fail"
    } else if records.iter().any(|v| v["status"] != "pass") {
        "unavailable"
    } else if records.is_empty() {
        "notApplicable"
    } else {
        "pass"
    };
    json!({"status":status,"records":records})
}

/// Canvas geometry is objective; a left-offset layout may still be the best
/// creative choice. Title safe is explicitly a reference inset, not UI prefs.
pub(crate) fn geometry_fact(
    id: &str,
    frame: i64,
    canvas: [u32; 2],
    bounds: Option<[f64; 4]>,
    weight: u16,
) -> Value {
    let Some([x, y, width, height]) =
        bounds.filter(|b| b.iter().all(|v| v.is_finite()) && b[2] > 0. && b[3] > 0.)
    else {
        return json!({"layerId":id,"frame":frame,"declaredFontWeight":weight,"horizontalCenter":"unavailable","verticalCenter":"unavailable","canvasBounds":"unavailable","titleSafeReference":"unavailable"});
    };
    let w = f64::from(canvas[0]);
    let h = f64::from(canvas[1]);
    let center = [x + width / 2., y + height / 2.];
    let normalized = [center[0] / w, center[1] / h];
    let offset = [center[0] - w / 2., center[1] - h / 2.];
    let classify = |value: f64, low: &str, high: &str| {
        if value < 0.49 {
            low.to_owned()
        } else if value > 0.51 {
            high.to_owned()
        } else {
            "centered".into()
        }
    };
    let inside = |left: f64, top: f64, right: f64, bottom: f64| {
        x >= left && y >= top && x + width <= right && y + height <= bottom
    };
    json!({"layerId":id,"frame":frame,"declaredFontWeight":weight,"canvasSizePx":canvas,"inkBoundsXyxyPx":[x,y,x+width,y+height],"normalizedCenter":normalized,"centerOffsetPx":offset,"centerToleranceNormalized":0.01,"horizontalCenter":classify(normalized[0],"leftOfCenter","rightOfCenter"),"verticalCenter":classify(normalized[1],"aboveCenter","belowCenter"),"canvasBounds":if inside(0.,0.,w,h){"inside"}else{"outside"},"titleSafeReference":if inside(w*0.1,h*0.1,w*0.9,h*0.9){"inside"}else{"outside"},"titleSafeReferenceBoundsPx":[w*0.1,h*0.1,w*0.9,h*0.9],"meaning":"Unmasked native text outline bounds (not final visible-pixel occlusion). Center classifications compare ink center with canvas midpoint at 1% tolerance, not an aesthetic score. Title safe reference is a 10% inset, not artist preferences or mandatory placement."})
}
const CLAIM_FIELDS: [&str; 5] = [
    "horizontalCenter",
    "verticalCenter",
    "canvasBounds",
    "titleSafeReference",
    "declaredFontWeight",
];
pub(crate) fn geometry_contradictions(facts: &Value, claims: &Value) -> Vec<Value> {
    let Some(expected) = facts.as_array() else {
        return vec![json!({"reason":"Missing host geometry evidence"})];
    };
    let Some(reported) = claims.as_array() else {
        return vec![json!({"reason":"Missing typed geometry observations"})];
    };
    let mut issues = Vec::new();
    for fact in expected {
        let matches = reported
            .iter()
            .filter(|r| r["layerId"] == fact["layerId"])
            .collect::<Vec<_>>();
        if matches.len() != 1 {
            issues.push(json!({"layerId":fact["layerId"],"reason":"Expected exactly one claim for measured title ID"}));
            continue;
        }
        for field in CLAIM_FIELDS {
            if matches[0][field] != fact[field] {
                issues.push(json!({"layerId":fact["layerId"],"field":field,"claimed":matches[0][field],"measured":fact[field]}));
            }
        }
    }
    for claim in reported {
        if !expected.iter().any(|v| v["layerId"] == claim["layerId"]) {
            issues.push(json!({"layerId":claim["layerId"],"reason":"Invented geometry identity"}));
        }
    }
    issues.truncate(12);
    issues
}

#[cfg(test)]
mod tests {
    use super::*;
    fn png(v: [u8; 4]) -> Vec<u8> {
        let mut cursor = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(image::ImageBuffer::from_pixel(32, 16, image::Rgba(v)))
            .write_to(&mut cursor, image::ImageFormat::Png)
            .unwrap();
        cursor.into_inner()
    }
    #[test]
    fn provisional_measurement_rejects_dark_title_and_unknown_backdrop() {
        let mask = png([255, 255, 255, 255]);
        let black = png([0, 0, 0, 255]);
        let dark = png([28, 30, 35, 255]);
        let white = png([240, 240, 240, 255]);
        let fail = measure("title", 0, 3., &dark, &black, &mask);
        assert_eq!(fail["status"], "fail");
        assert!(fail["medianContrast"].as_f64().unwrap() < 1.4);
        assert_eq!(
            measure("title", 0, 3., &white, &black, &mask)["status"],
            "pass"
        );
        assert_eq!(
            measure("title", 0, 3., &white, &png([0, 0, 0, 0]), &mask)["status"],
            "unavailable"
        );
        assert_eq!(
            measure("title", 0, 3., &black, &black, &mask)["status"],
            "fail"
        );
    }
}
