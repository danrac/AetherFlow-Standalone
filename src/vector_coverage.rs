//! Rasterize vector geometry at the final composition resolution with edge coverage.
use crate::{
    document::{Layer, PathGeometryV1, PathStyleV1, Shape},
    parenting::Matrix,
};
use resvg::tiny_skia::{
    FillRule, LineCap, LineJoin, Mask, MaskType, Paint, Path, PathBuilder, Pixmap, Rect, Stroke,
    Transform,
};
use std::collections::VecDeque;

/// CPU-side geometry only. The GPU vector backend consumes these already
/// transformed line segments; this preparation never evaluates pixel
/// coverage.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PreparedContour {
    pub points: Vec<[f32; 2]>,
    pub distances: Vec<f32>,
    pub total_length: f32,
    pub closed: bool,
}

/// Per-tile edge references for the GPU EvenOdd coverage pass. Tile bins are
/// geometry bookkeeping; no per-pixel coverage is produced on the CPU.
#[derive(Clone, Debug)]
pub(crate) struct PreparedFill {
    /// x at top in FDot16, per-row FDot16 slope, first/last scan rows,
    /// maximum endpoint x in 1/256 px, then three reserved words.
    pub segments: Vec<[i32; 8]>,
    pub ranges: Vec<[u32; 2]>,
    pub indices: Vec<u32>,
    pub tile_columns: u32,
    pub winding_rule: bool,
    /// Integer high-resolution pixel origin removed from fixed-point edges.
    /// Tile references and output coordinates remain global.
    pub bin_origin: [i32; 2],
    /// Conservative half-open high-resolution pixel bounds for nonzero
    /// coverage, clipped to the output canvas. The one-pixel guard preserves
    /// the antialias fringe around the transformed path.
    pub coverage_bounds: [u32; 4],
}

#[derive(Clone, Debug)]
pub(crate) struct PreparedStroke {
    /// a.xy, b.xy, cumulative distance at a, cumulative distance at b
    pub segments: Vec<[f32; 6]>,
    pub ranges: Vec<[u32; 2]>,
    pub indices: Vec<u32>,
    pub tile_columns: u32,
    pub closed: bool,
    pub total_length: f32,
}

const COVERAGE_TILE_SIZE: u32 = 16;
const MAX_PREPARED_POINTS: usize = 65_536;
const MAX_TILE_REFERENCES: usize = 4_000_000;
const MAX_FILL_SAMPLE_TESTS: u64 = 1_000_000_000;
const MAX_STROKE_SAMPLE_TESTS: u64 = 1_000_000_000;
pub(crate) const VECTOR_COVERAGE_TILE_PIXELS: u32 = 128;
#[cfg(test)]
pub(crate) const VECTOR_COVERAGE_SCRATCH_MAX_DIM: u32 = 8192;
#[cfg(test)]
pub(crate) const VECTOR_COVERAGE_SCRATCH_MAX_BYTES: u64 = 128 * 1024 * 1024;

/// Composition-space output tile. Its high-resolution geometry raster is
/// limited to a bounded scratch texture; `x` and `y` stay globally aligned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CoverageTile {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl CoverageTile {
    pub fn high_origin(self) -> [u32; 2] {
        [self.x * 4, self.y * 4]
    }

    pub fn high_size(self) -> [u32; 2] {
        [self.width * 4, self.height * 4]
    }
}

pub(crate) fn coverage_tile_intersects_bounds(tile: CoverageTile, bounds: [u32; 4]) -> bool {
    let [x, y] = tile.high_origin();
    let [width, height] = tile.high_size();
    bounds[0] < bounds[2]
        && bounds[1] < bounds[3]
        && x < bounds[2]
        && y < bounds[3]
        && x.saturating_add(width) > bounds[0]
        && y.saturating_add(height) > bounds[1]
}

pub(crate) fn coverage_tiles(width: u32, height: u32) -> Option<Vec<CoverageTile>> {
    if width == 0 || height == 0 {
        return None;
    }
    let columns = width.div_ceil(VECTOR_COVERAGE_TILE_PIXELS);
    let rows = height.div_ceil(VECTOR_COVERAGE_TILE_PIXELS);
    let count = (columns as usize).checked_mul(rows as usize)?;
    if count > MAX_TILE_REFERENCES {
        return None;
    }
    let mut tiles = Vec::with_capacity(count);
    for row in 0..rows {
        for column in 0..columns {
            let x = column * VECTOR_COVERAGE_TILE_PIXELS;
            let y = row * VECTOR_COVERAGE_TILE_PIXELS;
            tiles.push(CoverageTile {
                x,
                y,
                width: VECTOR_COVERAGE_TILE_PIXELS.min(width - x),
                height: VECTOR_COVERAGE_TILE_PIXELS.min(height - y),
            });
        }
    }
    Some(tiles)
}

/// Validate the temporary high-resolution allocation for a tile plus halo.
/// Large feather windows are handled by prefix-sum passes and use zero halo;
/// morphology stages pass their individual offset here.
#[cfg(test)]
pub(crate) fn vector_scratch_fits(tile: CoverageTile, halo: u32) -> bool {
    let [width, height] = tile.high_size();
    let Some(width) = width.checked_add(halo.saturating_mul(2)) else {
        return false;
    };
    let Some(height) = height.checked_add(halo.saturating_mul(2)) else {
        return false;
    };
    if width > VECTOR_COVERAGE_SCRATCH_MAX_DIM || height > VECTOR_COVERAGE_SCRATCH_MAX_DIM {
        return false;
    }
    (width as u64)
        .checked_mul(height as u64)
        .and_then(|pixels| pixels.checked_mul(16))
        .is_some_and(|bytes| bytes <= VECTOR_COVERAGE_SCRATCH_MAX_BYTES)
}

pub(crate) fn morphology_offsets(radius: u32) -> Option<Vec<u32>> {
    let mut offsets = Vec::new();
    let mut covered = 0u32;
    while covered < radius {
        let offset = covered
            .checked_mul(2)?
            .checked_add(1)?
            .min(radius - covered);
        if offset == 0 {
            return None;
        }
        offsets.push(offset);
        covered = covered.checked_add(offset)?;
        if offsets.len() > 32 {
            return None;
        }
    }
    Some(offsets)
}

/// Flatten the actual TinySkia path geometry for GPU coverage. This is
/// geometry preparation only; pixel coverage stays on the GPU.
#[cfg(test)]
pub(crate) fn prepare_tiny_path_fill(
    path: &Path,
    transform: [f64; 6],
    width: u32,
    height: u32,
) -> Option<PreparedFill> {
    prepare_tiny_path_fill_with_rule(path, transform, width, height, false)
}

#[cfg(test)]
pub(crate) fn prepare_tiny_path_fill_with_rule(
    path: &Path,
    transform: [f64; 6],
    width: u32,
    height: u32,
    winding_rule: bool,
) -> Option<PreparedFill> {
    prepare_tiny_path_fill_with_origin(path, transform, width, height, winding_rule, [0, 0])
}

/// As above, but translate the transformed path into a compact integer
/// coordinate frame before TinySkia's fixed-point subdivision. The returned
/// edge coordinates are relative; tile bins and dispatch coordinates stay
/// in the original canvas frame.
pub(crate) fn prepare_tiny_path_fill_centered(
    path: &Path,
    transform: [f64; 6],
    width: u32,
    height: u32,
    winding_rule: bool,
) -> Option<PreparedFill> {
    let tiny_transform = Transform::from_row(
        transform[0] as f32,
        transform[1] as f32,
        transform[2] as f32,
        transform[3] as f32,
        transform[4] as f32,
        transform[5] as f32,
    );
    if transform.iter().any(|value| !value.is_finite()) || width == 0 || height == 0 {
        return None;
    }
    let transformed = path.clone().transform(tiny_transform)?;
    let mut min = [f32::INFINITY; 2];
    let mut max = [f32::NEG_INFINITY; 2];
    use resvg::tiny_skia::PathSegment::*;
    for segment in transformed.segments() {
        let points: Vec<_> = match segment {
            MoveTo(p) | LineTo(p) => vec![p],
            QuadTo(a, p) => vec![a, p],
            CubicTo(a, b, p) => vec![a, b, p],
            Close => Vec::new(),
        };
        for p in points {
            if !p.x.is_finite() || !p.y.is_finite() {
                return None;
            }
            min[0] = min[0].min(p.x);
            min[1] = min[1].min(p.y);
            max[0] = max[0].max(p.x);
            max[1] = max[1].max(p.y);
        }
    }
    if min.iter().any(|value| !value.is_finite()) {
        return None;
    }
    // TinySkia's AA path builder uses its unclipped EdgeBuilder only when
    // the conservative integer path bounds fit entirely in the screen clip.
    // TinySkia rounds the float path bounds outward to an integer rectangle
    // before this containment test. Any part of that rectangle outside the
    // screen clip takes EdgeClipper, which also splits X extrema before
    // constructing cubic edges.
    let path_bounds = transformed.bounds();
    let conservative = [
        path_bounds.left().floor(),
        path_bounds.top().floor(),
        path_bounds.right().ceil(),
        path_bounds.bottom().ceil(),
    ];
    let clipped = conservative[0] < 0.0
        || conservative[1] < 0.0
        || conservative[2] > width as f32
        || conservative[3] > height as f32;
    let origin = [
        ((f64::from(min[0]) + f64::from(max[0])) * 0.5).floor(),
        ((f64::from(min[1]) + f64::from(max[1])) * 0.5).floor(),
    ];
    let origin = [
        i32::try_from(origin[0] as i64).ok()?,
        i32::try_from(origin[1] as i64).ok()?,
    ];
    prepare_transformed_tiny_path(&transformed, width, height, winding_rule, clipped, origin)
}

#[cfg(test)]
fn prepare_tiny_path_fill_with_origin(
    path: &Path,
    transform: [f64; 6],
    width: u32,
    height: u32,
    winding_rule: bool,
    origin: [i32; 2],
) -> Option<PreparedFill> {
    if transform.iter().any(|value| !value.is_finite()) || width == 0 || height == 0 {
        return None;
    }
    let tiny_transform = Transform::from_row(
        transform[0] as f32,
        transform[1] as f32,
        transform[2] as f32,
        transform[3] as f32,
        transform[4] as f32,
        transform[5] as f32,
    );
    let transformed = path.clone().transform(tiny_transform)?;
    let bounds = transformed.bounds();
    let clipped = bounds.left().floor() < 0.0
        || bounds.top().floor() < 0.0
        || bounds.right().ceil() > width as f32
        || bounds.bottom().ceil() > height as f32;
    prepare_transformed_tiny_path(&transformed, width, height, winding_rule, clipped, origin)
}

fn prepare_transformed_tiny_path(
    transformed: &Path,
    width: u32,
    height: u32,
    winding_rule: bool,
    split_x_extrema: bool,
    origin: [i32; 2],
) -> Option<PreparedFill> {
    use resvg::tiny_skia::PathSegment::*;
    let point = |p: resvg::tiny_skia::Point| [f64::from(p.x), f64::from(p.y)];
    let origin_fixed = [origin[0].checked_mul(256)?, origin[1].checked_mul(256)?];
    let mut segments = Vec::<[f32; 4]>::new();
    let mut start = None::<[f64; 2]>;
    let mut last = [0.0; 2];
    let mut push = |a: [f64; 2], b: [f64; 2]| -> Option<()> {
        if [a[0], a[1], b[0], b[1]]
            .iter()
            .any(|value| !value.is_finite() || value.abs() > f32::MAX as f64)
        {
            return None;
        }
        if segments.len() >= MAX_PREPARED_POINTS {
            return None;
        }
        segments.push([a[0] as f32, a[1] as f32, b[0] as f32, b[1] as f32]);
        Some(())
    };
    for segment in transformed.segments() {
        match segment {
            MoveTo(p) => {
                if let Some(first) = start.take() {
                    if split_x_extrema {
                        tiny_skia_clipped_line(
                            last,
                            first,
                            width as f32,
                            height as f32,
                            &mut |a, b| push(a, b),
                        )?;
                    } else {
                        push(last, first)?;
                    }
                }
                last = point(p);
                start = Some(last);
            }
            LineTo(p) => {
                let next = point(p);
                if split_x_extrema {
                    tiny_skia_clipped_line(
                        last,
                        next,
                        width as f32,
                        height as f32,
                        &mut |a, b| push(a, b),
                    )?;
                } else {
                    push(last, next)?;
                }
                last = next;
            }
            QuadTo(control, p) => {
                let end = point(p);
                let c = point(control);
                tiny_skia_quadratic_lines(
                    [last, c, end],
                    origin_fixed,
                    split_x_extrema,
                    [0.0, 0.0, width as f32, height as f32],
                    &mut |a, b| {
                        push(
                            globalize_fixed_point(a, origin),
                            globalize_fixed_point(b, origin),
                        )
                    },
                )?;
                last = end;
            }
            CubicTo(a, b, p) => {
                let end = point(p);
                let emit_edge = &mut |a, b| {
                    push(
                        globalize_fixed_point(a, origin),
                        globalize_fixed_point(b, origin),
                    )
                };
                tiny_skia_cubic_lines(
                    [last, point(a), point(b), end],
                    origin_fixed,
                    split_x_extrema.then_some([width as f32, height as f32]),
                    emit_edge,
                )?;
                last = end;
            }
            Close => {
                if let Some(first) = start.take() {
                    if split_x_extrema {
                        tiny_skia_clipped_line(
                            last,
                            first,
                            width as f32,
                            height as f32,
                            &mut |a, b| push(a, b),
                        )?;
                    } else {
                        push(last, first)?;
                    }
                    last = first;
                }
            }
        }
    }
    if let Some(first) = start.take() {
        if split_x_extrema {
            tiny_skia_clipped_line(last, first, width as f32, height as f32, &mut |a, b| {
                push(a, b)
            })?;
        } else {
            push(last, first)?;
        }
    }
    let path_bounds = transformed.bounds();
    let coverage_bounds = [
        (f64::from(path_bounds.left()).floor() - 1.0).clamp(0.0, f64::from(width)) as u32,
        (f64::from(path_bounds.top()).floor() - 1.0).clamp(0.0, f64::from(height)) as u32,
        (f64::from(path_bounds.right()).ceil() + 1.0).clamp(0.0, f64::from(width)) as u32,
        (f64::from(path_bounds.bottom()).ceil() + 1.0).clamp(0.0, f64::from(height)) as u32,
    ];
    prepare_fill_segments(
        &segments,
        width,
        height,
        winding_rule,
        origin,
        coverage_bounds,
    )
}

