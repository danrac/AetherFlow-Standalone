use aetherflow_headless::{artwork_import, editor, render, storage};
use std::sync::atomic::AtomicBool;

// Independent raw PSD fixture with a cropped translucent layer and a hidden
// multiply layer at a different nonzero canvas offset.
fn fixture() -> Vec<u8> {
    let mut b = b"8BPS".to_vec();
    b.extend(1u16.to_be_bytes());
    b.extend([0; 6]);
    b.extend(3u16.to_be_bytes());
    b.extend(2u32.to_be_bytes());
    b.extend(3u32.to_be_bytes());
    b.extend(8u16.to_be_bytes());
    b.extend(3u16.to_be_bytes());
    b.extend(0u32.to_be_bytes());
    b.extend(0u32.to_be_bytes());
    let layers = [
        (
            "Offset",
            0i32,
            1i32,
            1u8,
            2u8,
            128u8,
            *b"norm",
            [255, 0, 0, 128],
        ),
        (
            "Hidden Multiply",
            1,
            0,
            1,
            1,
            255,
            *b"mul ",
            [0, 255, 0, 255],
        ),
    ];
    let mut info = (layers.len() as i16).to_be_bytes().to_vec();
    for (name, top, left, height, width, opacity, blend, _) in &layers {
        for n in [
            *top,
            *left,
            *top + i32::from(*height),
            *left + i32::from(*width),
        ] {
            info.extend(n.to_be_bytes());
        }
        info.extend(4u16.to_be_bytes());
        for channel in [0i16, 1, 2, -1] {
            info.extend(channel.to_be_bytes());
            let channel_bytes = u32::from(*height) * u32::from(*width) + 2;
            info.extend(channel_bytes.to_be_bytes());
        }
        info.extend(b"8BIM");
        info.extend(blend);
        info.extend([
            *opacity,
            0,
            if *name == "Hidden Multiply" { 2 } else { 0 },
            0,
        ]);
        let padded_name_len = (name.len() + 1).div_ceil(4) * 4;
        let extra_len = 8 + padded_name_len;
        info.extend((extra_len as u32).to_be_bytes());
        info.extend([0; 8]);
        info.push(name.len() as u8);
        info.extend(name.as_bytes());
        info.resize(info.len() + padded_name_len - name.len() - 1, 0);
    }
    for (_, _, _, height, width, _, _, rgba) in &layers {
        let channels = [rgba[0], rgba[1], rgba[2], rgba[3]];
        for channel in channels {
            info.extend(0u16.to_be_bytes());
            for _ in 0..usize::from(*height) * usize::from(*width) {
                info.push(channel);
            }
        }
    }
    let mut section = (info.len() as u32).to_be_bytes().to_vec();
    section.extend(info);
    section.extend(0u32.to_be_bytes());
    b.extend((section.len() as u32).to_be_bytes());
    b.extend(section);
    b.extend(0u16.to_be_bytes());
    for channel in [0u8, 0, 0] {
        b.extend([channel; 6]);
    }
    b
}

#[test]
fn layered_psd_creates_real_source_items_and_renderable_layers() {
    let root = std::env::temp_dir().join(format!("afs-layered-test-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join("Art.psd");
    std::fs::write(&file, fixture()).unwrap();
    let original = editor::blank();
    let (doc, comp) = artwork_import::layered_psd(
        &original,
        &file,
        &root.join("Media"),
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    assert_eq!(doc.composition().id, comp);
    assert_eq!(doc.composition().layers.len(), 2);
    assert_eq!(doc.composition().layers[0].name, "Hidden Multiply");
    assert_eq!(doc.composition().layers[0].position, [0., 1.]);
    assert!(!doc.composition().layers[0].visible);
    assert_eq!(doc.composition().layers[0].blend, "multiply");
    assert_eq!(doc.composition().layers[1].name, "Offset");
    assert_eq!(doc.composition().layers[1].position, [1., 0.]);
    assert_eq!(doc.composition().layers[1].opacity, 128. / 255.);
    assert_eq!(doc.composition().layers[1].blend, "normal");
    assert_eq!(doc.assets.len(), original.assets.len() + 3);
    let layer_png = doc
        .assets
        .iter()
        .find(|asset| asset.name == "Offset")
        .unwrap()
        .path
        .as_ref()
        .unwrap();
    assert_eq!(
        image::open(layer_png).unwrap().to_rgba8().into_raw(),
        [255, 0, 0, 128].repeat(2),
        "GPU crop and final PNG encoder must preserve the exact source RGBA8 pixels"
    );
    let hidden_png = doc
        .assets
        .iter()
        .find(|asset| asset.name == "Hidden Multiply")
        .unwrap()
        .path
        .as_ref()
        .unwrap();
    assert_eq!(
        image::open(hidden_png).unwrap().to_rgba8().into_raw(),
        vec![0, 255, 0, 255]
    );
    let rendered = render::at_frame(&doc, 0).unwrap();
    let bytes = storage::project_bytes(&doc, &root.join("Art.afp")).unwrap();
    std::fs::write(root.join("Art.afp"), bytes).unwrap();
    let reopened = storage::open(&root.join("Art.afp")).unwrap();
    assert_eq!(
        render::at_frame(&reopened, 0).unwrap().pixels,
        rendered.pixels,
        "layer order, hidden state, opacity, blend, and offset must survive save/reopen"
    );
    let cancelled = root.join("Cancelled");
    assert!(artwork_import::layered_psd(
        &original,
        &file,
        &cancelled,
        &AtomicBool::new(true),
        |_| {}
    )
    .is_err());
    assert_eq!(std::fs::read_dir(cancelled).unwrap().count(), 0);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn imported_vector_points_remain_editable_and_saveable() {
    let data=br#"{"width":2,"height":2,"paths":[{"points":[[0,0],[0,0],[0,0],[2,0],[2,0],[2,0],[2,2],[2,2],[2,2],[0,2],[0,2],[0,2]],"color":[1,0,0,1]}]}"#;
    let (mut doc, _) = artwork_import::vector_document(&editor::blank(), data, "Vector").unwrap();
    assert_eq!(
        render::at_frame(&doc, 0).unwrap().pixels,
        vec![[1., 0., 0., 1.]; 4]
    );
    let layer = &mut doc.composition_mut().layers[0];
    assert_eq!(layer.shape.as_ref().unwrap().kind, "bezier");
    // Native shape edits affect the actual render, not just a separate preview.
    for p in &mut layer.shape.as_mut().unwrap().points {
        p[0] *= 0.5;
    }
    let reopened = storage::parse_project(&doc.serialize().unwrap()).unwrap();
    assert_eq!(render::at_frame(&reopened, 0).unwrap().pixels[1][3], 0.);
}
