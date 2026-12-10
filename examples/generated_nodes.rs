//! Connect actual generated files to Viewer/Render and verify persistence without inference.
use aetherflow_headless::{
    editor,
    export::{self, ImageFormat},
    generation, render,
    session::{Command, Session},
    storage, workflows as wf,
};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::path::PathBuf::from(std::env::args().nth(1).ok_or("output directory")?);
    let image = std::path::PathBuf::from(std::env::args().nth(2).ok_or("generated PNG")?);
    let hdri = std::path::PathBuf::from(std::env::args().nth(3).ok_or("generated EXR")?);
    std::fs::create_dir_all(&out)?;
    let mut doc = editor::blank();
    let mut book = wf::Book {
        version: 1,
        workflows: vec![],
    };
    for (kind, width, height, prompt) in [
        (
            "image_generate",
            256,
            256,
            "A studio photograph of a copper sphere on a dark stone pedestal, soft lighting",
        ),
        (
            "hdri_generate",
            256,
            128,
            "bright studio softbox warm lights",
        ),
    ] {
        let mut w = wf::new_workflow(kind, kind);
        w.width = width;
        w.height = height;
        w.frames = 1;
        let mut n = wf::new_node(&w, kind);
        let id = n.id.clone();
        let s = n.generation.as_mut().unwrap();
        s.prompt = prompt.into();
        s.width = width;
        s.height = height;
        w.nodes.push(n);
        for kind in ["image_output", "render_output"] {
            let n = wf::new_node(&w, kind);
            let output = n.id.clone();
            w.nodes.push(n);
            wf::connect(
                &mut w,
                &output,
                0,
                Some(wf::Link {
                    node: id.clone(),
                    port: "Image".into(),
                }),
            )?;
        }
        book.workflows.push(w);
    }
    wf::store(&mut doc, &book)?;
    for (w, file) in book.workflows.iter().zip([image, hdri]) {
        let log =
            std::fs::read_to_string(file.parent().ok_or("output folder")?.with_extension("log"))?;
        let provider = log
            .lines()
            .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
            .find_map(|v| v["result"]["provider"].as_str().map(str::to_owned))
            .ok_or("worker result missing")?;
        doc = generation::accept(
            &doc,
            &w.id,
            &w.nodes[0].id,
            &file,
            &out.join("Media"),
            &provider,
        )?;
    }
    let mut session = Session::new(editor::blank())?;
    session.apply(
        0,
        &[Command::ReplaceDocument {
            document: doc.clone(),
        }],
    )?;
    session.undo(session.revision())?;
    session.redo(session.revision())?;
    assert_eq!(session.snapshot().document, doc);
    let path = out.join("generated-nodes.afp");
    storage::atomic_write(
        &path,
        &storage::project_bytes(&doc, &path)?,
        storage::Fault::None,
    )?;
    let reopened = storage::open(&path)?;
    for w in wf::read(&reopened)?.workflows {
        let viewer = w.nodes.iter().find(|n| n.kind == "image_output").unwrap();
        let (built, _) = wf::build(&reopened, &w, &viewer.id)?;
        let displayed = render::at_frame(&built, 0)?;
        for (_, built) in wf::render_batch(&reopened, &w)? {
            let rendered = render::at_frame(&built, 0)?;
            assert_eq!(displayed.pixels, rendered.pixels);
            assert!(rendered.pixels.iter().flatten().all(|v| v.is_finite()));
            let max = rendered
                .pixels
                .iter()
                .flat_map(|v| v[..3].iter())
                .copied()
                .fold(0f32, f32::max);
            if w.id == "hdri_generate" {
                assert!(max > 1.0);
            }
            for format in [ImageFormat::Png16, ImageFormat::Exr32] {
                std::fs::write(
                    out.join(format!("{}.{}", w.id, format.extension())),
                    export::image_bytes(&rendered, format, None)?,
                )?;
            }
            println!(
                "{}: Viewer/Render identical; save/reopen/undo/redo passed; RGB maximum {max}",
                w.id
            );
        }
    }
    Ok(())
}