/// Match TinySkia's scan-conversion line clipper. Clipping straight edges is
/// significant even when their off-canvas winding would seem sufficient:
/// the clipper inserts vertical boundary segments and clips in Y before X.
fn tiny_skia_clipped_line(
    src: [f64; 2],
    dst: [f64; 2],
    clip_width: f32,
    clip_height: f32,
    emit: &mut impl FnMut([f64; 2], [f64; 2]) -> Option<()>,
) -> Option<()> {
    let source = [
        [src[0] as f32, src[1] as f32],
        [dst[0] as f32, dst[1] as f32],
    ];
    let (mut index0, mut index1) = if source[0][1] < source[1][1] {
        (0, 1)
    } else {
        (1, 0)
    };
    if source[index1][1] <= 0.0 || source[index0][1] >= clip_height {
        return Some(());
    }

    let mut clipped = source;
    if source[index0][1] < 0.0 {
        clipped[index0] = [line_x_at_y(source, 0.0), 0.0];
    }
    if clipped[index1][1] > clip_height {
        clipped[index1] = [line_x_at_y(source, clip_height), clip_height];
    }

    let mut reverse = if source[0][0] < source[1][0] {
        index0 = 0;
        index1 = 1;
        false
    } else {
        index0 = 1;
        index1 = 0;
        true
    };
    let mut points = Vec::<[f32; 2]>::with_capacity(4);
    if clipped[index1][0] <= 0.0 {
        points.extend([[0.0, clipped[0][1]], [0.0, clipped[1][1]]]);
        reverse = false;
    } else if clipped[index0][0] >= clip_width {
        points.extend([[clip_width, clipped[0][1]], [clip_width, clipped[1][1]]]);
        reverse = false;
    } else {
        if clipped[index0][0] < 0.0 {
            points.push([0.0, clipped[index0][1]]);
            points.push([0.0, line_y_at_x(clipped, 0.0)]);
        } else {
            points.push(clipped[index0]);
        }
        if clipped[index1][0] > clip_width {
            points.push([clip_width, line_y_at_x(clipped, clip_width)]);
            points.push([clip_width, clipped[index1][1]]);
        } else {
            points.push(clipped[index1]);
        }
    }
    if reverse {
        points.reverse();
    }
    for pair in points.windows(2) {
        emit(
            [f64::from(pair[0][0]), f64::from(pair[0][1])],
            [f64::from(pair[1][0]), f64::from(pair[1][1])],
        )?;
    }
    Some(())
}

fn line_x_at_y(line: [[f32; 2]; 2], y: f32) -> f32 {
    let dy = line[1][1] - line[0][1];
    if dy.abs() < f32::EPSILON {
        (line[0][0] + line[1][0]) * 0.5
    } else {
        let x0 = f64::from(line[0][0]);
        let y0 = f64::from(line[0][1]);
        let x1 = f64::from(line[1][0]);
        let y1 = f64::from(line[1][1]);
        (x0 + (f64::from(y) - y0) * (x1 - x0) / (y1 - y0)).clamp(x0.min(x1), x0.max(x1)) as f32
    }
}

fn line_y_at_x(line: [[f32; 2]; 2], x: f32) -> f32 {
    let dx = line[1][0] - line[0][0];
    if dx.abs() < f32::EPSILON {
        (line[0][1] + line[1][1]) * 0.5
    } else {
        let x0 = f64::from(line[0][0]);
        let y0 = f64::from(line[0][1]);
        let x1 = f64::from(line[1][0]);
        let y1 = f64::from(line[1][1]);
        (y0 + (f64::from(x) - x0) * (y1 - y0) / (x1 - x0)).clamp(y0.min(y1), y0.max(y1)) as f32
    }
}

/// Expand a cubic to the same bounded FDot6 line sequence used by TinySkia's
/// `CubicEdge` (AA shift=2). This is geometry preparation only: the GPU still
/// performs all scanline crossings, span accumulation, and output coverage.
fn tiny_skia_cubic_lines(
    points: [[f64; 2]; 4],
    origin_fixed: [i32; 2],
    clip_size: Option<[f32; 2]>,
    emit: &mut impl FnMut([f64; 2], [f64; 2]) -> Option<()>,
) -> Option<()> {
    let points = points.map(|point| [point[0] as f32, point[1] as f32]);
    // TinySkia's unclipped EdgeBuilder splits only in Y. Its clipped
    // EdgeClipper path additionally splits X and clips each monotone cubic
    // against the canvas, inserting the boundary closure edges that preserve
    // winding for geometry extending beyond the viewport.
    for y_piece in chop_cubic_axis(points, 1) {
        if let Some([clip_width, clip_height]) = clip_size {
            for xy_piece in chop_cubic_axis(y_piece, 0) {
                clipped_monotonic_cubic_lines(
                    xy_piece,
                    clip_width,
                    clip_height,
                    origin_fixed,
                    emit,
                )?;
            }
        } else {
            tiny_skia_monotonic_cubic_lines(
                y_piece.map(|point| [point[0] as f64, point[1] as f64]),
                origin_fixed,
                emit,
            )?;
        }
    }
    Some(())
}

#[cfg(test)]
pub(crate) fn tiny_path_flattened_coverage_reference(
    path: &Path,
    width: u32,
    height: u32,
) -> Option<Path> {
    use resvg::tiny_skia::PathSegment::*;

    if width == 0 || height == 0 {
        return None;
    }
    let mut min = [f32::INFINITY; 2];
    let mut max = [f32::NEG_INFINITY; 2];
    for segment in path.segments() {
        let points: Vec<_> = match segment {
            MoveTo(p) | LineTo(p) => vec![p],
            QuadTo(a, p) => vec![a, p],
            CubicTo(a, b, p) => vec![a, b, p],
            Close => Vec::new(),
        };
        for point in points {
            min[0] = min[0].min(point.x);
            min[1] = min[1].min(point.y);
            max[0] = max[0].max(point.x);
            max[1] = max[1].max(point.y);
        }
    }
    if min.iter().any(|value| !value.is_finite()) {
        return None;
    }
    let origin = [
        ((f64::from(min[0]) + f64::from(max[0])) * 0.5).floor() as i32,
        ((f64::from(min[1]) + f64::from(max[1])) * 0.5).floor() as i32,
    ];
    let origin_fixed = [origin[0].checked_mul(256)?, origin[1].checked_mul(256)?];
    let bounds = path.bounds();
    let conservative = [
        bounds.left().floor(),
        bounds.top().floor(),
        bounds.right().ceil(),
        bounds.bottom().ceil(),
    ];
    let clipped = conservative[0] < 0.0
        || conservative[1] < 0.0
        || conservative[2] > width as f32
        || conservative[3] > height as f32;
    let mut builder = PathBuilder::new();
    let mut output_current = None::<[f64; 2]>;
    let mut source_current = None::<[f64; 2]>;
    let mut source_start = None::<[f64; 2]>;
    let mut contour_open = false;
    macro_rules! emit {
        ($a:expr, $b:expr) => {{
            let a = $a;
            let b = $b;
            if output_current.is_none() {
                builder.move_to(a[0] as f32, a[1] as f32);
                contour_open = true;
            } else if output_current != Some(a) {
                builder.line_to(a[0] as f32, a[1] as f32);
            }
            builder.line_to(b[0] as f32, b[1] as f32);
            output_current = Some(b);
            Some(())
        }};
    }
    for segment in path.segments() {
        match segment {
            MoveTo(point) => {
                if contour_open {
                    builder.close();
                }
                output_current = None;
                let point = [f64::from(point.x), f64::from(point.y)];
                source_current = Some(point);
                source_start = Some(point);
                contour_open = false;
            }
            LineTo(point) => {
                let a = source_current?;
                let b = [f64::from(point.x), f64::from(point.y)];
                if clipped {
                    tiny_skia_clipped_line(a, b, width as f32, height as f32, &mut |a, b| {
                        emit!(a, b)
                    })?;
                } else {
                    emit!(a, b)?;
                }
                source_current = Some(b);
            }
            QuadTo(control, end) => {
                let start = source_current?;
                let endpoint = [f64::from(end.x), f64::from(end.y)];
                tiny_skia_quadratic_lines(
                    [
                        start,
                        [f64::from(control.x), f64::from(control.y)],
                        endpoint,
                    ],
                    origin_fixed,
                    clipped,
                    [0.0, 0.0, width as f32, height as f32],
                    &mut |a, b| {
                        emit!(
                            globalize_fixed_point(a, origin),
                            globalize_fixed_point(b, origin)
                        )
                    },
                )?;
                source_current = Some(endpoint);
            }
            CubicTo(control1, control2, end) => {
                let start = source_current?;
                let endpoint = [f64::from(end.x), f64::from(end.y)];
                tiny_skia_cubic_lines(
                    [
                        start,
                        [f64::from(control1.x), f64::from(control1.y)],
                        [f64::from(control2.x), f64::from(control2.y)],
                        endpoint,
                    ],
                    origin_fixed,
                    clipped.then_some([width as f32, height as f32]),
                    &mut |a, b| {
                        emit!(
                            globalize_fixed_point(a, origin),
                            globalize_fixed_point(b, origin)
                        )
                    },
                )?;
                source_current = Some(endpoint);
            }
            Close => {
                if let (Some(a), Some(b)) = (source_current, source_start) {
                    if clipped {
                        tiny_skia_clipped_line(a, b, width as f32, height as f32, &mut |a, b| {
                            emit!(a, b)
                        })?;
                    } else {
                        if output_current.is_none() {
                            builder.move_to(a[0] as f32, a[1] as f32);
                            contour_open = true;
                        } else if output_current != Some(a) {
                            builder.line_to(a[0] as f32, a[1] as f32);
                        }
                        builder.line_to(b[0] as f32, b[1] as f32);
                    }
                }
                if contour_open {
                    builder.close();
                }
                output_current = None;
                source_current = source_start;
                source_start = None;
                contour_open = false;
            }
        }
    }
    if contour_open {
        builder.close();
    }
    builder.finish()
}

fn clipped_monotonic_cubic_lines(
    mut points: [[f32; 2]; 4],
    clip_width: f32,
    clip_height: f32,
    origin_fixed: [i32; 2],
    emit: &mut impl FnMut([f64; 2], [f64; 2]) -> Option<()>,
) -> Option<()> {
    let mut reverse = false;
    if points[0][1] > points[3][1] {
        points.reverse();
        reverse = true;
    }
    if points[3][1] <= 0.0 || points[0][1] >= clip_height {
        return Some(());
    }

    if points[0][1] < 0.0 {
        let chopped = chop_monotonic_cubic_at(&points, 0.0, 1)?;
        points[0] = chopped[3];
        points[1] = chopped[4];
        points[2] = chopped[5];
        points[0][1] = 0.0;
        points[1][1] = points[1][1].max(0.0);
    }
    if points[3][1] > clip_height {
        let chopped = chop_monotonic_cubic_at(&points, clip_height, 1)?;
        points[1] = chopped[1];
        points[2] = chopped[2];
        points[3] = chopped[3];
        points[3][1] = clip_height;
        points[2][1] = points[2][1].min(clip_height);
    }

    if points[0][0] > points[3][0] {
        points.reverse();
        reverse = !reverse;
    }
    if points[3][0] <= 0.0 {
        return emit_clipped_vertical(0.0, points[0][1], points[3][1], reverse, origin_fixed, emit);
    }
    if points[0][0] >= clip_width {
        return emit_clipped_vertical(
            clip_width,
            points[0][1],
            points[3][1],
            reverse,
            origin_fixed,
            emit,
        );
    }

    if points[0][0] < 0.0 {
        let chopped = chop_monotonic_cubic_at(&points, 0.0, 0)?;
        if std::env::var_os("AFS_VECTOR_TRACE_PREPARED_EDGES").is_some() {
            eprintln!("GPU_CLIP_LEFT input={points:?} chopped={chopped:?} origin={origin_fixed:?}");
        }
        emit_clipped_vertical(
            0.0,
            chopped[0][1],
            chopped[3][1],
            reverse,
            origin_fixed,
            emit,
        )?;
        points[0] = [0.0, chopped[3][1]];
        points[1] = [chopped[4][0].max(0.0), chopped[4][1]];
        points[2] = chopped[5];
    }

    if points[3][0] > clip_width {
        let chopped = chop_monotonic_cubic_at(&points, clip_width, 0)?;
        if std::env::var_os("AFS_VECTOR_TRACE_PREPARED_EDGES").is_some() {
            eprintln!(
                "GPU_CLIP_RIGHT input={points:?} chopped={chopped:?} origin={origin_fixed:?}"
            );
        }
        let mut cubic = [chopped[0], chopped[1], chopped[2], chopped[3]];
        cubic[3][0] = clip_width;
        cubic[2][0] = cubic[2][0].min(clip_width);
        emit_clipped_cubic(cubic, reverse, origin_fixed, emit)?;
        emit_clipped_vertical(
            clip_width,
            chopped[3][1],
            chopped[6][1],
            reverse,
            origin_fixed,
            emit,
        )
    } else {
        emit_clipped_cubic(points, reverse, origin_fixed, emit)
    }
}

