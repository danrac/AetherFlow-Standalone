//! A separate editable, motivated point light for the emissive plume.
use aetherflow_headless::{document::Time, render, scene_lights, storage};
use std::{fs, path::Path};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let doc = storage::open(Path::new("review/flame.aetherflow.json"))?;
    let (mut lit, id) = scene_lights::create(&doc, scene_lights::Kind::Point)?;
    let c = lit.composition_mut();
    c.name = "Hearth · emissive density and sparks".into();
    let layer = c.layers.iter_mut().find(|l| l.id == id).unwrap();
    layer.name = "Fire spill · motivated warm point".into();
    layer.object_transform.as_mut().unwrap().position = [468., 418., 58.];
    let source = layer.light.as_mut().unwrap();
    source.color = [1., 0.19, 0.025];
    source.intensity = 1.8;
    source.distance = 220.;
    let mut sparks = storage::open(Path::new("review/embers.aetherflow.json"))?
        .composition()
        .layers[0]
        .clone();
    sparks.name = "Sparks".into();
    sparks.id = "sparks".into();
    for (k, v) in [
        ("extent_x", 9.),
        ("extent_y", 6.),
        ("extent_z", 100.),
        ("origin_y", 87.),
        ("rate", 72.),
        ("vx", 0.),
        ("spread", 35.),
    ] {
        sparks.effects[0].params.insert(k.into(), v);
    }
    c.layer_order.insert(0, sparks.id.clone());
    c.layers.insert(0, sparks);
    let mut first = None;
    for on in [true, false] {
        let mut trial = lit.clone();
        trial
            .composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == id)
            .unwrap()
            .visible = on;
        trial.validate()?;
        let frame = render::at_time_gpu_cancelable(&trial, Time::new(1, 1)?, &|| false)?
            .readback_image()?;
        let file = if on { "hearth" } else { "hearth_light_off" };
        fs::write(format!("review/{file}.png"), render::png_bytes(&frame)?)?;
        if on {
            fs::write(
                "review/hearth.aetherflow.json",
                serde_json::to_vec_pretty(&trial)?,
            )?;
        }
        if let Some(previous) = first {
            assert!(frame.pixels != previous);
        }
        first = Some(frame.pixels);
    }
    println!("motivated point light visibly changes plume");
    Ok(())
}
