//! Independent support-bound ROI checks for packed mask pages.
//!
//! GPU cases are ignored by default and run only in the explicit native mask
//! validation. Their CPU reference intentionally operates on owned u8 bytes,
//! without sharing the production ROI or filter implementation.

use super::{GpuMaskPages, PrefixAxis};

fn reference_box(
    input: &[u8],
    width: usize,
    height: usize,
    radius: usize,
    horizontal: bool,
) -> Vec<u8> {
    let mut output = vec![0; input.len()];
    if horizontal {
        for y in 0..height {
            let line = &input[y * width..(y + 1) * width];
            let mut prefix = vec![0u64; width + 1];
            for (index, value) in line.iter().enumerate() {
                prefix[index + 1] = prefix[index] + u64::from(*value);
            }
            for x in 0..width {
                let start = x.saturating_sub(radius);
                let end = x.saturating_add(radius + 1).min(width);
                let count = (end - start) as u64;
                output[y * width + x] = ((prefix[end] - prefix[start] + count / 2) / count) as u8;
            }
        }
    } else {
        for x in 0..width {
            let mut prefix = vec![0u64; height + 1];
            for y in 0..height {
                prefix[y + 1] = prefix[y] + u64::from(input[y * width + x]);
            }
            for y in 0..height {
                let start = y.saturating_sub(radius);
                let end = y.saturating_add(radius + 1).min(height);
                let count = (end - start) as u64;
                output[y * width + x] = ((prefix[end] - prefix[start] + count / 2) / count) as u8;
            }
        }
    }
    output
}

fn reference_morph(
    input: &[u8],
    width: usize,
    height: usize,
    offset: usize,
    vertical: bool,
    dilate: bool,
) -> Vec<u8> {
    let mut output = vec![0; input.len()];
    for y in 0..height {
        for x in 0..width {
            let center = input[y * width + x];
            let (ax, ay, bx, by) = if vertical {
                (
                    x,
                    y.saturating_sub(offset),
                    x,
                    y.saturating_add(offset).min(height - 1),
                )
            } else {
                (
                    x.saturating_sub(offset),
                    y,
                    x.saturating_add(offset).min(width - 1),
                    y,
                )
            };
            let a = input[ay * width + ax];
            let b = input[by * width + bx];
            output[y * width + x] = if dilate {
                center.max(a).max(b)
            } else {
                center.min(a).min(b)
            };
        }
    }
    output
}

fn expand_bounds(bounds: [u32; 4], dx: u32, dy: u32, width: u32, height: u32) -> [u32; 4] {
    [
        bounds[0].saturating_sub(dx),
        bounds[1].saturating_sub(dy),
        bounds[2].saturating_add(dx).min(width),
        bounds[3].saturating_add(dy).min(height),
    ]
}

#[test]
fn independent_u8_oracles_round_clipped_windows_and_clamp_morphology_edges() {
    let input = [0, 255, 0, 100, 20, 100, 0, 255, 0];
    assert_eq!(
        reference_box(&input, 3, 3, 1, true),
        [128, 85, 128, 60, 73, 60, 128, 85, 128]
    );
    assert_eq!(
        reference_box(&input, 3, 3, 1, false),
        [50, 138, 50, 33, 177, 33, 50, 138, 50]
    );
    assert_eq!(
        reference_morph(&input, 3, 3, 1, false, true),
        [255, 255, 255, 100, 100, 100, 255, 255, 255]
    );
    assert_eq!(
        reference_morph(&input, 3, 3, 1, true, false),
        [0, 20, 0, 0, 20, 0, 0, 20, 0]
    );
}

fn native_frame(width: u32, height: u32) -> crate::gpu_frame::GpuFrame {
    crate::gpu_frame::GpuFrame::upload_image(
        &crate::render::Image {
            role: crate::render::ImageRole::Color,
            width,
            height,
            time: crate::document::Time::new(0, 24).unwrap(),
            pixels: vec![[0.0; 4]; width as usize * height as usize],
        },
        32,
        false,
    )
    .unwrap()
}

