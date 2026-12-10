//! Timeline annotations; layer times are relative to the layer start.
use crate::{
    document::{Document, Time},
    error, Result,
};
use serde::{Deserialize, Serialize};
pub const EXT: &str = "org.aetherflow.markers";
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Marker {
    pub id: u64,
    pub composition: String,
    pub layer: Option<String>,
    pub time: Time,
    pub label: String,
}
pub fn read(doc: &Document) -> Vec<Marker> {
    doc.extensions
        .get(EXT)
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default()
}
pub fn store(doc: &mut Document, markers: &[Marker]) -> Result<()> {
    let mut next = doc.clone();
    next.extensions.insert(
        EXT.into(),
        serde_json::to_value(markers).map_err(|e| error("INVALID_MARKERS", EXT, &e.to_string()))?,
    );
    validate(&next)?;
    *doc = next;
    Ok(())
}
pub fn validate(doc: &Document) -> Result<()> {
    let Some(v) = doc.extensions.get(EXT) else {
        return Ok(());
    };
    let markers: Vec<Marker> = serde_json::from_value(v.clone())
        .map_err(|e| error("INVALID_MARKERS", EXT, &e.to_string()))?;
    let mut ids = std::collections::BTreeSet::new();
    if markers.len() > 4096 {
        return Err(error("INVALID_MARKERS", EXT, "marker limit exceeded"));
    }
    for m in markers {
        if m.id == u64::MAX
            || !ids.insert(m.id)
            || m.label.len() > 512
            || m.composition.is_empty()
            || m.time.den <= 0
            || m.time.seconds().abs() > 86400.
        {
            return Err(error("INVALID_MARKERS", EXT, "invalid marker"));
        }
    }
    Ok(())
}
