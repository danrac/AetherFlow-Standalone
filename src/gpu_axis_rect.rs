//! Bounded GPU area coverage for one device-space axis-aligned rectangle.
//! This module writes the existing rgba32float coverage target consumed by
//! the normal SVG/PDF paint and clip compositors; it does not touch colors,
//! opacity, draw order, or mask combination.

use crate::{error, gpu_context::GpuContext, Result};
#[cfg(test)]
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use wgpu::util::DeviceExt;

const WGSL: &str = include_str!("shaders/axis_rect_coverage.wgsl");
/// Pipelines are device-owned. Keep at most one cached pipeline and verify
/// device identity by upgrading its Weak handle and comparing Arc identity.
/// A standalone diagnostic context replaces the cache entry safely.
type PipelineCache = Option<(Weak<wgpu::Device>, Arc<wgpu::ComputePipeline>)>;
static PIPELINE: OnceLock<Mutex<PipelineCache>> = OnceLock::new();

#[cfg(test)]
static ANALYTIC_DISPATCH_COUNT: AtomicUsize = AtomicUsize::new(0);

#[cfg(test)]
pub(crate) fn reset_analytic_dispatch_count() {
    ANALYTIC_DISPATCH_COUNT.store(0, Ordering::Relaxed);
}

#[cfg(test)]
pub(crate) fn analytic_dispatch_count() -> usize {
    ANALYTIC_DISPATCH_COUNT.load(Ordering::Relaxed)
}

fn fail(message: impl std::fmt::Display) -> crate::Error {
    error("GPU_VECTOR_ERROR", "gpu-axis-rect", &message.to_string())
}

fn pipeline(context: &GpuContext) -> Result<Arc<wgpu::ComputePipeline>> {
    let cache = PIPELINE.get_or_init(Default::default);
    {
        let guard = cache
            .lock()
            .map_err(|_| fail("pipeline cache lock poisoned"))?;
        if let Some((cached_device, found)) = guard.as_ref() {
            if cached_device
                .upgrade()
                .is_some_and(|device| Arc::ptr_eq(&device, &context.device))
            {
                return Ok(found.clone());
            }
        }
    }
    let _lock = context
        .pipeline_lock
        .lock()
        .map_err(|_| fail("shared GPU pipeline lock poisoned"))?;
    {
        let guard = cache
            .lock()
            .map_err(|_| fail("pipeline cache lock poisoned"))?;
        if let Some((cached_device, found)) = guard.as_ref() {
            if cached_device
                .upgrade()
                .is_some_and(|device| Arc::ptr_eq(&device, &context.device))
            {
                return Ok(found.clone());
            }
        }
    }
    let device = &context.device;
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("GPU axis-rectangle coverage ABI"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::StorageTexture {
                    access: wgpu::StorageTextureAccess::WriteOnly,
                    format: wgpu::TextureFormat::Rgba32Float,
                    view_dimension: wgpu::TextureViewDimension::D2,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(48),
                },
                count: None,
            },
        ],
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("GPU axis-rectangle coverage layout"),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    });
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("GPU exact rectangle pixel-area coverage"),
        source: wgpu::ShaderSource::Wgsl(WGSL.into()),
    });
    let built = Arc::new(
        device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("GPU exact rectangle pixel-area coverage"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        }),
    );
    if let Some(problem) = pollster::block_on(scope.pop()) {
        return Err(fail(problem));
    }
    *cache
        .lock()
        .map_err(|_| fail("pipeline cache lock poisoned"))? =
        Some((Arc::downgrade(&context.device), built.clone()));
    Ok(built)
}

/// Append one bounded rectangle coverage pass to the caller's command encoder.
/// `rect` contains finite device-space half-open bounds; the caller computes
/// the intersection tile from the path bounds exactly as for row-event fills.
pub(crate) fn render_region_into_encoder(
    context: &GpuContext,
    output: &wgpu::Texture,
    rect: [f32; 4],
    logical_size: [u32; 2],
    global_origin: [u32; 2],
    encoder: &mut wgpu::CommandEncoder,
    cancelled: &dyn Fn() -> bool,
) -> Result<()> {
    render_region_into_encoder_with_mask_mode(
        context,
        output,
        rect,
        logical_size,
        global_origin,
        encoder,
        cancelled,
        false,
    )
}

