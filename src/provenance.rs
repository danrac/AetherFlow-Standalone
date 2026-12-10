//! Render-to-project links. Metadata is a locator, never embedded executable content.
use crate::{document::Document, error, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;
pub const EXT: &str = "org.aetherflow.render-origin";
pub const PNG_KEY: &str = "AetherFlow.Project";
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Origin {
    pub format: String,
    pub version: u32,
    pub project_path: String,
    pub composition: String,
}
impl Origin {
    pub fn validate(&self) -> Result<()> {
        if self.format != "aetherflow.render-origin"
            || self.version != 1
            || self.project_path.len() > 4096
            || self.project_path.contains('\0')
            || !Path::new(&self.project_path).is_absolute()
            || self.composition.len() > 256
        {
            return Err(error(
                "INVALID_METADATA",
                "render origin",
                "Unsupported or invalid project locator",
            ));
        }
        Ok(())
    }
}
pub fn attach(doc: &mut Document, path: &Path, enabled: bool) {
    doc.extensions.remove(EXT);
    if enabled && path.is_file() {
        if let Ok(path) = path.canonicalize() {
            let origin = Origin {
                format: "aetherflow.render-origin".into(),
                version: 1,
                project_path: path.display().to_string(),
                composition: doc.composition().id.clone(),
            };
            if origin.validate().is_ok() {
                doc.extensions
                    .insert(EXT.into(), serde_json::to_value(origin).unwrap());
            }
        }
    }
}
pub fn get(doc: &Document) -> Option<Origin> {
    let origin: Origin = serde_json::from_value(doc.extensions.get(EXT)?.clone()).ok()?;
    origin.validate().ok()?;
    Some(origin)
}
pub fn from_render(path: &Path) -> Result<Origin> {
    let fail = |e: String| error("RENDER_METADATA", "project link", &e);
    let text = if path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("png"))
    {
        let file = std::fs::File::open(path).map_err(|e| fail(e.to_string()))?;
        let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
        decoder.set_limits(png::Limits {
            bytes: 8 * 1024 * 1024,
        });
        let reader = decoder.read_info().map_err(|e| fail(e.to_string()))?;
        reader
            .info()
            .utf8_text
            .iter()
            .find(|c| c.keyword == PNG_KEY)
            .ok_or_else(|| fail("No AetherFlow project link in this PNG".into()))?
            .get_text()
            .map_err(|e| fail(e.to_string()))?
    } else if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("exr"))
    {
        let meta =
            exr::meta::MetaData::read_from_file(path, false).map_err(|e| fail(e.to_string()))?;
        meta.headers
            .iter()
            .find_map(|h| {
                h.own_attributes
                    .other
                    .get(&exr::prelude::Text::from(PNG_KEY))
            })
            .and_then(|v| match v {
                exr::meta::attribute::AttributeValue::Text(t) => Some(t.to_string()),
                _ => None,
            })
            .ok_or_else(|| fail("No AetherFlow project link in this EXR".into()))?
    } else {
        String::from_utf8(crate::media::run_helper(&[
            "project-origin".into(),
            path.display().to_string(),
        ])?)
        .map_err(|e| fail(e.to_string()))?
    };
    if text.len() > 8192 {
        return Err(fail("Project link exceeds metadata limit".into()));
    }
    let origin: Origin = serde_json::from_str(&text).map_err(|e| fail(e.to_string()))?;
    origin.validate()?;
    Ok(origin)
}
