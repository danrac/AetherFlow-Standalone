use aetherflow_headless::tracking_match::{track_reference, Gray};
fn pattern(x: f64, y: f64) -> f64 {
    let (x, y) = (x / 2., y / 2.);
    let (ix, iy) = (x.floor() as i64, y.floor() as i64);
    let (u, v) = (x - ix as f64, y - iy as f64);
    let noise = |x: i64, y: i64| {
        let mut n = (x as u64)
            .wrapping_mul(374761393)
            .wrapping_add((y as u64).wrapping_mul(668265263));
        n = (n ^ (n >> 13)).wrapping_mul(1274126177);
        ((n ^ (n >> 16)) & 65535) as f64 / 65535.
    };
    (noise(ix, iy) * (1. - u) + noise(ix + 1, iy) * u) * (1. - v)
        + (noise(ix, iy + 1) * (1. - u) + noise(ix + 1, iy + 1) * u) * v
}
fn fixture(dx: f64, dy: f64, angle: f64, scale: f64, brightness: f64) -> Vec<Gray> {
    let (s, c) = angle.to_radians().sin_cos();
    let pixels = (0..128 * 128)
        .map(|i| {
            let x = (i % 128) as f64 + 0.5 - 64. - dx;
            let y = (i / 128) as f64 + 0.5 - 64. - dy;
            (pattern(
                (c * x + s * y) / scale + 64.,
                (-s * x + c * y) / scale + 64.,
            ) * brightness) as f32
        })
        .collect();
    Gray {
        width: 128,
        height: 128,
        pixels,
    }
    .pyramid(3)
}
#[test]
fn translation_accuracy_coverage_and_backward() {
    let reference = fixture(0., 0., 0., 1., 1.);
    let mut errors = vec![];
    for i in -8..=8 {
        let dx = i as f64 * 0.73;
        let dy = i as f64 * 0.41;
        let next = fixture(dx, dy, 0., 1., 0.85);
        let m = track_reference(
            &reference,
            &next,
            [64., 64.],
            [64., 64.],
            12,
            30,
            0.8,
            0.025,
        );
        assert!(m.valid, "{i}: {m:?}");
        errors.push((m.position[0] - 64. - dx).hypot(m.position[1] - 64. - dy));
        let back = track_reference(
            &next,
            &reference,
            [64. + dx, 64. + dy],
            [64., 64.],
            12,
            30,
            0.8,
            0.025,
        );
        assert!(back.valid);
        assert!((back.position[0] - 64.).hypot(back.position[1] - 64.) < 1.);
    }
    errors.sort_by(f64::total_cmp);
    assert!(errors[8] <= 0.5);
    assert!(errors[16] <= 1.);
    eprintln!(
        "translation: 17/17 coverage, median={} px p95={} px",
        errors[8], errors[16]
    );
}
#[test]
fn modest_rotation_scale_and_failure_diagnostics() {
    let reference = fixture(0., 0., 0., 1., 1.);
    for (a, s) in [(3., 1.03), (-3., 0.97)] {
        let m = track_reference(
            &reference,
            &fixture(2.2, -1.7, a, s, 1.),
            [64., 64.],
            [64., 64.],
            12,
            30,
            0.8,
            0.025,
        );
        assert!(m.valid, "{m:?}");
        assert!((m.position[0] - 66.2).hypot(m.position[1] - 62.3) < 1.);
    }
    let beyond = track_reference(
        &reference,
        &fixture(60., 40., 0., 1., 1.),
        [64., 64.],
        [64., 64.],
        12,
        30,
        0.8,
        0.025,
    );
    assert!(
        !beyond.valid,
        "Out-of-range motion must not become a measurement"
    );
    let mut noisy = fixture(1.3, -0.8, 0., 1., 0.9);
    for (i, p) in noisy[0].pixels.iter_mut().enumerate() {
        *p += ((i * 17 % 13) as f32 - 6.) / 255.;
    }
    let noisy_match = track_reference(
        &reference,
        &noisy,
        [64., 64.],
        [64., 64.],
        12,
        30,
        0.8,
        0.025,
    );
    assert!(noisy_match.valid);
    assert!((noisy_match.position[0] - 65.3).hypot(noisy_match.position[1] - 63.2) < 1.);
    let flat = Gray {
        width: 128,
        height: 128,
        pixels: vec![0.4; 128 * 128],
    }
    .pyramid(3);
    assert!(!track_reference(&flat, &flat, [64., 64.], [64., 64.], 12, 30, 0.8, 0.025).valid);
    assert!(
        !track_reference(
            &reference,
            &flat,
            [64., 64.],
            [64., 64.],
            12,
            30,
            0.8,
            0.025
        )
        .valid
    );
    assert!(
        !track_reference(
            &reference,
            &reference,
            [1., 1.],
            [1., 1.],
            12,
            30,
            0.8,
            0.025
        )
        .valid
    );
    let stripes = Gray {
        width: 128,
        height: 128,
        pixels: (0..128 * 128)
            .map(|i| if i % 8 < 4 { 0.1 } else { 0.9 })
            .collect(),
    }
    .pyramid(3);
    assert!(
        !track_reference(
            &stripes,
            &stripes,
            [64., 64.],
            [64., 64.],
            12,
            30,
            0.8,
            0.025
        )
        .valid
    );
}
#[test]
fn similarity_degeneracy_and_rotation_wrap() {
    use aetherflow_headless::tracking::similarity;
    let (a, s) = similarity([[0., 0.], [10., 0.]], [[4., 3.], [4., 23.]]).unwrap();
    assert!((a - 90.).abs() < 1e-9);
    assert!((s - 2.).abs() < 1e-9);
    assert!(similarity([[0., 0.], [0., 0.]], [[0., 0.], [2., 3.]]).is_err());
}
#[test]
fn proxy_conversion_preserves_pixel_edge_and_center_contract() {
    use aetherflow_headless::tracking::source_to_analysis;
    assert_eq!(
        source_to_analysis([3840, 2160], [1920, 1080], [200.5, 400.5]),
        [100.25, 200.25]
    );
    assert_eq!(
        source_to_analysis([3840, 2160], [1920, 1080], [0., 0.]),
        [0., 0.]
    );
    assert_eq!(
        source_to_analysis([3840, 2160], [1920, 1080], [3840., 2160.]),
        [1920., 1080.]
    );
}