/// PDF solid rectangles use the predeclared byte-grid area mask. SVG and
/// clip callers keep the legacy float-area coverage through the sibling API.
pub(crate) fn render_pdf_rect_region_into_encoder(
    context: &GpuContext,
    output: &wgpu::Texture,
    rect: [f32; 4],
    logical_size: [u32; 2],
    global_origin: [u32; 2],
    encoder: &mut wgpu::CommandEncoder,
    cancelled: &dyn Fn() -> bool,
) -> Result<()> {
    render_region_into_encoder_with_mask_mode(
        context,
        output,
        rect,
        logical_size,
        global_origin,
        encoder,
        cancelled,
        true,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "The private renderer wrapper keeps the established bounded tile arguments intact."
)]
fn render_region_into_encoder_with_mask_mode(
    context: &GpuContext,
    output: &wgpu::Texture,
    rect: [f32; 4],
    logical_size: [u32; 2],
    global_origin: [u32; 2],
    encoder: &mut wgpu::CommandEncoder,
    cancelled: &dyn Fn() -> bool,
    byte_grid_mask: bool,
) -> Result<()> {
    const MAX_EXACT_F32_INTEGER: u32 = 16_777_216;
    let right = global_origin[0].checked_add(logical_size[0]);
    let bottom = global_origin[1].checked_add(logical_size[1]);
    if rect.iter().any(|v| !v.is_finite())
        || !(rect[0] < rect[2] && rect[1] < rect[3])
        || logical_size.contains(&0)
        || logical_size[0] > output.width()
        || logical_size[1] > output.height()
        || output.format() != wgpu::TextureFormat::Rgba32Float
        || !output
            .usage()
            .contains(wgpu::TextureUsages::STORAGE_BINDING)
    {
        return Err(fail("rectangle coverage target or bounds are invalid"));
    }
    if right.is_none_or(|value| value > MAX_EXACT_F32_INTEGER)
        || bottom.is_none_or(|value| value > MAX_EXACT_F32_INTEGER)
    {
        return Err(fail(
            "rectangle coverage tile coordinates exceed exact float bounds",
        ));
    }
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "gpu-axis-rect",
            "render canceled",
        ));
    }
    let pipeline = pipeline(context)?;
    let words = [
        logical_size[0],
        logical_size[1],
        global_origin[0],
        global_origin[1],
    ];
    let mut bytes = words
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect::<Vec<_>>();
    bytes.extend(rect.into_iter().flat_map(f32::to_le_bytes));
    bytes.extend(
        [u32::from(byte_grid_mask), 0, 0, 0]
            .into_iter()
            .flat_map(u32::to_le_bytes),
    );
    let params = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("GPU axis-rectangle coverage parameters"),
            contents: &bytes,
            usage: wgpu::BufferUsages::UNIFORM,
        });
    let view = output.create_view(&Default::default());
    let bind = context
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("GPU axis-rectangle coverage resources"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: params.as_entire_binding(),
                },
            ],
        });
    let timestamp_token = context.compute_pass_timestamp_writes("mask/coverage-raster");
    let timestamp_writes = timestamp_token.as_ref().map(|token| token.descriptor());
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("GPU axis-rectangle pixel-area coverage"),
            timestamp_writes,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind, &[]);
        #[cfg(test)]
        ANALYTIC_DISPATCH_COUNT.fetch_add(1, Ordering::Relaxed);
        pass.dispatch_workgroups(logical_size[0].div_ceil(8), logical_size[1].div_ceil(8), 1);
    }
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "gpu-axis-rect",
            "render canceled",
        ));
    }
    Ok(())
}
/// Recognize one single-contour axis-aligned rectangle in already-transformed
/// device coordinates. The strict line/close contract rejects curves,
/// subpaths, diagonals, malformed contours and degenerate rectangles.
pub(crate) fn axis_aligned_rect_bounds(path: &resvg::tiny_skia::Path) -> Option<[f32; 4]> {
    use resvg::tiny_skia::PathSegment;
    let mut segments = path.segments();
    let PathSegment::MoveTo(a) = segments.next()? else {
        return None;
    };
    let PathSegment::LineTo(b) = segments.next()? else {
        return None;
    };
    let PathSegment::LineTo(c) = segments.next()? else {
        return None;
    };
    let PathSegment::LineTo(d) = segments.next()? else {
        return None;
    };
    if !matches!(segments.next()?, PathSegment::Close) || segments.next().is_some() {
        return None;
    }
    let points = [a, b, c, d];
    if points.iter().any(|p| !p.x.is_finite() || !p.y.is_finite()) {
        return None;
    }
    let horizontal_vertical =
        |p: resvg::tiny_skia::Point, q: resvg::tiny_skia::Point| (p.x == q.x) ^ (p.y == q.y);
    // Close adds the final d→a edge implicitly; it must also be orthogonal.
    if !horizontal_vertical(a, b)
        || !horizontal_vertical(b, c)
        || !horizontal_vertical(c, d)
        || !horizontal_vertical(d, a)
    {
        return None;
    }
    let left = points.iter().map(|p| p.x).fold(f32::INFINITY, f32::min);
    let top = points.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
    let right = points.iter().map(|p| p.x).fold(f32::NEG_INFINITY, f32::max);
    let bottom = points.iter().map(|p| p.y).fold(f32::NEG_INFINITY, f32::max);
    if !(left < right && top < bottom) {
        return None;
    }
    // Confirm all four corners exist; this rejects bow-ties and repeated-edge shapes.
    let corners = [(left, top), (right, top), (right, bottom), (left, bottom)];
    if corners
        .iter()
        .any(|(x, y)| !points.iter().any(|p| p.x == *x && p.y == *y))
    {
        return None;
    }
    Some([left, top, right, bottom])
}

