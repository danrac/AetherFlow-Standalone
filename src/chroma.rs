//! Green/blue chromaticity key; analysis in sRGB, compositing in premultiplied linear RGB.
use crate::{document::Effect, effects::parameter, render::Image};
pub fn parameters() -> Vec<(&'static str, &'static str, f64, f64, f64)> {
    vec![
        ("screenR", "Screen R (sRGB)", 0., 0., 1.),
        ("screenG", "Screen G (sRGB)", 1., 0., 1.),
        ("screenB", "Screen B (sRGB)", 0., 0., 1.),
        ("similarity", "Similarity", 0.12, 0., 1.),
        ("softness", "Softness", 0.12, 0.0001, 1.),
        ("black", "Clip black", 0., 0., 1.),
        ("white", "Clip white", 1., 0., 1.),
        ("gamma", "Matte gamma", 1., 0.1, 10.),
        ("grow", "Grow / shrink px", 0., -16., 16.),
        ("feather", "Feather radius px", 0., 0., 16.),
        ("despill", "Despill amount", 0.75, 0., 1.),
        ("balance", "Despill balance", 1., 0., 1.),
    ]
}
pub fn encoded(v: f32) -> f32 {
    if v <= 0.0031308 {
        v.max(0.) * 12.92
    } else {
        1.055 * v.powf(1. / 2.4) - 0.055
    }
}
pub fn straight(p: [f32; 4]) -> [f32; 3] {
    if p[3] <= 1e-8 {
        [0.; 3]
    } else {
        [p[0] / p[3], p[1] / p[3], p[2] / p[3]]
    }
}
fn normalize(c: [f32; 3]) -> [f32; 3] {
    let sum = (c[0] + c[1] + c[2]).max(1e-6);
    [c[0] / sum, c[1] / sum, c[2] / sum]
}
pub fn raw(p: [f32; 4], e: &Effect) -> f32 {
    if e.kind == "luma_key" {
        return crate::luma::raw(p, e);
    }
    if p[3] <= 1e-8 {
        return 0.;
    }
    let rgb = straight(p).map(encoded);
    if rgb.iter().sum::<f32>() < 1e-5 {
        return 1.;
    }
    let c = normalize(rgb);
    let s = normalize([
        parameter(e, "screenR") as f32,
        parameter(e, "screenG") as f32,
        parameter(e, "screenB") as f32,
    ]);
    let d = c
        .iter()
        .zip(s)
        .map(|(a, b)| (a - b).powi(2))
        .sum::<f32>()
        .sqrt();
    let t = ((d - parameter(e, "similarity") as f32) / (parameter(e, "softness") as f32).max(1e-4))
        .clamp(0., 1.);
    t * t * (3. - 2. * t)
}
pub fn shape(m: f32, e: &Effect) -> f32 {
    let a = parameter(e, "black") as f32;
    let b = parameter(e, "white") as f32;
    ((m - a.min(b)) / (a - b).abs().max(1e-4))
        .clamp(0., 1.)
        .powf(1. / parameter(e, "gamma") as f32)
}
fn filter(input: &[f32], w: usize, h: usize, r: usize, axis: usize, mode: i32) -> Vec<f32> {
    if r == 0 {
        return input.to_vec();
    }
    let mut out = vec![0.; input.len()];
    for y in 0..h {
        for x in 0..w {
            let mut value: f32 = if mode < 0 { 1. } else { 0. };
            for k in -(r as i32)..=r as i32 {
                let (xx, yy) = if axis == 0 {
                    ((x as i32 + k).clamp(0, w as i32 - 1) as usize, y)
                } else {
                    (x, (y as i32 + k).clamp(0, h as i32 - 1) as usize)
                };
                let v = input[yy * w + xx];
                value = if mode < 0 {
                    value.min(v)
                } else if mode > 0 {
                    value.max(v)
                } else {
                    value + v
                };
            }
            out[y * w + x] = if mode == 0 {
                value / (2 * r + 1) as f32
            } else {
                value
            };
        }
    }
    out
}
pub fn mattes(image: &Image, e: &Effect) -> (Vec<f32>, Vec<f32>) {
    let raw: Vec<_> = image.pixels.iter().map(|p| raw(*p, e)).collect();
    let mut m: Vec<_> = raw.iter().map(|v| shape(*v, e)).collect();
    let grow = parameter(e, "grow").round() as i32;
    let feather = parameter(e, "feather").round() as usize;
    for axis in 0..2 {
        m = filter(
            &m,
            image.width as usize,
            image.height as usize,
            grow.unsigned_abs() as usize,
            axis,
            grow.signum(),
        );
    }
    for axis in 0..2 {
        m = filter(
            &m,
            image.width as usize,
            image.height as usize,
            feather,
            axis,
            0,
        );
    }
    (raw, m)
}
pub fn finish(p: [f32; 4], raw: f32, m: f32, e: &Effect) -> [f32; 4] {
    let mut c = straight(p);
    let axis = if parameter(e, "screenB") > parameter(e, "screenG") {
        2
    } else {
        1
    };
    let others = if axis == 1 {
        [c[0], c[2]]
    } else {
        [c[0], c[1]]
    };
    let balance = parameter(e, "balance") as f32;
    let target =
        (others[0] + others[1]) * 0.5 * (1. - balance) + others[0].max(others[1]) * balance;
    let excess = (c[axis] - target).max(0.);
    c[axis] -= excess * parameter(e, "despill") as f32 * (1. - raw);
    let alpha = p[3] * m;
    let keyed = [c[0] * alpha, c[1] * alpha, c[2] * alpha, alpha];
    let mix = e.amount as f32;
    std::array::from_fn(|i| p[i] * (1. - mix) + keyed[i] * mix)
}
pub fn apply_cpu(image: &mut Image, e: &Effect) {
    if !e.enabled || e.amount == 0. {
        return;
    }
    let (raw, matte) = mattes(image, e);
    for ((p, r), m) in image.pixels.iter_mut().zip(raw).zip(matte) {
        *p = finish(*p, r, m, e);
    }
}
pub fn diagnostic(image: &Image, e: &Effect, mode: &str) -> Image {
    let mut out = image.clone();
    let (raw, matte) = mattes(image, e);
    for (i, p) in out.pixels.iter_mut().enumerate() {
        *p = match mode {
            "Raw matte" => [raw[i], raw[i], raw[i], 1.],
            "Refined matte" => [matte[i], matte[i], matte[i], 1.],
            "Despill" => {
                let corrected = finish(image.pixels[i], raw[i], 1., e);
                let c = straight(corrected);
                [c[0], c[1], c[2], 1.]
            }
            _ => finish(image.pixels[i], raw[i], matte[i], e),
        };
    }
    out
}
