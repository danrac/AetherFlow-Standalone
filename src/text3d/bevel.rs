//! Conservative contour inset: refuse collisions instead of changing glyph topology.
use super::{fail, triangle, Bevel, MeshGeometry, Point, Result};
fn inside(contours: &[Vec<Point>], evenodd: bool, p: Point) -> bool {
    let mut winding = 0;
    for c in contours {
        for (a, b) in c.iter().zip(c.iter().cycle().skip(1)).take(c.len()) {
            if a[1].min(b[1]) <= p[1] && p[1] < a[1].max(b[1]) {
                let x = a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]);
                if x > p[0] {
                    winding += if b[1] > a[1] { 1 } else { -1 };
                }
            }
        }
    }
    if evenodd {
        winding % 2 != 0
    } else {
        winding != 0
    }
}
fn cross(a: Point, b: Point) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1]]
}
fn area(c: &[Point]) -> f64 {
    c.iter()
        .zip(c.iter().cycle().skip(1))
        .take(c.len())
        .map(|(a, b)| cross(*a, *b))
        .sum()
}
fn intersects(a: Point, b: Point, c: Point, d: Point) -> bool {
    let (ab, cd) = (sub(b, a), sub(d, c));
    let det = cross(ab, cd);
    if det.abs() < 1e-9 {
        if cross(sub(c, a), ab).abs() > 1e-7 {
            return false;
        }
        return (0..2).all(|i| {
            a[i].min(b[i]) <= c[i].max(d[i]) + 1e-7 && c[i].min(d[i]) <= a[i].max(b[i]) + 1e-7
        });
    }
    let t = cross(sub(c, a), cd) / det;
    let u = cross(sub(c, a), ab) / det;
    (-1e-7..=1. + 1e-7).contains(&t) && (-1e-7..=1. + 1e-7).contains(&u)
}
#[allow(clippy::too_many_arguments)]
pub(super) fn build(
    contours: &[Vec<Point>],
    evenodd: bool,
    depth: f64,
    bevel: &Bevel,
    caps: &mut MeshGeometry,
    sides: &mut MeshGeometry,
    bevels: &mut MeshGeometry,
) -> Result<()> {
    let contours: Vec<Vec<Point>> = contours
        .iter()
        .map(|c| {
            let mut c = c.clone();
            c.dedup();
            if c.len() > 1 && c.first() == c.last() {
                c.pop();
            }
            c
        })
        .collect();
    let mut inset = vec![];
    let mut orientations = vec![];
    for c in &contours {
        if c.len() < 3 {
            return Err(fail(
                "Degenerate outline; reduce bevel width or change text",
            ));
        }
        let mut normals = vec![];
        let mut lefts = vec![];
        for (a, b) in c.iter().zip(c.iter().cycle().skip(1)).take(c.len()) {
            let d = sub(*b, *a);
            let len = d[0].hypot(d[1]);
            if len < 1e-7 {
                return Err(fail("Degenerate bevel edge"));
            }
            let n = [-d[1] / len, d[0] / len];
            let mid = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
            let left = inside(
                &contours,
                evenodd,
                [mid[0] + n[0] * 1e-5, mid[1] + n[1] * 1e-5],
            );
            let right = inside(
                &contours,
                evenodd,
                [mid[0] - n[0] * 1e-5, mid[1] - n[1] * 1e-5],
            );
            if left == right {
                return Err(fail(
                    "Overlapping/internal outlines need a union before beveling",
                ));
            }
            normals.push(n.map(|v| if left { v } else { -v }));
            lefts.push(left);
        }
        let mut next = vec![];
        for (i, _) in c.iter().enumerate() {
            let a = normals[(i + c.len() - 1) % c.len()];
            let b = normals[i];
            let denom = 1. + a[0] * b[0] + a[1] * b[1];
            if denom < 0.03125 {
                return Err(fail(
                    "Bevel corner too sharp; use a smaller/rounder outline",
                ));
            }
            let p = [
                c[i][0] + bevel.width * (a[0] + b[0]) / denom,
                c[i][1] + bevel.width * (a[1] + b[1]) / denom,
            ];
            if !inside(&contours, evenodd, p) {
                return Err(fail("Bevel exceeds a glyph stroke; reduce width"));
            }
            next.push(p);
        }
        if area(c) * area(&next) <= 0. {
            return Err(fail("Bevel collapses a contour; reduce width"));
        }
        // Every inset edge must keep its original direction; catches narrow collapsed strokes.
        for (i, _) in c.iter().enumerate() {
            let j = (i + 1) % c.len();
            let a = sub(c[j], c[i]);
            let b = sub(next[j], next[i]);
            if a[0] * b[0] + a[1] * b[1] <= 1e-8 {
                return Err(fail("Bevel reverses an edge; reduce width"));
            }
        }
        inset.push(next);
        orientations.push(lefts);
    }
    // Nested loops can swap containment without crossing; preserve each filled side.
    for (ci, c) in inset.iter().enumerate() {
        for (i, _) in c.iter().enumerate() {
            let a = c[i];
            let b = c[(i + 1) % c.len()];
            let d = sub(b, a);
            let len = d[0].hypot(d[1]);
            let n = [-d[1] / len * 1e-5, d[0] / len * 1e-5];
            let mid = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
            if inside(&inset, evenodd, [mid[0] + n[0], mid[1] + n[1]]) != orientations[ci][i]
                || inside(&inset, evenodd, [mid[0] - n[0], mid[1] - n[1]]) == orientations[ci][i]
            {
                return Err(fail("Bevel reverses glyph containment; reduce width"));
            }
        }
    }
    let edges: Vec<_> = inset
        .iter()
        .enumerate()
        .flat_map(|(ci, c)| {
            c.iter()
                .enumerate()
                .map(move |(i, p)| (ci, i, *p, c[(i + 1) % c.len()]))
        })
        .collect();
    for (k, &(ci, i, a, b)) in edges.iter().enumerate() {
        for &(cj, j, c, d) in &edges[k + 1..] {
            if ci == cj && (j == (i + 1) % inset[ci].len() || i == (j + 1) % inset[ci].len()) {
                continue;
            }
            if intersects(a, b, c, d) {
                return Err(fail("Bevel contours collide; reduce width"));
            }
        }
    }
    super::tessellate(&inset, evenodd, depth, caps, &mut (vec![], vec![]))?;
    for (ci, c) in contours.iter().enumerate() {
        for (i, _) in c.iter().enumerate() {
            let j = (i + 1) % c.len();
            let left = orientations[ci][i];
            let point = |k: usize, t: f64, back: bool| {
                let q = bevel.sample(t);
                let xy = std::array::from_fn::<_, 2, _>(|a| {
                    inset[ci][k][a] * (1. - q[1]) + c[k][a] * q[1]
                });
                [
                    xy[0],
                    xy[1],
                    if back {
                        -depth + bevel.depth * q[0]
                    } else {
                        -bevel.depth * q[0]
                    },
                ]
            };
            let strip = |mesh: &mut MeshGeometry,
                         a: [f64; 3],
                         b: [f64; 3],
                         c: [f64; 3],
                         d: [f64; 3],
                         reverse: bool|
             -> Result<()> {
                for mut f in [[a, b, c], [a, c, d]] {
                    if reverse {
                        f.swap(1, 2);
                    }
                    triangle(mesh, f)?;
                }
                Ok(())
            };
            for back in [false, true] {
                for step in 0..bevel.segments {
                    let t = step as f64 / bevel.segments as f64;
                    let u = (step + 1) as f64 / bevel.segments as f64;
                    strip(
                        bevels,
                        point(i, t, back),
                        point(j, t, back),
                        point(j, u, back),
                        point(i, u, back),
                        left ^ back,
                    )?;
                }
            }
            strip(
                sides,
                point(i, 1., false),
                point(j, 1., false),
                point(j, 1., true),
                point(i, 1., true),
                left,
            )?;
        }
    }
    Ok(())
}
