use aetherflow_headless::{
    document::{Mask, PathGeometryV1, PathStyleV1, Shape, Time},
    editor,
    gpu_frame::GpuFrame,
    gpu_vector,
    render::{Image, ImageRole},
    vector_coverage,
};

fn source_frame(width: u32, height: u32) -> GpuFrame {
    let image = Image {
        role: ImageRole::Color,
        width,
        height,
        time: Time::new(0, 24).unwrap(),
        pixels: vec![[0.12, 0.06, 0.02, 0.2]; width as usize * height as usize],
    };
    GpuFrame::upload_image(&image, 32, false).unwrap()
}

fn close(actual: f32, expected: f32, label: &str) {
    assert!(
        (actual - expected).abs() <= 2.0 / 255.0,
        "{label}: GPU {actual} != independent CPU {expected}"
    );
}

fn trace_path_fill_highres(
    label: &str,
    input: &GpuFrame,
    geometry: &PathGeometryV1,
    transform: [f64; 6],
    actual_final: &Image,
    expected_final: &resvg::tiny_skia::Mask,
) {
    let cpu = vector_coverage::path_fill_highres_reference(
        geometry,
        transform,
        input.width(),
        input.height(),
    )
    .unwrap();
    let gpu = gpu_vector::diagnostic_path_fill_highres(input, geometry, transform, &|| false)
        .unwrap()
        .readback_image()
        .unwrap();
    let high_width = input.width() * 4;
    let high_height = input.height() * 4;
    assert_eq!(cpu.len(), (high_width * high_height) as usize);
    assert_eq!(gpu.pixels.len(), cpu.len());
    for (index, actual) in actual_final.pixels.iter().enumerate() {
        let actual_byte = (actual[3] * 255.0).round() as i32;
        let expected_byte = i32::from(expected_final.data()[index]);
        if (actual_byte - expected_byte).abs() > 2 {
            let x = index as u32 % input.width();
            let y = index as u32 / input.width();
            let mut cpu_cells = Vec::with_capacity(16);
            let mut gpu_cells = Vec::with_capacity(16);
            for dy in 0..4 {
                for dx in 0..4 {
                    let high_index = ((y * 4 + dy) * high_width + x * 4 + dx) as usize;
                    cpu_cells.push(cpu[high_index]);
                    gpu_cells.push((gpu.pixels[high_index][3] * 255.0).round() as u8);
                }
            }
            eprintln!(
                "{label} first mismatch ({x},{y}) cpu_byte={expected_byte} gpu_byte={actual_byte} cpu_high={cpu_cells:?} gpu_high={gpu_cells:?}"
            );
            return;
        }
    }
}

#[test]
#[ignore = "requires native GPU; invoked by GPU validation"]
fn gpu_vector_shape_coverage_preserves_transformed_partial_edges() {
    let width = 18;
    let height = 14;
    let mut document = editor::blank();
    document.composition_mut().width = width;
    document.composition_mut().height = height;
    let shape = Shape {
        kind: "ellipse".into(),
        points: vec![[1.25, 1.5], [10.75, 8.5]],
    };
    let layer = &mut document.composition_mut().layers[0];
    layer.size = [12.0, 10.0];
    layer.shape = Some(shape.clone());
    let transform = [0.9, 0.2, -0.15, 1.1, 2.25, 1.5];
    let expected = vector_coverage::mask(layer, layer.size, transform, width, height).unwrap();
    let input = source_frame(width, height);
    let actual = gpu_vector::shape_coverage(&input, &shape, transform, &|| false)
        .unwrap()
        .readback_image()
        .unwrap();
    let mut has_partial = false;
    for (index, pixel) in actual.pixels.iter().enumerate() {
        let value = expected.data()[index] as f32 / 255.0;
        has_partial |= value > 0.0 && value < 1.0;
        close(pixel[3], value, &format!("coverage pixel {index}"));
        assert_eq!(pixel[..3], [0.0, 0.0, 0.0]);
    }
    assert!(has_partial, "fixture must exercise partial edge coverage");
}

