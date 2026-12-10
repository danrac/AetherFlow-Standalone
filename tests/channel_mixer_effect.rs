use aetherflow_headless::{
    document::{Effect, Time},
    effects, gpu_effects,
    render::{Image, ImageRole},
};
use serde_json::Value;

#[path = "gpu_test_support.rs"]
mod gpu_test_support;

const ID: &str = "com.aetherflow.builtin.channel-mixer";
const PARAMS: [&str; 13] = [
    "rr",
    "rg",
    "rb",
    "rc",
    "gr",
    "gg",
    "gb",
    "gc",
    "br",
    "bg",
    "bb",
    "bc",
    "monochrome",
];

fn source_image() -> Image {
    let pixels = [
        [0.20, 0.30, 0.10, 0.50],
        [0.16, 0.08, 0.36, 0.60],
        [0.0, 0.0, 0.0, 0.0],
        [0.24, 0.10, 0.06, 0.40],
    ];
    Image {
        role: ImageRole::Color,
        width: 2,
        height: 2,
        time: Time::new(0, 1).unwrap(),
        pixels: pixels.to_vec(),
    }
}

fn channel_mixer_effect() -> Effect {
    let mut effect = effects::default_effect(ID);
    for (id, value) in [
        ("rr", 100.0),
        ("rg", 0.0),
        ("rb", 0.0),
        ("rc", 0.0),
        ("gr", 0.0),
        ("gg", 100.0),
        ("gb", 0.0),
        ("gc", 0.0),
        ("br", 0.0),
        ("bg", 0.0),
        ("bb", 100.0),
        ("bc", 0.0),
        ("monochrome", 0.0),
    ] {
        effect.params.insert(id.to_owned(), value);
    }
    effect
}

fn independent_reference(image: &Image, effect: &Effect) -> Vec<[f32; 4]> {
    image
        .pixels
        .iter()
        .map(|pixel| {
            let [r, g, b, alpha] = *pixel;
            let p = |id: &str| effects::parameter(effect, id) as f32 * 0.01;
            let red = r * p("rr") + g * p("rg") + b * p("rb") + alpha * p("rc");
            let green = r * p("gr") + g * p("gg") + b * p("gb") + alpha * p("gc");
            let blue = r * p("br") + g * p("bg") + b * p("bb") + alpha * p("bc");
            let mixed = if effects::parameter(effect, "monochrome") >= 0.5 {
                [red, red, red]
            } else {
                [red, green, blue]
            };
            [mixed[0], mixed[1], mixed[2], alpha]
        })
        .collect()
}

fn assert_pixels_close(actual: &[[f32; 4]], expected: &[[f32; 4]]) {
    assert_eq!(actual.len(), expected.len());
    for (index, (actual, expected)) in actual.iter().zip(expected).enumerate() {
        for channel in 0..4 {
            assert!(
                actual[channel].is_finite(),
                "pixel {index} channel {channel} is not finite"
            );
            assert!(
                (actual[channel] - expected[channel]).abs() < 2e-5,
                "pixel {index} channel {channel}: {} != {}",
                actual[channel],
                expected[channel]
            );
        }
    }
}

#[test]
#[ignore = "requires a native GPU; invoked by GPU validation"]
fn channel_mixer_schema_defaults_identity_and_monochrome_match_independent_math() {
    let manifest: Value = serde_json::from_slice(include_bytes!(
        "../examples/plugins/external-builtin-channel-mixer/aetherflow-effect.json"
    ))
    .unwrap();
    assert_eq!(manifest["id"], ID);
    assert_eq!(manifest["gpu"]["shaderPath"], "channel_mixer.wgsl");
    let parameters = manifest["parameters"].as_array().unwrap();
    assert_eq!(parameters.len(), PARAMS.len());
    for (index, id) in PARAMS.iter().enumerate() {
        assert_eq!(parameters[index]["id"], *id);
        if *id == "monochrome" {
            assert_eq!(parameters[index]["valueType"], "integer");
            assert_eq!(parameters[index]["minimum"], 0);
            assert_eq!(parameters[index]["maximum"], 1);
        } else {
            assert_eq!(parameters[index]["minimum"], -200);
            assert_eq!(parameters[index]["maximum"], 200);
        }
    }
    for (id, default) in [
        ("rr", 100.0),
        ("rg", 0.0),
        ("rb", 0.0),
        ("rc", 0.0),
        ("gr", 0.0),
        ("gg", 100.0),
        ("gb", 0.0),
        ("gc", 0.0),
        ("br", 0.0),
        ("bg", 0.0),
        ("bb", 100.0),
        ("bc", 0.0),
        ("monochrome", 0.0),
    ] {
        let entry = parameters.iter().find(|entry| entry["id"] == id).unwrap();
        assert_eq!(entry["default"].as_f64().unwrap(), default);
    }

    let registry = gpu_test_support::GpuRegistry::new(&[ID]);
    registry.enable(&[ID]);
    let mut identity = channel_mixer_effect();
    let mut image = source_image();
    let original = image.pixels.clone();
    gpu_effects::apply_effect(&mut image, &identity, false, 32, &|| false).unwrap();
    assert_pixels_close(&image.pixels, &original);

    for (id, value) in [
        ("rr", 80.0),
        ("rg", 30.0),
        ("rb", -10.0),
        ("rc", 5.0),
        ("gr", 10.0),
        ("gg", 90.0),
        ("gb", 0.0),
        ("gc", -5.0),
        ("br", 0.0),
        ("bg", 20.0),
        ("bb", 80.0),
        ("bc", 2.0),
    ] {
        identity.params.insert(id.to_owned(), value);
    }
    let expected = independent_reference(&source_image(), &identity);
    let mut image = source_image();
    gpu_effects::apply_effect(&mut image, &identity, false, 32, &|| false).unwrap();
    assert_pixels_close(&image.pixels, &expected);

    identity.params.insert("monochrome".to_owned(), 1.0);
    let expected = independent_reference(&source_image(), &identity);
    let mut image = source_image();
    gpu_effects::apply_effect(&mut image, &identity, false, 32, &|| false).unwrap();
    assert_pixels_close(&image.pixels, &expected);
}
