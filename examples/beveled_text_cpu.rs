//! CPU-only real-font geometry fixture; no GPU execution or GPU acceptance claim.
use aetherflow_headless::{
    document::Time,
    editor, editor_camera, media, render, scene3d,
    session::{Command, Session},
    storage,
    text::{self, TextSource},
    text3d::Extrusion,
};
use serde_json::json;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().collect();
    let out = std::path::PathBuf::from(args.get(1).ok_or("Output directory required")?);
    std::fs::create_dir_all(&out)?;
    let out = std::fs::canonicalize(out)?;
    let draft = TextSource {
        content: "BOLD 3D".into(),
        size: 84.,
        color: [244, 187, 95, 255],
        font: args
            .get(2)
            .cloned()
            .unwrap_or_else(|| TextSource::default().font),
        ..Default::default()
    };
    let svg = text::outlined_text(&draft, 640, 360)?;
    let path = out.join("title-outlines.svg");
    storage::atomic_write(&path, svg.as_bytes(), storage::Fault::None)?;
    let mut doc = editor::blank();
    let mut item = media::import(&path, &out, "title-source".into())?;
    item.kind = "text".into();
    item.name = draft.content.clone();
    doc.assets.push(item);
    doc.extensions
        .insert(text::EXT.into(), json!({"title-source":draft}));
    for f in ["project-items.v1", "media-sources.v1", "live-text.v1"] {
        editor::feature(&mut doc, f);
    }
    let (id, command) = editor::instance(&doc, "title-source")?;
    let mut session = Session::new(doc)?;
    session.apply(
        session.revision(),
        &[
            command,
            Command::TextExtrusion {
                layer: id.clone(),
                value: Some(Extrusion {
                    depth: 32.,
                    side_color: [0.15, 0.035, 0.28],
                    ..Default::default()
                }),
            },
        ],
    )?;
    if args.iter().any(|a| a == "--bevel") {
        use aetherflow_headless::{
            lighting::Surface,
            text3d::{materials::Material, Bevel},
        };
        let names = ["Face", "Back", "Walls", "Bevel"];
        let colors = [
            [0.8, 0.4, 0.06],
            [0.04, 0.6, 0.8],
            [0.15, 0.035, 0.28],
            [0.85, 0.9, 1.],
        ];
        let mut commands: Vec<_> = names
            .iter()
            .zip(colors)
            .map(|(name, color)| Command::TextMaterial {
                id: name.to_lowercase(),
                value: Some(Material {
                    graph: None,
                    name: name.to_string(),
                    surface: Surface {
                        color,
                        roughness: 0.25,
                        specular: 0.5,
                        ..Default::default()
                    },
                }),
            })
            .collect();
        commands.push(Command::TextExtrusion {
            layer: id.clone(),
            value: Some(Extrusion {
                depth: 32.,
                bevel: Some(Bevel {
                    width: 0.6,
                    depth: 2.,
                    segments: 8,
                    controls: [[0., 0.55228475], [0.44771525, 1.]],
                    ..Default::default()
                }),
                materials: names.map(|n| Some(n.to_lowercase())),
                ..Default::default()
            }),
        });
        session.apply(session.revision(), &commands)?;
    }
    let mut doc = session.snapshot().document;
    let layer = doc
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap();
    layer.object_transform.as_mut().unwrap().position = [100., 130., 0.];
    let time = Time::new(0, 1)?;
    let mut nav = editor_camera::Navigation::frame(&doc, time, None);
    nav.orbit(60., 25.);
    doc = editor_camera::create_from_view(&doc, &nav)?.0;
    doc.composition_mut().scene_samples = 4;
    editor::feature(&mut doc, "scene-antialias.v1");
    doc.composition_mut().name = "Live 3D Title".into();

    let time = Time::new(0, 1)?;
    let render_cpu=|doc:&aetherflow_headless::document::Document|->aetherflow_headless::Result<render::Image> {
        let c=doc.composition();let layers:Vec<_>=c.layer_order.iter().filter_map(|id|c.layers.iter().find(|l|&l.id==id && l.scene_3d)).collect();
        let mut pixels=vec![[0.;4];c.width as usize*c.height as usize];
        scene3d::composite_cpu(doc,&layers,time,&mut pixels,0)?;
        Ok(render::Image{role:Default::default(),width:c.width,height:c.height,time,pixels})
    };
    let image = render_cpu(&doc)?;
    storage::atomic_write(
        &out.join("beveled-title-cpu.png"),
        &render::png_bytes(&image)?,
        storage::Fault::None,
    )?;
    let path = out.join("beveled-title.afp");
    storage::atomic_write(
        &path,
        &storage::project_bytes(&doc, &path)?,
        storage::Fault::None,
    )?;
    let reopened = storage::open(&path)?;
    media::purge_caches();
    assert_eq!(render_cpu(&reopened)?.pixels, image.pixels);
    println!(
        "{}",
        json!({"status":"pass","renderer":"CPU reference only","project":path,"reopen_cache_purge":"exact pixels","gpu":"NOT RUN","native_ui":"NOT RUN"})
    );
    Ok(())
}