#[test]
#[ignore = "requires native GPU; invoked by GPU validation"]
fn gpu_vector_signed_origins_match_clipped_cpu_geometry() {
    let width = 300;
    let height = 270;
    let input = source_frame(width, height);
    let transform = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let cases = [
        (
            "negative-center partial rectangle",
            Shape {
                kind: "rectangle".into(),
                points: vec![[-3.25, 1.15], [2.4, 8.7]],
            },
        ),
        (
            "fully offscreen rectangle",
            Shape {
                kind: "rectangle".into(),
                points: vec![[-60.0, 4.0], [-20.0, 40.0]],
            },
        ),
        (
            "enclosing rectangle",
            Shape {
                kind: "rectangle".into(),
                points: vec![[-40.0, -30.0], [340.0, 310.0]],
            },
        ),
        (
            "negative-center rectangle crossing tile seam",
            Shape {
                kind: "rectangle".into(),
                points: vec![[-146.0, 50.0], [130.0, 220.0]],
            },
        ),
    ];

    for (label, shape) in cases {
        let mut document = editor::blank();
        document.composition_mut().width = width;
        document.composition_mut().height = height;
        let layer = &mut document.composition_mut().layers[0];
        layer.size = [width as f64, height as f64];
        layer.shape = Some(shape.clone());
        let expected = vector_coverage::mask(layer, layer.size, transform, width, height).unwrap();
        let actual = gpu_vector::shape_coverage(&input, &shape, transform, &|| false)
            .unwrap_or_else(|error| panic!("{label}: {error}"))
            .readback_image()
            .unwrap();
        for (index, pixel) in actual.pixels.iter().enumerate() {
            close(
                pixel[3],
                expected.data()[index] as f32 / 255.0,
                &format!("{label} pixel {index}"),
            );
        }
        match label {
            "negative-center partial rectangle" => {
                assert!(actual.pixels.iter().any(|pixel| pixel[3] > 0.0));
                assert!(actual
                    .pixels
                    .iter()
                    .any(|pixel| pixel[3] > 0.0 && pixel[3] < 1.0));
            }
            "fully offscreen rectangle" => {
                assert!(actual.pixels.iter().all(|pixel| pixel[3] == 0.0));
            }
            "enclosing rectangle" => {
                assert!(actual.pixels.iter().all(|pixel| pixel[3] > 0.99));
            }
            "negative-center rectangle crossing tile seam" => {
                let left = actual.pixels[(130 * width + 127) as usize][3];
                let right = actual.pixels[(130 * width + 128) as usize][3];
                assert!(left > 0.99 && right > 0.99, "seam coverage {left}/{right}");
            }
            _ => unreachable!(),
        }
    }
}

#[test]
#[ignore = "requires native GPU; invoked by GPU validation"]
fn gpu_vector_negative_center_cubic_fill_and_stroke_match_cpu() {
    let width = 40;
    let height = 32;
    let input = source_frame(width, height);
    let geometry = PathGeometryV1 {
        version: 1,
        geometry_modifiers: vec![],
        closed: true,
        points: vec![
            [-15.0, 5.0],
            [-15.0, 5.0],
            [-4.0, 2.0],
            [8.0, 19.0],
            [-4.0, 26.0],
            [8.0, 19.0],
        ],
    };
    let style = PathStyleV1::new_path_default(true);
    let transform = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let (expected_fill, _) =
        vector_coverage::path_masks(&geometry, &style, transform, width, height).unwrap();
    assert!(expected_fill
        .as_ref()
        .unwrap()
        .data()
        .iter()
        .any(|value| *value > 0));
    let stroke_geometry = PathGeometryV1 {
        version: 1,
        geometry_modifiers: vec![],
        closed: false,
        points: vec![
            [-12.0, 6.0],
            [-12.0, 6.0],
            [-4.0, 10.0],
            [10.0, 23.0],
            [2.0, 19.0],
            [10.0, 23.0],
        ],
    };
    let mut stroke_style = PathStyleV1::new_path_default(false);
    stroke_style.stroke.width = 2.0;
    stroke_style.stroke.cap = "round".into();
    let (_, expected_stroke) =
        vector_coverage::path_masks(&stroke_geometry, &stroke_style, transform, width, height)
            .unwrap();
    assert!(expected_stroke
        .as_ref()
        .unwrap()
        .data()
        .iter()
        .any(|value| *value > 0));

    let actual_fill = gpu_vector::path_fill_coverage(&input, &geometry, transform, &|| false)
        .unwrap()
        .readback_image()
        .unwrap();
    let actual_stroke = gpu_vector::path_stroke_coverage(
        &input,
        &stroke_geometry,
        &stroke_style,
        transform,
        &|| false,
    )
    .unwrap()
    .readback_image()
    .unwrap();
    trace_path_fill_highres(
        "negative-center cubic fill",
        &input,
        &geometry,
        transform,
        &actual_fill,
        expected_fill.as_ref().unwrap(),
    );
    for index in 0..(width * height) as usize {
        for (label, actual, expected) in [
            (
                "negative-center cubic fill",
                actual_fill.pixels[index][3],
                expected_fill.as_ref().unwrap().data()[index],
            ),
            (
                "negative-center cubic stroke",
                actual_stroke.pixels[index][3],
                expected_stroke.as_ref().unwrap().data()[index],
            ),
        ] {
            // Coverage is represented as byte/255 on both paths. Compare in
            // that domain so f32 representation of n/255 cannot spuriously
            // fail the existing two-byte oracle bound at its exact boundary.
            let actual_byte = (actual * 255.0).round() as i32;
            assert!(
                (actual_byte - i32::from(expected)).abs() <= 2,
                "{label} pixel {index}: GPU byte {actual_byte} != CPU byte {expected}"
            );
        }
    }

    // Retain the original top-clipped cubic as a separate regression. The
    // shifted case above isolates negative-origin support from top clipping.
    let top_clipped_geometry = PathGeometryV1 {
        version: 1,
        geometry_modifiers: vec![],
        closed: true,
        points: vec![
            [-22.0, 3.0],
            [-20.0, 0.0],
            [-10.0, -4.0],
            [9.0, 2.0],
            [12.0, 1.0],
            [11.0, 10.0],
            [-18.0, 21.0],
            [-18.0, 24.0],
            [-25.0, 14.0],
        ],
    };
    let top_style = PathStyleV1::new_path_default(true);
    let (top_expected, _) =
        vector_coverage::path_masks(&top_clipped_geometry, &top_style, transform, width, height)
            .unwrap();
    let top_actual =
        gpu_vector::path_fill_coverage(&input, &top_clipped_geometry, transform, &|| false)
            .unwrap()
            .readback_image()
            .unwrap();
    trace_path_fill_highres(
        "top-clipped cubic fill",
        &input,
        &top_clipped_geometry,
        transform,
        &top_actual,
        top_expected.as_ref().unwrap(),
    );
    for (index, pixel) in top_actual.pixels.iter().enumerate() {
        let expected = top_expected.as_ref().unwrap().data()[index];
        let actual_byte = (pixel[3] * 255.0).round() as i32;
        assert!(
            (actual_byte - i32::from(expected)).abs() <= 2,
            "top-clipped cubic fill pixel {index}: GPU byte {actual_byte} != CPU byte {expected}"
        );
    }
}