fn upload_bytes(mask: &GpuMaskPages, bytes: &[u8]) {
    assert_eq!(bytes.len() as u64, mask.layout.total_bytes);
    for (page, span) in mask.pages.iter().zip(&mask.layout.pages) {
        let start = (u64::from(span.start_row) * u64::from(mask.layout.width)) as usize;
        let end = start + span.bytes as usize;
        mask.context.queue.write_buffer(page, 0, &bytes[start..end]);
    }
}

fn read_bytes(mask: &GpuMaskPages) -> Vec<u8> {
    let readback = mask.context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Mask ROI test owned-byte readback"),
        size: mask.layout.total_bytes,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = mask
        .context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Mask ROI test owned-byte copy"),
        });
    for (page, span) in mask.pages.iter().zip(&mask.layout.pages) {
        let offset = u64::from(span.start_row) * u64::from(mask.layout.width);
        encoder.copy_buffer_to_buffer(page, 0, &readback, offset, span.bytes);
    }
    let submission = mask.context.queue.submit([encoder.finish()]);
    let (sender, receiver) = std::sync::mpsc::channel();
    readback
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
    mask.context
        .device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: Some(std::time::Duration::from_secs(30)),
        })
        .unwrap();
    receiver
        .recv_timeout(std::time::Duration::from_secs(2))
        .unwrap()
        .unwrap();
    let mapped = readback.slice(..).get_mapped_range().unwrap();
    let owned = mapped.to_vec();
    drop(mapped);
    readback.unmap();
    owned
}

fn run_prefix_box(mask: GpuMaskPages, axis: PrefixAxis, radius: u32) -> GpuMaskPages {
    let prefix = mask.build_prefix(axis, &|| false).unwrap();
    let output = mask.box_blur_stage(&prefix, radius, &|| false).unwrap();
    drop(prefix);
    drop(mask);
    output
}

fn run_box(mask: GpuMaskPages, axis: PrefixAxis, radius: u32) -> GpuMaskPages {
    if mask.prefers_direct_box(axis, radius) {
        let output = mask.direct_box_blur_stage(axis, radius, &|| false).unwrap();
        drop(mask);
        output
    } else {
        run_prefix_box(mask, axis, radius)
    }
}

fn run_morph(mask: GpuMaskPages, offset: u32, vertical: bool, dilate: bool) -> GpuMaskPages {
    let output = mask
        .morphology_stage(&[offset], vertical, dilate, &|| false)
        .unwrap();
    drop(mask);
    output
}

fn pattern(width: usize, height: usize) -> Vec<u8> {
    let mut bytes = vec![0; width * height];
    // Three disjoint support islands touch the top-left corner, cross the
    // 4096-row page seam, and touch the final frame row. Their conservative
    // bounding rectangle remains small enough to take the cropped path.
    for (x0, y0, x1, y1) in [(0, 0, 24, 24), (0, 4_088, 24, 4_104), (0, 4_376, 24, 4_400)] {
        for y in y0..y1 {
            for x in x0..x1 {
                bytes[y * width + x] = 1 + ((x * 19 + y * 31) % 255) as u8;
            }
        }
    }
    bytes
}