fn chop_monotonic_cubic_at(
    points: &[[f32; 2]; 4],
    value: f32,
    axis: usize,
) -> Option<[[f32; 2]; 7]> {
    let source = points.map(|point| point[axis]);
    let low = source[0];
    let high = source[3];
    if !value.is_finite() || value < low.min(high) || value > low.max(high) || low == high {
        return None;
    }

    if let Some(t) = monotonic_cubic_intersection_t(points, f64::from(value), axis) {
        return Some(chop_cubic_at_f64(points, t));
    }
    chop_monotonic_cubic_fallback(points, value, axis)
}

fn monotonic_cubic_intersection_t(points: &[[f32; 2]; 4], value: f64, axis: usize) -> Option<f64> {
    // Match TinySkia's path64 Cubic64 + line_cubic_intersections operation
    // order. The direct cubic formula supplies the primary root; the scan
    // converter's bounded closest-parameter walk remains the fallback.
    let [p0, p1, p2, p3] = points.map(|point| f64::from(point[axis]));
    let mut a = p3;
    let mut b = p2 * 3.0;
    let mut c = p1 * 3.0;
    let d = p0;
    a -= d - c + b;
    b += 3.0 * d - 2.0 * c;
    c -= 3.0 * d;
    let d = d - value;
    let mut roots = [0.0_f64; 3];
    let count = pinned_cubic_roots_valid_t(a, b, c, d, &mut roots);
    let mut root = roots[..count]
        .iter()
        .copied()
        .find(|root| root.is_finite() && *root > 0.0 && *root < 1.0)?;
    if (pinned_cubic_point_at(points, root)[axis] - value).abs() >= f64::EPSILON {
        root = pinned_cubic_binary_search(points, value, axis)?;
    }
    Some(root)
}

fn pinned_cubic_point_at(points: &[[f32; 2]; 4], t: f64) -> [f64; 2] {
    if t == 0.0 {
        return points[0].map(f64::from);
    }
    if t == 1.0 {
        return points[3].map(f64::from);
    }
    let one_t = 1.0 - t;
    let one_t2 = one_t * one_t;
    let a = one_t2 * one_t;
    let b = 3.0 * one_t2 * t;
    let t2 = t * t;
    let c = 3.0 * one_t * t2;
    let d = t2 * t;
    [0, 1].map(|index| {
        a * f64::from(points[0][index])
            + b * f64::from(points[1][index])
            + c * f64::from(points[2][index])
            + d * f64::from(points[3][index])
    })
}

fn pinned_cubic_binary_search(points: &[[f32; 2]; 4], intercept: f64, axis: usize) -> Option<f64> {
    let min = 0.0_f64;
    let max = 1.0_f64;
    let mut t = (min + max) / 2.0;
    let mut step = (t - min) / 2.0;
    let mut cubic_at_t = pinned_cubic_point_at(points, t);
    let mut calc_pos = cubic_at_t[axis];
    let mut calc_dist = calc_pos - intercept;
    loop {
        let prior_t = min.max(t - step);
        let less_pt = pinned_cubic_point_at(points, prior_t);
        if (less_pt[0] - cubic_at_t[0]).abs() < f64::from(f32::EPSILON / 2.0)
            && (less_pt[1] - cubic_at_t[1]).abs() < f64::from(f32::EPSILON / 2.0)
        {
            return None;
        }
        let less_dist = less_pt[axis] - intercept;
        let last_step = step;
        step /= 2.0;
        let ok = if calc_dist > 0.0 {
            calc_dist > less_dist
        } else {
            calc_dist < less_dist
        };
        if ok {
            t = prior_t;
        } else {
            let next_t = t + last_step;
            if next_t > max {
                return None;
            }
            let more_pt = pinned_cubic_point_at(points, next_t);
            if (more_pt[0] - cubic_at_t[0]).abs() < f64::from(f32::EPSILON / 2.0)
                && (more_pt[1] - cubic_at_t[1]).abs() < f64::from(f32::EPSILON / 2.0)
            {
                return None;
            }
            let more_dist = more_pt[axis] - intercept;
            let ok = if calc_dist > 0.0 {
                calc_dist <= more_dist
            } else {
                calc_dist >= more_dist
            };
            if ok {
                continue;
            }
            t = next_t;
        }
        cubic_at_t = pinned_cubic_point_at(points, t);
        calc_pos = cubic_at_t[axis];
        calc_dist = calc_pos - intercept;
        if (calc_pos - intercept).abs() < f64::EPSILON {
            return Some(t);
        }
    }
}

// The following small scalar routines mirror tiny-skia-path 0.12's
// path64::cubic64/quad64 root helpers (BSD-2-Clause; Yevhenii Reizner and
// Google). Pixel coverage remains in the GPU row kernel.
fn pinned_cubic_roots_valid_t(a: f64, b: f64, c: f64, d: f64, roots: &mut [f64; 3]) -> usize {
    let mut candidates = [0.0_f64; 3];
    let real_count = pinned_cubic_roots_real(a, b, c, d, &mut candidates);
    let mut found = 0;
    for candidate in candidates.iter().take(real_count).copied() {
        if candidate > -f64::EPSILON && candidate < 1.0 + f64::EPSILON {
            let candidate = candidate.clamp(0.0, 1.0);
            if !roots[..found]
                .iter()
                .any(|root| (*root - candidate).abs() < f64::EPSILON)
            {
                roots[found] = candidate;
                found += 1;
            }
        }
    }
    'outer: for candidate in candidates.iter().take(real_count).copied() {
        if candidate > 1.0 && candidate <= 1.00005 {
            for root in roots.iter().take(found) {
                if pinned_almost_dequal_ulps(*root, 1.0) {
                    continue 'outer;
                }
            }
            roots[found] = 1.0;
            found += 1;
        } else if (-0.00005..0.0).contains(&candidate) {
            for root in roots.iter().take(found) {
                if pinned_almost_dequal_ulps(*root, 0.0) {
                    continue 'outer;
                }
            }
            roots[found] = 0.0;
            found += 1;
        }
    }
    found
}

fn pinned_almost_dequal_ulps(a: f64, b: f64) -> bool {
    fn ordered(value: f64) -> i32 {
        let mut bits = (value as f32).to_bits() as i32;
        if bits < 0 {
            bits &= 0x7fff_ffff;
            bits = -bits;
        }
        bits
    }
    let a = ordered(a);
    let b = ordered(b);
    a < b + 16 && b < a + 16
}

fn pinned_cubic_roots_real(a: f64, b: f64, c: f64, d: f64, roots: &mut [f64; 3]) -> usize {
    if a.abs() < f64::EPSILON
        && (a == 0.0 || a.abs() < (b * f64::from(f32::EPSILON)).abs())
        && (a == 0.0 || a.abs() < (c * f64::from(f32::EPSILON)).abs())
        && (a == 0.0 || a.abs() < (d * f64::from(f32::EPSILON)).abs())
    {
        return pinned_quadratic_roots_real(b, c, d, roots);
    }
    if d == 0.0
        || (d.abs() < (a * f64::from(f32::EPSILON)).abs()
            && d.abs() < (b * f64::from(f32::EPSILON)).abs()
            && d.abs() < (c * f64::from(f32::EPSILON)).abs())
    {
        let mut count = pinned_quadratic_roots_real(a, b, c, roots);
        if !roots[..count].iter().any(|root| root.abs() < f64::EPSILON) {
            roots[count] = 0.0;
            count += 1;
        }
        return count;
    }
    if (a + b + c + d).abs() < f64::EPSILON {
        let mut count = pinned_quadratic_roots_real(a, a + b, -d, roots);
        if !roots[..count]
            .iter()
            .any(|root| pinned_almost_dequal_ulps(*root, 1.0))
        {
            roots[count] = 1.0;
            count += 1;
        }
        return count;
    }

    const PI: f64 = std::f64::consts::PI;
    let inv_a = 1.0 / a;
    let aa = b * inv_a;
    let bb = c * inv_a;
    let cc = d * inv_a;
    let a2 = aa * aa;
    let q = (a2 - bb * 3.0) / 9.0;
    let r = (2.0 * a2 * aa - 9.0 * aa * bb + 27.0 * cc) / 54.0;
    let r2 = r * r;
    let q3 = q * q * q;
    let delta = r2 - q3;
    let offset = aa / 3.0;
    if delta < 0.0 {
        let theta = (r / q3.sqrt()).clamp(-1.0, 1.0).acos();
        let scale = -2.0 * q.sqrt();
        roots[0] = scale * (theta / 3.0).cos() - offset;
        roots[1] = scale * ((theta + 2.0 * PI) / 3.0).cos() - offset;
        roots[2] = scale * ((theta - 2.0 * PI) / 3.0).cos() - offset;
        let mut count = 1;
        if !pinned_almost_dequal_ulps(roots[0], roots[1]) {
            roots[count] = roots[1];
            count += 1;
        }
        if !pinned_almost_dequal_ulps(roots[0], roots[2])
            && (count == 1 || !pinned_almost_dequal_ulps(roots[1], roots[2]))
        {
            roots[count] = roots[2];
            count += 1;
        }
        count
    } else {
        let sqrt_delta = delta.sqrt();
        let mut x = pinned_cbrt(r.abs() + sqrt_delta);
        if r > 0.0 {
            x = -x;
        }
        if x != 0.0 {
            x += q / x;
        }
        roots[0] = x - offset;
        if pinned_almost_dequal_ulps(roots[0], q3) {
            let alternate = -x / 2.0 - offset;
            if !pinned_almost_dequal_ulps(roots[0], alternate) {
                roots[1] = alternate;
                2
            } else {
                1
            }
        } else {
            1
        }
    }
}

fn pinned_quadratic_roots_real(a: f64, b: f64, c: f64, roots: &mut [f64; 3]) -> usize {
    if a == 0.0 {
        return pinned_quadratic_handle_zero(b, c, roots);
    }
    let p = b / (2.0 * a);
    let q = c / a;
    if a.abs() < f64::EPSILON
        && (p.abs() > 1.0 / f64::from(f32::EPSILON) || q.abs() > 1.0 / f64::from(f32::EPSILON))
    {
        return pinned_quadratic_handle_zero(b, c, roots);
    }
    let p2 = p * p;
    if p2 < q && !pinned_almost_dequal_ulps(p2, q) {
        return 0;
    }
    let sqrt_d = if p2 > q { (p2 - q).sqrt() } else { 0.0 };
    roots[0] = sqrt_d - p;
    roots[1] = -sqrt_d - p;
    1 + usize::from(!pinned_almost_dequal_ulps(roots[0], roots[1]))
}

fn pinned_quadratic_handle_zero(b: f64, c: f64, roots: &mut [f64; 3]) -> usize {
    if b.abs() < f64::EPSILON {
        roots[0] = 0.0;
        usize::from(c == 0.0)
    } else {
        roots[0] = -c / b;
        1
    }
}

fn pinned_cbrt(value: f64) -> f64 {
    if value.abs() < (f32::EPSILON * f32::EPSILON * f32::EPSILON) as f64 {
        return 0.0;
    }
    let mut estimate = f64::from_bits(((value.abs().to_bits() >> 32) / 3 + 715_094_163) << 32);
    for _ in 0..3 {
        let cube = estimate * estimate * estimate;
        estimate = estimate * (cube + value.abs() + value.abs()) / (cube + cube + value.abs());
    }
    if value < 0.0 {
        -estimate
    } else {
        estimate
    }
}

fn chop_cubic_at_f32(points: &[[f32; 2]; 4], t: f32) -> [[f32; 2]; 7] {
    let lerp = |a: [f32; 2], b: [f32; 2]| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
    let p01 = lerp(points[0], points[1]);
    let p12 = lerp(points[1], points[2]);
    let p23 = lerp(points[2], points[3]);
    let p012 = lerp(p01, p12);
    let p123 = lerp(p12, p23);
    let p0123 = lerp(p012, p123);
    [points[0], p01, p012, p0123, p123, p23, points[3]]
}

fn chop_cubic_at_f64(points: &[[f32; 2]; 4], t: f64) -> [[f32; 2]; 7] {
    if t == 0.5 {
        let coordinate = |axis: usize| {
            let p0 = f64::from(points[0][axis]);
            let p1 = f64::from(points[1][axis]);
            let p2 = f64::from(points[2][axis]);
            let p3 = f64::from(points[3][axis]);
            [
                p0,
                (p0 + p1) / 2.0,
                (p0 + 2.0 * p1 + p2) / 4.0,
                (p0 + 3.0 * (p1 + p2) + p3) / 8.0,
                (p1 + 2.0 * p2 + p3) / 4.0,
                (p2 + p3) / 2.0,
                p3,
            ]
        };
        let x = coordinate(0);
        let y = coordinate(1);
        return std::array::from_fn(|index| [x[index] as f32, y[index] as f32]);
    }
    let lerp = |a: [f32; 2], b: [f32; 2]| {
        [
            f64::from(a[0]) + (f64::from(b[0]) - f64::from(a[0])) * t,
            f64::from(a[1]) + (f64::from(b[1]) - f64::from(a[1])) * t,
        ]
    };
    let p01 = lerp(points[0], points[1]);
    let p12 = lerp(points[1], points[2]);
    let p23 = lerp(points[2], points[3]);
    let p012 = [
        p01[0] + (p12[0] - p01[0]) * t,
        p01[1] + (p12[1] - p01[1]) * t,
    ];
    let p123 = [
        p12[0] + (p23[0] - p12[0]) * t,
        p12[1] + (p23[1] - p12[1]) * t,
    ];
    let p0123 = [
        p012[0] + (p123[0] - p012[0]) * t,
        p012[1] + (p123[1] - p012[1]) * t,
    ];
    [
        points[0],
        [p01[0] as f32, p01[1] as f32],
        [p012[0] as f32, p012[1] as f32],
        [p0123[0] as f32, p0123[1] as f32],
        [p123[0] as f32, p123[1] as f32],
        [p23[0] as f32, p23[1] as f32],
        points[3],
    ]
}

