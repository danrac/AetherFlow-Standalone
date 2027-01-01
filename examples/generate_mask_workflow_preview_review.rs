//! Emit owned synthetic HD/4K review projects for Timeline and Node Canvas
//! mask-preview acceptance. No production media is referenced or modified.
//!
//! Run with:
//! `sh tools/cargo.sh run --offline --locked --example generate_mask_workflow_preview_review`
//! Optional output directory: `AFS_MASK_WORKFLOW_REVIEW_DIR`.

use std::{env, fs, path::PathBuf};

use aetherflow_headless::{
    document::{Key, Mask, Shape, Time, Track},
    editor, effects, plugin_api, storage,
    workflows::{self, Book},
};

const MASK_ID: &str = "review-contour-stable-id";

fn path(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<[f64; 2]> {
    [[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
        .into_iter()
        .flat_map(|point| [point, point, point])
        .collect()
}

fn key(seconds: i64, value: serde_json::Value) -> Key {
    Key {
        time: Time::new(seconds, 1).unwrap(),
        value,
        tangents: None,
    }
}

fn path_value(points: Vec<[f64; 2]>) -> serde_json::Value {
    aetherflow_headless::mask_animation::path_value(&Shape {
        kind: "bezier".into(),
        points,
    })
    .unwrap()
}

fn project(width: u32, height: u32) -> aetherflow_headless::document::Document {
    let mut doc = editor::blank();
    for feature in [
        "shape-masks.v1",
        "bezier-paths.v1",
        "mask-identities.v1",
        "animated-masks.v1",
        "image-effects.v1",
        "color-effects.v1",
    ] {
        editor::feature(&mut doc, feature);
    }
    if u64::from(width) * u64::from(height) > aetherflow_headless::document::MAX_PIXELS as u64 {
        editor::feature(&mut doc, "gpu-large-canvas.v1");
    }
    let comp = doc.composition_mut();
    comp.name = format!("Synthetic mask workflow review {width}x{height}");
    comp.width = width;
    comp.height = height;
    comp.fps = Time::new(24, 1).unwrap();
    comp.duration = Time::new(3, 2).unwrap();
    let layer = comp.layers.first_mut().expect("blank project layer");
    layer.name = "Masked color field".into();
    layer.size = [width as f64, height as f64];
    layer.position = [0.0, 0.0];
    layer.color_linear = [0.82, 0.18, 0.07, 1.0];
    let (x0, y0, x1, y1) = (
        width as f64 * 0.2,
        height as f64 * 0.22,
        width as f64 * 0.64,
        height as f64 * 0.76,
    );
    let shift = width as f64 * 0.12;
    layer.masks = vec![Mask {
        id: Some(MASK_ID.into()),
        name: Some("Review contour".into()),
        shape: Shape {
            kind: "bezier".into(),
            points: path(x0, y0, x1, y1),
        },
        inverted: false,
        enabled: true,
        mode: "intersect".into(),
        opacity: 0.85,
        feather: 2.0,
        feather_y: None,
        expansion: 1.0,
    }];
    layer.tracks = vec![
        Track {
            property: format!("mask/{MASK_ID}/path"),
            interpolation: "linear".into(),
            keys: vec![
                key(0, path_value(path(x0, y0, x1, y1))),
                key(1, path_value(path(x0 + shift, y0, x1 + shift, y1))),
            ],
        },
        Track {
            property: format!("mask/{MASK_ID}/opacity"),
            interpolation: "linear".into(),
            keys: vec![
                key(0, serde_json::json!(0.35)),
                key(1, serde_json::json!(0.9)),
            ],
        },
        Track {
            property: format!("mask/{MASK_ID}/feather"),
            interpolation: "linear".into(),
            keys: vec![
                key(0, serde_json::json!(0.0)),
                key(1, serde_json::json!(6.0)),
            ],
        },
        Track {
            property: format!("mask/{MASK_ID}/expansion"),
            interpolation: "linear".into(),
            keys: vec![
                key(0, serde_json::json!(-2.0)),
                key(1, serde_json::json!(4.0)),
            ],
        },
    ];
    let mut blur = effects::default_effect(plugin_api::BUILTIN_DIRECTIONAL_BLUR_ID);
    blur.amount = 12.0;
    blur.params.insert("direction".into(), 0.0);
    let mut shadow = effects::default_effect(plugin_api::BUILTIN_DROP_SHADOW_ID);
    shadow.amount = 60.0;
    shadow.params.insert("direction".into(), 130.0);
    shadow.params.insert("distance".into(), 18.0);
    shadow.params.insert("softness".into(), 7.0);
    layer.effects = vec![blur, shadow];

    let composition_id = doc.composition().id.clone();
    let mut workflow = workflows::new_workflow("mask-preview-review", "Mask preview review");
    workflow.width = width;
    workflow.height = height;
    workflow.fps = 24;
    workflow.frames = 36;
    let mut input = workflows::new_node(&workflow, "composition");
    workflows::bind(&doc, &mut input, &composition_id).unwrap();
    workflow.nodes.push(input);
    workflows::store(
        &mut doc,
        &Book {
            version: 1,
            workflows: vec![workflow],
        },
    )
    .unwrap();
    doc.validate().unwrap();
    doc
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out_dir = env::var_os("AFS_MASK_WORKFLOW_REVIEW_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("out/review/mask-workflow-preview-20261205")
        });
    fs::create_dir_all(&out_dir)?;
    for (width, height, label) in [(1920, 1080, "hd-1920x1080"), (3840, 2160, "4k-3840x2160")] {
        let doc = project(width, height);
        let path = out_dir.join(format!("synthetic-mask-workflow-{label}.afp"));
        if path.exists() {
            return Err(format!(
                "refusing to overwrite synthetic review fixture {}",
                path.display()
            )
            .into());
        }
        fs::write(&path, storage::project_bytes(&doc, &path)?)?;
        println!("synthetic review project: {}", path.display());
    }
    Ok(())
}