/// Pixel-aligned clip rectangles have binary per-pixel coverage. Multiplying
/// that binary mask by a separate paint coverage is exactly the coverage of
/// their intersection; fractional clip rectangles must remain on the legacy
/// route unless a joint paint/clip intersection is rasterized.
pub(crate) fn pixel_aligned_clip(rect: [f32; 4]) -> bool {
    const MAX_EXACT_F32_INTEGER: f32 = 16_777_216.0;
    rect.iter().all(|value| {
        value.is_finite() && value.abs() <= MAX_EXACT_F32_INTEGER && value.fract() == 0.0
    })
}

/// Fractional or unrecognized clips cannot be multiplied with separately
/// averaged paint coverage. A root fill uses the area kernel only when every
/// clip anywhere in this geometry plan is known to be pixel-aligned.
pub(crate) fn clips_allow_separate_area_coverage(
    clip_rectangles: impl IntoIterator<Item = Option<[f32; 4]>>,
) -> bool {
    clip_rectangles
        .into_iter()
        .all(|rect| rect.is_some_and(pixel_aligned_clip))
}

pub(crate) fn rect_paint_fast_path_allowed(
    is_pdf_original_solid: bool,
    is_fill: bool,
    at_root_canvas: bool,
    outside_pattern: bool,
    outside_mask: bool,
    all_plan_clips_pixel_aligned_rectangles: bool,
) -> bool {
    is_pdf_original_solid
        && is_fill
        && at_root_canvas
        && outside_pattern
        && outside_mask
        && all_plan_clips_pixel_aligned_rectangles
}

#[cfg(test)]
mod tests {
    use super::{
        axis_aligned_rect_bounds, clips_allow_separate_area_coverage, pixel_aligned_clip,
        rect_paint_fast_path_allowed, WGSL,
    };
    use resvg::tiny_skia::{PathBuilder, Transform};

    fn rect() -> resvg::tiny_skia::Path {
        let mut p = PathBuilder::new();
        p.move_to(2.25, 3.5);
        p.line_to(7.75, 3.5);
        p.line_to(7.75, 8.25);
        p.line_to(2.25, 8.25);
        p.close();
        p.finish().unwrap()
    }

