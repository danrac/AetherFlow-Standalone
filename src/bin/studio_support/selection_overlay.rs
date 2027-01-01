//! Canvas guides separate the bounding cage, the art path, and interactive handles.
pub(super) fn bounds_handles((min,max):([f64;2],[f64;2]))->[[f64;2];8]{
    handles([max[0]-min[0],max[1]-min[1]]).map(|p|[p[0]+min[0],p[1]+min[1]])
}
use crate::egui::{Color32, Painter, Pos2, Rect, Stroke, Vec2};

pub(super) fn handles([w, h]: [f64; 2]) -> [[f64; 2]; 8] {
    [
        [0., 0.],
        [w, 0.],
        [w, h],
        [0., h],
        [w * 0.5, 0.],
        [w, h * 0.5],
        [w * 0.5, h],
        [0., h * 0.5],
    ]
}

/// Split a segment around the *composition* rectangle, not the viewport crop.
/// Each returned interval is entirely on the pasteboard.
pub(super) fn exterior_segments(a: Pos2, b: Pos2, canvas: Rect) -> [Option<[Pos2; 2]>; 2] {
    if !a.is_finite() || !b.is_finite() || a.distance_sq(b) <= f32::EPSILON {
        return [None, None];
    }
    let d = b - a;
    let mut enter = 0.0_f32;
    let mut exit = 1.0_f32;
    for (origin, delta, lo, hi) in [
        (a.x, d.x, canvas.left(), canvas.right()),
        (a.y, d.y, canvas.top(), canvas.bottom()),
    ] {
        if delta.abs() <= f32::EPSILON {
            if !(lo..=hi).contains(&origin) {
                return [Some([a, b]), None];
            }
        } else {
            let first = (lo - origin) / delta;
            let last = (hi - origin) / delta;
            enter = enter.max(first.min(last));
            exit = exit.min(first.max(last));
            if enter > exit {
                return [Some([a, b]), None];
            }
        }
    }
    [
        (enter > 0.).then(|| [a, a + d * enter]),
        (exit < 1.).then(|| [a + d * exit, b]),
    ]
}

pub(super) fn paint_external_box(
    painter: &Painter,
    corners: &[Pos2],
    canvas: Rect,
    stroke: Stroke,
) {
    if corners.len() < 2 {
        return;
    }
    // Keep even the inside half of the stroke off the artwork at its edge.
    let canvas = canvas.expand(stroke.width * 0.5);
    for i in 0..corners.len() {
        for edge in exterior_segments(corners[i], corners[(i + 1) % corners.len()], canvas)
            .into_iter()
            .flatten()
        {
            painter.line_segment(edge, stroke);
        }
    }
}

pub(super) fn paint_handles(
    painter: &Painter,
    points: impl IntoIterator<Item = Pos2>,
    color: Color32,
) {
    for point in points {
        painter.rect_filled(Rect::from_center_size(point, Vec2::splat(6.)), 0., color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::egui::pos2;

    #[test]
    fn studio_selection_outline_draws_only_pasteboard_segments() {
        let area = Rect::from_min_max(pos2(10., 10.), pos2(110., 80.));
        assert_eq!(
            exterior_segments(pos2(20., 30.), pos2(100., 30.), area),
            [None, None]
        );
        assert_eq!(
            exterior_segments(pos2(0., 25.), pos2(120., 25.), area),
            [
                Some([pos2(0., 25.), pos2(10., 25.)]),
                Some([pos2(110., 25.), pos2(120., 25.)]),
            ]
        );
        let a = pos2(15., 40.);
        let b = pos2(120., 40.);
        assert_eq!(
            exterior_segments(a, b, area),
            [None, Some([pos2(110., 40.), b])]
        );
        let a = pos2(112., 30.);
        let b = pos2(130., 70.);
        assert_eq!(exterior_segments(a, b, area), [Some([a, b]), None]);
        let a = pos2(10., 12.);
        let b = pos2(10., 60.);
        assert_eq!(exterior_segments(a, b, area), [None, None]);
    }

    #[test]
    fn studio_selection_has_shared_corner_and_midpoint_hit_locations() {
        let points = handles([120., 80.]);
        assert_eq!(points[..4], [[0., 0.], [120., 0.], [120., 80.], [0., 80.]]);
        assert_eq!(points[4..], [[60., 0.], [120., 40.], [60., 80.], [0., 40.]]);
    }
}
