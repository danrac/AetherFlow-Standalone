use aetherflow_headless::{
    document::Time,
    editor, lighting, primitives, render,
    scene_lights::{self, Kind},
    storage,
};
#[test]
fn ambient_requires_feature_and_disallows_shadows() {
    let (mut d, id) = scene_lights::create(&editor::blank(), Kind::Ambient).unwrap();
    let mut bad = d.clone();
    bad.required_features.retain(|s| s != "ambient-light.v1");
    assert!(bad.validate().is_err());
    assert_eq!(storage::parse_project(&d.serialize().unwrap()).unwrap(), d);
    d.composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap()
        .light
        .as_mut()
        .unwrap()
        .shadows = true;
    assert!(d.validate().is_err());
}
#[test]
#[ignore = "requires native GPU"]
fn ambient_stacks_without_replacing_the_existing_key() {
    let mut d = editor::blank();
    let c = d.composition_mut();
    c.layers.clear();
    c.layer_order.clear();
    c.width = 96;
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
    t.position = [48., 48., 0.];
    t.rotation = [0.; 3];
    t.scale = [1., 1., 0.01];
    lighting::set(
        &mut d,
        &id,
        lighting::Surface {
            color: [0.5; 3],
            specular: 0.,
            ..Default::default()
        },
        lighting::Light {
            ambient: 0.,
            direction: [0., 0., 1.],
            intensity: 0.3,
            fill: None,
            ..Default::default()
        },
    )
    .unwrap();
    let draw = |doc: &aetherflow_headless::document::Document| {
        doc.validate().unwrap();
        aetherflow_headless::gpu_scene::take_used();
        let result = render::at_time_gpu_cancelable(doc, Time::new(0, 1).unwrap(), &|| false)
            .unwrap()
            .readback_image()
            .unwrap();
        assert!(aetherflow_headless::gpu_scene::take_used());
        if let Some(path) = std::env::var_os("AF_SPOT_IMAGES") {
            let dir = std::path::PathBuf::from(path);
            let label = format!("ambient-{}", doc.composition().layers.len());
            std::fs::write(
                dir.join(format!("{label}.png")),
                render::png_bytes(&result).unwrap(),
            )
            .unwrap();
            std::fs::write(dir.join(format!("{label}.afp")), doc.serialize().unwrap()).unwrap();
            eprintln!(
                "{label} center {:?}",
                result.pixels[result.pixels.len() / 2 + result.width as usize / 2]
            );
        }
        result.pixels[48 * 96 + 48]
    };
    let base = draw(&d);
    for x in [100., 500.] {
        let (mut scene, id) = scene_lights::create(&d, Kind::Ambient).unwrap();
        let l = scene
            .composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == id)
            .unwrap();
        l.object_transform.as_mut().unwrap().position[0] = x;
        let s = l.light.as_mut().unwrap();
        s.intensity = 0.2;
        s.color = [1., 0., 0.];
        d = scene;
    }
    let lit = draw(&d);
    assert!((lit[0] - base[0] - 0.2).abs() < 0.0001);
    assert_eq!(base[1..], lit[1..]);
}
