use aetherflow_headless::{
    document::{Document, Time},
    editor, generation,
    render::{self, Image, ImageRole},
    session::{Command, Session},
    workflows as wf,
};
#[test]
fn generated_asset_is_undoable_portable_and_evaluates_without_runtime() {
    let root = std::env::temp_dir().join(format!("afs-generation-test-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let png = root.join("fixture.png");
    let image = Image {
        role: ImageRole::Color,
        width: 2,
        height: 2,
        time: Time::new(0, 1).unwrap(),
        pixels: vec![[0.25, 0.5, 0.75, 1.]; 4],
    };
    std::fs::write(&png, render::png_bytes(&image).unwrap()).unwrap();
    let exr = root.join("fixture.exr");
    std::fs::write(
        &exr,
        aetherflow_headless::export::image_bytes(
            &image,
            aetherflow_headless::export::ImageFormat::Exr32,
            None,
        )
        .unwrap(),
    )
    .unwrap();
    for kind in ["image_generate", "hdri_generate"] {
        let mut doc = editor::blank();
        let mut w = wf::new_workflow("generation", "Generation fixture");
        w.width = 2;
        w.height = 2;
        let mut n = wf::new_node(&w, kind);
        n.generation.as_mut().unwrap().prompt = "Fixture contract test".into();
        let id = n.id.clone();
        w.nodes.push(n);
        let viewer = wf::new_node(&w, "image_output");
        let oid = viewer.id.clone();
        w.nodes.push(viewer);
        wf::connect(
            &mut w,
            &oid,
            0,
            Some(wf::Link {
                node: id.clone(),
                port: "Image".into(),
            }),
        )
        .unwrap();
        wf::store(
            &mut doc,
            &wf::Book {
                version: 1,
                workflows: vec![w],
            },
        )
        .unwrap();
        assert!(wf::build(&doc, &wf::read(&doc).unwrap().workflows[0], &oid).is_err());
        let original = doc.clone();
        let next = generation::accept(
            &doc,
            "generation",
            &id,
            if kind == "hdri_generate" { &exr } else { &png },
            &root,
            "fixture-not-model-inference",
        )
        .unwrap();
        let mut session = Session::new(doc).unwrap();
        session
            .apply(
                0,
                &[Command::ReplaceDocument {
                    document: next.clone(),
                }],
            )
            .unwrap();
        let reopened = Document::parse(&next.serialize().unwrap()).unwrap();
        let book = wf::read(&reopened).unwrap();
        let node = book.workflows[0].nodes.iter().find(|n| n.id == id).unwrap();
        assert_eq!(node.generation.as_ref().unwrap().versions.len(), 1);
        let (built, _) = wf::build(&reopened, &book.workflows[0], &oid).unwrap();
        let frame = render::at_frame(&built, 0).unwrap();
        assert!(frame.pixels.iter().any(|p| p[2] > 0.7));
        session.undo(session.revision()).unwrap();
        assert_eq!(session.snapshot().document, original);
        session.redo(session.revision()).unwrap();
        assert_eq!(session.snapshot().document, next);
        let again = generation::accept(
            &reopened,
            "generation",
            &id,
            if kind == "hdri_generate" { &exr } else { &png },
            &root,
            "second-fixture",
        )
        .unwrap();
        let versions = wf::read(&again).unwrap().workflows[0]
            .nodes
            .iter()
            .find(|n| n.id == id)
            .unwrap()
            .generation
            .as_ref()
            .unwrap()
            .versions
            .clone();
        assert_eq!(versions.len(), 2);
        assert_ne!(versions[0].asset, versions[1].asset);
        assert!(again.assets.iter().any(|a| a.id == versions[0].asset));
        assert!(generation::accept(&reopened, "generation", &id, &png, &root, "").is_err());
        let mut missing = reopened;
        missing
            .required_features
            .retain(|f| f != "generation-nodes.v1");
        assert!(missing.validate().is_err());
    }
}
