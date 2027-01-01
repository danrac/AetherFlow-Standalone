use aetherflow_headless::{
    creative::{Operation, Resources},
    document::{Document, Effect, Key, Layer, Time, Track},
    editor, effects, render, scene3d,
    session::Session,
    storage, volume_instance,
};
use std::{fs, path::Path, time::Instant};
type R<T> = Result<T, Box<dyn std::error::Error>>;
fn edit(s: &mut Session, id: &str, op: Operation) -> R<()> {
    let resources = Resources::new(&std::env::current_dir()?, Default::default())?;
    use aetherflow_headless::capabilities::dispatch::*;
    let mut grant = Grant::read_only(s, &["field".into(), "title".into(), "alternate".into()])?;
    grant.allow_creative(s, &[id.into()], resources, false)?;
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let req = |cap: &str, args| Invocation {
        version: 1,
        session_id: s.session_id(),
        expected_revision: s.revision(),
        capability: cap.into(),
        arguments: args,
    };
    let Outcome::Inspected(meta) = invoke(
        s,
        &grant,
        &req(
            "effects.inspect",
            serde_json::json!({"kind":"density_instance"}),
        ),
        &cancel,
    )?
    else {
        panic!()
    };
    fs::write("review/inspect.json", serde_json::to_vec_pretty(&meta)?)?;
    let payload = match op {
        Operation::Instance {
            source,
            id,
            name,
            position,
        } => {
            serde_json::json!({"kind":"instance","source":source,"id":id,"name":name,"position":position})
        }
        Operation::Effects { layer, effects } => {
            serde_json::json!({"kind":"effects","layer":layer,"effects":effects})
        }
        _ => unreachable!(),
    };
    let request = req(
        "creative.edit",
        serde_json::json!({"compositionId":id,"operation":payload}),
    );
    let Outcome::Prepared(prepared) = invoke(s, &grant, &request, &cancel)? else {
        panic!()
    };
    commit(s, &grant, prepared, "Place shared atmosphere", &cancel)?;
    Ok(())
}
fn layer<'a>(d: &'a mut Document, id: &str) -> &'a mut Layer {
    d.composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap()
}
fn values(e: &mut Effect, settings: &[(&str, f64)]) {
    for &(key, v) in settings {
        e.params.insert(key.into(), v);
    }
}
fn add_link(s: &mut Session, c: &str, id: &str, settings: &[(&str, f64)]) -> R<()> {
    edit(
        s,
        c,
        Operation::Instance {
            source: "field".into(),
            id: id.into(),
            name: id.into(),
            position: [0., 0.],
        },
    )?;
    let mut e = effects::new_effect(volume_instance::KIND);
    e.amount = 1.;
    values(&mut e, settings);
    edit(
        s,
        c,
        Operation::Effects {
            layer: id.into(),
            effects: vec![e.clone()],
        },
    )?;
    let recipe = serde_json::json!([{"kind":"instance","source":"field","id":id,"name":id,"position":[0,0]},{"kind":"effects","layer":id,"effects":[e]}]);
    let _: Vec<Operation> = serde_json::from_value(recipe.clone())?;
    fs::write(
        format!("review/{id}.json"),
        serde_json::to_vec_pretty(&recipe)?,
    )?;
    Ok(())
}
fn save(d: &Document, name: &str) -> R<Document> {
    let path = std::path::PathBuf::from(format!("review/{name}.afp"));
    let mut target = storage::SaveTarget::new(std::env::current_dir()?.join(&path))?;
    target.save(d, storage::Fault::None)?;
    Ok(storage::open(&path)?)
}
fn fixture() -> R<Document> {
    let mut d = storage::open(Path::new("review/full.aetherflow.json"))?;
    let mut src = d.composition().clone();
    src.id = "field".into();
    src.name = "Shared • Column".into();
    src.layers.truncate(1);
    src.layers[0].id = "nozzle".into();
    src.layers[0].name = "Edit this field".into();
    src.layer_order = vec!["nozzle".into()];
    values(
        &mut src.layers[0].effects[0],
        &[
            ("grid", 1.),
            ("steps", 92.),
            ("shadow_steps", 10.),
            ("ambient", 0.36),
            ("opacity", 9.),
            ("source_y", 78.),
            ("center_y", 40.),
            ("width", 0.077),
            ("jet", 0.69),
            ("decay", 0.012),
            ("roll", 0.72),
            ("pulse", 0.52),
            ("swirl", 0.68),
            ("wind", 0.08),
        ],
    );
    let mut template = src.layers[0].clone();
    template.effects.clear();
    let c = d.composition_mut();
    c.id = "title".into();
    c.name = "MIST • travelling camera".into();
    c.layers.remove(0);
    c.layer_order.remove(0);
    let mut bg = template.clone();
    bg.id = "paper".into();
    bg.name = "Ink".into();
    bg.color_linear = [0.004, 0.009, 0.021, 1.];
    c.layers.insert(0, bg);
    c.layer_order.insert(0, "paper".into());
    let mut planes = vec![];
    let mut bar = |glyph: &str, x: f64, y: f64, w: f64, h: f64| {
        let mut l = template.clone();
        l.position = [x, y];
        l.size = [w, h];
        l.id = format!("shape-{}", planes.len());
        l.name = format!("{glyph} · {}", planes.len());
        l.color_linear = [0.84, 0.79, 0.65, 1.];
        planes.push(l.id.clone());
        c.layer_order.push(l.id.clone());
        c.layers.push(l);
    };
    // Original modular lettering. All strokes are native opaque 3D planes.
    for (glyph, x, rows) in [
        ("M", 178., ["10001", "11011", "10101", "10001", "10001"]),
        ("I", 355., ["111", "010", "010", "010", "111"]),
        ("S", 462., ["11111", "10000", "11111", "00001", "11111"]),
        ("T", 640., ["11111", "00100", "00100", "00100", "00100"]),
    ] {
        for (j, row) in rows.iter().enumerate() {
            let mut k = 0;
            while k < row.len() {
                if row.as_bytes()[k] == b'0' {
                    k += 1;
                    continue;
                }
                let a = k;
                while k < row.len() && row.as_bytes()[k] == b'1' {
                    k += 1;
                }
                bar(
                    glyph,
                    x + a as f64 * 30.,
                    185. + j as f64 * 34.,
                    (k - a) as f64 * 30.,
                    34.,
                );
            }
        }
    }
    d = scene3d::toggle(&d, &planes, true)?;
    let (mut d, camera) = scene3d::create_camera(&d)?;
    layer(&mut d, &camera).tracks.push(Track {
        property: "objectPositionX".into(),
        interpolation: "linear".into(),
        keys: vec![
            Key {
                time: Time::new(0, 1)?,
                tangents: None,
                value: 385.into(),
            },
            Key {
                time: Time::new(3, 1)?,
                tangents: None,
                value: 575.into(),
            },
        ],
    });
    let mut other = d.composition().clone();
    other.id = "alternate".into();
    other.name = "MIST • second camera".into();
    let cam = other
        .layers
        .iter_mut()
        .find(|l| l.camera.is_some())
        .unwrap();
    cam.tracks.clear();
    cam.object_transform.as_mut().unwrap().position = [550., 248., 1175.];
    cam.camera.as_mut().unwrap().zoom = 1310.;
    for l in &mut other.layers {
        l.id = format!("alt-{}", l.id);
    }
    for id in &mut other.layer_order {
        *id = format!("alt-{id}");
    }
    d.compositions.extend([other, src]);
    editor::feature(&mut d, "composition-instances.v1");
    d.validate()?;
    let authored = d.compositions[2].layers[0].effects.clone();
    d.compositions[2].layers[0].effects.clear();
    let mut session = Session::new(d)?;
    edit(
        &mut session,
        "field",
        Operation::Effects {
            layer: "nozzle".into(),
            effects: authored.clone(),
        },
    )?;
    fs::write(
        "review/Source.json",
        serde_json::to_vec_pretty(
            &serde_json::json!({"kind":"effects","layer":"nozzle","effects":authored}),
        )?,
    )?;
    let back = [
        ("offset_x", -80.),
        ("offset_z", -325.),
        ("red_gain", 0.23),
        ("green_gain", 0.74),
        ("blue_gain", 1.4),
    ];
    let front = [
        ("offset_x", 48.),
        ("offset_z", 312.),
        ("scale", 0.85),
        ("red_gain", 1.4),
        ("green_gain", 0.38),
        ("blue_gain", 0.09),
        ("density_gain", 0.8),
    ];
    add_link(&mut session, "title", "Behind", &back)?;
    add_link(&mut session, "title", "Foreground", &front)?;
    add_link(&mut session, "alternate", "Alternative", &front)?;
    let prior = session.snapshot().document;
    let mut changed = prior.compositions[1]
        .layers
        .iter()
        .find(|l| l.id == "Alternative")
        .unwrap()
        .effects[0]
        .clone();
    values(
        &mut changed,
        &[
            ("red_gain", 0.4),
            ("green_gain", 1.3),
            ("blue_gain", 0.68),
            ("offset_x", -40.),
            ("density_gain", 1.5),
        ],
    );
    edit(
        &mut session,
        "alternate",
        Operation::Effects {
            layer: "Alternative".into(),
            effects: vec![changed],
        },
    )?;
    let revised = session.snapshot().document;
    assert_eq!(prior.compositions[0], revised.compositions[0]);
    assert_eq!(prior.compositions[2], revised.compositions[2]);
    assert_ne!(prior.compositions[1], revised.compositions[1]);
    session.undo(session.revision())?;
    assert_eq!(session.document(), &prior);
    session.redo(session.revision())?;
    assert_eq!(session.document(), &revised);
    save(&prior, "before-override")?;
    let loaded = save(&revised, "Shared-Mist")?;
    assert_eq!(loaded.compositions, revised.compositions);
    for id in ["title", "alternate"] {
        let mut view = loaded.clone();
        view.active_composition = Some(id.into());
        for l in view
            .composition()
            .layers
            .iter()
            .filter(|l| !l.effects.is_empty())
        {
            let p = volume_instance::resolve(&view, l, Time::new(1, 1)?)?.unwrap();
            println!("{id} {} offset {:?} gain {:?}", l.id, p.offset, p.gain);
        }
    }
    println!("Creative operations, source identity, Undo/Redo, save/reopen passed");
    Ok(loaded)
}
fn main() -> R<()> {
    let d = fixture()?;
    if std::env::args().any(|s| s == "gpu") {
        check(&d)?;
    }
    Ok(())
}
fn frame(d: &Document, f: i64) -> R<render::Image> {
    let t = Time::new(f, 24)?;
    let start = Instant::now();
    let g = render::at_time_gpu_preview_cancelable(d, t, 1, &|| false)?;
    g.wait_for_gpu_completion()?;
    println!(
        "render {} {f} {:.2}ms",
        d.composition().id,
        start.elapsed().as_secs_f64() * 1000.
    );
    Ok(g.readback_image()?)
}
fn still(im: &render::Image, s: &str) -> R<()> {
    fs::write(format!("review/{s}.png"), render::png_bytes(im)?)?;
    Ok(())
}
fn changed(a: &render::Image, b: &render::Image) -> usize {
    a.pixels
        .iter()
        .zip(&b.pixels)
        .filter(|(x, y)| x != y)
        .count()
}
fn centroid(im: &render::Image) -> f64 {
    let mut m = 0.;
    let mut x = 0.;
    for (i, p) in im.pixels.iter().enumerate() {
        m += p[3] as f64;
        x += p[3] as f64 * (i % 960) as f64;
    }
    x / m
}
fn flat(d: &Document) -> Document {
    let mut out = d.clone();
    for l in &mut out.composition_mut().layers {
        if l.effects
            .first()
            .is_some_and(|e| e.kind == "density_instance")
        {
            let e = l.effects.remove(0);
            l.position = [e.params["offset_x"], e.params["offset_y"]];
        }
    }
    out
}
fn check(d: &Document) -> R<()> {
    let f = 36;
    let main = frame(d, f)?;
    still(&main, "linked")?;
    let mut other = d.clone();
    other.active_composition = Some("alternate".into());
    let b = frame(&other, f)?;
    still(&b, "alternate")?;
    let mut no_clip = d.clone();
    for id in ["Behind", "Foreground"] {
        values(
            &mut layer(&mut no_clip, id).effects[0],
            &[("depth_clip", 0.)],
        );
    }
    let ghost = frame(&no_clip, f)?;
    still(&ghost, "depth-off")?;
    let mut rear_only = d.clone();
    values(
        &mut layer(&mut rear_only, "Behind").effects[0],
        &[("depth_clip", 0.)],
    );
    let mut front_only = d.clone();
    values(
        &mut layer(&mut front_only, "Foreground").effects[0],
        &[("depth_clip", 0.)],
    );
    let rear_count = changed(&frame(&rear_only, f)?, &main);
    let front_count = changed(&frame(&front_only, f)?, &main);
    println!("actual MIST letters, clipping enabled vs disabled, rear difference {rear_count} foreground difference {front_count}");
    assert!(rear_count > 1000 && front_count == 0);
    save(&no_clip, "Depth-off")?;
    let overlay = flat(d);
    let flat_frame = frame(&overlay, f)?;
    still(&flat_frame, "flat")?;
    save(&overlay, "Flat-control")?;
    let mut prior = storage::open(Path::new("review/before-override.afp"))?;
    assert_eq!(changed(&frame(&prior, f)?, &main), 0);
    prior.active_composition = Some("alternate".into());
    let delta = changed(&frame(&prior, f)?, &b);
    println!("instance override A=0 B={delta}");
    assert!(delta > 1000);
    let mut revised = d.clone();
    values(
        &mut revised.compositions[2].layers[0].effects[0],
        &[("seed", 98.)],
    );
    let a_delta = changed(&main, &frame(&revised, f)?);
    revised.active_composition = Some("alternate".into());
    let b_delta = changed(&b, &frame(&revised, f)?);
    println!("shared seed edit A={a_delta} B={b_delta}");
    assert!(a_delta > 1000 && b_delta > 1000);
    let mut probe = d.clone();
    layer(&mut probe, "Foreground").visible = false;
    layer(&mut probe, "paper").visible = false;
    for l in &mut probe.composition_mut().layers {
        if l.id.starts_with("shape-") {
            l.visible = false;
        }
    }
    let mut shifts = Vec::new();
    for (id, z) in [("back", -325.), ("front", 312.), ("flat", 0.)] {
        let mut p = if id == "flat" {
            flat(&probe)
        } else {
            probe.clone()
        };
        if id != "flat" {
            values(
                &mut layer(&mut p, "Behind").effects[0],
                &[("offset_z", z), ("depth_clip", 0.)],
            )
        }
        let mut centers = vec![];
        for x in [380., 580.] {
            let cam = p
                .composition_mut()
                .layers
                .iter_mut()
                .find(|l| l.camera.is_some())
                .unwrap();
            cam.tracks.clear();
            cam.object_transform.as_mut().unwrap().position[0] = x;
            let image = frame(&p, f)?;
            centers.push(centroid(&image));
        }
        shifts.push(centers[0] - centers[1]);
        println!("parallax {id} centers {centers:?}");
    }
    assert!(
        shifts[0] > 100. && shifts[1] > shifts[0] + 40. && shifts[2].abs() < 0.01,
        "{shifts:?}"
    );
    // One matte plane at three known world depths with identical source,
    // camera, time and light. The near plane must eliminate all field color.
    let mut p = probe.clone();
    let field = &mut layer(&mut p, "Behind").effects[0];
    values(field, &[("offset_x", 0.), ("offset_z", 0.)]);
    let mut ratios = vec![];
    for (tag, z) in [("near", 350.), ("cut", 0.), ("far", -350.)] {
        let card = layer(&mut p, "shape-0");
        card.visible = true;
        card.size = [2400., 1600.];
        card.color_linear = [0.02, 0.02, 0.02, 1.];
        let tr = card.object_transform.as_mut().unwrap();
        tr.anchor = [0., 0., 0.];
        tr.position = [-720., -530., z];
        let clipped = frame(&p, f)?;
        still(&clipped, tag)?;
        let mut uncut = p.clone();
        values(
            &mut layer(&mut uncut, "Behind").effects[0],
            &[("depth_clip", 0.)],
        );
        let reference = frame(&uncut, f)?;
        let mut clean = p.clone();
        layer(&mut clean, "Behind").visible = false;
        let base = frame(&clean, f)?;
        let energy = |img: &render::Image| {
            img.pixels
                .iter()
                .zip(&base.pixels)
                .map(|(a, b)| (0..3).map(|i| (a[i] - b[i]).abs() as f64).sum::<f64>())
                .sum::<f64>()
        };
        let ratio = energy(&clipped) / energy(&reference);
        ratios.push(ratio);
        println!(
            "plane {tag} z {z} residual {ratio:.5} changed vs empty {} vs uncut {}",
            changed(&base, &clipped),
            changed(&reference, &clipped)
        );
    }
    assert!(
        ratios[0] < 0.001 && ratios[1] > 0.01 && ratios[1] < 0.99 && (ratios[2] - 1.).abs() < 0.001
    );
    assert_eq!(changed(&main, &frame(d, f)?), 0);
    let mut cache_doc = d.clone();
    for op in ["rebuild-state", "rebuild-frame"] {
        aetherflow_headless::atmos_cache::bake_range(d, op, f, f, &|| false, |_| {})?;
    }
    for id in ["Foreground", "Behind"] {
        values(
            &mut layer(&mut cache_doc, id).effects[0],
            &[("freeze_state", 1.), ("freeze_frame", 1.)],
        );
    }
    assert_eq!(changed(&main, &frame(&cache_doc, f)?), 0);
    values(
        &mut layer(&mut cache_doc, "Foreground").effects[0],
        &[("red_gain", 0.03)],
    );
    assert!(changed(&main, &frame(&cache_doc, f)?) > 500);
    println!("scrub repeat, baked state & frame and material invalidation passed");
    for div in [2, 4] {
        let g = render::at_time_gpu_preview_cancelable(d, Time::new(f, 24)?, div, &|| false)?;
        assert_eq!(g.width(), 960 / div);
    }
    if std::env::args().any(|v| v == "movie") {
        for (key, doc) in [
            ("linked", d),
            ("flat", &overlay),
            ("second", &other),
            ("uncut", &no_clip),
        ] {
            for i in 0..72 {
                let im = frame(doc, i)?;
                fs::write(format!("review/{key}-{i:02}.png"), render::png_bytes(&im)?)?;
                std::thread::sleep(std::time::Duration::from_millis(48));
            }
        }
    }
    Ok(())
}
