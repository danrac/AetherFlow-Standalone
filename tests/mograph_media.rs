//! Real source admission and GPU comparison against independent placements.
use aetherflow_headless::{
    document::{Document, LayerTiming, Time},
    editor, export, media,
    mograph::{self, Source},
    render,
    session::Command,
    text,
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn scratch() -> Scratch {
    let p = std::env::temp_dir().join(format!("af-mograph-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&p).unwrap();
    Scratch(p)
}
fn base() -> Document {
    let mut d = editor::blank();
    let c = d.composition_mut();
    c.width = 400;
    c.height = 96;
    c.layers.clear();
    c.layer_order.clear();
    d
}
fn media_item(kind: &str, path: &Path, live: Option<text::TextSource>) -> Document {
    let mut d = base();
    let mut a = media::import(path, path.parent().unwrap(), "media".into()).unwrap();
    a.kind = kind.into();
    d.assets.push(a);
    for f in ["project-items.v1", "media-sources.v1"] {
        editor::feature(&mut d, f)
    }
    if let Some(live) = live {
        editor::feature(&mut d, "live-text.v1");
        d.extensions
            .insert(text::EXT.into(), serde_json::json!({"media":live}));
    }
    d
}
fn compare(d: &Document, asset: &str, label: &str, time: Time, timed: bool) -> Vec<[f32; 4]> {
    let (id, Command::ReplaceDocument { document: mut d }) = editor::instance(d, asset).unwrap()
    else {
        panic!()
    };
    if timed {
        editor::feature(&mut d, "layer-timing.v1")
    }
    let l = &mut d.composition_mut().layers[0];
    l.position = [6., 10.];
    l.opacity = 0.72;
    if timed {
        l.timing = Some(LayerTiming {
            start: Time::new(1, 4).unwrap(),
            in_point: Time::new(1, 4).unwrap(),
            out_point: Time::new(7, 4).unwrap(),
        })
    }
    let mut oracle = d.clone();
    for i in 1..3 {
        let mut copy = oracle.composition().layers[0].clone();
        copy.id = format!("manual-{i}");
        copy.position[0] += 130. * i as f64;
        copy.opacity *= 0.75f64.powi(i);
        oracle.composition_mut().layer_order.push(copy.id.clone());
        oracle.composition_mut().layers.push(copy);
    }
    d.composition_mut().layers[0].visible = false;
    let owner = mograph::create(&mut d, Source::Layer(id)).unwrap();
    let a = &mut d
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == owner)
        .unwrap()
        .modifiers[1];
    a.values.insert("x".into(), 130.);
    a.values.insert("opacity".into(), 0.75);
    let before = d.serialize().unwrap();
    let reopened = Document::parse(&before).unwrap();
    assert_eq!(reopened, d);
    let frame = render::at_time_gpu_cancelable(&reopened, time, &|| false).unwrap();
    let image = frame.readback_image().unwrap();
    let control = render::at_time_gpu_cancelable(&oracle, time, &|| false)
        .unwrap()
        .readback_image()
        .unwrap();
    let delta = image
        .pixels
        .iter()
        .zip(&control.pixels)
        .flat_map(|(p, q)| (0..4).map(move |i| (p[i] - q[i]).abs()))
        .fold(0f32, f32::max);
    println!("{label} max channel delta {delta}");
    assert!(delta <= 0.005);
    for x in [6usize, 136, 266] {
        let count = image
            .pixels
            .chunks_exact(400)
            .flat_map(|row| &row[x..x + 128])
            .filter(|p| p[3] > 0.05)
            .count();
        assert!(count > 10, "{label} at {x} has only {count} visible pixels");
    }
    if let Some(out) = std::env::var_os("AF_MOGRAPH_EVIDENCE") {
        let png = export::gpu_image_bytes(
            &frame,
            export::ImageFormat::Png8,
            None,
            &AtomicBool::new(false),
        )
        .unwrap();
        fs::write(PathBuf::from(out).join(format!("{label}.png")), png).unwrap();
    }
    assert_eq!(reopened.serialize().unwrap(), before);
    image.pixels
}
#[test]
#[ignore = "requires native GPU and system font"]
fn native_text() {
    let temp = scratch();
    let path = temp.0.join("title.svg");
    let src = text::TextSource {
        content: "Curve".into(),
        size: 27.,
        color: [210, 88, 37, 235],
        ..Default::default()
    };
    fs::write(&path, text::outlined_text(&src, 128, 64).unwrap()).unwrap();
    compare(
        &media_item("text", &path, Some(src)),
        "media",
        "text",
        Time::new(0, 1).unwrap(),
        false,
    );
}
#[test]
#[ignore = "requires native GPU"]
fn native_raster() {
    let temp = scratch();
    let path = temp.0.join("alpha.png");
    image::RgbaImage::from_fn(80, 68, |x, y| {
        image::Rgba([10, 140, 233, if (x + y) % 13 < 7 { 200 } else { 80 }])
    })
    .save(&path)
    .unwrap();
    compare(
        &media_item("image", &path, None),
        "media",
        "raster",
        Time::new(0, 1).unwrap(),
        false,
    );
}
#[test]
#[ignore = "requires native GPU, afs-movie and a timed color movie fixture"]
fn native_video() {
    let video = PathBuf::from(
        std::env::var_os("AF_MOGRAPH_VIDEO").expect("provide a 64x64 color-changing movie"),
    );
    let temp = scratch();
    let copy = temp.0.join("time.mov");
    fs::copy(video, &copy).unwrap();
    let d = media_item("video", &copy, None);
    let first = compare(&d, "media", "video-a", Time::new(1, 3).unwrap(), true);
    let second = compare(&d, "media", "video-b", Time::new(4, 3).unwrap(), true);
    assert_ne!(first, second);
}
#[test]
#[ignore = "requires native GPU"]
fn native_nested() {
    let mut d = base();
    let mut inner = editor::blank().composition().clone();
    inner.id = "child".into();
    inner.width = 96;
    inner.height = 64;
    inner.layers[0].size = [96., 64.];
    inner.layers[0].color_linear = [0.14, 0.6, 0.4, 0.75];
    d.compositions.push(inner);
    compare(&d, "child", "precomp", Time::new(0, 1).unwrap(), false);
}
