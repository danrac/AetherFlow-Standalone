//! Render a portable Trim Paths/taper review project and deterministic PNG samples.
use aetherflow_headless::{
    document::{Document, Key, PathGeometryV1, ProjectItem, Time, Track},
    editor, render,
    session::Command,
};
use serde_json::json;
use std::{env, fs, path::PathBuf};

const WIDTH: u32 = 800;
const HEIGHT: u32 = 450;

fn geometry(anchors: &[[f64; 2]], closed: bool) -> PathGeometryV1 {
    let mut points = Vec::with_capacity(anchors.len() * 3);
    for (index, point) in anchors.iter().enumerate() {
        let previous =
            (index > 0 || closed).then(|| anchors[(index + anchors.len() - 1) % anchors.len()]);
        let next =
            (index + 1 < anchors.len() || closed).then(|| anchors[(index + 1) % anchors.len()]);
        let incoming = previous.map_or(*point, |previous| {
            [
                point[0] - (point[0] - previous[0]) / 3.,
                point[1] - (point[1] - previous[1]) / 3.,
            ]
        });
        let outgoing = next.map_or(*point, |next| {
            [
                point[0] + (next[0] - point[0]) / 3.,
                point[1] + (next[1] - point[1]) / 3.,
            ]
        });
        points.extend([*point, incoming, outgoing]);
    }
    PathGeometryV1 {
        geometry_modifiers: Vec::new(),
        version: 1,
        closed,
        points,
    }
}

fn add_path(
    doc: &mut Document,
    id: &str,
    name: &str,
    anchors: &[[f64; 2]],
    closed: bool,
    color: [f64; 4],
    width: f64,
) -> Result<String, Box<dyn std::error::Error>> {
    doc.assets.push(ProjectItem {
        path_geometry: Some(geometry(anchors, closed)),
        primitive: None,
        shape: None,
        path: None,
        duration: None,
        id: id.into(),
        name: name.into(),
        kind: "solid".into(),
        size: [WIDTH as f64, HEIGHT as f64],
        color_linear: color,
    });
    let (layer_id, command) = editor::instance(doc, id)?;
    let Command::ReplaceDocument { document } = command else {
        return Err("path instance did not produce one atomic document replacement".into());
    };
    *doc = document;
    let layer = doc
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == layer_id)
        .ok_or("new path layer is missing")?;
    let style = layer
        .path_style
        .as_mut()
        .ok_or("path style was not initialized")?;
    style.fill_enabled = false;
    style.stroke.enabled = true;
    style.stroke.width = width;
    style.stroke.color_linear = Some(color);
    Ok(layer_id)
}

fn set_track(doc: &mut Document, layer_id: &str, property: &str, values: &[(i64, f64)]) {
    let layer = doc
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == layer_id)
        .expect("known path layer");
    layer.tracks.push(Track {
        property: property.into(),
        interpolation: "linear".into(),
        keys: values
            .iter()
            .map(|(frame, value)| Key {
                time: Time::new(*frame, 24).unwrap(),
                value: json!(value),
                tangents: None,
            })
            .collect(),
    });
}

fn write_png(path: &PathBuf, doc: &Document, frame: i64) -> Result<(), Box<dyn std::error::Error>> {
    let image = render::at_frame(doc, frame)?;
    fs::write(path, render::png_bytes(&image)?)?;
    Ok(())
}

