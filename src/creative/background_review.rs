//! Measured placement and stacking repair for an authored canvas fill.
use crate::document::{Composition, Document};
use serde_json::{Value,json};

pub(crate) fn expected_repair(document:&Document, comp:&Composition)->Option<Value> {
    let has_text=comp.layers.iter().any(|l| l.visible && l.source.as_deref()
        .and_then(|id| crate::text::source(document,id))
        .is_some_and(|text|!text.content.trim().is_empty()));
    if !has_text { return None; }
    let width=f64::from(comp.width);
    let height=f64::from(comp.height);
    let mut layers=comp.layers.iter().filter(|l| {
        let declared=l.name.trim().to_ascii_lowercase();
        matches!(declared.as_str(),"background"|"backdrop"|"canvas background"|"composition background"|"full frame background")
            && l.kind=="solid" && l.visible && l.color_linear[3]>=1. && l.blend=="normal"
            && l.size[0]>=width && l.size[1]>=height
            && l.source.is_none() && l.shape.is_none() && l.path_style.is_none()
            && l.masks.is_empty() && l.effects.is_empty() && l.modifiers.is_empty()
            && l.expressions.is_empty() && l.matte.is_none() && !l.scene_3d && l.edge_feather==0.
            && l.transform.is_default() && crate::parenting::link(document,&l.id).is_none()
            && l.tracks.iter().all(|t|t.property=="opacity")
    });
    let layer=layers.next()?;
    if layers.next().is_some() {return None;}
    let saved=&comp.layer_order;
    if !saved.contains(&layer.id) {return None;}
    let mut commands=Vec::new();
    if layer.position!=[0.,0.] {
        commands.push(json!({"kind":"property","layer":layer.id,"property":"position","value":[0,0]}));
    }
    if layer.size!=[width,height] {
        commands.push(json!({"kind":"property","layer":layer.id,"property":"size","value":[width,height]}));
    }
    if saved.first()!=Some(&layer.id) {
        let order=std::iter::once(&layer.id)
            .chain(saved.iter().filter(|id|*id!=&layer.id)).collect::<Vec<_>>();
        commands.push(json!({"kind":"order","layers":order}));
    }
    if commands.is_empty() {return None;}
    Some(json!({"code":"DECLARED_CANVAS_BACKGROUND_MISPLACED","severity":"warning",
        "layerId":layer.id,"canvas":[comp.width,comp.height],"position":layer.position,
        "size":layer.size,"expected":"Fit the declared canvas fill to the actual canvas; keep it behind foreground layers. No other fields may change.",
        "repair":{"kind":"batch","operations":commands}}))
}
