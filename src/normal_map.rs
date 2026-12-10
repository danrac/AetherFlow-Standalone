//! Tangent-space normals: RGB encodes XYZ in [0,1], +Y follows increasing V.
//! Degenerate UV triangles retain their geometric normal instead of inventing a basis.
type V = [f64; 3];
fn dot(a: V, b: V) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}
fn sub(a: V, b: V) -> V {
    std::array::from_fn(|i| a[i] - b[i])
}
fn unit(a: V) -> Option<V> {
    let length = dot(a, a).sqrt();
    (length.is_finite() && length > 1e-12).then(|| a.map(|v| v / length))
}
fn cross(a: V, b: V) -> V {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
/// Unnormalized world-space U and V derivatives, retaining mirrored handedness.
pub fn basis(points: [V; 3], uv: [[f64; 2]; 3]) -> Option<[V; 2]> {
    let e1 = sub(points[1], points[0]);
    let e2 = sub(points[2], points[0]);
    let u1 = uv[1][0] - uv[0][0];
    let v1 = uv[1][1] - uv[0][1];
    let u2 = uv[2][0] - uv[0][0];
    let v2 = uv[2][1] - uv[0][1];
    let det = u1 * v2 - u2 * v1;
    if !det.is_finite() || det.abs() < 1e-12 {
        return None;
    }
    let t = std::array::from_fn(|i| (e1[i] * v2 - e2[i] * v1) / det);
    let b = std::array::from_fn(|i| (e2[i] * u1 - e1[i] * u2) / det);
    unit(t)?;
    unit(b)?;
    Some([t, b])
}
/// Orthogonalize per shaded normal; strength zero is exactly the unchanged normal.
pub fn apply(normal: V, basis: Option<[V; 2]>, rgb: [f32; 3], strength: f64, flip_y: bool) -> V {
    let Some(n) = unit(normal) else {
        return normal;
    };
    let Some([t, b]) = basis else {
        return n;
    };
    if !strength.is_finite() || strength <= 0. || rgb.iter().any(|v| !v.is_finite()) {
        return n;
    }
    let Some(t) = unit(sub(t, n.map(|v| v * dot(n, t)))) else {
        return n;
    };
    let handedness = if dot(cross(n, t), b) < 0. { -1. } else { 1. };
    let b = cross(n, t).map(|v| v * handedness);
    let x = (rgb[0] as f64 * 2. - 1.) * strength;
    let y = (rgb[1] as f64 * 2. - 1.) * strength * if flip_y { -1. } else { 1. };
    let z = rgb[2] as f64 * 2. - 1.;
    unit(std::array::from_fn(|i| t[i] * x + b[i] * y + n[i] * z)).unwrap_or(n)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn close(a: V, b: V) {
        for i in 0..3 {
            assert!((a[i] - b[i]).abs() < 1e-8, "{a:?} != {b:?}");
        }
    }
    const P: [V; 3] = [[0., 0., 0.], [2., 0., 0.], [0., 3., 0.]];
    #[test]
    fn neutral_and_strength_zero_preserve_normal() {
        let b = basis(P, [[0., 0.], [1., 0.], [0., 1.]]);
        close(
            apply([0., 0., 1.], b, [0.5, 0.5, 1.], 1., false),
            [0., 0., 1.],
        );
        close(
            apply([0., 0., 1.], b, [1., 0.5, 0.5], 0., false),
            [0., 0., 1.],
        );
    }
    #[test]
    fn tilted_and_mirrored_uvs_keep_handedness() {
        let uv = [[0., 0.], [1., 0.], [0., 1.]];
        let b = basis(P, uv);
        close(
            apply([0., 0., 1.], b, [1., 0.5, 0.5], 1., false),
            [1., 0., 0.],
        );
        close(
            apply([0., 0., 1.], b, [0.5, 1., 0.5], 1., true),
            [0., -1., 0.],
        );
        let mirror = basis(P, uv.map(|v| [-v[0], v[1]]));
        close(
            apply([0., 0., 1.], mirror, [1., 0.5, 0.5], 1., false),
            [-1., 0., 0.],
        );
    }
    #[test]
    fn degenerate_uvs_and_invalid_samples_are_safe() {
        assert!(basis(P, [[0., 0.]; 3]).is_none());
        close(
            apply([0., 0., 1.], None, [1., 0., 0.], 1., false),
            [0., 0., 1.],
        );
        let b = basis(P, [[0., 0.], [1., 0.], [0., 1.]]);
        close(
            apply([0., 0., 1.], b, [f32::NAN, 0., 0.], 1., false),
            [0., 0., 1.],
        );
    }
}
