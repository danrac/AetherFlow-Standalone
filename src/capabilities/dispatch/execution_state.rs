//! Read-only material state from the authoritative native document, never model history.
use crate::document::{Composition, Document};
use serde_json::{json, Value};

fn effective_motion(layer: &crate::document::Layer, duration: crate::document::Time, spatial_only: bool) -> bool {
    layer.visible && layer.tracks.iter().any(|track| {
        matches!(track.property.as_str(), "position" | "scale" | "rotation" | "opacity")
            && (!spatial_only || track.property != "opacity")
            && track.keys.windows(2).any(|keys|
                keys[0].time.compare(keys[1].time).is_lt()
                    && keys[0].time.num >= 0
                    && (if matches!(crate::evaluate::segment_interpolation(&track.interpolation, &keys[0], &keys[1]), Some(crate::evaluate::SegmentInterpolation::Hold)) { keys[1].time.compare(duration).is_lt() }
                       else { !keys[1].time.compare(duration).is_gt() })
                    && keys[0].value != keys[1].value)
    })
}

pub(super) fn inspect(
    document: &Document,
    composition: &Composition,
    layer: Option<&str>,
) -> Value {
    let sources: std::collections::BTreeSet<_> = composition
        .layers
        .iter()
        .filter_map(|l| l.source.as_deref())
        .collect();
    let assets: Vec<_> = document
        .assets
        .iter()
        .filter(|a| sources.contains(a.id.as_str()))
        .collect();
    let scope_fingerprint = crate::creative_knowledge::content_sha256(
        &serde_json::to_vec(&(composition, assets)).expect("validated native values"),
    );
    let target = if let Some(id) = layer {
        let found = composition.layers.iter().find(|l| l.id == id);
        let source = found
            .and_then(|l| l.source.as_ref())
            .and_then(|id| document.assets.iter().find(|a| &a.id == id));
        let fingerprint = crate::creative_knowledge::content_sha256(
            &serde_json::to_vec(&(composition.id.as_str(), id, found, source))
                .expect("validated native target"),
        );
        json!({"scope":"layer","layerId":id,"exists":found.is_some(),"fingerprint":fingerprint,"authored":found.map(|l|json!({"name":l.name,"position":l.position,"size":l.size,"visible":l.visible,"opacity":l.opacity,"sourceId":l.source}))})
    } else {
        json!({"scope":"composition","exists":true,"fingerprint":scope_fingerprint})
    };
    let editable = composition.layer_order.iter().take(32).filter_map(|id|
        composition.layers.iter().find(|layer| &layer.id == id)).map(|layer| json!({
            "id":layer.id,"name":layer.name,
            "visualFingerprint": ({
                let mut v=serde_json::to_value(layer).expect("native layer");v.as_object_mut().unwrap().remove("name");
                let source=layer.source.as_ref().and_then(|id|document.assets.iter().find(|asset|&asset.id==id)).map(|asset|{let mut value=serde_json::to_value(asset).unwrap();value.as_object_mut().unwrap().remove("name");value});
                crate::creative_knowledge::content_sha256(&serde_json::to_vec(&(v,source)).expect("native visual fingerprint"))
            }),
            "editableText":layer.source.as_deref().is_some_and(|id| crate::text::source(document,id).is_some()),
            "canAnimate2d":!layer.scene_3d && layer.camera.is_none() && layer.light.is_none(),
            "positionAnimated":layer.tracks.iter().any(|track| track.property=="position")
                || layer.expressions.contains_key("position"),
            "effectiveMotion":effective_motion(layer, composition.duration, false),
            "effectiveSpatialMotion":effective_motion(layer, composition.duration, true),
            "positionPx":layer.position,"sizePx":layer.size,
            "geometryBoundsAtFrame0":crate::evaluate::frame_time(composition,0).ok().and_then(|time| {
                if layer.scene_3d || layer.camera.is_some() || layer.light.is_some(){return None;}
                let world=crate::parenting::world(document,layer,time).ok()?;
                let size=crate::evaluate::source_material(document,layer).0;
                let corners=[[0.,0.],[size[0],0.],[size[0],size[1]],[0.,size[1]]].map(|p|crate::parenting::point(world,p));
                Some([corners.iter().map(|p|p[0]).fold(f64::INFINITY,f64::min),corners.iter().map(|p|p[1]).fold(f64::INFINITY,f64::min),corners.iter().map(|p|p[0]).fold(f64::NEG_INFINITY,f64::max),corners.iter().map(|p|p[1]).fold(f64::NEG_INFINITY,f64::max)])
            }),
            "inkBoundsAtFrame0":layer.source.as_deref().and_then(|id|crate::text::source(document,id)).and_then(|_|crate::production::text_bounds(document,&composition.id,&layer.id,0).ok()).map(|v|v["compositionInkBounds"].clone()),
            "boundsNote":"geometry xyxy, text ink xywh; unmasked source bounds, not visible-pixel occlusion",
            "anchorPx":if layer.spatial_coordinates {layer.spatial_anchor} else {layer.transform.anchor},
            "scale":layer.transform.scale,"rotationDegrees":layer.transform.rotation,"visible":layer.visible,
            "opacity":layer.opacity,"colorLinear":layer.color_linear,
            "effectStack":layer.effects.iter().take(8).map(|effect|json!({"kind":effect.kind,"enabled":effect.enabled})).collect::<Vec<_>>(),
            "effectStackOmitted":layer.effects.len().saturating_sub(8),
            "textSource":layer.source.as_deref().and_then(|id|crate::text::source(document,id)).map(|text|json!({
                "content":text.content.chars().take(256).collect::<String>(),"contentSha256":crate::creative_knowledge::content_sha256(text.content.as_bytes()),
                "fontFamily":text.family,"fontSizePx":text.size,"trackingPx":text.spacing,"weight":text.weight,"colorRgba8":text.color,"provisionalStyleFingerprint":({let mut v=serde_json::to_value(&text).expect("native text");let obj=v.as_object_mut().unwrap();obj.remove("color");obj.remove("source");crate::creative_knowledge::content_sha256(&serde_json::to_vec(&v).unwrap())})
            })),
            "signalVector":layer.shape.as_ref().is_some_and(|shape|
                matches!(shape.kind.as_str(),"polygon"|"bezier") && shape.points.len()>=5)
    })).collect::<Vec<_>>();
    json!({"editableLayers":editable,"compositionId":composition.id,"scopeFingerprint":scope_fingerprint,"target":target,"inventory":{"ids":composition.layer_order.iter().take(32).collect::<Vec<_>>(),"complete":composition.layers.len()<=32,"omittedLayerCount":composition.layers.len().saturating_sub(32),"meaning":"Omitted inventory is unknown, not evidence that a layer is missing. target.exists is an exact native lookup."},"settings":{"width":composition.width,"height":composition.height,"fps":composition.fps,"duration":composition.duration,"timeUnits":"duration num/den is seconds; fps num/den is frames per second"}})
}
