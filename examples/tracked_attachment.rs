//! Reproducible real-decoder/point-tracker workflow using the self-authored plate.
use aetherflow_headless::{
    document::Time,
    editor, evaluate, media, render,
    session::{Command, Session},
    storage, tracking, workflows as wf,
};
use std::{path::PathBuf, sync::atomic::AtomicBool};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().collect();
    let source = PathBuf::from(
        args.get(1)
            .ok_or("Pass generated plate.mov then output directory")?,
    );
    let out = PathBuf::from(args.get(2).ok_or("Output directory required")?);
    std::fs::create_dir_all(&out)?;
    let out = std::fs::canonicalize(out)?;
    let mut d = editor::blank();
    let item = media::import(&source, &out, "tracking-plate".into())?;
    assert_eq!(
        item.size,
        [192., 128.],
        "Use generate_tracking_keyer.py plate"
    );
    d.assets.push(item);
    for f in ["project-items.v1", "media-sources.v1", "transform-2d.v1"] {
        editor::feature(&mut d, f);
    }
    let c = d.composition_mut();
    c.name = "Tracked Attachment".into();
    c.width = 192;
    c.height = 128;
    c.fps = Time::new(24, 1)?;
    c.duration = Time::new(1, 1)?;
    let plate = &mut c.layers[0];
    plate.name = "Track this footage".into();
    plate.source = Some("tracking-plate".into());
    plate.size = [192., 128.];
    plate.position = [0., 0.];
    plate.tracks.clear();
    let plate_id = plate.id.clone();
    let mut marker = plate.clone();
    marker.id = "attachment".into();
    marker.name = "Tracked attachment".into();
    marker.source = None;
    marker.size = [8., 8.];
    marker.position = [60., 28.];
    marker.color_linear = [1., 0.8, 0., 1.];
    c.layer_order.push(marker.id.clone());
    c.layers.push(marker);
    editor::materialize_sources(&mut d)?;
    let mut t = tracking::new(&d, &plate_id, 0, 0)?;
    t.name = "Textured patch".into();
    t.first = 0;
    t.last = 23;
    t.points[0].center = [64., 64.];
    t.points[0].offset = [0., -32.];
    let cancel = AtomicBool::new(false);
    let start = std::time::Instant::now();
    t = tracking::analyze(&d, &t, 0, 23, &cancel, |_| {})?;
    let analysis_ms = start.elapsed().as_secs_f64() * 1000.;
    assert_eq!(t.points[0].samples.len(), 24);
    let mut errors = vec![];
    for sample in &t.points[0].samples {
        assert!(
            sample.valid,
            "Unreliable frame {}: {}",
            sample.frame, sample.reason
        );
        let f = sample.frame as f64;
        errors.push((sample.center[0] - 64. - f * 0.6).hypot(sample.center[1] - 64. - f * 0.35));
    }
    errors.sort_by(f64::total_cmp);
    assert!(
        (errors[11] + errors[12]) * 0.5 <= 0.5 && errors[22] <= 1.,
        "Accuracy: {errors:?}"
    );
    // A known manual correction guides only the later interval.
    let unaffected: Vec<_> = t.points[0]
        .samples
        .iter()
        .filter(|s| s.frame < 12)
        .cloned()
        .collect();
    t.points[0].anchors.push(tracking::Anchor {
        frame: 12,
        center: [71.2, 68.2],
        offset: [0., -32.],
    });
    t = tracking::analyze(&d, &t, 12, 23, &cancel, |_| {})?;
    assert_eq!(
        unaffected,
        t.points[0]
            .samples
            .iter()
            .filter(|s| s.frame < 12)
            .cloned()
            .collect::<Vec<_>>()
    );
    assert!(t.points[0]
        .samples
        .iter()
        .any(|s| s.frame == 12 && s.manual));
    tracking::store(&mut d, &[t.clone()])?;
    let baked = tracking::bake(&d, &t.id, Some("attachment"), false, false, false)?;
    assert_eq!(
        tracking::bake(&baked, &t.id, Some("attachment"), false, false, false)?,
        baked
    );
    let target = baked
        .composition()
        .layers
        .iter()
        .find(|l| l.id == "attachment")
        .unwrap();
    let position = evaluate::layer_values(target, Time::new(23, 24)?)?.0;
    assert!(
        (position[0] - 73.8).hypot(position[1] - 36.05) <= 0.5,
        "Attachment offset/motion mismatch: {position:?}"
    );
    let mut session = Session::new(d.clone())?;
    session.apply(
        session.revision(),
        &[Command::ReplaceDocument {
            document: baked.clone(),
        }],
    )?;
    session.undo(session.revision())?;
    assert_eq!(session.snapshot().document, d);
    d = baked;
    let mut w = wf::new_workflow("tracked-attachment", "Tracked Attachment");
    w.width = 192;
    w.height = 128;
    w.frames = 24;
    let mut n = wf::new_node(&w, "composition");
    wf::bind(&d, &mut n, &d.composition().id)?;
    w.nodes.push(n);
    for kind in ["image_output", "render_output"] {
        let n = wf::new_node(&w, kind);
        let id = n.id.clone();
        w.nodes.push(n);
        wf::connect(
            &mut w,
            &id,
            0,
            Some(wf::Link {
                node: "node-1".into(),
                port: "Image".into(),
            }),
        )?;
    }
    wf::store(
        &mut d,
        &wf::Book {
            version: 1,
            workflows: vec![w.clone()],
        },
    )?;
    let preset = wf::preset(&w)?;
    assert_eq!(wf::import(&preset, &d)?.nodes, w.nodes);
    storage::atomic_write(
        &out.join("tracked-attachment.workflow.json"),
        &preset,
        storage::Fault::None,
    )?;
    let project = out.join("tracked-attachment.afp");
    storage::atomic_write(
        &project,
        &storage::project_bytes(&d, &project)?,
        storage::Fault::None,
    )?;
    let reopened = storage::open(&project)?;
    media::purge_caches();
    assert_eq!(tracking::read(&reopened), tracking::read(&d));
    for frame in [0, 12, 23] {
        let image = render::at_frame(&d, frame)?;
        assert_eq!(render::at_frame(&reopened, frame)?.pixels, image.pixels);
        for output in ["node-2", "node-3"] {
            let (built, _) = wf::build(&d, &w, output)?;
            assert_eq!(render::at_frame(&built, frame)?.pixels, image.pixels);
        }
        storage::atomic_write(
            &out.join(format!("frame-{frame:04}.png")),
            &render::png_bytes(&image)?,
            storage::Fault::None,
        )?;
    }
    println!(
        "{}",
        serde_json::json!({"status":"pass","project":project,"coverage":24,"expected_frames":24,"median_source_pixel_error":(errors[11]+errors[12])*0.5,"p95_source_pixel_error":errors[22],"analysis_including_decode_ms":analysis_ms,"correction_retrack":"preserved earlier samples","repeat_bake":"exact","undo":"exact","reopen_purge":"exact","native_ui":"NOT RUN"})
    );
    Ok(())
}
