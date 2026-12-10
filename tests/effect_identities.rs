use aetherflow_headless::{document::Document, editor, effects};

fn document_with_effect() -> Document {
    let mut doc = editor::blank();
    doc.composition_mut().layers[0]
        .effects
        .push(effects::default_effect("exposure"));
    editor::feature(&mut doc, "color-effects.v1");
    doc
}

#[test]
fn legacy_effects_round_trip_without_synthesizing_identity() {
    let doc = document_with_effect();
    doc.validate().unwrap();
    let bytes = doc.serialize().unwrap();
    let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let effects = json["compositions"][0]["layers"][0]["effects"]
        .as_array()
        .unwrap();
    assert!(effects[0].get("id").is_none());
    assert!(!doc
        .required_features
        .iter()
        .any(|feature| feature == "effect-identities.v1"));
    assert_eq!(Document::parse(&bytes).unwrap(), doc);
}

#[test]
fn identity_feature_requires_unique_ids_per_layer_and_allows_cross_layer_reuse() {
    let mut doc = document_with_effect();
    doc.composition_mut().layers[0].effects[0].id = Some("effect-example".into());
    editor::feature(&mut doc, "effect-identities.v1");
    doc.validate().unwrap();

    let mut other = doc.composition().layers[0].clone();
    other.id = "layer-other".into();
    doc.composition_mut().layers.push(other.clone());
    doc.composition_mut().layer_order.push(other.id);
    doc.validate().unwrap();

    let mut duplicate = doc.clone();
    let mut same_layer_duplicate = duplicate.composition().layers[0].effects[0].clone();
    same_layer_duplicate.id = duplicate.composition().layers[0].effects[0].id.clone();
    duplicate.composition_mut().layers[0]
        .effects
        .push(same_layer_duplicate);
    let error = duplicate.validate().unwrap_err();
    assert_eq!(error.code, "DUPLICATE_ID");
}

#[test]
fn effect_identity_feature_is_required_when_any_layer_effect_has_an_id() {
    let mut doc = document_with_effect();
    doc.composition_mut().layers[0].effects[0].id = Some("effect-one".into());
    let error = doc.validate().unwrap_err();
    assert_eq!(error.code, "MISSING_FEATURE");
    assert!(error.message.contains("effect-identities.v1"));
}

#[test]
fn assigning_effect_ids_preserves_existing_values_and_allocates_distinct_fresh_ids() {
    let mut doc = document_with_effect();
    let layer = &mut doc.composition_mut().layers[0];
    layer.effects.push(layer.effects[0].clone());
    assert!(editor::ensure_effect_ids(layer));
    let first = layer.effects[0].id.clone().unwrap();
    let second = layer.effects[1].id.clone().unwrap();
    assert_ne!(first, second);
    assert!(!editor::ensure_effect_ids(layer));
    editor::feature(&mut doc, "effect-identities.v1");
    doc.validate().unwrap();
}
