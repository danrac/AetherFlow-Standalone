use aetherflow_headless::{
    document::{Document, Time},
    editor, lighting, primitives, render,
    scene_render_settings::Lens,
    storage,
};
fn panel(radius: u32, focus_distance: u32) -> Document {
    let mut d = editor::blank();
    let c = d.composition_mut();
    c.layers.clear();
    c.layer_order.clear();
    c.width = 128;
    c.height = 96;
    let (mut d, id) = primitives::add(&d, "cube").unwrap();
    let t = d
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap()
        .object_transform
        .as_mut()
        .unwrap();
    t.position = [64., 48., 0.];
    t.rotation = [0.; 3];
    t.scale = [0.2, 0.24, 0.01];
    lighting::set(
        &mut d,
        &id,
        lighting::Surface {
            color: [1.; 3],
            emission: 1.,
            ..Default::default()
        },
        Default::default(),
    )
    .unwrap();
    editor::feature(&mut d, "render-engine-properties.v1");
    d.composition_mut().render_engine.final_render.lens = Lens {
        radius,
        focus_distance,
        samples: 8,
    };
    d
}
#[test]
fn lens_is_typed_bounded_and_round_trips() {
    let d = panel(20, 192);
    assert_eq!(storage::parse_project(&d.serialize().unwrap()).unwrap(), d);
    assert!(panel(20, 0).validate().is_err());
    assert!(panel(513, 100).validate().is_err());
}
#[test]
#[ignore = "requires native GPU"]
fn displaced_lens_renders_focus_and_changes_silhouette_only_out_of_focus() {
    let draw = |r, f, preview| {
        let d = panel(r, f);
        d.validate().unwrap();
        aetherflow_headless::gpu_scene::take_used();
        let t = Time::new(0, 1).unwrap();
        let image = if preview {
            render::at_time_gpu_preview_cancelable(&d, t, 1, &|| false)
        } else {
            render::at_time_gpu_cancelable(&d, t, &|| false)
        }
        .unwrap();
        let result = image.readback_image().unwrap();
        assert!(aetherflow_headless::gpu_scene::take_used());
        if let Some(path) = std::env::var_os("AF_SPOT_IMAGES") {
            let dir = std::path::PathBuf::from(path);
            let label = format!("lens-{r}-{f}-{preview}");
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
    let sharp = draw(0, 192, false);
    let focused = draw(12, 191, false);
    let near = draw(12, 96, false);
    let delta = |im: &Vec<[f32; 4]>| {
        sharp
            .iter()
            .zip(im)
            .map(|(a, b)| (a[3] - b[3]).abs())
            .sum::<f32>()
    };
    assert!(delta(&near) > 60. && delta(&focused) < 0.1 * delta(&near));
    assert!(near
        .iter()
        .zip(&sharp)
        .any(|(a, b)| b[3] == 0. && a[3] > 0.05 && a[3] < 1.));
    assert_eq!(draw(12, 96, true), sharp);
    assert_eq!(draw(12, 96, false), near);
}