#[test]
#[ignore = "requires native GPU; compares support-cropped filters with full dispatch and independent u8 oracle"]
fn native_roi_filters_match_full_dispatch_and_cpu_through_pages_and_edges() {
    let source_frame = native_frame(64, 1_100); // 256 x 4400 supersampled bytes.
    let blank = GpuMaskPages::allocate(&source_frame, 7, 0).unwrap();
    assert_eq!(blank.layout.page_rows, 4_096);
    assert_eq!(blank.layout.pages.len(), 2);
    let width = blank.layout.width as usize;
    let height = blank.layout.height as usize;
    let cpu_source = pattern(width, height);
    let input_bounds = [0, 0, 24, height as u32];

    let mut cropped = GpuMaskPages::allocate(&source_frame, 7, 0).unwrap();
    cropped.support_bounds = Some(input_bounds);
    upload_bytes(&cropped, &cpu_source);
    let mut full = GpuMaskPages::allocate(&source_frame, 7, 0).unwrap();
    full.support_bounds = None;
    upload_bytes(&full, &cpu_source);
    assert!(cropped.has_cropped_support());
    assert!(!full.has_cropped_support());

    let mut expected = cpu_source;
    let mut expected_bounds = input_bounds;
    let radius = 7usize;
    assert!(cropped.prefers_direct_box(PrefixAxis::Horizontal, radius as u32));
    assert!(cropped.prefers_direct_box(PrefixAxis::Vertical, radius as u32));
    for _ in 0..3 {
        for (axis, horizontal) in [
            (PrefixAxis::Horizontal, true),
            (PrefixAxis::Vertical, false),
        ] {
            expected = reference_box(&expected, width, height, radius, horizontal);
            expected_bounds = expand_bounds(
                expected_bounds,
                if horizontal { radius as u32 } else { 0 },
                if horizontal { 0 } else { radius as u32 },
                width as u32,
                height as u32,
            );
            cropped = run_box(cropped, axis, radius as u32);
            full = run_box(full, axis, radius as u32);
            assert_eq!(cropped.support_bounds, Some(expected_bounds));
            assert_eq!(read_bytes(&cropped), expected, "cropped filter output");
            assert_eq!(read_bytes(&full), expected, "full-dispatch filter output");
        }
    }

    for (offset, vertical, dilate) in [
        (3usize, false, true),
        (2, true, true),
        (2, false, false),
        (1, true, false),
    ] {
        expected = reference_morph(&expected, width, height, offset, vertical, dilate);
        if dilate {
            expected_bounds = expand_bounds(
                expected_bounds,
                if vertical { 0 } else { offset as u32 },
                if vertical { offset as u32 } else { 0 },
                width as u32,
                height as u32,
            );
        }
        cropped = run_morph(cropped, offset as u32, vertical, dilate);
        full = run_morph(full, offset as u32, vertical, dilate);
        assert_eq!(cropped.support_bounds, Some(expected_bounds));
        assert_eq!(read_bytes(&cropped), expected, "cropped morphology output");
        assert_eq!(read_bytes(&full), expected, "full morphology output");
    }
}