    #[test]
    fn accepts_transformed_axis_rectangles_and_rejects_other_paths() {
        let source = rect();
        let transforms = [
            Transform::from_row(1.0, 0.0, 0.0, 1.0, 11.0, 5.0),
            // tiny-skia row order is [sx, ky, kx, sy, tx, ty].
            Transform::from_row(0.0, 1.0, -1.0, 0.0, 30.0, 2.0),
            Transform::from_row(-1.0, 0.0, 0.0, -1.0, 30.0, 20.0),
            Transform::from_row(0.0, -1.0, 1.0, 0.0, 2.0, 20.0),
        ];
        let expected = [
            [13.25, 8.5, 18.75, 13.25],
            [21.75, 4.25, 26.5, 9.75],
            [22.25, 11.75, 27.75, 16.5],
            [5.5, 12.25, 10.25, 17.75],
        ];
        for (transform, expected) in transforms.into_iter().zip(expected) {
            let transformed = source.clone().transform(transform).unwrap();
            assert_eq!(axis_aligned_rect_bounds(&transformed), Some(expected));
        }

        let mut triangle = PathBuilder::new();
        triangle.move_to(0.0, 0.0);
        triangle.line_to(2.0, 0.0);
        triangle.line_to(1.0, 2.0);
        triangle.close();
        assert_eq!(axis_aligned_rect_bounds(&triangle.finish().unwrap()), None);

        let mut curve = PathBuilder::new();
        curve.move_to(0.0, 0.0);
        curve.line_to(1.0, 0.0);
        curve.quad_to(2.0, 0.0, 2.0, 1.0);
        curve.line_to(0.0, 1.0);
        curve.close();
        assert_eq!(axis_aligned_rect_bounds(&curve.finish().unwrap()), None);

        let mut degenerate = PathBuilder::new();
        degenerate.move_to(1.0, 2.0);
        degenerate.line_to(3.0, 2.0);
        degenerate.line_to(3.0, 2.0);
        degenerate.line_to(1.0, 2.0);
        degenerate.close();
        assert_eq!(
            axis_aligned_rect_bounds(&degenerate.finish().unwrap()),
            None
        );

        let mut extra_segment = PathBuilder::new();
        extra_segment.move_to(0.0, 0.0);
        extra_segment.line_to(2.0, 0.0);
        extra_segment.line_to(2.0, 1.0);
        extra_segment.line_to(0.0, 1.0);
        extra_segment.close();
        extra_segment.move_to(4.0, 4.0);
        extra_segment.line_to(5.0, 4.0);
        extra_segment.close();
        assert_eq!(
            axis_aligned_rect_bounds(&extra_segment.finish().unwrap()),
            None
        );
    }

    #[test]
    fn rectangle_area_shader_parses_and_validates() {
        let module = wgpu::naga::front::wgsl::parse_str(WGSL)
            .unwrap_or_else(|problem| panic!("{}", problem.emit_to_string(WGSL)));
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("axis rectangle coverage WGSL is valid");
    }

    fn byte_grid_code(overlap: f32) -> u32 {
        ((overlap.clamp(0.0, 1.0) * 256.0).ceil() as i32 - 1).clamp(0, 255) as u32
    }

    #[test]
    fn predeclared_pdf_byte_grid_edges_and_separable_corner_masks() {
        for (fraction, expected) in [
            (0.0, 0),
            (1.0 / 8.0, 31),
            (1.0 / 4.0, 63),
            (3.0 / 8.0, 95),
            (1.0 / 2.0, 127),
            (3.0 / 4.0, 191),
            (1.0 / 7.0, 36),
            (2.0 / 7.0, 73),
            (1.0, 255),
        ] {
            assert_eq!(byte_grid_code(fraction), expected, "fraction={fraction}");
        }
        for (x, y, expected) in [
            (1.0 / 4.0, 1.0 / 4.0, 15),
            (1.0 / 2.0, 1.0 / 2.0, 63),
            (1.0 / 7.0, 2.0 / 7.0, 10),
        ] {
            let x_byte = byte_grid_code(x);
            let y_byte = byte_grid_code(y);
            assert_eq!((x_byte * y_byte) / 255, expected);
        }
    }

    fn pixel_area(rect: [f64; 4], pixel: [f64; 4]) -> f64 {
        let x = (rect[2].min(pixel[2]) - rect[0].max(pixel[0])).max(0.0);
        let y = (rect[3].min(pixel[3]) - rect[1].max(pixel[1])).max(0.0);
        x * y
    }

