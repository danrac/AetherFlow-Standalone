use aetherflow_headless::{
    document::{Document, Time},
    editor, lighting, primitives, render, storage,
};
fn slab(weight: f64, thickness: f64) -> Document {
    let mut d = editor::blank();
    let c = d.composition_mut();
    c.layers.clear();
    c.layer_order.clear();
    c.width = 96;
    c.height = 96;
    let (mut d, id) = primitives::add(&d, "cube").unwrap();
    let l = d
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap();
    let t = l.object_transform.as_mut().unwrap();
    t.position = [48., 48., 0.];
    t.scale = [0.25, 0.25, thickness / (0.64 * l.size[0])];
    t.rotation = [0.; 3];
    lighting::set(
        &mut d,
        &id,
        lighting::Surface {
            subsurface: weight,
            scatter_radius: [20., 10., 5.],
            enabled: true,
            color: [1.; 3],
            specular: 0.,
            ..Default::default()
        },
        lighting::Light {
            ambient: 0.,
            intensity: 1.,
            direction: [0., 0., -1.],
            color: [1.; 3],
            fill: None,
            ..Default::default()
        },
    )
    .unwrap();
    d
}
#[test]
fn medium_requires_valid_profile_and_closed_opaque_geometry() {
    let mut d = slab(1., 20.);
    let reopened = storage::parse_project(&d.serialize().unwrap()).unwrap();
    assert_eq!(reopened, d);
    let id = d.composition().layers[0].id.clone();
    let mut s = lighting::surface(&d, &id).unwrap();
    s.scatter_radius[1] = 0.;
    assert!(lighting::set(&mut d, &id, s, Default::default()).is_err());
    let mut bad = reopened.clone();
    bad.required_features.retain(|f| f != "subsurface.v1");
    assert!(bad.validate().is_err());
    bad = reopened;
    bad.composition_mut().layers[0].opacity = 0.4;
    assert!(bad.validate().is_err());
}
#[test]
#[ignore = "requires native GPU"]
fn backlit_slab_matches_single_scatter_integral() {
    for (weight, depth) in [(0., 20.), (1., 20.), (0.5, 20.), (1., 40.)] {
        let d = slab(weight, depth);
        d.validate().unwrap();
        aetherflow_headless::gpu_scene::take_used();
        let f = render::at_time_gpu_cancelable(&d, Time::new(0, 1).unwrap(), &|| false).unwrap();
        let image = f.readback_image().unwrap();
        assert!(aetherflow_headless::gpu_scene::take_used());
        let c = image.pixels[48 * 96 + 48];
        println!("weight {weight} depth {depth} center {c:?}");
        assert_eq!(c[3], 1.);
        assert_eq!(image.pixels[0][3], 0.);
        for (k, r) in [20., 10., 5.].into_iter().enumerate() {
            let tau = depth / r;
            let expected = weight * tau * (-tau).exp() / (4. * std::f64::consts::PI);
            assert!(
                (c[k] as f64 - expected).abs() < 0.00012,
                "channel {k} expected {expected}"
            );
        }
    }
}

#[test]
#[ignore = "requires native GPU"]
fn native_backlit_sphere_uses_rgb_paths_preserves_alpha_and_responds_to_preview_sampling() {
    let mut d = slab(1., 20.);
    for a in &mut d.assets {
        if let Some(p) = &mut a.primitive {
            p.kind = "sphere".into();
        }
    }
    d.composition_mut().layers[0]
        .object_transform
        .as_mut()
        .unwrap()
        .scale = [0.34; 3];
    editor::feature(&mut d, "render-engine-properties.v1");
    let q = &mut d.composition_mut().render_engine;
    q.preview.transport_samples = 1;
    q.final_render.transport_samples = 16;
    let id = d.composition().layers[0].id.clone();
    let draw = |weight, preview, name| {
        let mut doc = d.clone();
        let s = lighting::Surface {
            subsurface: weight,
            scatter_radius: [40., 18., 8.],
            color: [1.; 3],
            specular: 0.,
            smooth: true,
            ..Default::default()
        };
        lighting::set(
            &mut doc,
            &id,
            s,
            lighting::Light {
                ambient: 0.,
                intensity: 6.,
                direction: [0.5, 0., -1.],
                color: [1.; 3],
                fill: None,
                ..Default::default()
            },
        )
        .unwrap();
        doc.validate().unwrap();
        let t = Time::new(0, 1).unwrap();
        let f = if preview {
            render::at_time_gpu_preview_cancelable(&doc, t, 1, &|| false)
        } else {
            render::at_time_gpu_cancelable(&doc, t, &|| false)
        }
        .unwrap();
        let image = f.readback_image().unwrap();
        if let Some(dir) = std::env::var_os("AF_SPOT_IMAGES") {
            let root = std::path::PathBuf::from(dir);
            std::fs::write(
                root.join(format!("{name}.png")),
                render::png_bytes(&image).unwrap(),
            )
            .unwrap();
            std::fs::write(root.join(format!("{name}.afp")), doc.serialize().unwrap()).unwrap();
        }
        image.pixels
    };
    let off = draw(0., false, "medium-off");
    let lit = draw(1., false, "medium-on");
    let coarse = draw(1., true, "medium-preview");
    let i = 48 * 96 + 48;
    eprintln!(
        "center off {:?} final {:?} preview {:?}",
        off[i], lit[i], coarse[i]
    );
    assert_eq!(off[i][0], 0.);
    assert!(lit[i][0] > lit[i][1] && lit[i][1] > lit[i][2] && lit[i][2] > 0.);
    assert!(lit
        .iter()
        .zip(&off)
        .all(|(a, b)| a[3] == b[3] && (a[3] != 0. || a == b)));
    assert_ne!(coarse, lit);
    assert_eq!(draw(1., false, "medium-on"), lit);
}