fn chop_monotonic_cubic_fallback(
    points: &[[f32; 2]; 4],
    value: f32,
    axis: usize,
) -> Option<[[f32; 2]; 7]> {
    let source = points.map(|point| point[axis]);

    // Pinned TinySkia fallback, used only when the binary64 primary cannot
    // produce a stable strict interior parameter.
    let d = source[0];
    let a = source[3] + 3.0 * (source[1] - source[2]) - d;
    let b = 3.0 * (source[2] - source[1] - source[1] + d);
    let c = 3.0 * (source[1] - d);
    let target = value - d;
    let mut t = 0.5f32;
    let mut best_t = t;
    let mut step = 0.25f32;
    let mut closest = f32::MAX;
    loop {
        let loc = ((a * t + b) * t + c) * t;
        let dist = (loc - target).abs();
        if closest > dist {
            closest = dist;
            best_t = t;
        }
        let last_t = t;
        t += if loc < target { step } else { -step };
        step *= 0.5;
        if !(closest > 0.25 && last_t != t) {
            break;
        }
    }

    Some(chop_cubic_at_f32(points, best_t))
}

fn emit_clipped_cubic(
    mut points: [[f32; 2]; 4],
    reverse: bool,
    origin_fixed: [i32; 2],
    emit: &mut impl FnMut([f64; 2], [f64; 2]) -> Option<()>,
) -> Option<()> {
    if reverse {
        points.reverse();
    }
    tiny_skia_monotonic_cubic_lines(
        points.map(|point| [f64::from(point[0]), f64::from(point[1])]),
        origin_fixed,
        emit,
    )
}

fn emit_clipped_vertical(
    x: f32,
    y0: f32,
    y1: f32,
    reverse: bool,
    origin_fixed: [i32; 2],
    emit: &mut impl FnMut([f64; 2], [f64; 2]) -> Option<()>,
) -> Option<()> {
    let origin = [
        f64::from(origin_fixed[0]) / 256.0,
        f64::from(origin_fixed[1]) / 256.0,
    ];
    let (a, b) = if reverse { (y1, y0) } else { (y0, y1) };
    emit(
        [f64::from(x) - origin[0], f64::from(a) - origin[1]],
        [f64::from(x) - origin[0], f64::from(b) - origin[1]],
    )
}

/*
 * The clipped path branch is intentionally kept geometry-only. Coverage
 * remains the GPU row-event kernel's responsibility.
 */

/// Expand a quadratic to TinySkia's AA=2 FDot6 edge sequence. Fill rasterization
/// chops only at Y extrema before `QuadraticEdge`; pixel coverage remains GPU
/// work just as for cubic and line edges.
fn tiny_skia_quadratic_lines(
    points: [[f64; 2]; 3],
    origin_fixed: [i32; 2],
    split_x_extrema: bool,
    clip: [f32; 4],
    emit: &mut impl FnMut([f64; 2], [f64; 2]) -> Option<()>,
) -> Option<()> {
    let points = points.map(|point| [point[0] as f32, point[1] as f32]);
    for y_piece in chop_quadratic_axis(points, 1) {
        if split_x_extrema {
            for xy_piece in chop_quadratic_axis(y_piece, 0) {
                tiny_skia_clipped_monotonic_quadratic_lines(xy_piece, clip, origin_fixed, emit)?;
            }
        } else {
            tiny_skia_monotonic_quadratic_lines(
                y_piece.map(|point| [point[0] as f64, point[1] as f64]),
                origin_fixed,
                emit,
            )?;
        }
    }
    Some(())
}

// Match TinySkia EdgeClipper's monotonic quadratic clipping before constructing
// QuadraticEdge recurrence state. Clipping after recurrence loses the exact
// fixed-point endpoints at canvas boundaries (notably on curves crossing the
// left edge). This is geometry preparation only; coverage remains on the GPU.
fn tiny_skia_clipped_monotonic_quadratic_lines(
    source: [[f32; 2]; 3],
    clip: [f32; 4],
    origin_fixed: [i32; 2],
    emit: &mut impl FnMut([f64; 2], [f64; 2]) -> Option<()>,
) -> Option<()> {
    let [left, top, right, bottom] = clip;
    let mut points = source;
    let mut reversed = points[0][1] > points[2][1];
    if reversed {
        points.reverse();
    }
    if points[2][1] <= top || points[0][1] >= bottom {
        return Some(());
    }

    // Chop at top, retaining the lower half; then at bottom, retaining the
    // upper half. The clamps mirror EdgeClipper::chop_quad_in_y.
    if points[0][1] < top {
        if let Some(t) = quadratic_clip_root(points, 1, top) {
            let chopped = chop_quad_at_f32(points, t);
            points = [chopped[2], chopped[3], chopped[4]];
            points[0][1] = top;
            points[1][1] = points[1][1].max(top);
        } else {
            for p in &mut points {
                p[1] = p[1].max(top);
            }
        }
    }
    if points[2][1] > bottom {
        if let Some(t) = quadratic_clip_root(points, 1, bottom) {
            let chopped = chop_quad_at_f32(points, t);
            points[1] = [chopped[1][0], chopped[1][1].min(bottom)];
            points[2] = [chopped[2][0], bottom];
        } else {
            for p in &mut points {
                p[1] = p[1].min(bottom);
            }
        }
    }

    if points[0][0] > points[2][0] {
        points.reverse();
        reversed = !reversed;
    }
    if points[2][0] <= left {
        return emit_clipped_vertical_f32(
            left,
            points[0][1],
            points[2][1],
            reversed,
            origin_fixed,
            emit,
        );
    }
    if points[0][0] >= right {
        return emit_clipped_vertical_f32(
            right,
            points[0][1],
            points[2][1],
            reversed,
            origin_fixed,
            emit,
        );
    }

    if points[0][0] < left {
        if let Some(t) = quadratic_clip_root(points, 0, left) {
            let chopped = chop_quad_at_f32(points, t);
            emit_clipped_vertical_f32(
                left,
                chopped[0][1],
                chopped[2][1],
                reversed,
                origin_fixed,
                emit,
            )?;
            points = [chopped[2], chopped[3], chopped[4]];
            points[0][0] = left;
            points[1][0] = points[1][0].max(left);
        } else {
            emit_clipped_vertical_f32(
                left,
                points[0][1],
                points[2][1],
                reversed,
                origin_fixed,
                emit,
            )?;
            return Some(());
        }
    }

    if points[2][0] > right {
        if let Some(t) = quadratic_clip_root(points, 0, right) {
            let chopped = chop_quad_at_f32(points, t);
            let mut visible = [chopped[0], chopped[1], chopped[2]];
            visible[1][0] = visible[1][0].min(right);
            visible[2][0] = right;
            emit_oriented_monotonic_quadratic(visible, reversed, origin_fixed, emit)?;
            emit_clipped_vertical_f32(
                right,
                chopped[2][1],
                chopped[4][1],
                reversed,
                origin_fixed,
                emit,
            )?;
        } else {
            points[1][0] = points[1][0].min(right);
            points[2][0] = points[2][0].min(right);
            emit_oriented_monotonic_quadratic(points, reversed, origin_fixed, emit)?;
        }
    } else {
        emit_oriented_monotonic_quadratic(points, reversed, origin_fixed, emit)?;
    }
    Some(())
}

fn emit_oriented_monotonic_quadratic(
    mut points: [[f32; 2]; 3],
    reversed: bool,
    origin_fixed: [i32; 2],
    emit: &mut impl FnMut([f64; 2], [f64; 2]) -> Option<()>,
) -> Option<()> {
    if reversed {
        points.reverse();
    }
    tiny_skia_monotonic_quadratic_lines(
        points.map(|p| [f64::from(p[0]), f64::from(p[1])]),
        origin_fixed,
        emit,
    )
}

fn quadratic_clip_root(points: [[f32; 2]; 3], axis: usize, target: f32) -> Option<f32> {
    let c0 = points[0][axis];
    let c1 = points[1][axis];
    let c2 = points[2][axis];
    let a = c0 - c1 - c1 + c2;
    let b = 2.0 * (c1 - c0);
    let c = c0 - target;
    quadratic_unit_roots(a, b, c).into_iter().next()
}

fn quadratic_unit_roots(a: f32, b: f32, c: f32) -> Vec<f32> {
    if a == 0.0 {
        return valid_unit_divide(-c, b).into_iter().collect();
    }
    let mut discriminant = f64::from(b) * f64::from(b) - 4.0 * f64::from(a) * f64::from(c);
    if discriminant < 0.0 {
        return Vec::new();
    }
    discriminant = discriminant.sqrt();
    let root = discriminant as f32;
    if !root.is_finite() {
        return Vec::new();
    }
    let q = if b < 0.0 {
        -(b - root) / 2.0
    } else {
        -(b + root) / 2.0
    };
    let mut roots = Vec::with_capacity(2);
    roots.extend(valid_unit_divide(q, a));
    roots.extend(valid_unit_divide(c, q));
    roots.sort_by(f32::total_cmp);
    roots.dedup();
    roots
}

fn chop_quad_at_f32(points: [[f32; 2]; 3], t: f32) -> [[f32; 2]; 5] {
    let lerp = |a: [f32; 2], b: [f32; 2]| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
    let p01 = lerp(points[0], points[1]);
    let p12 = lerp(points[1], points[2]);
    [points[0], p01, lerp(p01, p12), p12, points[2]]
}

fn emit_clipped_vertical_f32(
    x: f32,
    y0: f32,
    y1: f32,
    reversed: bool,
    origin: [i32; 2],
    emit: &mut impl FnMut([f64; 2], [f64; 2]) -> Option<()>,
) -> Option<()> {
    let (a, b) = if reversed { (y1, y0) } else { (y0, y1) };
    emit(
        [
            f64::from(x) - f64::from(origin[0]) / 256.0,
            f64::from(a) - f64::from(origin[1]) / 256.0,
        ],
        [
            f64::from(x) - f64::from(origin[0]) / 256.0,
            f64::from(b) - f64::from(origin[1]) / 256.0,
        ],
    )
}

fn chop_quadratic_axis(points: [[f32; 2]; 3], axis: usize) -> Vec<[[f32; 2]; 3]> {
    let a = points[0][axis];
    let b = points[1][axis];
    let c = points[2][axis];
    let ab = a - b;
    let mut bc = b - c;
    if ab < 0.0 {
        bc = -bc;
    }
    if ab == 0.0 || bc < 0.0 {
        if let Some(t) = valid_unit_divide(a - b, a - b - b + c) {
            let lerp =
                |p: [f32; 2], q: [f32; 2]| [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t];
            let control_left = lerp(points[0], points[1]);
            let control_right = lerp(points[1], points[2]);
            let middle = lerp(control_left, control_right);
            let mut left = [points[0], control_left, middle];
            let mut right = [middle, control_right, points[2]];
            left[1][axis] = left[2][axis];
            right[1][axis] = right[0][axis];
            return vec![left, right];
        }

        // TinySkia forces a monotonic control coordinate if the extremum
        // parameter cannot be represented as a normalized f32.
        let mut monotonic = points;
        monotonic[1][axis] = if (a - b).abs() < (b - c).abs() { a } else { c };
        return vec![monotonic];
    }
    vec![points]
}

fn chop_cubic_axis(points: [[f32; 2]; 4], axis: usize) -> Vec<[[f32; 2]; 4]> {
    let roots = cubic_extrema_axis(points, axis);
    let mut pieces = chop_cubic_at_roots(points, &roots);
    for (index, piece) in pieces.iter_mut().enumerate() {
        if roots.is_empty() {
            break;
        }
        if index == 0 || (roots.len() == 2 && index == 1) {
            piece[2][axis] = piece[3][axis];
        }
        if (roots.len() == 1 && index == 1) || (roots.len() == 2 && index >= 1) {
            piece[1][axis] = piece[0][axis];
        }
    }
    pieces
}

