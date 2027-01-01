use aetherflow_headless::{
    document::{Document, Time},
    editor, lighting, primitives, render, storage,
};
fn glass(width: f64) -> Document {
    let mut d = editor::blank();
    let c = d.composition_mut();
    c.layers.clear();
    c.layer_order.clear();
    c.width = 128;
    c.height = 96;
    let (d, panel) = primitives::add(&d, "cube").unwrap();
    let (mut d, glass) = primitives::add(&d, "cube").unwrap();
    for (id, x, z, scale) in [
        (&panel, 100., -50., [0.35, 0.8, 0.02]),
        (&glass, 64., 30., [0.55, 0.5, 0.09]),
    ] {
        let t = d
            .composition_mut()
            .layers
            .iter_mut()
            .find(|l| &l.id == id)
            .unwrap()
            .object_transform
            .as_mut()
            .unwrap();
        t.position = [x, 48., z];
        t.rotation = [0.; 3];
        t.scale = scale;
    }
    let light = lighting::Light {
        ambient: 0.,
        intensity: 0.,
        fill: None,
        ..Default::default()
    };
    lighting::set(
        &mut d,
        &panel,
        lighting::Surface {
            emission: 1.,
            color: [1., 0., 0.],
            ..Default::default()
        },
        light.clone(),
    )
    .unwrap();
    lighting::set(
        &mut d,
        &glass,
        lighting::Surface {
            model: lighting::Model::MetallicRoughness,
            transmission: 1.,
            transmission_roughness: width,
            ..Default::default()
        },
        light,
    )
    .unwrap();
    editor::feature(&mut d, "render-engine-properties.v1");
    let q = &mut d.composition_mut().render_engine;
    q.final_render.scene_refraction = true;
    q.final_render.transport_samples = 16;
    q.preview.scene_refraction = false;
    d
}
#[test]
fn rough_entry_roundtrip_and_missing_feature() {
    let mut d = glass(0.5);
    assert_eq!(storage::parse_project(&d.serialize().unwrap()).unwrap(), d);
    d.required_features.retain(|f| f != "rough-entry.v1");
    assert!(d.validate().is_err());
    assert!(!glass(0.)
        .required_features
        .iter()
        .any(|f| f == "rough-entry.v1"));
}
#[test]
#[ignore = "requires native GPU"]
fn entry_spreads_light_across_a_transmitted_edge() {
    let draw = |width, preview| {
        let d = glass(width);
        d.validate().unwrap();
        aetherflow_headless::gpu_scene::take_used();
        let t = Time::new(0, 1).unwrap();
        let f = if preview {
            render::at_time_gpu_preview_cancelable(&d, t, 1, &|| false)
        } else {
            render::at_time_gpu_cancelable(&d, t, &|| false)
        }
        .unwrap();
        let result = f.readback_image().unwrap();
        assert!(aetherflow_headless::gpu_scene::take_used());
        if let Some(path) = std::env::var_os("AF_SPOT_IMAGES") {
            let dir = std::path::PathBuf::from(path);
            let label = format!("rough-{width}-{preview}");
            std::fs::write(
                dir.join(format!("{label}.png")),
                render::png_bytes(&result).unwrap(),
            )
            .unwrap();
            std::fs::write(dir.join(format!("{label}.afp")), d.serialize().unwrap()).unwrap();
            eprintln!(
                "{label} center {:?}",
                result.pixels[result.pixels.len() / 2 + result.width as usize / 2]
            );
        }
        result.pixels
    };
    let clear = draw(0., false);
    let rough = draw(0.6, false);
    let off = draw(0.6, true);
    let row = 48 * 128;
    // Normal incidence slab with IOR 1.5 and two visible transmitted paths.
    let fr = ((1.5f32 - 1.) / (1.5 + 1.)).powi(2);
    let expected = (1. - fr).powi(2) * (1. + fr * fr);
    assert!((clear[row + 64][0] - expected).abs() < 0.0001);
    assert!(rough
        .iter()
        .zip(&clear)
        .all(|(r, c)| r[3] == c[3] && r[0].is_finite() && (0. ..=1.0001).contains(&r[0])));
    assert!((36..64).any(|x| rough[row + x][0] > clear[row + x][0] + 0.03));
    assert!((64..88).any(|x| rough[row + x][0] < clear[row + x][0] - 0.03));
    assert!(off[row + 75][0] < 0.001);
    assert_eq!(rough, draw(0.6, false));
}
