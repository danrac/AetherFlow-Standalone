#[path = "gpu_test_support.rs"]
mod gpu_test_support;

use aetherflow_headless::{
    document::Time,
    editor,
    effects::{default_effect, REPEAT_TILE_ID, ROUGHEN_EDGES_ID, UNMULT_ID},
    gpu_effects,
    render::{self, Image, ImageRole},
};

fn test_image(width: u32, height: u32, pixels: Vec<[f32; 4]>) -> Image {
    Image {
        role: ImageRole::Color,
        width,
        height,
        time: Time::new(0, 1).unwrap(),
        pixels,
    }
}

fn close(actual: [f32; 4], expected: [f32; 4]) {
    for (a, b) in actual.into_iter().zip(expected) {
        assert!((a - b).abs() < 0.0001, "{actual:?} != {expected:?}");
    }
}

#[test]
#[ignore = "requires an Apple Metal or D3D12 device and enrolled effect packages"]
fn native_compositing_effects_match_known_pixels_and_tile_a_translated_layer() {
    let ids = [UNMULT_ID, ROUGHEN_EDGES_ID, REPEAT_TILE_ID];
    let registry = gpu_test_support::GpuRegistry::new(&ids);
    registry.enable(&ids);
    let mut unmult = default_effect(UNMULT_ID);
    let mut black = test_image(
        3,
        1,
        vec![[0., 0., 0., 1.], [0.5, 0.25, 0., 1.], [0.1, 0., 0., 0.5]],
    );
    gpu_effects::apply_effect(&mut black, &unmult, false, 32, &|| false).unwrap();
    close(black.pixels[0], [0.; 4]);
    close(black.pixels[1], [0.5, 0.25, 0., 0.5]);
    close(black.pixels[2], [0.1, 0., 0., 0.1]);
    unmult.params.insert("white".into(), 1.);
    let mut white = test_image(3, 1, vec![[1.; 4], [0.875, 0.75, 0.5, 1.], [0.; 4]]);
    gpu_effects::apply_effect(&mut white, &unmult, false, 32, &|| false).unwrap();
    close(white.pixels[0], [0.; 4]);
    close(white.pixels[1], [0.375, 0.25, 0., 0.5]);
    close(white.pixels[2], [0.; 4]);

    let mut roughen = default_effect(ROUGHEN_EDGES_ID);
    roughen.amount = 2.;
    roughen.params.insert("influence".into(), 0.);
    let mut pixels = vec![[0.; 4]; 81];
    for y in 1..8 {
        for x in 1..8 {
            pixels[y * 9 + x] = [1.; 4];
        }
    }
    let mut rough = test_image(9, 9, pixels);
    gpu_effects::apply_effect(&mut rough, &roughen, false, 32, &|| false).unwrap();
    close(rough.pixels[9 + 4], [0.; 4]);
    close(rough.pixels[4 * 9 + 4], [1.; 4]);
    close(rough.pixels[0], [0.; 4]);

    let red = [1., 0., 0., 1.];
    let blue = [0., 0., 1., 1.];
    let mut tile = default_effect(REPEAT_TILE_ID);
    tile.params.insert("tile_width".into(), 50.);
    tile.params.insert("output_width".into(), 100.);
    tile.params.insert("mirror".into(), 1.);
    let mut tiled = test_image(4, 1, vec![red, red, blue, blue]);
    gpu_effects::apply_effect(&mut tiled, &tile, false, 32, &|| false).unwrap();
    for (actual, expected) in tiled.pixels.into_iter().zip([red, red, blue, blue]) {
        close(actual, expected);
    }

    let mut doc = editor::blank();
    let comp = doc.composition_mut();
    comp.width = 8;
    comp.height = 4;
    comp.layers.truncate(1);
    comp.layer_order = vec![comp.layers[0].id.clone()];
    let layer = &mut comp.layers[0];
    layer.source = None;
    layer.timing = None;
    layer.position = [3., 1.];
    layer.size = [2., 2.];
    layer.color_linear = [1., 0., 0., 1.];
    layer.opacity = 1.;
    layer.tracks.clear();
    layer.effects = vec![default_effect(REPEAT_TILE_ID)];
    editor::feature(&mut doc, "color-effects.v1");
    editor::feature(&mut doc, "image-effects.v1");
    let frame = render::at_time_gpu_cancelable(&doc, Time::new(0, 1).unwrap(), &|| false)
        .unwrap()
        .readback_image()
        .unwrap();
    for (x, expected) in [[0.; 4], [0.; 4], red, red, red, red, [0.; 4], [0.; 4]]
        .into_iter()
        .enumerate()
    {
        close(frame.pixels[8 + x], expected);
    }

    let saved = aetherflow_headless::storage::project_bytes(
        &doc,
        std::path::Path::new("compositing-effects.afp"),
    )
    .unwrap();
    drop(registry);
    let reopened = aetherflow_headless::storage::parse_project(&saved).unwrap();
    assert_eq!(
        reopened.composition().layers[0].effects,
        doc.composition().layers[0].effects
    );

    let registry = gpu_test_support::GpuRegistry::new(&[REPEAT_TILE_ID]);
    registry.enable(&[REPEAT_TILE_ID]);
    tile.params.insert("tile_width".into(), 0.);
    let mut invalid = test_image(1, 1, vec![red]);
    assert!(gpu_effects::apply_effect(&mut invalid, &tile, false, 32, &|| false).is_err());
}
