use aetherflow_headless::{document::Document, editor, effects, render, scene_lights};
use std::{fs, time::Instant};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut base = editor::blank();
    let c = base.composition_mut();
    c.width = 960;
    c.height = 540;
    let l = &mut c.layers[0];
    l.source = None;
    l.position = [0., 0.];
    l.size = [960., 540.];
    l.tracks.clear();
    l.color_linear = [0.008, 0.016, 0.04, 1.];
    editor::feature(&mut base, "image-effects.v1");
    editor::feature(&mut base, "color-effects.v1");
    for (name, values) in aetherflow_headless::particles3d::LOOKS {
        let mut doc = base.clone();
        let mut e = effects::new_effect("particles3d");
        for &(key, v) in *values {
            e.params.insert(key.into(), v);
        }
        doc.composition_mut().layers[0].effects = vec![e];
        if name == &"lit" {
            doc = scene_lights::create(&doc, scene_lights::Kind::Directional)?.0;
        }
        doc.validate()?;
        let path = format!("review/{name}.aetherflow.json");
        fs::write(&path, serde_json::to_vec_pretty(&doc)?)?;
        let reopened: Document = serde_json::from_slice(&fs::read(path)?)?;
        reopened.validate()?;
        let mut first = None;
        for f in [24, 48, 24] {
            let start = Instant::now();
            let time = aetherflow_headless::evaluate::frame_time(reopened.composition(), f)?;
            let gpu = render::at_time_gpu_preview_cancelable(&reopened, time, 1, &|| false)?;
            gpu.wait_for_gpu_completion()?;
            println!("resident {name} {f} {:?}", start.elapsed());
            let image = gpu.readback_image()?;
            println!(
                "{name} {f} {:?} visible {}",
                start.elapsed(),
                image.pixels.iter().filter(|p| p[3] > 0.).count()
            );
            assert!(image.pixels.iter().any(|p| p[3] > 0.));
            if let Some(ref pixels) = first {
                assert_eq!(image.pixels == *pixels, f == 24);
            } else {
                fs::write(format!("review/{name}.png"), render::png_bytes(&image)?)?;
                first = Some(image.pixels);
            }
        }
    }
    Ok(())
}