fn tiny_skia_monotonic_quadratic_lines(
    points: [[f64; 2]; 3],
    origin_fixed: [i32; 2],
    emit: &mut impl FnMut([f64; 2], [f64; 2]) -> Option<()>,
) -> Option<()> {
    const MAX_COEFF_SHIFT: i32 = 6;
    let mut p = [[0i32; 2]; 3];
    for (dst, src) in p.iter_mut().zip(points) {
        dst[0] = relative_curve_fixed(src[0], origin_fixed[0])?;
        dst[1] = relative_curve_fixed(src[1], origin_fixed[1])?;
    }
    let winding = if p[0][1] > p[2][1] { -1 } else { 1 };
    if p[0][1] > p[2][1] {
        p.swap(0, 2);
    }
    if (p[0][1] + 32) >> 6 == (p[2][1] + 32) >> 6 {
        return Some(());
    }
    let dx = (2 * p[1][0] - p[0][0] - p[2][0]) >> 2;
    let dy = (2 * p[1][1] - p[0][1] - p[2][1]) >> 2;
    let mut shift = diff_to_shift(dx, dy, 2);
    shift = shift.clamp(1, MAX_COEFF_SHIFT);
    let curve_count = 1i32 << shift;
    let curve_shift = (shift - 1) as u32;
    let axis_state = |axis: usize| {
        let p0 = p[0][axis];
        let p1 = p[1][axis];
        let p2 = p[2][axis];
        let a = (p0 - 2 * p1 + p2) << 9;
        let b = (p1 - p0) << 10;
        let origin = p0 << 10;
        let delta = b + (a >> shift);
        let dd = a >> (shift - 1);
        (origin, delta, dd, p2 << 10)
    };
    let (mut x, mut dx, ddx, last_x) = axis_state(0);
    let (mut y, mut dy, ddy, last_y) = axis_state(1);
    let mut count = curve_count;
    let mut emitted = 0usize;
    while count > 0 {
        count -= 1;
        let (nx, ny) = if count > 0 {
            let nx = x + (dx >> curve_shift);
            dx += ddx;
            let ny = y + (dy >> curve_shift);
            dy += ddy;
            (nx, ny)
        } else {
            (last_x, last_y)
        };
        let x0 = x >> 10;
        let y0 = y >> 10;
        let x1 = nx >> 10;
        let y1 = ny >> 10;
        if (y0 + 32) >> 6 != (y1 + 32) >> 6 {
            let start = [x0 as f64 / 256.0, y0 as f64 / 256.0];
            let end = [x1 as f64 / 256.0, y1 as f64 / 256.0];
            if winding < 0 {
                emit(end, start)?;
            } else {
                emit(start, end)?;
            }
            emitted += 1;
            if emitted > MAX_PREPARED_POINTS {
                return None;
            }
        }
        x = nx;
        y = ny;
    }
    Some(())
}

fn cubic_extrema_axis(points: [[f32; 2]; 4], axis: usize) -> Vec<f32> {
    let [a, b, c, d] = points.map(|point| point[axis]);
    let qa = d - a + 3.0 * (b - c);
    let qb = 2.0 * (a - b - b + c);
    let qc = b - a;
    if qa == 0.0 {
        return valid_unit_divide(-qc, qb).into_iter().collect();
    }
    let discriminant = f64::from(qb) * f64::from(qb) - 4.0 * f64::from(qa) * f64::from(qc);
    if discriminant < 0.0 {
        return Vec::new();
    }
    let root = discriminant.sqrt() as f32;
    if !root.is_finite() {
        return Vec::new();
    }
    let q = if qb < 0.0 {
        -(qb - root) / 2.0
    } else {
        -(qb + root) / 2.0
    };
    let mut roots = Vec::with_capacity(2);
    if let Some(value) = valid_unit_divide(q, qa) {
        roots.push(value);
    }
    if let Some(value) = valid_unit_divide(qc, q) {
        roots.push(value);
    }
    roots.sort_by(f32::total_cmp);
    roots.dedup();
    roots
}

fn valid_unit_divide(mut numerator: f32, mut denominator: f32) -> Option<f32> {
    if numerator < 0.0 {
        numerator = -numerator;
        denominator = -denominator;
    }
    if denominator == 0.0 || numerator == 0.0 || numerator >= denominator {
        return None;
    }
    let value = numerator / denominator;
    (value.is_finite() && value > 0.0 && value < 1.0).then_some(value)
}

fn chop_cubic_at_roots(points: [[f32; 2]; 4], roots: &[f32]) -> Vec<[[f32; 2]; 4]> {
    if roots.is_empty() {
        return vec![points];
    }
    let mut pieces = Vec::with_capacity(roots.len() + 1);
    let mut remaining = points;
    let mut prior = 0.0f32;
    for &root in roots {
        // Match tiny-skia-path::path_geometry::chop_cubic_at: renormalize
        // every root against the remaining curve with its guarded division.
        // If f32 rounding collapses a later root onto the previous one, the
        // pinned implementation emits a degenerate final cubic instead of
        // dividing by a rounded zero or stepping past t=1.
        let numerator = root - prior;
        let denominator = 1.0 - prior;
        let local = valid_unit_divide(numerator, denominator);
        let Some(local) = local else {
            pieces.push([remaining[3]; 4]);
            return pieces;
        };
        let chopped = chop_cubic_at_f32(&remaining, local);
        pieces.push([chopped[0], chopped[1], chopped[2], chopped[3]]);
        remaining = [chopped[3], chopped[4], chopped[5], chopped[6]];
        prior = root;
    }
    pieces.push(remaining);
    pieces
}

fn tiny_skia_monotonic_cubic_lines(
    points: [[f64; 2]; 4],
    origin_fixed: [i32; 2],
    emit: &mut impl FnMut([f64; 2], [f64; 2]) -> Option<()>,
) -> Option<()> {
    const MAX_COEFF_SHIFT: i32 = 6;
    let mut p = [[0i32; 2]; 4];
    for (dst, src) in p.iter_mut().zip(points) {
        dst[0] = relative_fixed(src[0], origin_fixed[0])?;
        dst[1] = relative_fixed(src[1], origin_fixed[1])?;
    }
    let winding = if p[0][1] > p[3][1] { -1 } else { 1 };
    if p[0][1] > p[3][1] {
        p.swap(0, 3);
        p.swap(1, 2);
    }
    if (p[0][1] + 32) >> 6 == (p[3][1] + 32) >> 6 {
        return Some(());
    }
    let dx = cubic_delta_from_line(p[0][0], p[1][0], p[2][0], p[3][0]);
    let dy = cubic_delta_from_line(p[0][1], p[1][1], p[2][1], p[3][1]);
    let mut shift = diff_to_shift(dx, dy, 2) + 1;
    shift = shift.clamp(1, MAX_COEFF_SHIFT);
    let mut up_shift = 6;
    let mut down_shift = shift + up_shift - 10;
    if down_shift < 0 {
        down_shift = 0;
        up_shift = 10 - shift;
    }
    let curve_count = -(1i32 << shift);
    let curve_shift = shift as u32;
    let dshift = down_shift as u32;
    let coeffs = |axis: usize| {
        let x0 = p[0][axis];
        let x1 = p[1][axis];
        let x2 = p[2][axis];
        let x3 = p[3][axis];
        let b = fdot6_up_shift(3 * (x1 - x0), up_shift);
        let c = fdot6_up_shift(3 * (x0 - 2 * x1 + x2), up_shift);
        let d = fdot6_up_shift(x3 + 3 * (x1 - x2) - x0, up_shift);
        let origin = x0 << 10;
        let delta = b + (c >> shift) + (d >> (2 * shift));
        let dd = 2 * c + ((3 * d) >> (shift - 1));
        let ddd = (3 * d) >> (shift - 1);
        (origin, delta, dd, ddd, x3 << 10)
    };
    let (mut x, mut dx, mut ddx, dddx, last_x) = coeffs(0);
    let (mut y, mut dy, mut ddy, dddy, last_y) = coeffs(1);
    let mut count = curve_count;
    let mut emitted = 0usize;
    loop {
        count += 1;
        let (nx, ny) = if count < 0 {
            let nx = x + (dx >> dshift);
            dx += ddx >> curve_shift;
            ddx += dddx;
            let ny = y + (dy >> dshift);
            dy += ddy >> curve_shift;
            ddy += dddy;
            (nx, ny.max(y))
        } else {
            (last_x, last_y)
        };
        let x0 = x >> 10;
        let y0 = y >> 10;
        let x1 = nx >> 10;
        let y1 = ny >> 10;
        if (y0 + 32) >> 6 != (y1 + 32) >> 6 {
            // CubicEdge::update forwards these FDot16 endpoints to
            // LineEdge::update, which truncates each to the same FDot6 grid.
            let start = [x0 as f64 / 256.0, y0 as f64 / 256.0];
            let end = [x1 as f64 / 256.0, y1 as f64 / 256.0];
            if winding < 0 {
                emit(end, start)?;
            } else {
                emit(start, end)?;
            }
            emitted += 1;
            if emitted > MAX_PREPARED_POINTS {
                return None;
            }
        }
        x = nx;
        y = ny;
        if count == 0 {
            break;
        }
    }
    Some(())
}

fn diff_to_shift(dx: i32, dy: i32, shift_aa: i32) -> i32 {
    let mut distance = dx.abs().max(dy.abs()) + (dx.abs().min(dy.abs()) >> 1);
    distance = (distance + (1 << (2 + shift_aa))) >> (3 + shift_aa);
    (32 - distance.leading_zeros() as i32) >> 1
}

fn cubic_delta_from_line(a: i32, b: i32, c: i32, d: i32) -> i32 {
    let one_third = ((a * 8 - b * 15 + 6 * c + d) * 19) >> 9;
    let two_third = ((a + 6 * b - c * 15 + d * 8) * 19) >> 9;
    one_third.abs().max(two_third.abs())
}

fn fdot6_up_shift(value: i32, shift: i32) -> i32 {
    value << shift
}

fn relative_fixed(value: f64, origin_fixed: i32) -> Option<i32> {
    if !value.is_finite() || value.abs() > f64::from(i32::MAX) / 256.0 {
        return None;
    }
    let absolute = (value * 256.0) as i32;
    let relative = absolute.checked_sub(origin_fixed)?;
    (i64::from(relative).abs() <= 8192 * 256).then_some(relative)
}

fn relative_curve_fixed(value: f64, origin_fixed: i32) -> Option<i32> {
    let relative = relative_fixed(value, origin_fixed)?;
    (i64::from(relative).abs() <= 8191 * 256).then_some(relative)
}

fn globalize_fixed_point(point: [f64; 2], origin: [i32; 2]) -> [f64; 2] {
    [
        point[0] + f64::from(origin[0]),
        point[1] + f64::from(origin[1]),
    ]
}

fn estimated_fill_work(edge_count: u64) -> Option<u64> {
    if edge_count == 0 {
        return Some(0);
    }
    // The GPU row-event kernel scans each 16x16 geometry bin for 64
    // quarter-pixel rows (two 16x8 workgroups), then shades each pixel once.
    // It does not rescan the edge list for every pixel.
    edge_count.checked_mul(64)?.checked_add(16 * 16)
}

fn prepare_fill_segments(
    segments: &[[f32; 4]],
    width: u32,
    height: u32,
    winding_rule: bool,
    bin_origin: [i32; 2],
    coverage_bounds: [u32; 4],
) -> Option<PreparedFill> {
    if width == 0 || height == 0 {
        return None;
    }
    let columns = width.div_ceil(COVERAGE_TILE_SIZE);
    let rows = height.div_ceil(COVERAGE_TILE_SIZE);
    let tile_count = (columns as usize).checked_mul(rows as usize)?;
    if tile_count > MAX_TILE_REFERENCES {
        return None;
    }
    if segments.is_empty() {
        return Some(PreparedFill {
            segments: Vec::new(),
            ranges: vec![[0, 0]; tile_count],
            indices: Vec::new(),
            tile_columns: columns,
            winding_rule,
            bin_origin,
            coverage_bounds,
        });
    }
    let mut fixed_segments = Vec::<[i32; 8]>::with_capacity(segments.len());
    let mut by_tile = vec![Vec::<u32>::new(); tile_count];
    let mut references = 0usize;
    let origin_fixed = [
        bin_origin[0].checked_mul(256)?,
        bin_origin[1].checked_mul(256)?,
    ];
    for segment in segments {
        // TinySkia's antialias edge builder scales coordinates by 256 (4x
        // coverage rows times FDot6), truncates to integers, and advances an
        // FDot16 slope once per scan row. Store bounded edge state; the GPU
        // performs the row stepping, span construction, and pixel coverage.
        let mut x0 = relative_fixed(f64::from(segment[0]), origin_fixed[0])?;
        let mut y0 = relative_fixed(f64::from(segment[1]), origin_fixed[1])?;
        let mut x1 = relative_fixed(f64::from(segment[2]), origin_fixed[0])?;
        let mut y1 = relative_fixed(f64::from(segment[3]), origin_fixed[1])?;
        let winding = if y0 > y1 { -1 } else { 1 };
        if y0 > y1 {
            std::mem::swap(&mut x0, &mut x1);
            std::mem::swap(&mut y0, &mut y1);
        }
        let first_scan = (y0 + 32) >> 6;
        let bottom_scan = (y1 + 32) >> 6;
        if first_scan == bottom_scan {
            continue;
        }
        let last_scan = bottom_scan - 1;
        let dy = (first_scan << 6) + 32 - y0;
        let delta_y = y1 - y0;
        if delta_y == 0 {
            continue;
        }
        let slope = i32::try_from(((i64::from(x1 - x0)) << 16) / i64::from(delta_y)).ok()?;
        let x_at_top = x0.checked_add(((i64::from(slope) * i64::from(dy)) >> 16) as i32)?;
        let x_fixed_raw = i64::from(x_at_top) * (1 << 10);
        let x_fixed = if x_fixed_raw == i64::from(i32::MAX) + 1 && slope == 0 {
            // This vertical edge lies exactly on the right canvas boundary;
            // no sample falls on its far side, so the representable maximum
            // retains the same winding for every in-canvas sample.
            i32::MAX
        } else {
            i32::try_from(x_fixed_raw).ok()?
        };
        let max_x = x0.max(x1);
        let last_delta = last_scan - first_scan;
        let _final_x = x_fixed.checked_add(slope.checked_mul(last_delta)?)?;
        let edge_index = u32::try_from(fixed_segments.len()).ok()?;
        fixed_segments.push([x_fixed, slope, first_scan, last_scan, max_x, winding, 0, 0]);

        let min_y = ((first_scan >> 2) + bin_origin[1]).max(0) as u32;
        let max_y = (((last_scan >> 2) + 1) + bin_origin[1]).clamp(0, height as i32) as u32;
        if min_y >= height || max_y == 0 {
            continue;
        }
        let row0 = min_y / COVERAGE_TILE_SIZE;
        let row1 = (max_y - 1) / COVERAGE_TILE_SIZE;
        let max_x = max_x.checked_add(origin_fixed[0])? as f32 / 256.0;
        // Edges wholly left of the canvas still contribute to each tile's
        // right-side winding seed. Keep them in the first column instead of
        // dropping them; the shader clips their spans against the tile.
        let col1 = ((max_x.ceil().max(1.0) as u32 - 1) / COVERAGE_TILE_SIZE).min(columns - 1);
        for row in row0..=row1.min(rows - 1) {
            for col in 0..=col1 {
                let list = &mut by_tile[row as usize * columns as usize + col as usize];
                list.push(edge_index);
                references += 1;
                if references > MAX_TILE_REFERENCES {
                    return None;
                }
            }
        }
    }
    let mut ranges = Vec::with_capacity(tile_count);
    let mut indices = Vec::with_capacity(references);
    let mut estimated_tests = 0u64;
    for list in by_tile {
        let offset = u32::try_from(indices.len()).ok()?;
        let count = u32::try_from(list.len()).ok()?;
        estimated_tests = estimated_tests.checked_add(estimated_fill_work(u64::from(count))?)?;
        if estimated_tests > MAX_FILL_SAMPLE_TESTS {
            if std::env::var_os("AFS_VECTOR_PREP_DIAGNOSTICS").is_some() {
                eprintln!(
                    "GPU vector prep estimated-work cap: accumulated={estimated_tests}, tile_edges={count}, tile={} prior_refs={references}",
                    ranges.len()
                );
            }
            return None;
        }
        ranges.push([offset, count]);
        indices.extend(list);
    }
    Some(PreparedFill {
        segments: fixed_segments,
        ranges,
        indices,
        tile_columns: columns,
        winding_rule,
        bin_origin,
        coverage_bounds,
    })
}

