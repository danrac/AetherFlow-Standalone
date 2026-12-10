#[path = "gpu_test_support.rs"]
mod gpu_test_support;
use aetherflow_headless::{document::Time, editor, media, render};
use std::path::PathBuf;
fn root() -> PathBuf {
    // Tests run concurrently; wall-clock timestamps can repeat on macOS.
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let p = std::env::temp_dir().join(format!(
        "afs-image-formats-{}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&p).unwrap();
    p
}
#[test]
#[ignore = "requires native GPU; run explicitly with isolated WGSL package fixture"]
fn exr_preserves_linear_highlights_and_partial_alpha() {
    let _gpu_registry = gpu_test_support::GpuRegistry::new(&["studio.aetherflow.exposure"]);
    _gpu_registry.enable(&["studio.aetherflow.exposure"]);
    let root = root();
    let path = root.join("hdr.exr");
    let image = image::ImageBuffer::<image::Rgba<f32>, _>::from_raw(
        2,
        1,
        vec![4., 0.5, 0.25, 0.5, 2., 1., 0., 1.],
    )
    .unwrap();
    image::DynamicImage::ImageRgba32F(image)
        .save(&path)
        .unwrap();
    let item = media::import(&path, &root.join("Media"), "hdr-source".into()).unwrap();
    let raster = media::raster(&item, Time::new(0, 1).unwrap()).unwrap();
    let pixel = raster.linear.as_ref().unwrap()[0];
    assert!((pixel[0] - 4.).abs() < 1e-5);
    assert!((pixel[3] - 0.5).abs() < 1e-5);
    let mut d = editor::blank();
    d.composition_mut().width = 2;
    d.composition_mut().height = 1;
    let l = &mut d.composition_mut().layers[0];
    l.source = Some(item.id.clone());
    l.position = [0., 0.];
    l.size = [2., 1.];
    l.tracks.clear();
    l.effects.clear();
    l.opacity = 1.;
    d.assets.push(item);
    editor::feature(&mut d, "project-items.v1");
    editor::feature(&mut d, "media-sources.v1");
    let output = render::at_frame(&d, 0).unwrap();
    assert!(
        (output.pixels[0][0] - 2.).abs() < 1e-5,
        "premultiply HDR exactly once: {:?}",
        output.pixels
    );
    aetherflow_headless::precision::set(&mut d, 32).unwrap();
    d.composition_mut().layers[0]
        .effects
        .push(aetherflow_headless::effects::default_effect("exposure"));
    d.composition_mut().layers[0].effects[0].amount = 1.;
    editor::feature(&mut d, "color-effects.v1");
    assert!((render::at_frame(&d, 0).unwrap().pixels[0][0] - 4.).abs() < 1e-5);
    let before = d.clone();
    let mut session = aetherflow_headless::session::Session::new(d.clone()).unwrap();
    for bits in [8, 16] {
        aetherflow_headless::precision::set(&mut d, bits).unwrap();
        let image = render::at_frame(&d, 0).unwrap();
        assert!(image.pixels[0][0] <= image.pixels[0][3]);
    }
    session
        .apply(
            session.revision(),
            &[aetherflow_headless::session::Command::ReplaceDocument {
                document: d.clone(),
            }],
        )
        .unwrap();
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, before);
    assert_eq!(
        aetherflow_headless::precision::depth(
            &serde_json::from_str(&serde_json::to_string(&d).unwrap()).unwrap()
        ),
        16
    );
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn sixteen_bit_png_keeps_precision_beyond_eight_bit_proxy() {
    let root = root();
    let path = root.join("deep.png");
    let image = image::ImageBuffer::<image::Rgba<u16>, _>::from_raw(
        2,
        1,
        vec![30000, 30000, 30000, 65535, 30001, 30001, 30001, 65535],
    )
    .unwrap();
    image::DynamicImage::ImageRgba16(image).save(&path).unwrap();
    let item = media::import(&path, &root.join("Media"), "deep-source".into()).unwrap();
    let r = media::raster(&item, Time::new(0, 1).unwrap()).unwrap();
    assert!(r.linear.as_ref().unwrap()[1][0] > r.linear.as_ref().unwrap()[0][0]);
    assert_eq!(r.rgba[0], r.rgba[4]);
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
#[ignore = "requires macOS ImageIO/Quartz artwork helper"]
fn photoshop_merged_rgb_composite_imports() {
    let root = root();
    let path = root.join("plate.psd");
    let mut bytes = b"8BPS".to_vec();
    bytes.extend(1u16.to_be_bytes());
    bytes.extend([0; 6]);
    bytes.extend(3u16.to_be_bytes());
    bytes.extend(2u32.to_be_bytes());
    bytes.extend(2u32.to_be_bytes());
    bytes.extend(8u16.to_be_bytes());
    bytes.extend(3u16.to_be_bytes());
    for _ in 0..3 {
        bytes.extend(0u32.to_be_bytes());
    }
    bytes.extend(0u16.to_be_bytes());
    bytes.extend([255, 255, 255, 255, 0, 0, 0, 0, 0, 0, 0, 0]);
    std::fs::write(&path, bytes).unwrap();
    let item = media::import(&path, &root.join("Media"), "psd-source".into()).unwrap();
    let r = media::raster(&item, Time::new(0, 1).unwrap()).unwrap();
    assert_eq!((r.width, r.height), (2, 2));
    assert!(r.rgba[0] > 240 && r.rgba[1] < 10);
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
#[ignore = "requires macOS Quartz artwork helper"]
fn pdf_compatible_illustrator_imports_first_page() {
    let root = root();
    let path = root.join("vector.ai");
    let stream = "1 0 0 rg 0 0 64 36 re f\n";
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Count 1 /Kids [3 0 R] >>".into(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 64 36] /Resources << >> /Contents 4 0 R >>"
            .into(),
        format!(
            "<< /Length {} >>\nstream\n{}endstream",
            stream.len(),
            stream
        ),
    ];
    let mut pdf = "%PDF-1.4\n".to_string();
    let mut offsets = Vec::new();
    for (i, o) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf += &format!("{} 0 obj\n{}\nendobj\n", i + 1, o);
    }
    let xref = pdf.len();
    pdf += "xref\n0 5\n0000000000 65535 f \n";
    for offset in offsets {
        pdf += &format!("{offset:010} 00000 n \n");
    }
    pdf += &format!("trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n");
    std::fs::write(&path, pdf).unwrap();
    let item = media::import(&path, &root.join("Media"), "ai-source".into()).unwrap();
    let r = media::raster(&item, Time::new(0, 1).unwrap()).unwrap();
    assert_eq!((r.width, r.height), (64, 36));
    assert!(r.rgba[0] > 240 && r.rgba[1] < 10);
    let helper = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/release/afs-movie");
    let output = std::process::Command::new(&helper)
        .arg("vector-artwork")
        .arg(&path)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let (doc, _) = aetherflow_headless::artwork_import::vector_document(
        &editor::blank(),
        &output.stdout,
        "Editable AI",
    )
    .unwrap();
    assert_eq!(doc.composition().layers.len(), 1);
    assert!(doc.composition().layers[0].shape.is_some());
    assert!(render::at_frame(&doc, 0)
        .unwrap()
        .pixels
        .iter()
        .all(|p| *p == [1., 0., 0., 1.]));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[ignore = "requires native GPU; run explicitly with isolated WGSL package fixture"]
fn integer_precision_rounds_between_exposure_effects() {
    let _gpu_registry = gpu_test_support::GpuRegistry::new(&["studio.aetherflow.exposure"]);
    _gpu_registry.enable(&["studio.aetherflow.exposure"]);
    let mut d = editor::blank();
    d.composition_mut().width = 1;
    d.composition_mut().height = 1;
    let l = &mut d.composition_mut().layers[0];
    l.position = [0., 0.];
    l.size = [1., 1.];
    l.tracks.clear();
    l.color_linear = [0.105, 0., 0., 1.];
    l.effects = vec![aetherflow_headless::effects::default_effect("exposure"); 2];
    l.effects[0].amount = -1.;
    l.effects[1].amount = 1.;
    editor::feature(&mut d, "color-effects.v1");
    aetherflow_headless::precision::set(&mut d, 8).unwrap();
    let image = render::at_frame(&d, 0).unwrap();
    assert!(
        (image.pixels[0][0] - 28. / 255.).abs() < 1e-6,
        "{:?}",
        image.pixels
    );
}
