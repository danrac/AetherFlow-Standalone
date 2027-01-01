use aetherflow_headless::{
    document::Time, editor, lighting, mesh_texture, primitives, render, scene3d,
};

#[test]
#[ignore = "requires native GPU access"]
fn scene_group_renders_to_resident_frame_without_pixel_readback_path() {
    let mut doc = editor::blank();
    doc.composition_mut().width = 64;
    doc.composition_mut().height = 48;
    let (mut doc, layer_id) = primitives::add(&doc, "cube").unwrap();
    doc.composition_mut()
        .layers
        .retain(|layer| layer.id == layer_id);
    doc.composition_mut().layer_order = vec![layer_id.clone()];
    let layer = &mut doc.composition_mut().layers[0];
    layer.size = [28.0, 28.0];
    let transform = layer.object_transform.as_mut().unwrap();
    transform.position = [32.0, 24.0, 0.0];
    transform.rotation = [0.0; 3];
    doc.validate().unwrap();

    let time = Time::new(0, 1).unwrap();
    let actual = render::at_time_gpu_cancelable(&doc, time, &|| false)
        .expect("eligible scene must render through the strict resident path");
    assert_eq!(
        (actual.width(), actual.height(), actual.time()),
        (64, 48, time)
    );
    let image = actual.readback_image().unwrap();
    assert!(image.pixels.iter().any(|pixel| pixel[3] > 0.0));

    let mut expected = vec![[0.0; 4]; 64 * 48];
    let layers: Vec<_> = doc
        .composition()
        .layers
        .iter()
        .filter(|layer| layer.scene_3d)
        .collect();
    scene3d::composite_cpu(&doc, &layers, time, &mut expected, 0).unwrap();
    assert!(
        expected[24 * 64 + 32][3] > 0.0,
        "CPU scene oracle must cover the canvas center"
    );
    assert_eq!(image.pixels.len(), expected.len());
    for (index, (actual, expected)) in image.pixels.iter().zip(&expected).enumerate() {
        for channel in 0..4 {
            assert!(
                (actual[channel] - expected[channel]).abs() < 0.004,
                "pixel {index}, channel {channel}: GPU {} != CPU {}",
                actual[channel],
                expected[channel]
            );
        }
    }
}

