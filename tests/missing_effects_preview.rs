use aetherflow_headless as af;
use std::collections::BTreeSet;
#[test]
fn opaque_missing_numeric_effect_roundtrips_and_explicit_mute(){
 let mut doc=af::editor::blank();af::editor::feature(&mut doc,"image-effects.v1");af::editor::feature(&mut doc,"color-effects.v1");
 let mut effect=af::effects::new_effect("invert");effect.kind="com.artist.missing-filter".into();effect.params.insert("custom_amount".into(),2.4);
 doc.composition_mut().layers[0].effects.push(effect.clone());doc.validate().unwrap();
 let encoded=serde_json::to_vec(&doc).unwrap();let reopened=af::document::Document::parse(&encoded).unwrap();
 assert_eq!(reopened,doc);let (effective,missing)=af::missing_effects::effective_preview(&doc);
 assert_eq!(missing.len(),1);assert!(missing[0].location.contains(&doc.composition().layers[0].name));
 let effective=effective.unwrap();assert!(!effective.composition().layers[0].effects[0].enabled);assert_eq!(doc.composition().layers[0].effects[0],effect);effective.validate().unwrap();
 assert_eq!(af::missing_effects::require_available(&doc).unwrap_err().code,"MISSING_EFFECT_PACKAGES");
 assert!(af::missing_effects::require_available(&effective).is_ok());
}
#[test]
fn legacy_host_reference_fallback_preserved_without_registry(){
 // One actual host reference pixel test, no GPU dispatch or package loading.
 let mut image=af::render::Image{role:af::render::ImageRole::Color,width:1,height:1,
  time:af::document::Time::new(0,1).unwrap(),pixels:vec![[0.2,0.3,0.4,1.0]]};
 let mut invert=af::effects::default_effect("invert");invert.amount=1.;
 af::effects::try_apply_precision(&mut image,&[invert.clone()],false).unwrap();
 assert_eq!(image.pixels,vec![[0.8,0.7,0.6,1.0]]);
 let mut doc=af::editor::blank();af::editor::feature(&mut doc,"image-effects.v1");af::editor::feature(&mut doc,"color-effects.v1");
 doc.composition_mut().layers[0].effects.push(invert);
 let items=af::missing_effects::report(&doc);
 // The CPU reference route above remains usable. Production GPU aliases are
 // classified independently and must not silently fall back to CPU pixels.
 if af::gpu_effects::is_gpu_effect("invert") && !af::plugin_api::external_replacement_is_enabled_for_legacy_effect("invert"){
  assert_eq!(items.len(),1);assert_eq!(items[0].package,"studio.aetherflow.invert");
 }else{assert!(items.is_empty())}
}
