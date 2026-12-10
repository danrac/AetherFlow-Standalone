//! A live shared body followed by two alternate end cards, picture-only.
use aetherflow_headless::{editor, render, storage, workflows as wf};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::path::PathBuf::from(std::env::args().nth(1).ok_or("Output directory required")?);
    std::fs::create_dir_all(&out)?;
    let mut doc = editor::demo();
    doc.composition_mut().name = "Shared Body".into();
    editor::materialize_sources(&mut doc)?;
    let mut w = wf::new_workflow("sequence-demo", "Body and End Cards");
    w.frames = 60;
    let mut body = wf::new_node(&w, "composition");
    wf::bind(&doc, &mut body, &doc.composition().id)?;
    w.nodes.push(body);
    for (id, color) in [
        ("end-a", [0.1, 0.6, 0.2, 1.]),
        ("end-b", [0.6, 0.1, 0.2, 1.]),
    ] {
        let mut a = doc.assets[0].clone();
        a.id = id.into();
        a.name = id.into();
        a.path = None;
        a.kind = "solid".into();
        a.size = [640., 360.];
        a.color_linear = color;
        a.shape = None;
        doc.assets.push(a);
        let mut n = wf::new_node(&w, "object");
        wf::bind(&doc, &mut n, id)?;
        w.nodes.push(n);
    }
    for end in ["node-2", "node-3"] {
        let mut seq = wf::new_node(&w, "sequence");
        seq.inputs = vec![
            Some(wf::Link {
                node: "node-1".into(),
                port: "Image".into(),
            }),
            Some(wf::Link {
                node: end.into(),
                port: "Image".into(),
            }),
        ];
        seq.segments = vec![
            wf::Segment {
                trim: 0,
                frames: 48,
            },
            wf::Segment {
                trim: 0,
                frames: 24,
            },
        ];
        seq.overlap_frames = 12;
        let sid = seq.id.clone();
        w.nodes.push(seq);
        let mut sink = wf::new_node(&w, "render_output");
        sink.name = format!("Delivery {}", end);
        sink.inputs[0] = Some(wf::Link {
            node: sid,
            port: "Image".into(),
        });
        w.nodes.push(sink);
    }
    wf::store(
        &mut doc,
        &wf::Book {
            version: 1,
            workflows: vec![w.clone()],
        },
    )?;
    let path = out.join("sequence-transition.afp");
    storage::atomic_write(
        &path,
        &storage::project_bytes(&doc, &path)?,
        storage::Fault::None,
    )?;
    storage::atomic_write(
        &out.join("sequence-transition.workflow.json"),
        &wf::preset(&w)?,
        storage::Fault::None,
    )?;
    let reopened = storage::open(&path)?;
    let batch = wf::render_batch(&reopened, &wf::read(&reopened)?.workflows[0])?;
    assert_eq!(
        render::at_frame(&batch[0].1, 35)?.pixels,
        render::at_frame(&batch[1].1, 35)?.pixels
    );
    assert_ne!(
        render::at_frame(&batch[0].1, 48)?.pixels,
        render::at_frame(&batch[1].1, 48)?.pixels
    );
    for (name, d) in batch {
        for f in [0, 35, 42, 59] {
            storage::atomic_write(
                &out.join(format!("{name}-{f}.png")),
                &render::png_bytes(&render::at_frame(&d, f)?)?,
                storage::Fault::None,
            )?;
        }
    }
    println!("PASS: shared body, overlap boundaries, distinct end cards, reopened batch renders");
    Ok(())
}
