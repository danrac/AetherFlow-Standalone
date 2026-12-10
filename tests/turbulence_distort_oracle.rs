use aetherflow_headless::{
    document::{Effect, Time},
    effects, gpu_effects,
    gpu_frame::GpuFrame,
    render::{Image, ImageRole},
};
#[path = "gpu_test_support.rs"]
mod gpu_test_support;

const ID: &str = "com.aetherflow.builtin.turbulence-distort";

fn fixture(time: Time) -> Image {
    let width = 19;
    let height = 13;
    let pixels = (0..height)
        .flat_map(|y| {
            (0..width).map(move |x| {
                let alpha = [0.0_f32, 0.2, 0.55, 1.0][(x * 3 + y) % 4];
                let red = ((x * 7 + y * 3) % 29) as f32 / 10.0;
                let green = ((x * 2 + y * 11) % 23) as f32 / 8.0;
                let blue = ((x * 13 + y * 5) % 31) as f32 / 9.0;
                [red * alpha, green * alpha, blue * alpha, alpha]
            })
        })
        .collect();
    Image {
        role: ImageRole::Color,
        width: width as u32,
        height: height as u32,
        time,
        pixels,
    }
}

fn effect(amount: f64, scale: f64, speed: f64, seed: f64) -> Effect {
    let mut effect = effects::default_effect("turbulence_distort");
    effect.amount = amount;
    effect.params.insert("scale".into(), scale);
    effect.params.insert("speed".into(), speed);
    effect.params.insert("seed".into(), seed);
    effect
}

fn assert_close(actual: &[[f32; 4]], expected: &[[f32; 4]], case: &str) {
    assert_eq!(actual.len(), expected.len(), "{case}: pixel count");
    for (pixel_index, (actual, expected)) in actual.iter().zip(expected).enumerate() {
        for channel in 0..4 {
            assert!(actual[channel].is_finite(), "{case}: non-finite output");
            assert!(
                (actual[channel] - expected[channel]).abs() <= 1.2e-4,
                "{case}: pixel {pixel_index}, channel {channel}: {} != {}",
                actual[channel],
                expected[channel]
            );
        }
    }
}

#[test]
#[ignore = "requires native GPU; run from serialized GPU validation"]
fn turbulence_distort_resident_matches_legacy_reference_at_edges_and_rational_times() {
    let registry = gpu_test_support::GpuRegistry::new(&[ID]);
    let mut first_time_output = None;
    for time in [Time::new(7, 24).unwrap(), Time::new(2, 5).unwrap()] {
        let source_image = fixture(time);
        assert!(source_image.pixels.iter().any(|pixel| pixel[3] == 0.0));
        assert!(source_image
            .pixels
            .iter()
            .any(|pixel| pixel[0] > pixel[3] || pixel[1] > pixel[3] || pixel[2] > pixel[3]));
        let source = GpuFrame::upload_image(&source_image, 32, true).unwrap();
        source.wait_for_gpu_completion().unwrap();

        // The legacy CPU effect implementation is the independent compatibility
        // oracle. These settings exercise zero alpha, HDR premultiplication,
        // clipped bilinear footprints at all four edges, non-default time, and a
        // seed near the declared upper bound.
        for (amount, scale, speed, seed) in
            [(4.75, 3.5, -1.25, 65_535.0), (42.0, 7.25, 0.875, 19.0)]
        {
            let configured = effect(amount, scale, speed, seed);
            registry.disable();
            let mut expected = source_image.clone();
            effects::try_apply_precision(&mut expected, std::slice::from_ref(&configured), true)
                .unwrap();
            assert_ne!(
                expected.pixels, source_image.pixels,
                "oracle fixture must exercise displacement"
            );
            registry.enable(&[ID]);
            let (actual_frame, report) = gpu_effects::apply_chain_frame(
                &source,
                std::slice::from_ref(&configured),
                true,
                32,
                &|| false,
            )
            .unwrap();
            assert_eq!(
                (report.width, report.height),
                (source_image.width, source_image.height)
            );
            assert_eq!(report.effect_passes, 1);
            assert_eq!(report.precision_passes, 0);
            assert_eq!(report.upload_bytes, 0);
            assert_eq!(report.readback_bytes, 0);
            assert!(!report.completion_waited);
            actual_frame.wait_for_gpu_completion().unwrap();
            let actual = actual_frame.readback_image().unwrap();
            assert_eq!(actual.time, source_image.time);
            assert_close(
                &actual.pixels,
                &expected.pixels,
                &format!("amount={amount}, time={time:?}"),
            );
            if amount == 4.75 {
                if let Some(previous) = &first_time_output {
                    assert_ne!(
                        previous, &actual.pixels,
                        "speed must evolve across rational source times"
                    );
                } else {
                    first_time_output = Some(actual.pixels.clone());
                }
            }

            // Reusing the exact resident input must be deterministic and must not
            // let a prior invocation mutate its source texture.
            let (repeated_frame, _) =
                gpu_effects::apply_chain_frame(&source, &[configured], true, 32, &|| false)
                    .unwrap();
            repeated_frame.wait_for_gpu_completion().unwrap();
            assert_eq!(
                repeated_frame.readback_image().unwrap().pixels,
                actual.pixels
            );
        }
        source.wait_for_gpu_completion().unwrap();
        assert_eq!(source.readback_image().unwrap().pixels, source_image.pixels);
    }
}
