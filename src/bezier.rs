//! Closed cubic paths: triples of anchor, incoming control, outgoing control.
use crate::document::Shape;
pub fn cubic(a: [f64; 2], out: [f64; 2], input: [f64; 2], b: [f64; 2], t: f64) -> [f64; 2] {
    let u = 1. - t;
    std::array::from_fn(|i| {
        u * u * u * a[i] + 3. * u * u * t * out[i] + 3. * u * t * t * input[i] + t * t * t * b[i]
    })
}
pub fn polygon(shape: &Shape) -> Shape {
    let mut points = vec![];
    let vertices: Vec<_> = shape.points.chunks_exact(3).collect();
    for (i, a) in vertices.iter().enumerate() {
        let b = vertices[(i + 1) % vertices.len()];
        for step in 0..32 {
            points.push(cubic(a[0], a[2], b[1], b[0], step as f64 / 32.));
        }
    }
    Shape {
        kind: "polygon".into(),
        points,
    }
}

pub fn from_shape(shape: &Shape) -> Shape {
    if shape.kind == "bezier" {
        return shape.clone();
    }
    if shape.kind == "polygon" {
        return Shape {
            kind: "bezier".into(),
            points: shape.points.iter().flat_map(|p| [*p, *p, *p]).collect(),
        };
    }
    let a = shape.points[0];
    let b = shape.points[1];
    let x = a[0].min(b[0]);
    let y = a[1].min(b[1]);
    let w = (b[0] - a[0]).abs();
    let h = (b[1] - a[1]).abs();
    let points = if shape.kind == "ellipse" {
        let k = 0.5522847498307936;
        let rx = w / 2.;
        let ry = h / 2.;
        let cx = x + rx;
        let cy = y + ry;
        vec![
            [cx, y],
            [cx - k * rx, y],
            [cx + k * rx, y],
            [x + w, cy],
            [x + w, cy - k * ry],
            [x + w, cy + k * ry],
            [cx, y + h],
            [cx + k * rx, y + h],
            [cx - k * rx, y + h],
            [x, cy],
            [x, cy + k * ry],
            [x, cy - k * ry],
        ]
    } else {
        [[x, y], [x + w, y], [x + w, y + h], [x, y + h]]
            .into_iter()
            .flat_map(|p| [p, p, p])
            .collect()
    };
    Shape {
        kind: "bezier".into(),
        points,
    }
}
