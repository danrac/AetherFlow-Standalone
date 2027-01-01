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
    for codec in movie::Codec::ALL {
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
        let actual=provenance::from_render(&path).unwrap();
        assert!(actual.same_legacy(&expected));
        let details=actual.details.as_ref().expect("XML or explicit sidecar");
        let expected_details=expected.details.as_ref().unwrap();
        assert_eq!(details.document_id,expected_details.document_id);
        assert_eq!(details.saved_sha256,expected_details.saved_sha256);
        assert_eq!((details.first_frame,details.last_frame),(Some(0),Some(1)));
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

#[test]
fn versioned_xml_project_origin_roundtrips_native_stills_and_imported_media() {
    use aetherflow_headless::{provenance, export, media, render};
    let root=temp();
    let path=root.join("Original & É.afp");
    let mut original=editor::new_project();
    original.composition_mut().width=8;
    original.composition_mut().height=8;
    original.composition_mut().name="R&D – É".into();
    storage::SaveTarget::new(path.clone()).unwrap().save(&original,storage::Fault::None).unwrap();
    let mut render_doc=original.clone();
    provenance::attach(&mut render_doc,&path,true);
    provenance::update_range(&mut render_doc,0,0);
    let origin=provenance::get(&render_doc).unwrap();
    let details=origin.details.as_ref().unwrap();
    assert_eq!(details.composition_name,"R&D – É");
    assert_eq!(details.document_id,original.document_id);
    let xml=origin.xml().unwrap().unwrap();
    assert!(xml.contains("&amp;") && xml.contains("&#xC9;"));
    assert_eq!(provenance::Origin::from_xml(&xml).unwrap(),origin);
    assert!(provenance::Origin::from_xml(&format!("<!DOCTYPE x [<!ENTITY test SYSTEM 'file:///etc/passwd'>]>{xml}")).is_err());
    assert!(provenance::Origin::from_xml(&xml.replace("</af:Version>","</af:Version><af:Version>2</af:Version>")).is_err());
    let legacy:serde_json::Value=serde_json::from_str(&origin.legacy_json().unwrap()).unwrap();
    assert!(legacy.get("details").is_none());
    assert_eq!(legacy["project_path"],origin.project_path);

    let frame=render::at_frame(&render_doc,0).unwrap();
    for format in export::ImageFormat::ALL {
        let tagged=export::image_bytes(&frame,format,Some(&origin)).unwrap();
        let plain=export::image_bytes(&frame,format,None).unwrap();
        let file=root.join(format!("test-{}.{}",format.id(),format.extension()));
        std::fs::write(&file,&tagged).unwrap();
        assert_eq!(provenance::from_render(&file).unwrap(),origin);
        // Metadata must not change source pixels for any supported still
        // format; decode using its own codec, not PNG for every integer format.
        let read_format=match format {
            export::ImageFormat::Exr32 => image::ImageFormat::OpenExr,
            export::ImageFormat::Tiff8 | export::ImageFormat::Tiff16 => image::ImageFormat::Tiff,
            export::ImageFormat::Png8 | export::ImageFormat::Png16 => image::ImageFormat::Png,
        };
        let a=image::load_from_memory_with_format(&plain,read_format).unwrap();
        let b=image::load_from_memory_with_format(&tagged,read_format).unwrap();
        assert_eq!(a,b);
        let imported=media::import(&file,&root.join("managed"),"imported".into()).unwrap();
        assert_eq!(provenance::from_render(std::path::Path::new(imported.path.as_ref().unwrap())).unwrap(),origin);
    }
    let (opened,_)=provenance::open_verified_project(&origin,&path,false).unwrap();
    assert_eq!(opened.document_id,original.document_id);
    // Another project with the same default composition ID must not be opened.
    let wrong=root.join("different.afp");
    storage::SaveTarget::new(wrong.clone()).unwrap().save(&editor::new_project(),storage::Fault::None).unwrap();
    assert!(provenance::open_verified_project(&origin,&wrong,false).is_err());
    let moved=root.join("Relinked.afp");
    std::fs::copy(&path,&moved).unwrap();
    assert!(provenance::open_verified_project(&origin,&moved,false).is_ok());
    let mut changed=original.clone();
    changed.composition_mut().name="Renamed original composition".into();
    storage::SaveTarget::new(moved.clone()).unwrap().save(&changed,storage::Fault::None).unwrap();
    // New unique project ID allows an artist to return to a legitimately
    // updated saved project, without treating a different project as itself.
    assert!(provenance::open_verified_project(&origin,&moved,false).is_ok());

    let old_origin:provenance::Origin=serde_json::from_str(&origin.legacy_json().unwrap()).unwrap();
    assert!(provenance::open_verified_project(&old_origin,&path,false).is_err());
    assert!(provenance::open_verified_project(&old_origin,&path,true).is_ok());
    provenance::attach(&mut render_doc,&path,false);
    assert!(provenance::get(&render_doc).is_none());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn sequence_reference_embeds_render_range_on_each_frame_and_writes_movie_packet() {
    use aetherflow_headless::{provenance,export};
    let root=temp();
    let path=root.join("Source.afp");
    let mut doc=editor::new_project();
    doc.composition_mut().width=8;
    doc.composition_mut().height=8;
    storage::SaveTarget::new(path.clone()).unwrap().save(&doc,storage::Fault::None).unwrap();
    provenance::attach(&mut doc,&path,true);
    let output=root.join("sequence");
    let report=export::sequence_reference(&doc,0,&output,0,1,&std::sync::atomic::AtomicBool::new(false),|_|{}).unwrap();
    assert_eq!(report.completed_frames,2);
    let first=provenance::from_render(&output.join("frame-000000.png")).unwrap();
    let second=provenance::from_render(&output.join("frame-000001.png")).unwrap();
    assert_eq!(first,second);
    assert_eq!(first.details.as_ref().unwrap().first_frame,Some(0));
    assert_eq!(first.details.as_ref().unwrap().last_frame,Some(1));
    let packet=provenance::read_xml_file(&output.join(provenance::SEQUENCE_XMP)).unwrap();
    assert_eq!(provenance::Origin::from_xml(&packet).unwrap(),first);
    std::fs::remove_dir_all(root).unwrap();
}
