//! Rasterize vector geometry at the final composition resolution with edge coverage.
use crate::{
    document::{Layer, Shape},
    parenting::Matrix,
};
use resvg::tiny_skia::{FillRule, Mask, Path, PathBuilder, Rect, Transform};
fn path(shape: &Shape) -> Option<Path> {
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
pub fn mask(
    layer: &Layer,
    size: [f64; 2],
    matrix: Matrix,
    width: u32,
    height: u32,
) -> Option<Mask> {
    if layer.shape.is_none() && !layer.masks.iter().any(|m| m.enabled) {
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
    for m in layer.masks.iter().filter(|m| m.enabled) {
        let mut input = Mask::new(width * 4, height * 4)?;
        if let Some(path) = path(&m.shape) {
            input.fill_path(&path, FillRule::EvenOdd, true, tr);
        }
        if m.inverted {
            input.invert();
        }
        for (a, b) in result.data_mut().iter_mut().zip(input.data()) {
            *a = ((*a as u16 * *b as u16 + 127) / 255) as u8;
        }
    }
    let mut output = Mask::new(width, height)?;
    for y in 0..height {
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