pub(crate) fn prepare_stroke_tiles(
    contour: &PreparedContour,
    width: u32,
    height: u32,
    screen_radius: f32,
    inverse: [f64; 6],
) -> Option<PreparedStroke> {
    if width == 0
        || height == 0
        || contour.points.len() < 2
        || !screen_radius.is_finite()
        || screen_radius <= 0.
        || inverse.iter().any(|value| !value.is_finite())
    {
        return None;
    }
    let local_points: Vec<[f32; 2]> = contour
        .points
        .iter()
        .map(|point| {
            [
                (inverse[0] * point[0] as f64 + inverse[2] * point[1] as f64 + inverse[4]) as f32,
                (inverse[1] * point[0] as f64 + inverse[3] * point[1] as f64 + inverse[5]) as f32,
            ]
        })
        .collect();
    let segment_count = if contour.closed {
        contour.points.len()
    } else {
        contour.points.len() - 1
    };
    let mut segments = Vec::with_capacity(segment_count);
    let mut screen_segments = Vec::with_capacity(segment_count);
    for index in 0..segment_count {
        let next = (index + 1) % contour.points.len();
        let distance_end = if contour.closed && next == 0 {
            contour.total_length
        } else {
            contour.distances[next]
        };
        screen_segments.push([
            contour.points[index][0],
            contour.points[index][1],
            contour.points[next][0],
            contour.points[next][1],
        ]);
        segments.push([
            local_points[index][0],
            local_points[index][1],
            local_points[next][0],
            local_points[next][1],
            contour.distances[index],
            distance_end,
        ]);
    }
    let columns = width.div_ceil(COVERAGE_TILE_SIZE);
    let rows = height.div_ceil(COVERAGE_TILE_SIZE);
    let tile_count = (columns as usize).checked_mul(rows as usize)?;
    let mut by_tile = vec![Vec::<u32>::new(); tile_count];
    let margin = screen_radius + 1.0;
    let mut references = 0usize;
    for (index, segment) in screen_segments.iter().enumerate() {
        let x0 = ((segment[0].min(segment[2]) - margin).floor() as i64).clamp(0, width as i64 - 1)
            as u32
            / COVERAGE_TILE_SIZE;
        let x1 = ((segment[0].max(segment[2]) + margin).ceil() as i64).clamp(0, width as i64 - 1)
            as u32
            / COVERAGE_TILE_SIZE;
        let y0 = ((segment[1].min(segment[3]) - margin).floor() as i64).clamp(0, height as i64 - 1)
            as u32
            / COVERAGE_TILE_SIZE;
        let y1 = ((segment[1].max(segment[3]) + margin).ceil() as i64).clamp(0, height as i64 - 1)
            as u32
            / COVERAGE_TILE_SIZE;
        if segment[0].max(segment[2]) + margin < 0.0
            || segment[1].max(segment[3]) + margin < 0.0
            || segment[0].min(segment[2]) - margin >= width as f32
            || segment[1].min(segment[3]) - margin >= height as f32
        {
            continue;
        }
        for row in y0..=y1 {
            for col in x0..=x1 {
                by_tile[row as usize * columns as usize + col as usize].push(index as u32);
                references += 1;
                if references > MAX_TILE_REFERENCES {
                    return None;
                }
            }
        }
    }
    let mut ranges = Vec::with_capacity(tile_count);
    let mut indices = Vec::with_capacity(references);
    let mut estimated_tests = 0u64;
    for list in by_tile {
        estimated_tests = estimated_tests.checked_add(
            (list.len() as u64)
                .checked_mul((COVERAGE_TILE_SIZE * COVERAGE_TILE_SIZE * 16) as u64)?,
        )?;
        if estimated_tests > MAX_STROKE_SAMPLE_TESTS {
            return None;
        }
        ranges.push([
            u32::try_from(indices.len()).ok()?,
            u32::try_from(list.len()).ok()?,
        ]);
        indices.extend(list);
    }
    let total_length = contour.total_length;
    Some(PreparedStroke {
        segments,
        ranges,
        indices,
        tile_columns: columns,
        closed: contour.closed,
        total_length,
    })
}

pub(crate) fn path(shape: &Shape) -> Option<Path> {
    let mut p = PathBuilder::new();
    if shape.kind == "bezier" {
        let vertices: Vec<_> = shape.points.chunks_exact(3).collect();
        p.move_to(vertices[0][0][0] as f32, vertices[0][0][1] as f32);
        for (i, a) in vertices.iter().enumerate() {
            let b = vertices[(i + 1) % vertices.len()];
            p.cubic_to(
                a[2][0] as f32,
                a[2][1] as f32,
                b[1][0] as f32,
                b[1][1] as f32,
                b[0][0] as f32,
                b[0][1] as f32,
            );
        }
        p.close();
    } else if shape.kind == "polygon" {
        p.move_to(shape.points[0][0] as f32, shape.points[0][1] as f32);
        for point in &shape.points[1..] {
            p.line_to(point[0] as f32, point[1] as f32);
        }
        p.close();
    } else {
        let a = shape.points[0];
        let b = shape.points[1];
        let rect = Rect::from_ltrb(
            a[0].min(b[0]) as f32,
            a[1].min(b[1]) as f32,
            a[0].max(b[0]) as f32,
            a[1].max(b[1]) as f32,
        )?;
        if shape.kind == "ellipse" {
            p.push_oval(rect);
        } else {
            p.push_rect(rect);
        }
    }
    p.finish()
}

fn morph_line(source: &[u8], radius: usize, dilate: bool) -> Vec<u8> {
    if radius == 0 || source.is_empty() {
        return source.to_vec();
    }
    let mut output = vec![0; source.len()];
    let mut candidates = VecDeque::<usize>::new();
    let mut right = 0usize;
    for (center, value) in output.iter_mut().enumerate() {
        let end = center.saturating_add(radius).min(source.len() - 1);
        while right <= end {
            while candidates.back().is_some_and(|&i| {
                if dilate {
                    source[i] <= source[right]
                } else {
                    source[i] >= source[right]
                }
            }) {
                candidates.pop_back();
            }
            candidates.push_back(right);
            right += 1;
        }
        let start = center.saturating_sub(radius);
        while candidates.front().is_some_and(|&i| i < start) {
            candidates.pop_front();
        }
        *value = source[*candidates.front().expect("non-empty morphology window")];
    }
    output
}

fn box_blur_line(source: &[u8], radius: usize) -> Vec<u8> {
    if radius == 0 || source.is_empty() {
        return source.to_vec();
    }
    let mut prefix = Vec::with_capacity(source.len() + 1);
    prefix.push(0u64);
    for value in source {
        prefix.push(prefix.last().copied().unwrap() + *value as u64);
    }
    (0..source.len())
        .map(|index| {
            let start = index.saturating_sub(radius);
            let end = index.saturating_add(radius + 1).min(source.len());
            let sum = prefix[end] - prefix[start];
            let count = (end - start) as u64;
            ((sum + count / 2) / count) as u8
        })
        .collect()
}

fn filter_mask(mask: &mut Mask, expansion_px: f64, feather_px: [f64;2]) {
    let width = mask.width() as usize;
    let height = mask.height() as usize;
    let mut pixels = mask.data().to_vec();
    let morph_radius = (expansion_px.abs() * 4.).round() as usize;
    if morph_radius > 0 {
        let dilate = expansion_px > 0.;
        let mut horizontal = vec![0; pixels.len()];
        for y in 0..height {
            let start = y * width;
            horizontal[start..start + width].copy_from_slice(&morph_line(
                &pixels[start..start + width],
                morph_radius,
                dilate,
            ));
        }
        for x in 0..width {
            let column: Vec<_> = (0..height).map(|y| horizontal[y * width + x]).collect();
            let filtered = morph_line(&column, morph_radius, dilate);
            for y in 0..height {
                pixels[y * width + x] = filtered[y];
            }
        }
    }
    let [radius_x,radius_y] = feather_px.map(|v|(v*2.).round() as usize);
    if radius_x>0 || radius_y>0 {
        let mut tmp = vec![0; pixels.len()];
        // Three inexpensive box passes approximate a Gaussian while keeping
        // feathering bounded to linear work in image area.
        for _ in 0..3 {
            for y in 0..height {
                let start = y * width;
                tmp[start..start + width]
                    .copy_from_slice(&box_blur_line(&pixels[start..start + width], radius_x));
            }
            for x in 0..width {
                let column: Vec<_> = (0..height).map(|y| tmp[y * width + x]).collect();
                let filtered = box_blur_line(&column, radius_y);
                for y in 0..height {
                    pixels[y * width + x] = filtered[y];
                }
            }
        }
    }
    mask.data_mut().copy_from_slice(&pixels);
}
pub fn mask(
    layer: &Layer,
    size: [f64; 2],
    matrix: Matrix,
    width: u32,
    height: u32,
) -> Option<Mask> {
    mask_cancelable(layer, size, matrix, width, height, &|| false)
}

pub fn mask_cancelable(
    layer: &Layer,
    size: [f64; 2],
    matrix: Matrix,
    width: u32,
    height: u32,
    cancelled: &dyn Fn() -> bool,
) -> Option<Mask> {
    mask_cancelable_with_masks(layer, &layer.masks, size, matrix, width, height, cancelled)
}

/// CPU reference mask rasterization with a caller-supplied evaluated stack.
/// Layer shape remains static geometry; only the ordered mask entries vary.
pub fn mask_cancelable_with_masks(
    layer: &Layer,
    masks: &[crate::document::Mask],
    size: [f64; 2],
    matrix: Matrix,
    width: u32,
    height: u32,
    cancelled: &dyn Fn() -> bool,
) -> Option<Mask> {
    if cancelled() {
        return None;
    }
    if layer.shape.is_none() && !masks.iter().any(|m| m.enabled) {
        return None;
    }
    let matrix = matrix.map(|x| x * 4.);
    let tr = Transform::from_row(
        matrix[0] as f32,
        matrix[1] as f32,
        matrix[2] as f32,
        matrix[3] as f32,
        matrix[4] as f32,
        matrix[5] as f32,
    );
    let mut result = Mask::new(width * 4, height * 4)?;
    let bounds = Shape {
        kind: "rectangle".into(),
        points: vec![[0., 0.], size],
    };
    // Rasterize the shape once; clipping identical bounds twice would darken edge pixels.
    let shape = layer.shape.as_ref().unwrap_or(&bounds);
    if let Some(path) = path(shape) {
        result.fill_path(&path, FillRule::EvenOdd, true, tr);
    }
    if layer.shape.as_ref().is_some_and(|s| {
        s.points
            .iter()
            .any(|p| p[0] < 0. || p[1] < 0. || p[0] > size[0] || p[1] > size[1])
    }) {
        if let Some(path) = path(&bounds) {
            result.intersect_path(&path, FillRule::EvenOdd, true, tr);
        }
    }
    let mut has_mask = false;
    let mut mask_stack = Mask::new(width * 4, height * 4)?;
    for m in crate::mask_animation::render_order(masks) {
        if cancelled() {
            return None;
        }
        let mut input = Mask::new(width * 4, height * 4)?;
        if let Some(path) = path(&m.shape) {
            input.fill_path(&path, FillRule::EvenOdd, true, tr);
        }
        if m.inverted {
            input.invert();
        }
        filter_mask(&mut input, m.expansion, m.feather_axes());
        for (index, (a, b)) in mask_stack
            .data_mut()
            .iter_mut()
            .zip(input.data())
            .enumerate()
        {
            if index.is_multiple_of(65_536) && cancelled() {
                return None;
            }
            let next = *b as f64 / 255. * m.opacity;
            if !has_mask {
                // The first enabled mask establishes the mask stack. Its
                // selected region is then intersected with the layer shape.
                let value=if m.is_occlusion(){1.-next}else{next};
                *a = (value.clamp(0., 1.) * 255. + 0.5) as u8;
            } else {
                let current = *a as f64 / 255.;
                let combined = match m.render_mode() {
                    "add" => current + next - current * next,
                    "subtract"|"occlusion" => current * (1. - next),
                    "difference" => current + next - 2. * current * next,
                    "lighten" => current.max(next),
                    "darken" => current.min(next),
                    _ => current * next,
                };
                *a = (combined.clamp(0., 1.) * 255. + 0.5) as u8;
            }
        }
        has_mask = true;
    }
    if has_mask {
        // Keep shape/layer geometry as the outer coverage while applying the
        // independent mask stack inside it.
        for (value, coverage) in result.data_mut().iter_mut().zip(mask_stack.data()) {
            *value = ((*value as u16 * *coverage as u16 + 127) / 255) as u8;
        }
    }
    let mut output = Mask::new(width, height)?;
    for y in 0..height {
        if y.is_multiple_of(8) && cancelled() {
            return None;
        }
        for x in 0..width {
            let mut sum = 0u16;
            for dy in 0..4 {
                for dx in 0..4 {
                    sum += result.data()[((y * 4 + dy) * width * 4 + x * 4 + dx) as usize] as u16;
                }
            }
            output.data_mut()[(y * width + x) as usize] = ((sum + 8) / 16) as u8;
        }
    }
    Some(output)
}

