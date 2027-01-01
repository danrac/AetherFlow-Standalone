use aetherflow_headless::{
    document::{Document, Key, ProjectItem, Shape, Time, Track},
    editor,
    production::{Binding, MaskBinding},
};
use serde_json::json;
use std::path::PathBuf;
pub(crate) struct Directory(pub(crate) PathBuf);
impl Directory {
    pub(crate) fn new() -> Self {
        let p = std::env::temp_dir().join(format!("afs-lower-third-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&p).unwrap();
        Self(p.canonicalize().unwrap())
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
pub(crate) fn rect(w: f64, h: f64) -> Shape {
    Shape {
        kind: "rectangle".into(),
        points: vec![[0., 0.], [w, h]],
    }
}
pub(crate) fn bezier_rect(w: f64, h: f64) -> Shape {
    Shape {
        kind: "bezier".into(),
        points: [[0., 0.], [w, 0.], [w, h], [0., h]]
            .into_iter()
            .flat_map(|p| [p, p, p])
            .collect(),
    }
}
pub(crate) fn outline(
    doc: &mut Document,
    dir: &Directory,
    id: &str,
    content: &str,
    width: f64,
    height: f64,
) {
    let path = dir.0.join(format!("{id}.svg"));
    std::fs::write(&path,format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\"><path fill=\"white\" d=\"M0 0H{width}V{height}H0Z\"/></svg>")).unwrap();
    doc.assets.push(ProjectItem {
        id: id.into(),
        name: content.into(),
        kind: "text".into(),
        size: [width, height],
        path: Some(path.display().to_string()),
        color_linear: [1.; 4],
        duration: None,
        shape: None,
        primitive: None,
        path_geometry: None,
    });
    doc.extensions
        .entry(aetherflow_headless::text::EXT.into())
        .or_insert(json!({}))[id] = serde_json::to_value(aetherflow_headless::text::TextSource {
        source: Some(id.into()),
        content: content.into(),
        size: 24.,
        ..Default::default()
    })
    .unwrap();
}
pub(crate) fn fixture(dir: &Directory, kind: &str, actual_font: bool) -> (Document, Binding) {
    let mut d = editor::blank();
    let c = d.composition_mut();
    c.width = 1280;
    c.height = 240;
    c.duration = Time::new(1, 1).unwrap();
    c.fps = Time::new(12, 1).unwrap();
    let mut bg = c.layers[0].clone();
    bg.id = "plate".into();
    bg.name = "Blue graphic".into();
    bg.size = [240., 90.];
    bg.position = [40., 90.];
    bg.tracks.clear();
    bg.color_linear = [0., 0., 1., 1.];
    bg.shape = Some(rect(240., 90.));
    if kind == "path" {
        bg.shape = Some(Shape {
            kind: "polygon".into(),
            points: vec![
                [0., 0.],
                [230., 0.],
                [240., 10.],
                [240., 80.],
                [230., 90.],
                [0., 90.],
            ],
        });
    }
    let mut name = bg.clone();
    name.id = "person".into();
    name.name = "Name".into();
    name.size = [120., 20.];
    name.position = [50., 100.];
    name.source = Some("name-source".into());
    name.shape = None;
    name.color_linear = [1.; 4];
    let mut title = name.clone();
    title.id = "job".into();
    title.name = "Title".into();
    title.source = Some("title-source".into());
    title.position[1] = 135.;
    let mut masks = vec![];
    if kind == "mask" {
        let mut mask:aetherflow_headless::document::Mask=serde_json::from_value(json!({"id":"reveal","shape":bezier_rect(240.,90.),"inverted":false,"enabled":true,"mode":"add","opacity":1.,"feather":0.,"expansion":0.})).unwrap();
        mask.name = Some("Reveal".into());
        bg.masks.push(mask);
        masks.push(MaskBinding {
            layer_id: "plate".into(),
            mask_id: "reveal".into(),
        });
        bg.tracks.push(Track {
            property: "mask/reveal/path".into(),
            interpolation: "linear".into(),
            keys: vec![
                Key {
                    time: Time::new(0, 1).unwrap(),
                    value: aetherflow_headless::mask_animation::path_value(&bezier_rect(1., 90.))
                        .unwrap(),
                    tangents: None,
                },
                Key {
                    time: Time::new(1, 3).unwrap(),
                    value: aetherflow_headless::mask_animation::path_value(&bezier_rect(240., 90.))
                        .unwrap(),
                    tangents: None,
                },
            ],
        });
    }
    if kind == "scale" {
        bg.tracks.push(Track {
            property: "scale".into(),
            interpolation: "smooth".into(),
            keys: vec![
                Key {
                    time: Time::new(0, 1).unwrap(),
                    value: json!([0.001, 1.]),
                    tangents: None,
                },
                Key {
                    time: Time::new(1, 3).unwrap(),
                    value: json!([1., 1.]),
                    tangents: None,
                },
            ],
        });
    }
    if kind == "expression" {
        bg.expressions.insert(
            "scaleX".into(),
            aetherflow_headless::expressions::Expression {
                version: 1,
                enabled: true,
                source: "value * clamp(time * 3, 0.001, 1)".into(),
            },
        );
        editor::feature(&mut d, "scalar-expressions.v1");
    }
    for l in [&mut name, &mut title] {
        l.tracks.push(Track {
            property: "opacity".into(),
            interpolation: "hold".into(),
            keys: vec![
                Key {
                    time: Time::new(0, 1).unwrap(),
                    value: json!(0.),
                    tangents: None,
                },
                Key {
                    time: Time::new(1, 3).unwrap(),
                    value: json!(1.),
                    tangents: None,
                },
            ],
        });
    }
    d.composition_mut().layers = vec![bg, name, title];
    d.composition_mut().layer_order = vec!["plate".into(), "person".into(), "job".into()];
    for (id, content, w, h) in [
        ("name-source", "Alex", 120., 20.),
        ("title-source", "Designer", 150., 18.),
    ] {
        outline(&mut d, dir, id, content, w, h);
        if actual_font {
            let mut draft = aetherflow_headless::text::source(&d, id).unwrap();
            draft.font = std::env::var("AFS_TEST_FONT").unwrap_or(draft.font);
            let svg = aetherflow_headless::text::outlined_text(&draft, 1280, 240).unwrap();
            let tree = resvg::usvg::Tree::from_data_nested(
                svg.as_bytes(),
                &resvg::usvg::Options::default(),
            )
            .unwrap();
            let a = d.assets.iter_mut().find(|a| a.id == id).unwrap();
            a.size = [tree.size().width() as f64, tree.size().height() as f64];
            std::fs::write(a.path.as_ref().unwrap(), svg).unwrap();
            d.extensions
                .get_mut(aetherflow_headless::text::EXT)
                .unwrap()[id] = serde_json::to_value(draft).unwrap();
        }
    }
    for f in [
        "live-text.v1",
        "project-items.v1",
        "media-sources.v1",
        "shape-masks.v1",
        "eased-tracks.v1",
        "transform-2d.v1",
    ] {
        editor::feature(&mut d, f);
    }
    if kind == "mask" {
        editor::feature(&mut d, "mask-identities.v1");
        editor::feature(&mut d, "animated-masks.v1");
        editor::feature(&mut d, "bezier-paths.v1");
    }
    let binding = Binding {
        composition_id: d.composition().id.clone(),
        name_layer_id: "person".into(),
        title_layer_id: "job".into(),
        background_layer_id: "plate".into(),
        masks,
        frame: 6,
    };
    d.validate().unwrap();
    (d, binding)
}
