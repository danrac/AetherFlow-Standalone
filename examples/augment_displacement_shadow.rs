//! Add a 3D receiver and shadow-casting light to the displacement demo.
use aetherflow_headless::{render, scene_lights, storage};
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let input = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "out/prototype/displacement-demo/displacement-composition.afp".into());
    let output = std::env::args().nth(2).unwrap_or_else(|| {
        "out/prototype/displacement-demo/displacement-shadow-composition.afp".into()
    });
    let mut document = storage::open(Path::new(&input))?;
    let (next, light_id) = scene_lights::create(&document, scene_lights::Kind::Point)?;
    document = next;
    let comp = document.composition_mut();
    let sphere = comp
        .layers
        .iter()
        .find(|layer| layer.name == "3D sphere")
        .map(|layer| layer.id.clone())
        .ok_or("displacement demo sphere is missing")?;
    let receiver = comp
        .layers
        .iter()
        .find(|layer| layer.name == "3D cube")
        .map(|layer| layer.id.clone())
        .ok_or("displacement demo receiver is missing")?;
    let cylinder = comp
        .layers
        .iter()
        .find(|layer| layer.name == "3D cylinder")
        .map(|layer| layer.id.clone());
    if let Some(layer) = comp.layers.iter_mut().find(|layer| layer.id == receiver) {
        let transform = layer
            .object_transform
            .as_mut()
            .ok_or("receiver has no transform")?;
        transform.position = [320., 240., -80.];
        transform.scale = [4.5, 3.0, 0.05];
        transform.rotation = [0., 0., 0.];
        layer.name = "Displacement shadow receiver".into();
    }
    if let Some(layer) = comp.layers.iter_mut().find(|layer| layer.id == sphere) {
        let transform = layer
            .object_transform
            .as_mut()
            .ok_or("sphere has no transform")?;
        transform.position = [320., 170., 40.];
        transform.scale = [1.25, 1.25, 1.25];
    }
    if let Some(id) = cylinder {
        if let Some(layer) = comp.layers.iter_mut().find(|layer| layer.id == id) {
            layer.visible = false;
        }
    }
    let light = comp
        .layers
        .iter_mut()
        .find(|layer| layer.id == light_id)
        .ok_or("created light is missing")?;
    let transform = light
        .object_transform
        .as_mut()
        .ok_or("light has no transform")?;
    transform.position = [520., 80., 360.];
    let source = light.light.as_mut().ok_or("light has no source")?;
    source.distance = 1000.;
    source.intensity = 1.4;
    source.shadows = true;
    source.bias = 0.08;
    document.validate()?;
    storage::atomic_write(
        Path::new(&output),
        &storage::project_bytes(&document, Path::new(&output))?,
        storage::Fault::None,
    )?;
    let image = render::at_frame(&document, 0)?;
    let png = format!("{output}.png");
    std::fs::write(&png, render::png_bytes(&image)?)?;
    println!("{output}\n{png}");
    Ok(())
}
