use crate::{
    document::{Key, Layer, Time, Track},
    Result,
};
pub fn axis(property: &str) -> Option<(&'static str, usize)> {
    match property {
        "positionX" => Some(("position", 0)),
        "positionY" => Some(("position", 1)),
        "scaleX" => Some(("scale", 0)),
        "scaleY" => Some(("scale", 1)),
        _ => None,
    }
}
pub fn names(property: &str) -> Option<[&'static str; 2]> {
    match property {
        "position" => Some(["positionX", "positionY"]),
        "scale" => Some(["scaleX", "scaleY"]),
        _ => None,
    }
}
pub fn has_spatial(track:&Track)->bool{crate::spatial_path::has_spatial(track)}
pub fn can_split(layer:&Layer,property:&str)->bool{
    !layer.tracks.iter().any(|t|t.property==property&&has_spatial(t))
}
pub fn split(layer: &mut Layer, property: &str) -> Result<()> {
    if !can_split(layer,property){return Err(crate::error("SPATIAL_PATH_ERROR",property,"Remove spatial Motion Path handles before separating dimensions"));}
    if let Some(names) = names(property) {
        if let Some(index) = layer.tracks.iter().position(|t| t.property == property) {
            let track = layer.tracks.remove(index);
            for (axis, name) in names.into_iter().enumerate() {
                if layer.tracks.iter().any(|t| t.property == name) {
                    continue;
                }
                let mut t = track.clone();
                t.property = name.into();
                for key in &mut t.keys {
                    key.value = key.value[axis].clone();
                }
                layer.tracks.push(t);
            }
        }
    }
    Ok(())
}
pub fn edit(
    layer: &mut Layer,
    property: &str,
    value: &serde_json::Value,
    time: Time,
    force_key: bool,
) -> Result<()> {
    crate::document::property_value(property, value)?;
    if let Some(names) = names(property) {
        for (index, name) in names.into_iter().enumerate() {
            edit(layer, name, &value[index], time, force_key)?;
        }
        return Ok(());
    }
    let (base, index) = axis(property)
        .ok_or_else(|| crate::error("INVALID_PROPERTY", property, "not a separated dimension"))?;
    split(layer, base)?;
    if force_key || layer.tracks.iter().any(|t| t.property == property) {
        let mut track = layer
            .tracks
            .iter()
            .find(|t| t.property == property)
            .cloned()
            .unwrap_or(Track {
                property: property.into(),
                interpolation: "linear".into(),
                keys: vec![],
            });
        let tangents = track
            .keys
            .iter()
            .find(|k| k.time.compare(time).is_eq())
            .and_then(|k| k.tangents);
        track.keys.retain(|k| !k.time.compare(time).is_eq());
        track.keys.push(Key {
            time,
            value: value.clone(),
            tangents,
        });
        track.keys.sort_by(|a, b| a.time.compare(b.time));
        layer.tracks.retain(|t| t.property != property);
        layer.tracks.push(track);
    } else if base == "position" {
        layer.position[index] = value.as_f64().unwrap();
    } else {
        layer.transform.scale[index] = value.as_f64().unwrap();
    }
    Ok(())
}
