//! Bounded native geometry from evaluated Shape contours.
//! Single simple closed contour only. Never reinterpret an open stroke or
//! partial Trim as a filled capped volume. Multi-contour holes are rejected.
use crate::path_geometry::{Cubic, Path, Point};
use std::collections::{BTreeMap, HashSet};
pub const MAX_POINTS: usize = 1024;
pub const MAX_VERTICES: usize = 100_000;
pub const MAX_FACES: usize = 65_536;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Region {
    Front,
    Back,
    Side,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Mesh {
    pub vertices: Vec<[f32; 3]>,
    pub faces: Vec<[usize; 3]>,
    pub normals: Vec<[[f64; 3]; 3]>,
    pub uvs: Vec<[[f64; 2]; 3]>,
    pub regions: Vec<Region>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    OpenOrTrimmed,
    MultipleContours,
    InvalidCoordinate,
    Degenerate,
    SelfIntersection,
    Complexity,
    Topology,
    InvalidDepth,
    InvalidSubdivision,
}
type Result<T> = std::result::Result<T, Error>;
fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1]]
}
fn cross(a: Point, b: Point) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn orient(a: Point, b: Point, c: Point) -> f64 {
    cross(sub(b, a), sub(c, a))
}
fn distance(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn midpoint(a: Point, b: Point) -> Point {
    [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]
}
fn area(p: &[Point]) -> f64 {
    // Local origin avoids subtracting large absolute coordinates.
    let o = p[0];
    p.iter()
        .zip(p.iter().cycle().skip(1))
        .take(p.len())
        .map(|(a, b)| cross(sub(*a, o), sub(*b, o)))
        .sum::<f64>()
        * 0.5
}
fn flatten(c: Cubic, epsilon: f64, depth: u8, out: &mut Vec<Point>) -> Result<()> {
    if out.len() >= MAX_POINTS {
        return Err(Error::Complexity);
    }
    let chord = distance(c.p0, c.p3);
    let excess = distance(c.p0, c.p1) + distance(c.p1, c.p2) + distance(c.p2, c.p3) - chord;
    let dist = |p| {
        if chord > 1e-12 {
            orient(c.p0, c.p3, p).abs() / chord
        } else {
            distance(c.p0, p)
        }
    };
    // Excess guards curves whose controls travel along the chord but double
    // back. Both flatness and arc excess must meet the fixed source-pixel tolerance.
    if excess <= epsilon && dist(c.p1) <= epsilon && dist(c.p2) <= epsilon {
        out.push(c.p3);
        return Ok(());
    }
    if depth >= 16 {
        return Err(Error::Complexity);
    }
    let a = midpoint(c.p0, c.p1);
    let b = midpoint(c.p1, c.p2);
    let d = midpoint(c.p2, c.p3);
    let q = midpoint(a, b);
    let r = midpoint(b, d);
    let m = midpoint(q, r);
    flatten(
        Cubic {
            p0: c.p0,
            p1: a,
            p2: q,
            p3: m,
        },
        epsilon,
        depth + 1,
        out,
    )?;
    flatten(
        Cubic {
            p0: m,
            p1: r,
            p2: d,
            p3: c.p3,
        },
        epsilon,
        depth + 1,
        out,
    )
}
pub(crate) fn simple_contour(path: &Path, tolerance: f64) -> Result<Vec<Point>> {
    if !path.closed || path.cubics.is_empty() {
        return Err(Error::OpenOrTrimmed);
    }
    if path.cubics.len() > 256 || !tolerance.is_finite() || !(0.05..=0.5).contains(&tolerance) {
        return Err(Error::Complexity);
    }
    let mut p = vec![path.cubics[0].p0];
    for c in &path.cubics {
        if [c.p0, c.p1, c.p2, c.p3]
            .iter()
            .flatten()
            .any(|v| !v.is_finite() || v.abs() > 1e6)
        {
            return Err(Error::InvalidCoordinate);
        }
        if p.last().copied() != Some(c.p0) {
            return Err(Error::OpenOrTrimmed);
        }
        flatten(*c, tolerance, 0, &mut p)?;
    }
    if p.first() != p.last() {
        return Err(Error::OpenOrTrimmed);
    }
    p.pop();
    // Render geometry is f32; validate actual quantized coordinates rather
    // than certify topology in f64 then silently collapse a narrow edge.
    for q in &mut p {
        *q = q.map(|v| f64::from(v as f32));
    }
    p.dedup();
    if p.len() >= 2 && p[0] == *p.last().unwrap() {
        p.pop();
    }
    // Remove exact straight intermediate samples only when the direction
    // continues; backtracking segments are invalid, not simplified away.
    loop {
        if p.len() < 3 {
            return Err(Error::Degenerate);
        }
        let n = p.len();
        let mut drop = None;
        for i in 0..n {
            let (a, b, c) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
            if orient(a, b, c) == 0. {
                let ab = sub(b, a);
                let bc = sub(c, b);
                if ab[0] * bc[0] + ab[1] * bc[1] <= 0. {
                    return Err(Error::SelfIntersection);
                }
                drop = Some(i);
                break;
            }
        }
        if let Some(i) = drop {
            p.remove(i);
        } else {
            break;
        }
    }
    let lo: [f64; 2] =
        std::array::from_fn(|j| p.iter().map(|q| q[j]).fold(f64::INFINITY, f64::min));
    let hi: [f64; 2] =
        std::array::from_fn(|j| p.iter().map(|q| q[j]).fold(f64::NEG_INFINITY, f64::max));
    let extent = (hi[0] - lo[0]).max(hi[1] - lo[1]);
    if !extent.is_finite() || extent < 1e-3 {
        return Err(Error::Degenerate);
    }
    let eps = extent * extent * 1e-12;
    let n = p.len();
    let on = |a: Point, b: Point, c: Point| {
        orient(a, b, c).abs() <= eps
            && (0..2).all(|j| {
                c[j] >= a[j].min(b[j]) - extent * 1e-12 && c[j] <= a[j].max(b[j]) + extent * 1e-12
            })
    };
    for i in 0..n {
        if distance(p[i], p[(i + 1) % n]) <= extent * 1e-8 {
            return Err(Error::Degenerate);
        }
        for j in i + 1..n {
            if j == i + 1 || (i == 0 && j == n - 1) {
                continue;
            }
            let (a, b, c, d) = (p[i], p[(i + 1) % n], p[j], p[(j + 1) % n]);
            let (ab_c, ab_d, cd_a, cd_b) = (
                orient(a, b, c),
                orient(a, b, d),
                orient(c, d, a),
                orient(c, d, b),
            );
            if on(a, b, c)
                || on(a, b, d)
                || on(c, d, a)
                || on(c, d, b)
                || ((ab_c > eps && ab_d < -eps || ab_c < -eps && ab_d > eps)
                    && (cd_a > eps && cd_b < -eps || cd_a < -eps && cd_b > eps))
            {
                return Err(Error::SelfIntersection);
            }
        }
    }
    let a = area(&p);
    if a.abs() <= eps {
        return Err(Error::Degenerate);
    }
    if a < 0. {
        p.reverse();
    }
    Ok(p)
}
/// Deterministic ear clipping for one validated CCW simple contour. Use
/// original ring indices for caps; no independent slab vertices/T-junctions.
pub(crate) fn triangulate(p: &[Point]) -> Result<Vec<[usize; 3]>> {
    let mut ring = (0..p.len()).collect::<Vec<_>>();
    let mut tris = Vec::with_capacity(p.len() - 2);
    let extent = (0..2)
        .map(|j| {
            p.iter().map(|q| q[j]).fold(f64::NEG_INFINITY, f64::max)
                - p.iter().map(|q| q[j]).fold(f64::INFINITY, f64::min)
        })
        .fold(0., f64::max);
    let eps = extent * extent * 1e-12;
    let mut budget = 0usize;
    while ring.len() > 3 {
        let n = ring.len();
        let mut ear = None;
        for i in 0..n {
            let (a, b, c) = (ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]);
            if orient(p[a], p[b], p[c]) <= eps {
                continue;
            }
            let mut contains = false;
            for q in &ring {
                budget += 1;
                if budget > 8_000_000 {
                    return Err(Error::Complexity);
                }
                if *q == a || *q == b || *q == c {
                    continue;
                }
                let q = p[*q];
                if orient(p[a], p[b], q) >= -eps
                    && orient(p[b], p[c], q) >= -eps
                    && orient(p[c], p[a], q) >= -eps
                {
                    contains = true;
                    break;
                }
            }
            if !contains {
                ear = Some((i, [a, b, c]));
                break;
            }
        }
        let Some((i, t)) = ear else {
            return Err(Error::Degenerate);
        };
        tris.push(t);
        ring.remove(i);
    }
    let t = [ring[0], ring[1], ring[2]];
    if orient(p[t[0]], p[t[1]], p[t[2]]) <= eps {
        return Err(Error::Degenerate);
    }
    tris.push(t);
    let sum = tris
        .iter()
        .map(|t| orient(p[t[0]], p[t[1]], p[t[2]]) * 0.5)
        .sum::<f64>();
    let expected = area(p);
    if (sum - expected).abs() > expected * 1e-8 {
        return Err(Error::Topology);
    }
    Ok(tris)
}
impl Mesh {
    pub(crate) fn push(
        &mut self,
        face: [usize; 3],
        normals: [[f64; 3]; 3],
        uvs: [[f64; 2]; 3],
        region: Region,
    ) {
        self.faces.push(face);
        self.normals.push(normals);
        self.uvs.push(uvs);
        self.regions.push(region);
    }
    pub(crate) fn empty() -> Self {
        Self {
            vertices: vec![],
            faces: vec![],
            normals: vec![],
            uvs: vec![],
            regions: vec![],
        }
    }
    /// Every shared indexed edge paired with opposite winding; reject
    /// degeneracy and unused/duplicate face vertices, verify Euler=2 for
    /// simple profile. This is a single-shell prism, not a dielectric promise.
    pub fn validate_closed_prism(&self) -> Result<()> {
        self.validate_shell(2)
    }
    pub(crate) fn validate_shell(&self, euler: i64) -> Result<()> {
        if self.faces.is_empty()
            || self.vertices.len() > MAX_VERTICES
            || self.faces.len() > MAX_FACES
            || self.faces.len() != self.normals.len()
            || self.faces.len() != self.uvs.len()
            || self.faces.len() != self.regions.len()
        {
            return Err(Error::Complexity);
        }
        let mut edges = BTreeMap::<(usize, usize), (u8, i8)>::new();
        let mut faces = HashSet::new();
        let mut used = HashSet::new();
        for (i, t) in self.faces.iter().enumerate() {
            if t.iter().any(|j| *j >= self.vertices.len())
                || t[0] == t[1]
                || t[1] == t[2]
                || t[0] == t[2]
            {
                return Err(Error::Topology);
            }
            let mut key = *t;
            key.sort_unstable();
            if !faces.insert(key) {
                return Err(Error::Topology);
            }
            let p = t.map(|j| self.vertices[j].map(f64::from));
            let a = sub3(p[1], p[0]);
            let b = sub3(p[2], p[0]);
            let n = cross3(a, b);
            if dot3(n, n) <= 0. || !dot3(n, n).is_finite() {
                return Err(Error::Degenerate);
            }
            if self.normals[i].iter().any(|v| {
                !dot3(*v, *v).is_finite() || (dot3(*v, *v) - 1.).abs() > 1e-9 || dot3(*v, n) <= 0.
            }) || self.uvs[i].iter().flatten().any(|v| !v.is_finite())
            {
                return Err(Error::Topology);
            }
            for j in 0..3 {
                let (a, b) = (t[j], t[(j + 1) % 3]);
                used.insert(a);
                let e = edges.entry((a.min(b), a.max(b))).or_default();
                e.0 += 1;
                e.1 += if a < b { 1 } else { -1 };
                if e.0 > 2 || (e.0 == 2 && e.1 != 0) {
                    return Err(Error::Topology);
                }
            }
        }
        if edges.values().any(|e| *e != (2, 0))
            || used.len() != self.vertices.len()
            || self.vertices.len() as i64 - edges.len() as i64 + self.faces.len() as i64 != euler
        {
            return Err(Error::Topology);
        }
        Ok(())
    }
}
fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}
fn cross3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| a[i] * b[i]).sum()
}
fn unit(a: [f64; 3]) -> Result<[f64; 3]> {
    let l = dot3(a, a).sqrt();
    if !l.is_finite() || l < 1e-12 {
        return Err(Error::Degenerate);
    }
    Ok(a.map(|v| v / l))
}
/// Native indexed prism from evaluated Shape profile. Original XY remain
/// unchanged; extrusion extends toward negative Z like existing text. Face
/// corners carry region, normals and UV seam; no baked image/file.
pub fn extrude(contours: &[Path], depth: f64, tolerance: f64) -> Result<Mesh> {
    if contours.len() != 1 {
        return Err(Error::MultipleContours);
    }
    if !depth.is_finite() || !(0.1..=1000.).contains(&depth) {
        return Err(Error::InvalidDepth);
    }
    let p = simple_contour(&contours[0], tolerance)?;
    let cap = triangulate(&p)?;
    let n = p.len();
    if 2 * n > MAX_VERTICES || 4 * n - 4 > MAX_FACES {
        return Err(Error::Complexity);
    }
    let mut m = Mesh::empty();
    for z in [0., -depth as f32] {
        for q in &p {
            m.vertices.push([q[0] as f32, q[1] as f32, z]);
        }
    }
    let lo: [f64; 2] =
        std::array::from_fn(|j| p.iter().map(|q| q[j]).fold(f64::INFINITY, f64::min));
    let hi: [f64; 2] =
        std::array::from_fn(|j| p.iter().map(|q| q[j]).fold(f64::NEG_INFINITY, f64::max));
    let uv = |i: usize| std::array::from_fn(|j| (p[i][j] - lo[j]) / (hi[j] - lo[j]));
    for t in cap {
        m.push(t, [[0., 0., 1.]; 3], t.map(uv), Region::Front);
        m.push(
            [t[0] + n, t[2] + n, t[1] + n],
            [[0., 0., -1.]; 3],
            [uv(t[0]), uv(t[2]), uv(t[1])],
            Region::Back,
        );
    }
    let lengths: Vec<_> = (0..n).map(|i| distance(p[i], p[(i + 1) % n])).collect();
    let total = lengths.iter().sum::<f64>();
    let mut offset = 0.;
    for i in 0..n {
        let j = (i + 1) % n;
        let length = lengths[i];
        let d = sub(p[j], p[i]);
        let normal = [d[1] / length, -d[0] / length, 0.];
        let u0 = offset / total;
        offset += length;
        let u1 = offset / total;
        m.push(
            [i, i + n, j + n],
            [normal; 3],
            [[u0, 0.], [u0, 1.], [u1, 1.]],
            Region::Side,
        );
        m.push(
            [i, j + n, j],
            [normal; 3],
            [[u0, 0.], [u1, 1.], [u1, 0.]],
            Region::Side,
        );
    }
    m.validate_closed_prism()?;
    Ok(m)
}
/// Actual topology-preserving indexed midpoint tessellation: each triangle
/// becomes four and shared edges get one midpoint. No smoothing is claimed.
/// Keep region and independent face-corner UV/normal seams, interpolate
/// within each face. Useful before displacement; not Catmull-Clark/Loop.
pub fn subdivide_linear(input: &Mesh, levels: u8) -> Result<Mesh> {
    if !(1..=3).contains(&levels) {
        return Err(Error::InvalidSubdivision);
    }
    input.validate_closed_prism()?;
    let count = input
        .faces
        .len()
        .checked_mul(4usize.pow(levels as u32))
        .ok_or(Error::Complexity)?;
    if count > MAX_FACES {
        return Err(Error::Complexity);
    }
    let mut m = input.clone();
    for _ in 0..levels {
        let mut next = Mesh::empty();
        next.vertices = m.vertices.clone();
        let mut edge_mid = BTreeMap::<(usize, usize), usize>::new();
        for (i, t) in m.faces.iter().enumerate() {
            let mut indices = [t[0], t[1], t[2], 0, 0, 0];
            let (n, u) = (m.normals[i], m.uvs[i]);
            let mut normals = [n[0], n[1], n[2], [0.; 3], [0.; 3], [0.; 3]];
            let mut uv = [u[0], u[1], u[2], [0.; 2], [0.; 2], [0.; 2]];
            for (j, a, b) in [(3, 0, 1), (4, 1, 2), (5, 2, 0)] {
                let key = (t[a].min(t[b]), t[a].max(t[b]));
                let mid = [0, 1, 2].map(|k| {
                    ((f64::from(m.vertices[t[a]][k]) + f64::from(m.vertices[t[b]][k])) * 0.5) as f32
                });
                let id = if let Some(id) = edge_mid.get(&key) {
                    *id
                } else {
                    if next.vertices.len() >= MAX_VERTICES {
                        return Err(Error::Complexity);
                    }
                    let id = next.vertices.len();
                    next.vertices.push(mid);
                    edge_mid.insert(key, id);
                    id
                };
                indices[j] = id;
                normals[j] = unit(std::array::from_fn(|k| (n[a][k] + n[b][k]) * 0.5))?;
                uv[j] = midpoint(u[a], u[b]);
            }
            for tri in [[0, 3, 5], [3, 1, 4], [5, 4, 2], [3, 4, 5]] {
                next.push(
                    tri.map(|j| indices[j]),
                    tri.map(|j| normals[j]),
                    tri.map(|j| uv[j]),
                    m.regions[i],
                );
            }
        }
        next.validate_closed_prism()?;
        m = next;
    }
    Ok(m)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn polygon(points: &[Point], closed: bool) -> Path {
        let mut cubics = vec![];
        for w in points.windows(2) {
            cubics.push(Cubic {
                p0: w[0],
                p1: w[0],
                p2: w[1],
                p3: w[1],
            })
        }
        if closed {
            let a = *points.last().unwrap();
            let b = points[0];
            cubics.push(Cubic {
                p0: a,
                p1: a,
                p2: b,
                p3: b,
            });
        }
        Path { cubics, closed }
    }
    #[test]
    fn concave_prism_caps_winding_and_volume() {
        let points = [[0., 0.], [4., 0.], [4., 1.], [1., 1.], [1., 4.], [0., 4.]];
        let m = extrude(&[polygon(&points, true)], 3., 0.2).unwrap();
        assert_eq!(m.vertices.len(), 12);
        assert_eq!(m.faces.len(), 20);
        let volume = m
            .faces
            .iter()
            .map(|t| {
                let p = t.map(|i| m.vertices[i].map(f64::from));
                dot3(p[0], cross3(p[1], p[2])) / 6.
            })
            .sum::<f64>();
        assert!((volume - 21.).abs() < 1e-7);
        let front = m
            .faces
            .iter()
            .zip(&m.regions)
            .filter(|(_, r)| **r == Region::Front)
            .map(|(t, _)| {
                let q = t.map(|i| m.vertices[i]);
                orient(
                    [q[0][0] as f64, q[0][1] as f64],
                    [q[1][0] as f64, q[1][1] as f64],
                    [q[2][0] as f64, q[2][1] as f64],
                ) * 0.5
            })
            .sum::<f64>();
        assert!((front - 7.).abs() < 1e-7);
        let reversed: Vec<_> = points.iter().copied().rev().collect();
        assert_eq!(
            extrude(&[polygon(&reversed, true)], 3., 0.2)
                .unwrap()
                .faces
                .len(),
            20
        );
        let s = subdivide_linear(&m, 2).unwrap();
        assert_eq!(s.faces.len(), 320);
        assert!(s.vertices.len() < 960);
        let volume2 = s
            .faces
            .iter()
            .map(|t| {
                let p = t.map(|i| s.vertices[i].map(f64::from));
                dot3(p[0], cross3(p[1], p[2])) / 6.
            })
            .sum::<f64>();
        assert!((volume2 - volume).abs() < 1e-6);
    }
    #[test]
    fn refuses_open_trim_self_intersection_holes() {
        let a = polygon(&[[0., 0.], [3., 0.], [3., 3.]], false);
        assert_eq!(extrude(&[a], 1., 0.2), Err(Error::OpenOrTrimmed));
        let a = polygon(&[[0., 0.], [3., 3.], [0., 3.], [3., 0.]], true);
        assert_eq!(extrude(&[a], 1., 0.2), Err(Error::SelfIntersection));
        let a = polygon(&[[0., 0.], [4., 0.], [4., 4.], [0., 4.]], true);
        let b = polygon(&[[1., 1.], [2., 1.], [2., 2.], [1., 2.]], true);
        assert_eq!(extrude(&[a, b], 1., 0.2), Err(Error::MultipleContours));
    }
    #[test]
    fn curved_profile_and_bounded_subdivision() {
        let path = Path {
            closed: true,
            cubics: vec![Cubic {
                p0: [0., 0.],
                p1: [8., -4.],
                p2: [8., 4.],
                p3: [0., 0.],
            }],
        };
        // This closed teardrop has one cubic; flattened ring is valid, no
        // artificial straight chord across the curve.
        let m = extrude(&[path], 2., 0.1).unwrap();
        assert!(m.vertices.len() > 6);
        m.validate_closed_prism().unwrap();
        assert_eq!(subdivide_linear(&m, 0), Err(Error::InvalidSubdivision));
    }
}
