use aetherflow_headless::{
    document::{Document, Time},
    render,
    session::{Command, Session},
    storage,
};

fn fixture() -> Session {
    Session::new(Document::parse(include_bytes!("../examples/two-solids.json")).unwrap()).unwrap()
}

#[test]
fn solo_saves_and_undoes_without_changing_the_visibility_switches() {
    let mut session = fixture();
    let initial = session.snapshot().document;
    session
        .apply(
            0,
            &[Command::Solo {
                layer: "solid-red".into(),
                value: true,
            }],
        )
        .unwrap();
    let solo = session.snapshot().document;
    assert!(solo.composition().layers[1].solo);
    assert!(solo.composition().layers.iter().all(|layer| layer.visible));
    let saved = storage::project_bytes(&solo, std::path::Path::new("solo.afp")).unwrap();
    let restored = storage::parse_project(&saved).unwrap();
    assert_eq!(restored, solo);
    let time = Time::new(0, 1).unwrap();
    let before = render::at_time(&initial, time).unwrap();
    let after = render::at_time(&restored, time).unwrap();
    assert_eq!(before.pixels[0], [0.5, 0., 0.5, 1.]);
    assert_eq!(after.pixels[0], [0.5, 0., 0., 0.5]);
    assert_eq!(after.pixels[2], [0.; 4]);
    session
        .apply(
            session.revision(),
            &[Command::Solo {
                layer: "solid-blue".into(),
                value: true,
            }],
        )
        .unwrap();
    assert_eq!(
        render::at_time(&session.snapshot().document, time)
            .unwrap()
            .pixels,
        before.pixels
    );
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, solo);
    session.undo(session.revision()).unwrap();
    assert_eq!(session.snapshot().document, initial);
}

#[test]
#[ignore = "requires native GPU"]
fn solo_masks_the_same_layers_in_full_and_half_resolution_gpu_rendering() {
    let mut doc = fixture().snapshot().document;
    doc.composition_mut().layers[1].solo = true;
    aetherflow_headless::editor::feature(&mut doc, "layer-solo.v1");
    let time = Time::new(0, 1).unwrap();
    let full = render::at_time_gpu_cancelable(&doc, time, &|| false)
        .unwrap()
        .readback_image()
        .unwrap();
    assert_eq!(full.pixels[0], [0.5, 0., 0., 0.5]);
    assert_eq!(full.pixels[2], [0.; 4]);
    let half = render::at_time_gpu_preview_cancelable(&doc, time, 2, &|| false)
        .unwrap()
        .readback_image()
        .unwrap();
    assert_eq!(half.pixels, vec![[0.5, 0., 0., 0.5], [0.; 4]]);
}
