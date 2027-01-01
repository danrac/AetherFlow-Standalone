//! Artist-facing stock documents, deliberately separate from the stable
//! editor::demo/blank/new_project fixtures and saved-user-project loading.
use crate::{document::Document, editor, error, Result};

/// Intentionally file all native generated items in a stock document. This
/// is never called while opening, recovering or upgrading a user project.
fn file_stock_generated(doc: &mut Document) -> Result<()> {
    editor::materialize_sources(doc)?;
    // Stock creation is one transaction from an empty project. The normal
    // organizer understands mesh source items vs source-less camera/light
    // layer shortcuts and preserves existing folder membership.
    let mut before = doc.clone();
    before.assets.clear();
    for c in &mut before.compositions {
        c.layers.clear();
        c.layer_order.clear();
    }
    crate::project_folders::organize_generated_items(&before, doc)?;
    doc.validate()
}

/// Center an intentionally stock, plain 2D solid while preserving its exact
/// affine transform and position animation. A constant transform permits an
/// analytic translation of every position key, retaining interpolation and
/// tangents. Refuse animated rotation/scale/anchor here rather than silently
/// alter a more complex future template. Existing saved user docs untouched.
fn center_stock_solids(doc: &mut Document) -> Result<()> {
    let mut changed = false;
    for c in &mut doc.compositions {
        for l in &mut c.layers {
            if l.kind != "solid" || l.scene_3d || l.camera.is_some() || l.light.is_some() {
                continue;
            }
            if l.source.is_some()
                || l.spatial_coordinates
                || !l.expressions.is_empty()
                || l.tracks.iter().any(|t| {
                    !matches!(
                        t.property.as_str(),
                        "position" | "positionX" | "positionY" | "opacity"
                    )
                })
            {
                return Err(error("INVALID_STOCK_TEMPLATE",&l.id,"Stock pivot normalization requires plain 2D solids and constant rotation/scale/anchor"));
            }
            let center = l.size.map(|v| v * 0.5);
            let delta = crate::evaluate::world(center, [0., 0.], &l.transform);
            if l.transform.anchor == center {
                continue;
            }
            l.position[0] += delta[0];
            l.position[1] += delta[1];
            for t in &mut l.tracks {
                for k in &mut t.keys {
                    match t.property.as_str() {
                        "position" => {
                            let mut v: [f64; 2] =
                                serde_json::from_value(k.value.clone()).map_err(|_| {
                                    error(
                                        "INVALID_STOCK_TEMPLATE",
                                        &l.id,
                                        "Invalid stock position key",
                                    )
                                })?;
                            v[0] += delta[0];
                            v[1] += delta[1];
                            k.value = serde_json::json!(v);
                        }
                        "positionX" | "positionY" => {
                            let axis = usize::from(t.property == "positionY");
                            let v = k.value.as_f64().ok_or_else(|| {
                                error(
                                    "INVALID_STOCK_TEMPLATE",
                                    &l.id,
                                    "Invalid stock position axis key",
                                )
                            })?;
                            k.value = serde_json::json!(v + delta[axis]);
                        }
                        _ => {}
                    }
                }
            }
            l.transform.anchor = center;
            changed = true;
        }
    }
    if changed {
        editor::feature(doc, "transform-2d.v1");
    }
    doc.validate()
}

/// File > New retains the established blank composition and content, with
/// correct reusable source filing and centered pivot. The internal fixture
/// editor::new_project remains unchanged for headless clients and tests.
pub fn blank_project() -> Result<Document> {
    stock_example(editor::new_project())
}
pub fn stock_example(mut doc: Document) -> Result<Document> {
    center_stock_solids(&mut doc)?;
    file_stock_generated(&mut doc)?;
    Ok(doc)
}

/// Fresh startup scene: one editable native cube composition, one actual
/// camera and one light. No historical Motion Study, no duplicated workflows,
/// no baked/rendered asset or external dependency.
pub fn default_cube() -> Result<(Document, String)> {
    let mut doc = editor::new_project();
    doc.assets.clear();
    let c = doc.composition_mut();
    c.layers.clear();
    c.layer_order.clear();
    c.name = "Default Cube".into();
    let size = [c.width as f64, c.height as f64];
    let center = [size[0] * 0.5, size[1] * 0.5, 0.];
    doc.active_composition = Some(doc.composition().id.clone());
    doc.validate()?;
    let (mut doc, cube) = crate::primitives::add(&doc, "cube")?;
    let source = {
        let l = doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == cube)
            .unwrap();
        l.name = "Cube".into();
        *l.object_transform.as_mut().unwrap() = crate::document::ObjectTransform {
            position: center,
            ..Default::default()
        };
        l.source.clone().unwrap()
    };
    doc.assets.iter_mut().find(|a| a.id == source).unwrap().name = "Cube".into();
    // A native neutral material, no painted lighting or image map.
    let mut surface = crate::lighting::surface(&doc, &cube).unwrap_or_default();
    surface.color = [0.58, 0.60, 0.63];
    surface.roughness = 0.6;
    surface.smooth = false;
    let light = crate::lighting::light(&doc);
    crate::lighting::set(&mut doc, &cube, surface, light)?;
    // Camera is authored around the cube's actual center, not by rotating
    // the mesh away from its default editable zero rotation.
    let nav = crate::editor_camera::Navigation {
        target: center,
        yaw: 30.,
        pitch: 20.,
        distance: 2200.,
        focal: Some(size[0] * 1.5),
        ..Default::default()
    };
    let (mut doc, camera) = crate::editor_camera::create_from_view(&doc, &nav)?;
    doc.composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == camera)
        .unwrap()
        .name = "Camera".into();
    let (mut doc, light_id) =
        crate::scene_lights::create(&doc, crate::scene_lights::Kind::Directional)?;
    let light = doc
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == light_id)
        .unwrap();
    light.name = "Light".into();
    let transform = light.object_transform.as_mut().unwrap();
    transform.position = [center[0] + 440., center[1] - 320., 520.];
    transform.rotation = [35., 25., 0.];
    let source = light.light.as_mut().unwrap();
    source.intensity = 1.0;
    doc.composition_mut().scene_samples = 4;
    editor::feature(&mut doc, "scene-antialias.v1");
    file_stock_generated(&mut doc)?;
    Ok((doc, cube))
}