#[test]
#[ignore = "requires native GPU; verifies empty, unknown, inverted/full, max-radius, and cancellation fallbacks"]
fn native_roi_empty_unknown_full_and_cancelled_paths_are_safe() {
    let frame = native_frame(64, 1_100);
    let mut empty = GpuMaskPages::allocate(&frame, 2_000, 0).unwrap();
    let full_bounds = [0, 0, empty.layout.width, empty.layout.height];
    empty.support_bounds = Some([17, 4_101, 17, 4_101]);
    assert!(empty.has_cropped_support());
    assert_eq!(empty.roi_for_page(0, 1), [0; 4]);
    assert_eq!(empty.roi_for_page(1, 4), [0; 4]);
    assert_eq!(
        empty.expand_support_bounds(2_000, 2_000),
        Some([17, 4_101, 17, 4_101])
    );

    let empty_prefix = empty
        .build_prefix(PrefixAxis::Horizontal, &|| false)
        .unwrap();
    let empty_output = empty.box_blur_stage(&empty_prefix, 3, &|| false).unwrap();
    assert_eq!(empty_output.support_bounds, Some([17, 4_101, 17, 4_101]));
    assert!(read_bytes(&empty_output).iter().all(|byte| *byte == 0));

    let mut unknown = GpuMaskPages::allocate(&frame, 2_000, 0).unwrap();
    assert_eq!(unknown.support_bounds, None);
    assert!(!unknown.has_cropped_support());
    assert_eq!(
        unknown.roi_for_page(0, 4),
        [0, 0, unknown.layout.width / 4, unknown.layout.pages[0].rows]
    );
    unknown.support_bounds = Some(full_bounds); // Inversion and other unknown operators conservatively use full support.
    assert!(!unknown.has_cropped_support());
    assert_eq!(
        unknown.roi_for_page(1, 4),
        [0, 0, unknown.layout.width / 4, unknown.layout.pages[1].rows]
    );
    unknown.support_bounds = Some([0, 0, 24, unknown.layout.height]);
    assert_eq!(
        unknown.expand_support_bounds(2_000, 2_000),
        Some(full_bounds)
    );
    assert!(!unknown.support_requires_crop(Some(full_bounds)));

    let prefix = unknown
        .build_prefix(PrefixAxis::Vertical, &|| false)
        .unwrap();
    let cancelled = unknown.box_blur_stage(&prefix, 2, &|| true);
    assert!(
        cancelled.is_err(),
        "canceled ROI work must not return a partial page set"
    );

    let mut bounded = GpuMaskPages::allocate(&frame, 8, 0).unwrap();
    bounded.support_bounds = Some([1, 4_101, 23, 4_117]);
    let second_page_roi = bounded.roi_for_page(1, 4);
    assert_eq!(second_page_roi[0], 0);
    assert_eq!(second_page_roi[1], 4, "vertical invocation rows round down");
    assert_eq!(second_page_roi[2], 6, "packed words round outward");
    assert_eq!(
        second_page_roi[3], 17,
        "actual guarded rows remain unrounded"
    );

    // Exercise the documented property limits on a tiny image. These radii
    // expand the support to the full domain, so the production ROI route must
    // fall back to the full dispatch while preserving every u8 result.
    let tiny_frame = native_frame(5, 7); // 20 x 28 supersampled mask.
    let mut tiny = GpuMaskPages::allocate(&tiny_frame, 2_000, 0).unwrap();
    let tiny_width = tiny.layout.width as usize;
    let tiny_height = tiny.layout.height as usize;
    let mut tiny_source = vec![0u8; tiny_width * tiny_height];
    for y in 7..19 {
        for x in 5..15 {
            tiny_source[y * tiny_width + x] = 1 + ((x * 13 + y * 29) % 255) as u8;
        }
    }
    // Conservatively include the whole vertical extent so the maximum
    // horizontal feather expands to full support and exercises full dispatch.
    let mut tiny_bounds = [5, 0, 15, tiny_height as u32];
    tiny.support_bounds = Some(tiny_bounds);
    upload_bytes(&tiny, &tiny_source);

    assert_eq!((500.0_f64 * 2.0).round() as u32, 1_000);
    assert!(!tiny.prefers_direct_box(PrefixAxis::Horizontal, 1_000));
    let expected_blur = reference_box(&tiny_source, tiny_width, tiny_height, 1_000, true);
    let blurred = run_prefix_box(tiny, PrefixAxis::Horizontal, 1_000);
    tiny_bounds = expand_bounds(tiny_bounds, 1_000, 0, tiny_width as u32, tiny_height as u32);
    assert_eq!(blurred.support_bounds, Some(tiny_bounds));
    assert!(!blurred.has_cropped_support());
    assert_eq!(
        read_bytes(&blurred),
        expected_blur,
        "maximum feather radius"
    );

    assert_eq!((500.0_f64 * 4.0).round() as u32, 2_000);
    let expected_morph =
        reference_morph(&expected_blur, tiny_width, tiny_height, 2_000, false, true);
    let max_morph = run_morph(blurred, 2_000, false, true);
    tiny_bounds = expand_bounds(tiny_bounds, 2_000, 0, tiny_width as u32, tiny_height as u32);
    assert_eq!(max_morph.support_bounds, Some(tiny_bounds));
    assert!(!max_morph.has_cropped_support());
    assert_eq!(
        read_bytes(&max_morph),
        expected_morph,
        "maximum expansion radius"
    );
}