pub(crate) fn path_from_cubics(
    cubics: &[crate::path_geometry::Cubic],
    close: bool,
) -> Option<Path> {
    let first = cubics.first()?.p0;
    let mut builder = PathBuilder::new();
    builder.move_to(first[0] as f32, first[1] as f32);
    for cubic in cubics {
        builder.cubic_to(
            cubic.p1[0] as f32,
            cubic.p1[1] as f32,
            cubic.p2[0] as f32,
            cubic.p2[1] as f32,
            cubic.p3[0] as f32,
            cubic.p3[1] as f32,
        );
    }
    if close {
        builder.close();
    }
    builder.finish()
}

/// A monotonic collinear cubic with a collapsed endpoint handle has the same
/// geometric locus as its endpoint line. Emit that line for strokes so
/// zero-handle corners retain a one-sided tangent at the join. The cross
/// tolerance only handles floating-point roundoff; controls must be strictly
/// in-bounds and ordered, so backtracking stays cubic. Noncollapsed handles
/// retain the existing raster path even when collinear.
fn stroke_cubic_is_monotonic_line(cubic: &crate::path_geometry::Cubic) -> bool {
    if cubic.p0 != cubic.p1 && cubic.p2 != cubic.p3 {
        return false;
    }
    let dx = cubic.p3[0] - cubic.p0[0];
    let dy = cubic.p3[1] - cubic.p0[1];
    let length_sq = dx * dx + dy * dy;
    if !length_sq.is_finite() || length_sq <= f64::EPSILON {
        return false;
    }
    let cross_tolerance = length_sq * 1e-12;
    let controls = [cubic.p1, cubic.p2];
    let mut projections = [0.0; 2];
    for (index, control) in controls.into_iter().enumerate() {
        let cx = control[0] - cubic.p0[0];
        let cy = control[1] - cubic.p0[1];
        let cross = dx * cy - dy * cx;
        let projection = dx * cx + dy * cy;
        if !cross.is_finite()
            || !projection.is_finite()
            || cross.abs() > cross_tolerance
            || !(0.0..=length_sq).contains(&projection)
        {
            return false;
        }
        projections[index] = projection;
    }
    projections[0] <= projections[1]
}

pub(crate) fn stroke_path_from_cubics(
    cubics: &[crate::path_geometry::Cubic],
    close: bool,
) -> Option<Path> {
    let first = cubics.first()?.p0;
    let mut builder = PathBuilder::new();
    builder.move_to(first[0] as f32, first[1] as f32);
    for cubic in cubics {
        if stroke_cubic_is_monotonic_line(cubic) {
            builder.line_to(cubic.p3[0] as f32, cubic.p3[1] as f32);
        } else {
            builder.cubic_to(
                cubic.p1[0] as f32,
                cubic.p1[1] as f32,
                cubic.p2[0] as f32,
                cubic.p2[1] as f32,
                cubic.p3[0] as f32,
                cubic.p3[1] as f32,
            );
        }
    }
    if close {
        builder.close();
    }
    builder.finish()
}

fn downsample_mask(
    high: &Mask,
    width: u32,
    height: u32,
    cancelled: &dyn Fn() -> bool,
) -> Option<Mask> {
    let mut output = Mask::new(width, height)?;
    for y in 0..height {
        if y.is_multiple_of(8) && cancelled() {
            return None;
        }
        for x in 0..width {
            let mut sum = 0u16;
            for dy in 0..4 {
                for dx in 0..4 {
                    sum += high.data()[((y * 4 + dy) * width * 4 + x * 4 + dx) as usize] as u16;
                }
            }
            output.data_mut()[(y * width + x) as usize] = ((sum + 8) / 16) as u8;
        }
    }
    Some(output)
}

pub(crate) fn taper_stroke_mask(
    mask: &mut Mask,
    path: &crate::path_geometry::Path,
    style: &PathStyleV1,
    matrix: Matrix,
    cancelled: &dyn Fn() -> bool,
) -> Option<()> {
    if path.closed
        || (style.taper_start_length == 0. && style.taper_end_length == 0.)
        || style.stroke.width <= 0.
    {
        return Some(());
    }
    let measured = crate::path_geometry::ArcLengthTable::measure(path, 0.1).ok()?;
    let polyline = measured.polyline();
    if polyline.len() < 2 || polyline.len() > 4097 {
        return None;
    }
    let total = measured.total_length();
    if total <= 0. {
        return Some(());
    }
    let mut start_len = total * style.taper_start_length / 100.;
    let mut end_len = total * style.taper_end_length / 100.;
    if start_len + end_len > total {
        let scale = total / (start_len + end_len);
        start_len *= scale;
        end_len *= scale;
    }
    let start_tip = style.start_tip_width / 100.;
    let end_tip = style.end_tip_width / 100.;
    let determinant = matrix[0] * matrix[3] - matrix[1] * matrix[2];
    if !determinant.is_finite() || determinant.abs() < 1e-12 {
        return Some(());
    }
    // Frobenius norm conservatively bounds the maximum scale even when the
    // layer transform includes shear or nonuniform scale.
    let max_scale = matrix[..4]
        .iter()
        .map(|component| component * component)
        .sum::<f64>()
        .sqrt()
        .max(1e-6);
    let antialias = 0.125 / max_scale;
    let base_radius = style.stroke.width / 2.;
    const CELL: u32 = 32;
    const MAX_GRID_ENTRIES: usize = 2_000_000;
    const MAX_PIXEL_TESTS: usize = 4_000_000;
    let columns = mask.width().div_ceil(CELL) as usize;
    let rows = mask.height().div_ceil(CELL) as usize;
    let mut bins = vec![Vec::<usize>::new(); columns.checked_mul(rows)?];
    let mut entries = 0usize;
    let margin = base_radius * max_scale * 4. + 2.;
    let mut segments = Vec::with_capacity(polyline.len() - 1);
    for pair in polyline.windows(2) {
        if segments.len().is_multiple_of(128) && cancelled() {
            return None;
        }
        let (a, da) = pair[0];
        let (b, db) = pair[1];
        let project = |p: [f64; 2]| {
            [
                (matrix[0] * p[0] + matrix[2] * p[1] + matrix[4]) * 4.,
                (matrix[1] * p[0] + matrix[3] * p[1] + matrix[5]) * 4.,
            ]
        };
        let sa = project(a);
        let sb = project(b);
        let x0 = ((sa[0].min(sb[0]) - margin).floor() as i64).clamp(0, mask.width() as i64 - 1)
            as u32
            / CELL;
        let x1 = ((sa[0].max(sb[0]) + margin).ceil() as i64).clamp(0, mask.width() as i64 - 1)
            as u32
            / CELL;
        let y0 = ((sa[1].min(sb[1]) - margin).floor() as i64).clamp(0, mask.height() as i64 - 1)
            as u32
            / CELL;
        let y1 = ((sa[1].max(sb[1]) + margin).ceil() as i64).clamp(0, mask.height() as i64 - 1)
            as u32
            / CELL;
        let segment = segments.len();
        segments.push((a, b, da, db));
        if (sa[0].max(sb[0]) + margin < 0.)
            || (sa[1].max(sb[1]) + margin < 0.)
            || (sa[0].min(sb[0]) - margin >= mask.width() as f64)
            || (sa[1].min(sb[1]) - margin >= mask.height() as f64)
        {
            continue;
        }
        for cy in y0..=y1 {
            for cx in x0..=x1 {
                entries += 1;
                if entries > MAX_GRID_ENTRIES {
                    return None;
                }
                bins[cy as usize * columns + cx as usize].push(segment);
            }
        }
    }
    let mut pixel_tests = 0usize;
    for cell_y in 0..rows {
        if cell_y.is_multiple_of(4) && cancelled() {
            return None;
        }
        for cell_x in 0..columns {
            let candidates = &bins[cell_y * columns + cell_x];
            if candidates.is_empty() {
                continue;
            }
            let x_start = cell_x as u32 * CELL;
            let y_start = cell_y as u32 * CELL;
            let x_end = (x_start + CELL).min(mask.width());
            let y_end = (y_start + CELL).min(mask.height());
            for y in y_start..y_end {
                for x in x_start..x_end {
                    let index = (y * mask.width() + x) as usize;
                    if mask.data()[index] == 0 {
                        continue;
                    }
                    pixel_tests = pixel_tests.saturating_add(candidates.len());
                    if pixel_tests > MAX_PIXEL_TESTS {
                        return None;
                    }
                    let tx = (x as f64 + 0.5) / 4. - matrix[4];
                    let ty = (y as f64 + 0.5) / 4. - matrix[5];
                    let point = [
                        (matrix[3] * tx - matrix[2] * ty) / determinant,
                        (-matrix[1] * tx + matrix[0] * ty) / determinant,
                    ];
                    let mut coverage = 0.0_f64;
                    for segment in candidates {
                        let (a, b, da, db) = segments[*segment];
                        let delta = [b[0] - a[0], b[1] - a[1]];
                        let length2 = delta[0] * delta[0] + delta[1] * delta[1];
                        let f = if length2 > 0. {
                            (((point[0] - a[0]) * delta[0] + (point[1] - a[1]) * delta[1])
                                / length2)
                                .clamp(0., 1.)
                        } else {
                            0.
                        };
                        let nearest = [a[0] + delta[0] * f, a[1] + delta[1] * f];
                        let distance = (point[0] - nearest[0]).hypot(point[1] - nearest[1]);
                        let along = da + (db - da) * f;
                        let start_factor = if start_len > 0. && along < start_len {
                            start_tip + (1. - start_tip) * along / start_len
                        } else {
                            1.
                        };
                        let from_end = total - along;
                        let end_factor = if end_len > 0. && from_end < end_len {
                            end_tip + (1. - end_tip) * from_end / end_len
                        } else {
                            1.
                        };
                        let radius = base_radius * start_factor.min(end_factor);
                        coverage = coverage.max(
                            ((radius + antialias - distance) / (2. * antialias)).clamp(0., 1.),
                        );
                    }
                    let alpha = mask.data()[index] as f64;
                    mask.data_mut()[index] = (alpha * coverage + 0.5) as u8;
                }
            }
        }
    }
    Some(())
}

/// Rasterize the untrimmed closed fill and the independently trimmed stroke.
/// The returned masks are at composition tile resolution with 4x supersampling.
pub fn path_masks(
    geometry: &PathGeometryV1,
    style: &PathStyleV1,
    matrix: Matrix,
    width: u32,
    height: u32,
) -> Option<(Option<Mask>, Option<Mask>)> {
    path_masks_cancelable(geometry, style, matrix, width, height, &|| false)
}

pub fn path_masks_cancelable(
    geometry: &PathGeometryV1,
    style: &PathStyleV1,
    matrix: Matrix,
    width: u32,
    height: u32,
    cancelled: &dyn Fn() -> bool,
) -> Option<(Option<Mask>, Option<Mask>)> {
    if cancelled() {
        return None;
    }
    if width == 0 || height == 0 {
        return Some((None, None));
    }
    let path = geometry.as_path().ok()?;
    let taper_matrix = matrix;
    let matrix = matrix.map(|x| x * 4.);
    let transform = Transform::from_row(
        matrix[0] as f32,
        matrix[1] as f32,
        matrix[2] as f32,
        matrix[3] as f32,
        matrix[4] as f32,
        matrix[5] as f32,
    );
    let mut fill_mask = None;
    if style.fill_enabled && geometry.closed {
        let original = path_from_cubics(&path.cubics, true)?;
        let mut pixmap = Pixmap::new(width.checked_mul(4)?, height.checked_mul(4)?)?;
        let mut paint = Paint::default();
        paint.set_color_rgba8(255, 255, 255, 255);
        pixmap.fill_path(&original, &paint, FillRule::EvenOdd, transform, None);
        if cancelled() {
            return None;
        }
        fill_mask = Some(downsample_mask(
            &Mask::from_pixmap(pixmap.as_ref(), MaskType::Alpha),
            width,
            height,
            cancelled,
        )?);
    }
    let mut stroke_mask = None;
    if style.stroke.enabled && style.stroke.width > 0. {
        let table = crate::path_geometry::ArcLengthTable::measure(&path, 0.1).ok()?;
        let trimmed = table
            .trim(
                &path,
                crate::path_geometry::Trim {
                    start_percent: style.trim_start,
                    end_percent: style.trim_end,
                    offset_degrees: style.trim_offset,
                },
            )
            .ok()?;
        if let Some(trimmed) = trimmed {
            let visible_path = crate::path_geometry::Path {
                cubics: trimmed.cubics.clone(),
                closed: trimmed.closed,
            };
            let visible = stroke_path_from_cubics(&trimmed.cubics, trimmed.closed)?;
            let mut pixmap = Pixmap::new(width.checked_mul(4)?, height.checked_mul(4)?)?;
            let mut paint = Paint::default();
            paint.set_color_rgba8(255, 255, 255, 255);
            let stroke = Stroke {
                width: style.stroke.width as f32,
                miter_limit: style.stroke.miter_limit as f32,
                line_cap: match style.stroke.cap.as_str() {
                    "round" => LineCap::Round,
                    "square" => LineCap::Square,
                    _ => LineCap::Butt,
                },
                line_join: match style.stroke.join.as_str() {
                    "round" => LineJoin::Round,
                    "bevel" => LineJoin::Bevel,
                    _ => LineJoin::Miter,
                },
                ..Default::default()
            };
            pixmap.stroke_path(&visible, &paint, &stroke, transform, None);
            if cancelled() {
                return None;
            }
            let mut high = Mask::from_pixmap(pixmap.as_ref(), MaskType::Alpha);
            taper_stroke_mask(&mut high, &visible_path, style, taper_matrix, cancelled)?;
            stroke_mask = Some(downsample_mask(&high, width, height, cancelled)?);
        }
    }
    Some((fill_mask, stroke_mask))
}

