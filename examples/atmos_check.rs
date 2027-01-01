use aetherflow_headless::{
    document::{Document, Time},
    editor, effects, render, scene3d,
    session::{Command, Session},
    storage,
};
use std::{fs, path::Path};
type R<T> = Result<T, Box<dyn std::error::Error>>;
fn frame(doc: &Document, div: u32) -> R<render::Image> {
    let time = Time::new(1, 1).unwrap();
    Ok(render::at_time_gpu_preview_cancelable(doc, time, div, &|| false)?.readback_image()?)
}
fn load(n: &str) -> R<Document> {
    Ok(storage::open(Path::new(&format!(
        "review/{n}.aetherflow.json"
    )))?)
}
fn set(d: &mut Document, key: &str, v: f64) {
    d.composition_mut()
        .layers
        .iter_mut()
        .find(|l| !l.effects.is_empty())
        .unwrap()
        .effects[0]
        .params
        .insert(key.into(), v);
}
fn save(doc: &Document, n: &str) -> R<()> {
    fs::write(
        format!("review/{n}.aetherflow.json"),
        serde_json::to_vec_pretty(doc)?,
    )?;
    fs::write(
        format!("review/{n}.png"),
        render::png_bytes(&frame(doc, 1)?)?,
    )?;
    Ok(())
}
fn main() -> R<()> {
    println!(
        "adapter {:?}",
        aetherflow_headless::gpu_context::shared()?.adapter_info
    );
    let mut doc = load("snow")?;
    let mut point = doc.clone();
    for (k, v) in [
        ("shape", 0.),
        ("spread", 0.),
        ("rate", 0.),
        ("burst", 1.),
        ("pre_roll", 0.),
        ("origin_y", 50.),
        ("drag", 0.),
        ("vx", 40.),
        ("vy", 20.),
        ("gravity", 40.),
        ("swirl", 0.),
        ("variation", 0.),
        ("radius", 6.),
        ("end_radius", 6.),
    ] {
        set(&mut point, k, v);
    }
    let test = frame(&point, 1)?;
    // One second: (480,270) + (40,20) + half of (0,40).
    let mut moments = [0.; 3];
    for (i, p) in test.pixels.iter().enumerate() {
        moments[0] += (i % 960) as f64 * p[3] as f64;
        moments[1] += (i / 960) as f64 * p[3] as f64;
        moments[2] += p[3] as f64;
    }
    for (i, x) in [520., 310.].iter().enumerate() {
        assert!((moments[i] / moments[2] + 0.5 - x).abs() < 0.01);
    }
    set(&mut point, "rate", 10000.);
    set(&mut point, "pre_roll", 20.);
    set(&mut point, "life", 30.);
    assert!(frame(&point, 1).is_err());
    set(&mut point, "seed", 0.5);
    assert!(point.validate().is_err());
    println!("point trajectory, particle budget and fractional seed refusal OK");
    let c = doc.composition();
    let mut s = Session::new(doc.clone())?;
    s.apply(
        s.revision(),
        &[Command::SetCreativeStack {
            composition: c.id.clone(),
            layer: c.layers[0].id.clone(),
            masks: None,
            effects: Some(vec![effects::new_effect("density3d")]),
        }],
    )?;
    assert_eq!(
        s.document().composition().layers[0].effects[0].kind,
        "density3d"
    );
    s.undo(s.revision())?;
    assert_eq!(s.document(), &doc);
    s.redo(s.revision())?;
    println!("SetCreativeStack undo redo OK");
    let snow = frame(&doc, 1)?;
    for div in [2, 4] {
        let image = frame(&doc, div)?;
        assert_eq!(image.width, 960 / div);
        assert!(image.pixels.iter().any(|p| p[3] > 0.));
    }
    let mut child = doc.composition().clone();
    child.id = "snow-comp".into();
    child.layers[0].id = "emitter".into();
    child.layer_order = vec!["emitter".into()];
    let parent = &mut doc.composition_mut().layers[0];
    parent.effects.clear();
    parent.source = Some(child.id.clone());
    doc.compositions.push(child);
    editor::feature(&mut doc, "composition-instances.v1");
    doc.validate()?;
    save(&doc, "nested")?;
    assert_eq!(frame(&load("nested")?, 1)?.pixels == snow.pixels, true);
    println!("nested save reopen parity and reduced preview OK");
    let mut shifted = scene3d::create_camera(&load("snow")?)?.0;
    shifted
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.camera.is_some())
        .unwrap()
        .object_transform
        .as_mut()
        .unwrap()
        .position[0] += 80.;
    assert!(frame(&shifted, 1)?.pixels != snow.pixels);
    println!("native camera OK");
    for (n, key) in [("snow", "occlude"), ("preview", "shafts")] {
        let mut d = load(n)?;
        let mut blocker = d
            .composition()
            .layers
            .iter()
            .find(|l| !l.effects.is_empty())
            .unwrap()
            .clone();
        blocker.id = "blocker".into();
        blocker.effects.clear();
        blocker.position = [385., 0.];
        blocker.size = [95., 540.];
        blocker.color_linear = [0.01, 0.01, 0.01, 1.];
        let c = d.composition_mut();
        c.layer_order.insert(0, blocker.id.clone());
        c.layers.insert(0, blocker);
        d = scene3d::toggle(&d, &["blocker".into()], true)?;
        d.composition_mut().layers[0]
            .object_transform
            .as_mut()
            .unwrap()
            .position[2] = 300.;
        if n == "preview" {
            d.composition_mut()
                .layers
                .iter_mut()
                .find(|l| l.light.is_some())
                .unwrap()
                .object_transform
                .as_mut()
                .unwrap()
                .rotation[1] = -15.;
        }
        let before = frame(&d, 1)?;
        fs::write(format!("review/{key}_off.png"), render::png_bytes(&before)?)?;
        set(&mut d, key, 1.);
        let after = frame(&d, 1)?;
        let changed = before
            .pixels
            .iter()
            .zip(after.pixels.iter())
            .filter(|(a, b)| a != b)
            .count();
        println!("{key} changed {changed}");
        assert!(changed > 0);
        save(&d, key)?;
        if n == "preview" {
            // Place an opaque surface in front of the effect, change density
            // behind it, and test the visible surface independently.
            let mut ordered = d.clone();
            ordered.composition_mut().layer_order.swap(0, 1);
            let surface = frame(&ordered, 1)?;
            set(&mut ordered, "source", 0.);
            let clear = frame(&ordered, 1)?;
            let affected = surface
                .pixels
                .iter()
                .zip(&clear.pixels)
                .filter(|(a, b)| a[3] == 1. && b[3] == 1. && a != b)
                .count();
            let opaque = clear.pixels.iter().filter(|p| p[3] == 1.).count();
            println!("opaque pixels={opaque}, changed with density={affected} (no surface shadow transport)");
        }
    }
    for n in ["snow", "preview"] {
        let mut d = load(n)?;
        let before = frame(&d, 1)?;
        set(&mut d, "freeze_state", 1.);
        let baked = frame(&d, 1)?;
        let max = before
            .pixels
            .iter()
            .flatten()
            .zip(baked.pixels.iter().flatten())
            .map(|(a, b)| (a - b).abs())
            .fold(0f32, f32::max);
        println!("{n} simulation max error {max}");
        assert!(max < 0.00001);
        set(&mut d, "freeze_frame", 1.);
        assert!(frame(&d, 1)?.pixels == before.pixels);
        set(&mut d, if n == "snow" { "birth_r" } else { "ambient" }, 0.);
        assert!(frame(&d, 1)?.pixels != before.pixels);
        set(&mut d, "seed", 571.);
        assert!(frame(&d, 1)?.pixels != before.pixels);
    }
    Ok(())
}
