use aetherflow_headless::{document::Time, editor, export, provenance, render, storage};

#[test]
fn native_short_extension_keeps_legacy_projects_readable() {
    let doc = editor::blank();
    for name in ["/tmp/test.afp", "/tmp/test.AFP", "/tmp/test.aetherflow"] {
        let bytes = storage::project_bytes(&doc, std::path::Path::new(name)).unwrap();
        assert!(bytes.starts_with(storage::PROJECT_MAGIC));
        assert_eq!(storage::parse_project(&bytes).unwrap(), doc);
    }
    assert_eq!(
        storage::parse_project(&doc.serialize().unwrap()).unwrap(),
        doc
    );
}

#[test]
fn deep_exports_preserve_alpha_precision_highlights_and_project_link() {
    let image = render::Image {
        role: Default::default(),
        width: 2,
        height: 1,
        time: Time::new(0, 1).unwrap(),
        pixels: vec![[2., 0.25, 0., 0.5], [0., 0., 0., 0.]],
    };
    let origin = provenance::Origin {
        format: "aetherflow.render-origin".into(),
        version: 1,
        project_path: "/tmp/deep.afp".into(),
        composition: "comp".into(),
        details: None,
    };
    let png = export::image_bytes(&image, export::ImageFormat::Png16, Some(&origin)).unwrap();
    let decoded = image::load_from_memory(&png).unwrap().to_rgba16();
    assert_eq!(decoded.get_pixel(0, 0).0, [65535, 48192, 0, 32768]);
    assert_eq!(decoded.get_pixel(1, 0).0, [0; 4]);
    let bytes = export::image_bytes(&image, export::ImageFormat::Exr32, Some(&origin)).unwrap();
    let path = std::env::temp_dir().join(format!("afs-export-{}.exr", std::process::id()));
    std::fs::write(&path, bytes).unwrap();
    let decoded = image::open(&path).unwrap().to_rgba32f();
    assert_eq!(decoded.get_pixel(0, 0).0, [4., 0.5, 0., 0.5]);
    assert_eq!(decoded.get_pixel(1, 0).0, [0.; 4]);
    assert_eq!(provenance::from_render(&path).unwrap(), origin);
    std::fs::remove_file(path).unwrap();
}
