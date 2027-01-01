use aetherflow_headless::{document::Time, editor, effects, render, scene_lights};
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
    editor::feature(&mut base, "image-effects.v1");
    editor::feature(&mut base, "color-effects.v1");
    let mut before = None;
    for (name, grid, steps, light, shadow, fire, skip) in [
        ("preview", 0, 40, true, 1, 0, 1),
        ("preview_fixed", 0, 40, true, 1, 0, 0),
        ("mid", 1, 72, true, 1, 0, 1),
        ("full", 2, 120, true, 1, 0, 1),
        ("no_shadow", 2, 120, true, 0, 0, 1),
        ("no_light", 2, 120, false, 1, 0, 1),
        ("flame", 2, 120, true, 1, 2, 1),
    ] {
        let mut doc = base.clone();
        let mut e = effects::new_effect("density3d");
        for (key, v) in [
            ("grid", grid),
            ("steps", steps),
            ("shadow", shadow),
            ("fire", fire),
            ("skip", skip),
        ] {
            e.params.insert(key.into(), v as f64);
        }
        doc.composition_mut().layers[0].effects = vec![e];
        if light {
            doc = scene_lights::create(&doc, scene_lights::Kind::Directional)?.0;
        }
        doc.validate()?;
        fs::write(
            format!("review/{name}.aetherflow.json"),
            serde_json::to_vec_pretty(&doc)?,
        )?;
        let mut first = None;
        for f in [24, 24, 25, 24] {
            let start = Instant::now();
            let frame = render::at_time_gpu_preview_cancelable(
                &doc,
                Time::new(f, 24).unwrap(),
                1,
                &|| false,
            )?;
            frame.wait_for_gpu_completion()?;
            let elapsed = start.elapsed();
            let image = frame.readback_image()?;
            println!(
                "{name} {f} {elapsed:?} with_readback={:?} visible={}",
                start.elapsed(),
                image.pixels.iter().filter(|p| p[3] > 0.).count()
            );
            assert!(image.pixels.iter().any(|p| p[3] > 0.));
            if let Some(ref pixels) = first {
                assert_eq!(image.pixels == *pixels, f == 24);
            } else {
                if let Some(ref b) = before {
                    assert!(image.pixels != *b);
                }
                fs::write(format!("review/{name}.png"), render::png_bytes(&image)?)?;
                before = Some(image.pixels.clone());
                first = Some(image.pixels);
            }
        }
    }
    Ok(())
}