fn cyan_bounds(image: &render::Image) -> Option<(u32, u32, usize)> {
    let mut xs = image
        .pixels
        .iter()
        .enumerate()
        .filter(|(_, pixel)| pixel[1] > 0.45 && pixel[2] > 0.5 && pixel[3] > 0.9)
        .map(|(index, _)| index as u32 % image.width);
    let first = xs.next()?;
    let (min_x, max_x, count) = xs.fold((first, first, 1), |(min_x, max_x, count), x| {
        (min_x.min(x), max_x.max(x), count + 1)
    });
    Some((min_x, max_x, count))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = env::args_os().nth(1).map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("out/review/trim-paths-20260927")
    });
    fs::create_dir_all(&out)?;

    let mut doc = editor::blank();
    let comp = doc.composition_mut();
    comp.name = "Trim Paths and Taper Review".into();
    comp.width = WIDTH;
    comp.height = HEIGHT;
    comp.duration = Time::new(2, 1)?;

    // Use a legacy solid source as an intentional full-canvas background so
    // transparent path regions remain easy to inspect in project viewers.
    doc.composition_mut().layers.clear();
    doc.composition_mut().layer_order.clear();
    doc.assets.push(ProjectItem {
        path_geometry: None,
        primitive: None,
        shape: None,
        path: None,
        duration: None,
        id: "review-background".into(),
        name: "Legacy full-canvas background".into(),
        kind: "solid".into(),
        size: [WIDTH as f64, HEIGHT as f64],
        color_linear: [0.018, 0.028, 0.065, 1.0],
    });
    let (background_id, command) = editor::instance(&doc, "review-background")?;
    let Command::ReplaceDocument { document } = command else {
        return Err("background instance did not produce an atomic replacement".into());
    };
    doc = document;
    doc.composition_mut()
        .layer_order
        .retain(|layer_id| layer_id != &background_id);
    doc.composition_mut().layer_order.insert(0, background_id);

    // Preserve the original legacy-only project for a pixel-identical baseline.
    let legacy = doc.clone();

    let draw_id = add_path(
        &mut doc,
        "review-draw-on",
        "Animated open draw-on",
        &[[52., 66.], [240., 66.], [560., 66.], [748., 66.]],
        false,
        [0.15, 0.86, 1.0, 1.0],
        10.0,
    )?;
    set_track(&mut doc, &draw_id, "pathTrimEnd", &[(0, 0.0), (24, 100.0)]);

    let wrap_id = add_path(
        &mut doc,
        "review-closed-wrap",
        "Closed contour seam wrap",
        &[[90., 145.], [210., 145.], [210., 270.], [90., 270.]],
        true,
        [1.0, 0.67, 0.16, 1.0],
        9.0,
    )?;
    let wrap = doc
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == wrap_id)
        .unwrap()
        .path_style
        .as_mut()
        .unwrap();
    wrap.trim_start = 75.0;
    wrap.trim_end = 25.0;

    let taper_id = add_path(
        &mut doc,
        "review-two-tips",
        "Tapered open stroke",
        &[[286., 184.], [430., 184.], [598., 184.], [752., 184.]],
        false,
        [1.0, 0.28, 0.42, 1.0],
        18.0,
    )?;
    let taper = doc
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == taper_id)
        .unwrap()
        .path_style
        .as_mut()
        .unwrap();
    taper.taper_start_length = 30.0;
    taper.start_tip_width = 0.0;
    taper.taper_end_length = 30.0;
    taper.end_tip_width = 12.0;

    let crossing_id = add_path(
        &mut doc,
        "review-crossing-taper",
        "Self-crossing tapered stroke",
        &[
            [286., 330.],
            [422., 412.],
            [560., 330.],
            [422., 365.],
            [286., 330.],
        ],
        false,
        [0.37, 1.0, 0.46, 1.0],
        22.0,
    )?;
    let crossing = doc
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == crossing_id)
        .unwrap()
        .path_style
        .as_mut()
        .unwrap();
    crossing.taper_start_length = 70.0;
    crossing.start_tip_width = 0.0;
    crossing.trim_start = 0.0;
    crossing.trim_end = 100.0;

    doc.validate()?;
    let encoded = doc.serialize()?;
    let reopened = Document::parse(&encoded)?;
    if reopened != doc {
        return Err("portable project changed during save/reopen".into());
    }
    fs::write(out.join("trim-paths-review.aetherflow.json"), encoded)?;

    // The path-feature document without its new path sources/layers must still
    // produce the exact legacy-only baseline pixels.
    let mut pathless = reopened.clone();
    let path_ids = [
        draw_id.as_str(),
        wrap_id.as_str(),
        taper_id.as_str(),
        crossing_id.as_str(),
    ];
    pathless
        .composition_mut()
        .layers
        .retain(|layer| !path_ids.contains(&layer.id.as_str()));
    pathless
        .composition_mut()
        .layer_order
        .retain(|id| !path_ids.contains(&id.as_str()));
    pathless.assets.retain(|asset| {
        ![
            "review-draw-on",
            "review-closed-wrap",
            "review-two-tips",
            "review-crossing-taper",
        ]
        .contains(&asset.id.as_str())
    });
    pathless
        .required_features
        .retain(|feature| feature != "path-strokes.v1");
    pathless.validate()?;
    let legacy_pixels = render::rgba8(&render::at_frame(&legacy, 12)?);
    let pathless_pixels = render::rgba8(&render::at_frame(&pathless, 12)?);
    if legacy_pixels != pathless_pixels {
        return Err("legacy render changed after adding and removing path features".into());
    }

    let mut draw_only = reopened.clone();
    for layer in &mut draw_only.composition_mut().layers {
        if path_ids.contains(&layer.id.as_str()) {
            layer.visible = layer.id == draw_id;
        }
    }
    let draw_start = render::at_frame(&draw_only, 0)?;
    let draw_middle = render::at_frame(&draw_only, 12)?;
    let draw_end = render::at_frame(&draw_only, 24)?;
    let start_bounds = cyan_bounds(&draw_start);
    let middle_bounds = cyan_bounds(&draw_middle).ok_or("middle draw-on frame has no stroke")?;
    let end_bounds = cyan_bounds(&draw_end).ok_or("end draw-on frame has no stroke")?;
    if start_bounds.is_some()
        || middle_bounds.0 != end_bounds.0
        || middle_bounds.1 >= end_bounds.1
        || middle_bounds.2 >= end_bounds.2
    {
        return Err("animated Trim End did not grow the path geometry from a fixed start".into());
    }

    let samples = [
        ("legacy-baseline", 12, None),
        ("draw-on-start", 0, Some(draw_id.as_str())),
        ("draw-on-middle", 12, Some(draw_id.as_str())),
        ("draw-on-end", 24, Some(draw_id.as_str())),
        ("closed-seam-wrap", 12, Some(wrap_id.as_str())),
        ("two-ended-taper", 12, Some(taper_id.as_str())),
        ("self-crossing-taper", 12, Some(crossing_id.as_str())),
    ];
    for (name, frame, only_layer) in samples {
        let source = if let Some(only_layer) = only_layer {
            let mut isolated = reopened.clone();
            for layer in &mut isolated.composition_mut().layers {
                if path_ids.contains(&layer.id.as_str()) {
                    layer.visible = layer.id == only_layer;
                }
            }
            isolated
        } else {
            legacy.clone()
        };
        write_png(&out.join(format!("{name}.png")), &source, frame)?;
    }
    let report = format!(
        "project=trim-paths-review.aetherflow.json\nresolution={WIDTH}x{HEIGHT}\nproject_save_reopen=PASS\nlegacy_pathless_pixel_parity=PASS\nreview_pngs=each path isolated for clarity; portable project retains all paths together\nanimated_draw_on_frames=0,12,24\ndraw_on_geometry_bounds=PASS start={start_bounds:?} middle={middle_bounds:?} end={end_bounds:?}\nclosed_wrap=trimStart75_trimEnd25\ntaper=two_ended_tip_widths0_and12_percent\nself_crossing_taper=startLength70_percent\nalpha_fade_demonstration=pathTrimEnd track only; frame0 has no stroke pixels, while frame12 and frame24 preserve the same first x coordinate and grow max x/pixel count\n"
    );
    fs::write(out.join("render-report.txt"), report)?;
    println!(
        "wrote {}",
        out.join("trim-paths-review.aetherflow.json").display()
    );
    println!("wrote review samples to {}", out.display());
    Ok(())
}