#[test]
#[ignore = "requires native GPU access"]
fn textured_mesh_copies_mipped_atlas_directly_into_resident_scene_buffer() {
    use aetherflow_headless::session::{Command, Session};

    let base = editor::blank();
    let (mut doc, layer_id) = primitives::add(&base, "cube").unwrap();
    doc.composition_mut().width = 64;
    doc.composition_mut().height = 48;
    doc.composition_mut()
        .layers
        .retain(|layer| layer.id == layer_id);
    doc.composition_mut().layer_order = vec![layer_id.clone()];
    {
        let layer = doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        layer.size = [28.0, 28.0];
        let transform = layer.object_transform.as_mut().unwrap();
        transform.position = [32.0, 24.0, 0.0];
        transform.rotation = [0.0; 3];
    }
    let source_id = doc
        .composition()
        .layers
        .iter()
        .find(|layer| layer.id == layer_id)
        .unwrap()
        .source
        .clone()
        .unwrap();
    let mesh = doc
        .assets
        .iter()
        .find(|asset| asset.id == source_id)
        .unwrap();
    let mut image = mesh.clone();
    image.id = "scene-chart".into();
    image.name = "Scene chart".into();
    image.kind = "image".into();
    image.primitive = None;
    image.size = [2., 2.];
    image.path = Some(
        std::fs::canonicalize("examples/mesh-texture/chart.png")
            .unwrap()
            .to_string_lossy()
            .into_owned(),
    );
    doc.assets.push(image);
    editor::feature(&mut doc, "media-sources.v1");
    let mut session = Session::new(doc.clone()).unwrap();
    session
        .apply(
            session.revision(),
            &[Command::Material {
                layer: layer_id.clone(),
                surface: lighting::Surface {
                    color: [1.; 3],
                    texture: Some("scene-chart".into()),
                    filter: mesh_texture::Filter::Trilinear,
                    mapping: mesh_texture::Mapping {
            projection: Default::default(),
                        address: mesh_texture::Address::Repeat,
                        scale: [2., 3.],
                        offset: [-0.25, 0.5],
            axis_address: None,
            rotation_degrees: 0.,
                    },
                    maps: lighting::Maps {
                        normal: Some("scene-chart".into()),
                        ..Default::default()
                    },
                    model: lighting::Model::MetallicRoughness,
                    ..Default::default()
                },
                light: lighting::Light {
                    ambient: 0.15,
                    intensity: 0.8,
                    ..Default::default()
                },
            }],
        )
        .unwrap();
    let doc = session.snapshot().document;
    doc.validate().unwrap();

    let time = Time::new(0, 1).unwrap();
    aetherflow_headless::gpu_scene::purge();
    let actual = render::at_time_gpu_cancelable(&doc, time, &|| false)
        .expect("textured mesh should remain resident through its mip atlas copy");
    assert!(
        aetherflow_headless::gpu_scene::last_scene_triangle_count() > 0,
        "the resident scene packet must contain mesh triangles"
    );
    let transfers = aetherflow_headless::gpu_scene::last_scene_atlas_transfer_bytes();
    assert!(
        transfers.0 <= 16,
        "only the one-texel neutral material-map constant may use CPU atlas upload"
    );
    assert!(
        transfers.1 > 0,
        "the GPU atlas-copy path should report copied mip texels"
    );

    let actual = actual.readback_image().unwrap();
    // A transform changes projected geometry and tile metadata, not the
    // source texture. The independent atlas must remain resident and the
    // warm result must exactly match a freshly allocated cold render.
    let mut moved=doc.clone();
    moved.composition_mut().layers[0].object_transform.as_mut().unwrap().position[0]+=3.;
    let capture=aetherflow_headless::profile_capture::begin();
    let warm=render::at_time_gpu_cancelable(&moved,time,&||false).unwrap().readback_image().unwrap();
    let report=capture.finish_report();
    assert!(report.counters.iter().any(|c|c.label=="3D resident atlas hit"&&c.sum>0));
    assert_eq!(aetherflow_headless::gpu_scene::last_scene_atlas_transfer_bytes().1,0);
    assert_ne!(warm.pixels,actual.pixels);
    aetherflow_headless::gpu_scene::purge();
    let cold=render::at_time_gpu_cancelable(&moved,time,&||false).unwrap().readback_image().unwrap();
    assert!(aetherflow_headless::gpu_scene::last_scene_atlas_transfer_bytes().1>0);
    assert_eq!(warm.pixels,cold.pixels);
    // Swapping the underlying source must invalidate its identity, even
    // though the atlas offset and the authored material ID have not changed.
    let replacement=std::env::temp_dir().join(format!("af-atlas-replacement-{}.png",uuid::Uuid::new_v4()));
    image::RgbaImage::from_pixel(2,2,image::Rgba([240,45,60,255])).save(&replacement).unwrap();
    let mut changed=moved.clone();
    changed.assets.iter_mut().find(|asset|asset.id=="scene-chart").unwrap().path=Some(replacement.to_string_lossy().into_owned());
    let replaced=render::at_time_gpu_cancelable(&changed,time,&||false).unwrap().readback_image().unwrap();
    assert!(aetherflow_headless::gpu_scene::last_scene_atlas_transfer_bytes().1>0);
    assert_ne!(replaced.pixels,warm.pixels);
    aetherflow_headless::gpu_scene::purge();
    let cold_replaced=render::at_time_gpu_cancelable(&changed,time,&||false).unwrap().readback_image().unwrap();
    assert_eq!(replaced.pixels,cold_replaced.pixels);
    std::fs::remove_file(replacement).unwrap();


    assert!(actual.pixels.iter().any(|pixel| pixel[3] > 0.0));
    let layers: Vec<_> = doc
        .composition()
        .layers
        .iter()
        .filter(|layer| layer.scene_3d)
        .collect();
    let mut expected =
        vec![[0.; 4]; doc.composition().width as usize * doc.composition().height as usize];
    scene3d::composite_cpu(&doc, &layers, time, &mut expected, 0).unwrap();
    assert!(
        expected[24 * 64 + 32][3] > 0.0,
        "CPU mesh oracle must cover the canvas center"
    );
    assert!(expected.iter().any(|pixel| pixel[3] > 0.0));
    assert_eq!(actual.pixels.len(), expected.len());
    for (index, (actual, expected)) in actual.pixels.iter().zip(&expected).enumerate() {
        for channel in 0..4 {
            assert!(
                (actual[channel] - expected[channel]).abs() < 0.006,
                "pixel {index}, channel {channel}: GPU {actual:?} != CPU {expected:?}"
            );
        }
    }
}