#[test]
#[ignore = "requires native GPU; invoked by GPU validation"]
fn gpu_vector_tiled_shape_has_no_seam_at_tile_boundaries() {
    let width = 300;
    let height = 270;
    let shape = Shape {
        kind: "ellipse".into(),
        points: vec![[220.25, 92.5], [286.75, 188.5]],
    };
    let transform = [0.98, 0.13, -0.09, 1.02, 3.0, -2.0];
    let mut document = editor::blank();
    document.composition_mut().width = width;
    document.composition_mut().height = height;
    let layer = &mut document.composition_mut().layers[0];
    layer.size = [300.0, 270.0];
    layer.shape = Some(shape.clone());
    let expected = vector_coverage::mask(layer, layer.size, transform, width, height).unwrap();
    let input = source_frame(width, height);
    let actual = gpu_vector::shape_coverage(&input, &shape, transform, &|| false)
        .unwrap()
        .readback_image()
        .unwrap();
    for (index, pixel) in actual.pixels.iter().enumerate() {
        close(
            pixel[3],
            expected.data()[index] as f32 / 255.0,
            &format!("tiled seam pixel {index}"),
        );
    }
}

#[test]
#[ignore = "requires native GPU; verifies bounded 4K tile execution"]
fn gpu_vector_shape_coverage_executes_4k_with_bounded_scratch() {
    let width = 4096;
    let height = 2160;
    let input = source_frame(width, height);
    let shape = Shape {
        kind: "ellipse".into(),
        points: vec![[80.0, 80.0], [4016.0, 2080.0]],
    };
    let output =
        gpu_vector::shape_coverage(&input, &shape, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], &|| false)
            .unwrap();
    assert_eq!([output.width(), output.height()], [width, height]);
    let rendered = output.readback_image().unwrap();
    let alpha_at = |x: u32, y: u32| rendered.pixels[(y * width + x) as usize][3];
    assert!(
        alpha_at(2048, 1080) > 0.99,
        "ellipse interior must be filled"
    );
    assert_eq!(alpha_at(0, 0), 0.0, "ellipse exterior must be empty");
    assert!(
        (156..=161).any(|x| {
            let alpha = alpha_at(x, 800);
            alpha > 0.0 && alpha < 1.0
        }),
        "ellipse must retain a partial antialiased boundary"
    );

    let rectangle = Shape {
        kind: "rectangle".into(),
        points: vec![[256.0, 256.0], [3840.0, 2048.0]],
    };
    let output =
        gpu_vector::shape_coverage(&input, &rectangle, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], &|| {
            false
        })
        .unwrap();
    let rendered = output.readback_image().unwrap();
    let alpha_at = |x: u32, y: u32| rendered.pixels[(y * width + x) as usize][3];
    assert!(
        alpha_at(2048, 1080) > 0.99,
        "rectangle interior must be filled"
    );
    assert_eq!(alpha_at(0, 0), 0.0, "rectangle exterior must be empty");
}