/// Render a path into the legacy 4x TinySkia reference raster before the
/// production byte downsample. This is for independent GPU-oracle diagnostics
/// and tests; production callers use `gpu_vector` coverage frames.
pub fn path_fill_highres_reference(
    geometry: &PathGeometryV1,
    transform: Matrix,
    width: u32,
    height: u32,
) -> Option<Vec<u8>> {
    if width == 0 || height == 0 || !geometry.closed {
        return None;
    }
    let path = geometry.as_path().ok()?;
    let path = path_from_cubics(&path.cubics, true)?;
    let high_width = width.checked_mul(4)?;
    let high_height = height.checked_mul(4)?;
    let matrix = transform.map(|component| component * 4.0);
    let tiny_transform = Transform::from_row(
        matrix[0] as f32,
        matrix[1] as f32,
        matrix[2] as f32,
        matrix[3] as f32,
        matrix[4] as f32,
        matrix[5] as f32,
    );
    let mut pixmap = Pixmap::new(high_width, high_height)?;
    let mut paint = Paint::default();
    paint.set_color_rgba8(255, 255, 255, 255);
    pixmap.fill_path(&path, &paint, FillRule::EvenOdd, tiny_transform, None);
    Some(pixmap.data().chunks_exact(4).map(|rgba| rgba[3]).collect())
}

#[cfg(test)]
mod stroke_path_tests {
    use super::stroke_cubic_is_monotonic_line;
    use crate::path_geometry::Cubic;

    #[test]
    fn stroke_line_normalization_keeps_curves_and_backtracking_cubics() {
        let zero_handle_corner_segment = Cubic {
            p0: [8., 24.],
            p1: [8., 24.],
            p2: [8., 8.],
            p3: [8., 8.],
        };
        assert!(stroke_cubic_is_monotonic_line(&zero_handle_corner_segment));

        let curved = Cubic {
            p0: [0., 0.],
            p1: [1., 0.],
            p2: [1., 1.],
            p3: [2., 1.],
        };
        assert!(!stroke_cubic_is_monotonic_line(&curved));

        let noncollapsed_straight = Cubic {
            p0: [0., 0.],
            p1: [0.5, 0.],
            p2: [1.5, 0.],
            p3: [2., 0.],
        };
        assert!(!stroke_cubic_is_monotonic_line(&noncollapsed_straight));

        let backtracking = Cubic {
            p0: [0., 0.],
            p1: [1., 0.],
            p2: [-1., 0.],
            p3: [2., 0.],
        };
        assert!(!stroke_cubic_is_monotonic_line(&backtracking));
    }
}

#[cfg(test)]
mod coverage_tiling_tests {
    use super::{
        coverage_tiles, estimated_fill_work, morphology_offsets, path, relative_fixed,
        tiny_skia_clipped_line, vector_scratch_fits,
    };
    use crate::document::Shape;

    #[test]
    fn four_k_tiles_are_bounded_and_cover_partial_edges() {
        let tiles = coverage_tiles(3840, 2160).unwrap();
        let area: u64 = tiles
            .iter()
            .map(|tile| u64::from(tile.width) * u64::from(tile.height))
            .sum();
        assert_eq!(area, 3840 * 2160);
        assert!(tiles.iter().all(|tile| {
            let [width, height] = tile.high_size();
            width <= 512 && height <= 512
        }));
        let last = tiles.last().unwrap();
        assert_eq!(
            (last.x, last.y, last.width, last.height),
            (3712, 2048, 128, 112)
        );
        assert_eq!(last.high_origin(), [14_848, 8_192]);
        assert_eq!(last.high_size(), [512, 448]);
    }

    #[test]
    fn morphology_offset_decomposition_fits_bounded_rgba_scratch() {
        let tile = coverage_tiles(3840, 2160).unwrap()[0];
        let offsets = morphology_offsets(2_000).unwrap();
        assert_eq!(offsets.iter().sum::<u32>(), 2_000);
        let largest = *offsets.iter().max().unwrap();
        assert!(vector_scratch_fits(tile, largest));
        assert!(!vector_scratch_fits(tile, 3_000));
        assert!(vector_scratch_fits(tile, 0));
    }

    #[test]
    fn clipped_line_edges_match_tinyskia_boundary_closure_order() {
        let mut forward = Vec::new();
        tiny_skia_clipped_line([-2.0, 1.0], [2.0, 3.0], 8.0, 6.0, &mut |a, b| {
            forward.push((a, b));
            Some(())
        })
        .unwrap();
        assert_eq!(
            forward,
            vec![([0.0, 1.0], [0.0, 2.0]), ([0.0, 2.0], [2.0, 3.0])]
        );

        let mut reverse = Vec::new();
        tiny_skia_clipped_line([2.0, 3.0], [-2.0, 1.0], 8.0, 6.0, &mut |a, b| {
            reverse.push((a, b));
            Some(())
        })
        .unwrap();
        assert_eq!(
            reverse,
            forward
                .iter()
                .rev()
                .map(|(a, b)| (*b, *a))
                .collect::<Vec<_>>()
        );

        let mut outside = Vec::new();
        tiny_skia_clipped_line([-3.0, 4.0], [-1.0, 2.0], 8.0, 6.0, &mut |a, b| {
            outside.push((a, b));
            Some(())
        })
        .unwrap();
        assert_eq!(outside, vec![([0.0, 4.0], [0.0, 2.0])]);
    }

    #[test]
    fn empty_fill_bins_do_not_consume_crossing_work_budget() {
        assert_eq!(estimated_fill_work(0), Some(0));
        // A nonempty tile shades 16×16 output pixels and scans 64
        // quarter-pixel rows per referenced edge: 256 + 64×edge_count.
        assert_eq!(estimated_fill_work(1), Some(320));
        assert_eq!(estimated_fill_work(2), Some(384));
        let high_res_4k_tiles =
            u64::from(16_384_u32.div_ceil(16)) * u64::from(8_640_u32.div_ceil(16));
        let empty_tile_work = high_res_4k_tiles * estimated_fill_work(0).unwrap();
        assert_eq!(empty_tile_work, 0);
    }

    #[test]
    fn centered_fixed_edges_keep_4k_global_geometry_inside_i32_range() {
        let shape = Shape {
            kind: "ellipse".into(),
            points: vec![[80.0, 80.0], [4016.0, 2080.0]],
        };
        let path = path(&shape).unwrap();
        let prepared = super::prepare_tiny_path_fill_centered(
            &path,
            [4.0, 0.0, 0.0, 4.0, 0.0, 0.0],
            16_384,
            8_640,
            false,
        )
        .expect("4K ellipse should fit centered fixed-point coordinates");
        assert_eq!(prepared.bin_origin, [8_192, 4_320]);
        assert!(prepared
            .segments
            .iter()
            .all(|edge| { edge[0] != i32::MIN && edge[0] != i32::MAX && edge[1] != i32::MIN }));

        // Quantizing after subtraction can change TinySkia's 1/256 edge
        // coordinate near a half-step. Keep global FDot6 quantization first.
        #[expect(
            clippy::excessive_precision,
            reason = "Pinned fixed-point boundary fixture; exact input documents the regression case"
        )]
        let near_boundary = f64::from(320.00146484375_f32);
        let global_then_relative = relative_fixed(near_boundary, 8_192 * 256).unwrap();
        let subtract_then_quantize = relative_fixed(near_boundary - 8_192.0, 0).unwrap();
        assert_eq!(global_then_relative, -2_015_232);
        assert_ne!(global_then_relative, subtract_then_quantize);
    }

    #[test]
    fn centered_fixed_edges_admit_full_4k_rectangle_and_reject_oversized_bounds() {
        let full_canvas = Shape {
            kind: "rect".into(),
            points: vec![[0.0, 0.0], [4096.0, 2160.0]],
        };
        let full_path = path(&full_canvas).unwrap();
        let prepared = super::prepare_tiny_path_fill_centered(
            &full_path,
            [4.0, 0.0, 0.0, 4.0, 0.0, 0.0],
            16_384,
            8_640,
            false,
        )
        .expect("full-canvas 4K rectangle uses representable boundary edges");
        assert_eq!(prepared.bin_origin, [8_192, 4_320]);

        let oversized = Shape {
            kind: "rect".into(),
            points: vec![[-500.0, 0.0], [4500.0, 2160.0]],
        };
        let oversized_path = path(&oversized).unwrap();
        assert!(super::prepare_tiny_path_fill_centered(
            &oversized_path,
            [4.0, 0.0, 0.0, 4.0, 0.0, 0.0],
            16_384,
            8_640,
            false,
        )
        .is_none());
    }

    #[test]
    fn centered_fixed_edges_admit_visible_geometry_with_negative_origin() {
        let partial = Shape {
            kind: "rect".into(),
            points: vec![[-3.0, 1.0], [2.0, 5.0]],
        };
        let partial_path = path(&partial).unwrap();
        let prepared = super::prepare_tiny_path_fill_centered(
            &partial_path,
            [4.0, 0.0, 0.0, 4.0, 0.0, 0.0],
            64,
            40,
            false,
        )
        .expect("partly visible path may have a negative center origin");
        assert!(prepared.bin_origin[0] < 0);
        assert!(prepared.bin_origin[1] >= 0);
        assert!(!prepared.indices.is_empty());
    }

    #[test]
    fn fully_offscreen_paths_are_empty_but_canvas_enclosing_paths_are_covered() {
        let offscreen = Shape {
            kind: "rect".into(),
            points: vec![[40.0, 30.0], [52.0, 42.0]],
        };
        let offscreen_path = path(&offscreen).unwrap();
        let empty = super::prepare_tiny_path_fill_centered(
            &offscreen_path,
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            24,
            20,
            false,
        )
        .expect("finite offscreen geometry is transparent, not a flattening error");
        assert!(empty.segments.is_empty());
        assert!(empty.indices.is_empty());
        assert_eq!(empty.tile_columns, 2);
        assert_eq!(empty.ranges, vec![[0, 0]; 4]);
        assert_eq!(empty.coverage_bounds, [24, 20, 24, 20]);

        let enclosing = Shape {
            kind: "rect".into(),
            points: vec![[-2.0, -2.0], [26.0, 22.0]],
        };
        let enclosing_path = path(&enclosing).unwrap();
        let covered = super::prepare_tiny_path_fill_centered(
            &enclosing_path,
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            24,
            20,
            false,
        )
        .expect("canvas-enclosing geometry remains a normal covered path");
        assert!(!covered.segments.is_empty());
        assert!(!covered.indices.is_empty());
        assert_eq!(covered.coverage_bounds, [0, 0, 24, 20]);
    }

    #[test]
    fn empty_coverage_still_refuses_overcomplex_canvas_bounds() {
        let width = (super::MAX_TILE_REFERENCES as u32 + 1)
            .checked_mul(super::COVERAGE_TILE_SIZE)
            .expect("test dimension fits u32");
        assert!(super::prepare_fill_segments(&[], width, 1, false, [0, 0], [0; 4]).is_none());
    }
}

#[cfg(test)]
mod tiny_skia_extrema_tests {
    use super::chop_quadratic_axis;

    #[test]
    fn quadratic_scan_conversion_splits_y_then_x_extrema() {
        // This is the first stroked-outline quadratic that crosses the
        // outlined-SVG coverage regression at pixel 82. TinySkia's
        // EdgeClipper splits its interior X extremum before edge setup.
        let source = [
            [10.476_021, 2.921_878_8],
            [14.258_4, 6.117_339],
            [12.291_241, 10.925_961_5],
        ];
        let y_parts = chop_quadratic_axis(source, 1);
        assert_eq!(y_parts.len(), 1);
        let x_parts = chop_quadratic_axis(y_parts[0], 0);
        assert_eq!(x_parts.len(), 2);
        let left = x_parts[0];
        let right = x_parts[1];
        assert_eq!(left[1][0], left[2][0]);
        assert_eq!(right[1][0], right[0][0]);
        assert!((left[2][0] - 12.964_289).abs() < 2e-6);
        assert!((left[2][1] - 7.824_336).abs() < 2e-6);
        assert_eq!(left[2], right[0]);
    }
}
