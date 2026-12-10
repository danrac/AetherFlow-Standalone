use aetherflow_headless::{
    editor, provenance, render,
    session::{Command, Session},
    storage,
};
static TEMP_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
fn temp() -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!(
        "afs-native-project-{}-{}-{}",
        std::process::id(),
        TEMP_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&p).unwrap();
    p
}
#[test]
fn native_file_roundtrip_legacy_read_version_rejection_and_atomic_save() {
    let root = temp();
    let path = root.join("Artist project.aetherflow");
    let d = editor::blank();
    let mut save = storage::SaveTarget::new(path.clone()).unwrap();
    save.save(&d, storage::Fault::None).unwrap();
    assert!(std::fs::read(&path)
        .unwrap()
        .starts_with(storage::PROJECT_MAGIC));
    assert_eq!(storage::open(&path).unwrap(), d);
    assert_eq!(storage::parse_project(&d.serialize().unwrap()).unwrap(), d);
    assert!(storage::parse_project(b"AETHERFLOW PROJECT 2\n{}").is_err());
    let mut next = d.clone();
    next.composition_mut().name = "New title".into();
    assert!(save.save(&next, storage::Fault::BeforeReplace).is_err());
    assert_eq!(storage::open(&path).unwrap(), d);
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn png_metadata_links_saved_project_and_never_changes_pixels() {
    let root = temp();
    let project = root.join("Saved project.aetherflow");
    let mut d = editor::blank();
    storage::SaveTarget::new(project.clone())
        .unwrap()
        .save(&d, storage::Fault::None)
        .unwrap();
    provenance::attach(&mut d, &project, true);
    let origin = provenance::get(&d).unwrap();
    let frame = render::at_frame(&d, 0).unwrap();
    let plain = render::png_bytes(&frame).unwrap();
    let tagged = render::png_bytes_with_origin(&frame, Some(&origin)).unwrap();
    let path = root.join("render.png");
    std::fs::write(&path, &tagged).unwrap();
    assert_eq!(provenance::from_render(&path).unwrap(), origin);
    assert_eq!(
        image::load_from_memory(&plain).unwrap(),
        image::load_from_memory(&tagged).unwrap()
    );
    assert_eq!(
        storage::open(std::path::Path::new(&origin.project_path)).unwrap(),
        editor::blank()
    );
    provenance::attach(&mut d, &project, false);
    assert!(provenance::get(&d).is_none());
    provenance::attach(&mut d, &root.join("unsaved.aetherflow"), true);
    assert!(provenance::get(&d).is_none());
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn null_is_a_project_item_and_never_renders_even_when_visible() {
    let d = editor::blank();
    let before = render::at_frame(&d, 0).unwrap();
    let (id, Command::ReplaceDocument { document: mut next }) = editor::new_null(&d).unwrap()
    else {
        panic!()
    };
    let l = next
        .composition()
        .layers
        .iter()
        .find(|l| l.id == id)
        .unwrap();
    assert_eq!(l.kind, "null");
    assert!(l.visible);
    let source = l.source.as_ref().unwrap();
    assert_eq!(
        next.assets.iter().find(|a| &a.id == source).unwrap().kind,
        "null"
    );
    assert_eq!(render::at_frame(&next, 0).unwrap().pixels, before.pixels);
    editor::materialize_sources(&mut next).unwrap();
    assert_eq!(render::at_frame(&next, 0).unwrap().pixels, before.pixels);
    let mut session = Session::new(d.clone()).unwrap();
    session
        .apply(0, &[Command::ReplaceDocument { document: next }])
        .unwrap();
    session.undo(1).unwrap();
    assert_eq!(session.snapshot().document, d);
}

#[test]
#[ignore = "requires native macOS movie helper and encoders"]
fn movie_project_metadata_survives_h264_prores_and_audio_mix() {
    use aetherflow_headless::{document::ProjectItem, movie};
    let root = temp();
    let project = root.join("Movie source.aetherflow");
    let mut d = editor::blank();
    {
        let c = d.composition_mut();
        c.width = 64;
        c.height = 64;
        c.layers[0].size = [64., 64.];
    }
    // Independently generated mono PCM for the audio-mixing export path.
    let samples: Vec<i16> = (0..4410)
        .map(|i| ((i as f64 * 440. * std::f64::consts::TAU / 44100.).sin() * 2000.) as i16)
        .collect();
    let len = (samples.len() * 2) as u32;
    let mut wav = Vec::new();
    wav.extend(b"RIFF");
    wav.extend((36 + len).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(44100u32.to_le_bytes());
    wav.extend(88200u32.to_le_bytes());
    wav.extend(2u16.to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(len.to_le_bytes());
    for sample in samples {
        wav.extend(sample.to_le_bytes());
    }
    let audio = root.join("tone.wav");
    std::fs::write(&audio, wav).unwrap();
    d.assets.push(ProjectItem {
        path_geometry: None,
        primitive: None,
        id: "test-audio".into(),
        name: "Test audio".into(),
        kind: "audio".into(),
        size: [64., 64.],
        color_linear: [1.; 4],
        shape: None,
        path: Some(audio.display().to_string()),
        duration: Some(0.1),
    });
    editor::feature(&mut d, "media-sources.v1");
    editor::feature(&mut d, "project-items.v1");
    let (_, Command::ReplaceDocument { document }) = editor::instance(&d, "test-audio").unwrap()
    else {
        panic!()
    };
    d = document;
    storage::SaveTarget::new(project.clone())
        .unwrap()
        .save(&d, storage::Fault::None)
        .unwrap();
    provenance::attach(&mut d, &project, true);
    let expected = provenance::get(&d).unwrap();
    for codec in [
        movie::Codec::H264,
        movie::Codec::Prores422,
        movie::Codec::Prores4444,
    ] {
        let path = root.join(format!("{}.{}", codec.label(), codec.extension()));
        let result = movie::video_only(
            &d,
            0,
            &path,
            (0, 1),
            codec,
            &std::sync::atomic::AtomicBool::new(false),
            |_| {},
        )
        .unwrap();
        assert!(result.status.starts_with("complete"), "{}", result.status);
        assert_eq!(provenance::from_render(&path).unwrap(), expected);
        eprintln!(
            "{}: embedded project locator survived encoding and audio mix",
            codec.label()
        );
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires built native helper and generated MOV fixture"]
fn mov_import_over_old_size_limit_and_between_source_frames() {
    use aetherflow_headless::{document::Time, media};
    let root = temp();
    let source = root.join("Large plate.MOV");
    let fixture =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("out/tracking-keyer-demo/plate.mov");
    std::fs::copy(fixture, &source).unwrap();
    // A sparse tail preserves the independently encoded movie while exceeding the old admission limit.
    std::fs::OpenOptions::new()
        .write(true)
        .open(&source)
        .unwrap()
        .set_len(513 * 1024 * 1024)
        .unwrap();
    let item = media::import(&source, &root.join("Imported"), "large-movie".into()).unwrap();
    assert_eq!(item.kind, "video");
    assert!(item.duration.unwrap() > 0.9);
    assert_eq!(
        std::fs::metadata(item.path.as_ref().unwrap())
            .unwrap()
            .len(),
        513 * 1024 * 1024
    );
    let frame = media::raster(&item, Time::new(1, 100).unwrap()).unwrap();
    assert_eq!((frame.width, frame.height), (192, 128));
    assert!(frame.rgba.iter().any(|v| *v != 0));
    std::fs::remove_dir_all(root).unwrap();
}