    #[test]
    fn fractional_clip_requires_joint_intersection_and_integer_clip_is_binary() {
        let pixel = [0.0, 0.0, 1.0, 1.0];
        let paint = [0.2, 0.2, 0.8, 0.8];
        let clip_inside = [0.4, 0.4, 0.6, 0.6];
        let intersection = [0.4, 0.4, 0.6, 0.6];
        assert!((pixel_area(intersection, pixel) - 0.04).abs() < 1e-12);
        assert!((pixel_area(paint, pixel) * pixel_area(clip_inside, pixel) - 0.0144).abs() < 1e-12);
        assert_ne!(
            pixel_area(intersection, pixel),
            pixel_area(paint, pixel) * pixel_area(clip_inside, pixel)
        );
        assert_eq!(pixel_area([0.0, 0.0, 0.3, 1.0], [0.7, 0.0, 1.0, 1.0]), 0.0);
        assert!(pixel_aligned_clip([1.0, -2.0, 8.0, 9.0]));
        assert!(!pixel_aligned_clip([0.0, 0.25, 8.0, 9.0]));
        assert!(clips_allow_separate_area_coverage(
            Vec::<Option<[f32; 4]>>::new()
        ));
        assert!(clips_allow_separate_area_coverage([Some([
            0.0, 0.0, 8.0, 9.0
        ])]));
        assert!(!clips_allow_separate_area_coverage([Some([
            0.0, 0.25, 8.0, 9.0
        ])]));
        assert!(!clips_allow_separate_area_coverage([None]));
        assert!(rect_paint_fast_path_allowed(
            true, true, true, true, true, true
        ));
        assert!(!rect_paint_fast_path_allowed(
            true, true, true, true, true, false
        ));
        assert!(!rect_paint_fast_path_allowed(
            true, true, true, true, false, true
        ));
    }
    #[test]
    fn fractional_or_unknown_clip_in_plan_forces_legacy_paint_route() {
        let fractional_clip = [Some([0.0, 0.25, 8.0, 9.0])];
        let unknown_clip = [None];
        let integral_clip = [Some([0.0, 0.0, 8.0, 9.0])];
        for clips in [fractional_clip.as_slice(), unknown_clip.as_slice()] {
            let plan_is_safe = clips_allow_separate_area_coverage(clips.iter().copied());
            assert!(!rect_paint_fast_path_allowed(
                true,
                true,
                true,
                true,
                true,
                plan_is_safe
            ));
        }
        let plan_is_safe = clips_allow_separate_area_coverage(integral_clip);
        assert!(rect_paint_fast_path_allowed(
            true,
            true,
            true,
            true,
            true,
            plan_is_safe
        ));
    }
    #[test]
    fn ordinary_svg_and_non_pdf_solids_keep_the_legacy_row_route() {
        // The analytic area candidate is a PDF-original-solid compatibility
        // path. Ordinary SVG solids and SVG gradient/pattern paints continue
        // using the established row-event coverage route.
        let ordinary_svg_pdf_rgba: Option<[f32; 4]> = None;
        let gradient_svg_pdf_rgba: Option<[f32; 4]> = None;
        let pattern_svg_pdf_rgba: Option<[f32; 4]> = None;
        assert!(!rect_paint_fast_path_allowed(
            ordinary_svg_pdf_rgba.is_some(),
            true,
            true,
            true,
            true,
            true
        ));
        assert!(!rect_paint_fast_path_allowed(
            gradient_svg_pdf_rgba.is_some(),
            true,
            true,
            true,
            true,
            true
        ));
        assert!(!rect_paint_fast_path_allowed(
            pattern_svg_pdf_rgba.is_some(),
            true,
            true,
            false,
            true,
            true
        ));
        // Even a PDF-origin fill remains legacy when represented in a pattern,
        // mask, isolated group, stroke, or unsupported clip plan.
        assert!(!rect_paint_fast_path_allowed(
            true, true, false, true, true, true
        ));
        assert!(!rect_paint_fast_path_allowed(
            true, true, true, false, true, true
        ));
        assert!(!rect_paint_fast_path_allowed(
            true, true, true, true, false, true
        ));
        assert!(!rect_paint_fast_path_allowed(
            true, false, true, true, true, true
        ));
    }
}