#[test]
#[ignore = "requires native GPU; invoked by GPU validation"]
fn gpu_vector_path_fill_and_open_tapered_stroke_match_cpu_masks() {
    let width = 24;
    let height = 18;
    let input = source_frame(width, height);
    let geometry = PathGeometryV1 {
        version: 1,
        geometry_modifiers: vec![],
        closed: false,
        points: vec![
            [2.25, 9.0],
            [2.25, 9.0],
            [7.0, 3.0],
            [13.0, 11.0],
            [17.0, 16.0],
            [19.0, 14.0],
        ],
    };
    let mut style = PathStyleV1::new_path_default(false);
    style.stroke.width = 2.5;
    style.stroke.cap = "square".into();
    style.stroke.join = "miter".into();
    style.stroke.miter_limit = 3.0;
    style.trim_start = 7.0;
    style.trim_end = 91.0;
    style.taper_start_length = 35.0;
    style.taper_end_length = 20.0;
    style.start_tip_width = 10.0;
    style.end_tip_width = 15.0;
    let transform = [1.0, 0.0, 0.0, 1.0, 1.0, 0.0];
    let (_, expected) =
        vector_coverage::path_masks(&geometry, &style, transform, width, height).unwrap();
    let expected = expected.unwrap();
    let actual = gpu_vector::path_stroke_coverage(&input, &geometry, &style, transform, &|| false)
        .unwrap()
        .readback_image()
        .unwrap();
    assert!(expected.data().iter().any(|coverage| *coverage > 0));
    assert!(actual.pixels.iter().any(|pixel| pixel[3] > 0.0));
    for (index, pixel) in actual.pixels.iter().enumerate() {
        close(
            pixel[3],
            expected.data()[index] as f32 / 255.0,
            &format!("stroke pixel {index}"),
        );
    }
}

#[test]
#[ignore = "requires native GPU; invoked by GPU validation"]
fn gpu_vector_equal_trim_interval_is_valid_empty_coverage() {
    let input = source_frame(32, 24);
    let geometry = PathGeometryV1 {
        version: 1,
        geometry_modifiers: vec![],
        closed: false,
        points: vec![
            [3.0, 12.0],
            [3.0, 12.0],
            [10.0, 3.0],
            [16.0, 20.0],
            [24.0, 12.0],
            [24.0, 12.0],
        ],
    };
    let mut style = PathStyleV1::new_path_default(false);
    style.stroke.width = 3.0;
    style.trim_start = 37.0;
    style.trim_end = 37.0;
    let output = gpu_vector::path_stroke_coverage(
        &input,
        &geometry,
        &style,
        [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        &|| false,
    )
    .unwrap()
    .readback_image()
    .unwrap();
    assert!(output.pixels.iter().all(|pixel| pixel[3] == 0.0));
}

#[test]
#[ignore = "requires native GPU; invoked by GPU validation"]
fn gpu_vector_ordered_masks_keep_inversion_modes_expansion_and_feather() {
    let width = 16;
    let height = 12;
    let input = source_frame(width, height);
    let shape = Shape {
        kind: "rectangle".into(),
        points: vec![[1.0, 1.0], [15.0, 11.0]],
    };
    let masks = vec![
        Mask {
            id: None,
            name: None,
            shape: Shape {
                kind: "ellipse".into(),
                points: vec![[2.0, 2.0], [12.0, 10.0]],
            },
            inverted: true,
            enabled: true,
            mode: "intersect".into(),
            opacity: 0.85,
            feather: 1.0,
            feather_y: None,
            expansion: 1.0,
        },
        Mask {
            id: None,
            name: None,
            shape: Shape {
                kind: "rectangle".into(),
                points: vec![[6.5, 0.0], [14.0, 12.0]],
            },
            inverted: false,
            enabled: true,
            mode: "add".into(),
            opacity: 0.55,
            feather: 0.0,
            feather_y: None,
            expansion: -1.0,
        },
    ];
    let mut document = editor::blank();
    document.composition_mut().width = width;
    document.composition_mut().height = height;
    let layer = &mut document.composition_mut().layers[0];
    layer.size = [16.0, 12.0];
    layer.shape = Some(shape.clone());
    layer.masks = masks.clone();
    let transform = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let expected = vector_coverage::mask(layer, layer.size, transform, width, height).unwrap();
    let actual =
        gpu_vector::apply_layer_masks(&input, layer.size, Some(&shape), &masks, transform, &|| {
            false
        })
        .unwrap()
        .readback_image()
        .unwrap();
    let source = input.readback_image().unwrap();
    for (index, pixel) in actual.pixels.iter().enumerate() {
        let coverage = expected.data()[index] as f32 / 255.0;
        for (channel, value) in pixel.iter().enumerate() {
            close(
                *value,
                source.pixels[index][channel] * coverage,
                &format!("masked pixel {index}, channel {channel}"),
            );
        }
    }
}
