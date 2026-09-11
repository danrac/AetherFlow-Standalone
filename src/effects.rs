//! Deterministic composition-space image effects, applied in stack order.
use crate::{document::Effect, render::Image};
pub const CATALOG: &[(&str, &str, &str)] = &[
    ("blur", "Blur", "Blur & Glow"),
    ("glow", "Glow", "Blur & Glow"),
    ("gradient", "Gradient", "Generate"),
    ("turbulence_noise", "Turbulence Noise", "Generate"),
    ("voronoi", "Voronoi Noise", "Generate"),
    ("particles", "Particles", "Generate"),
    ("turbulence_distort", "Turbulent Displace", "Distort"),
    ("wave", "Wave", "Distort"),
    ("fractal_distort", "Fractal Displace", "Distort"),
    ("exposure", "Exposure", "Color"),
    ("contrast", "Contrast", "Color"),
    ("saturation", "Saturation", "Color"),
    ("hue", "Hue", "Color"),
    ("grayscale", "Grayscale", "Color"),
    ("invert", "Invert", "Color"),
];
pub fn spatial(e: &Effect) -> bool {
    ![
        "exposure",
        "invert",
        "grayscale",
        "contrast",
        "saturation",
        "hue",
    ]
    .contains(&e.kind.as_str())
}
pub fn extended(e: &Effect) -> bool {
    !["exposure", "invert", "grayscale"].contains(&e.kind.as_str())
}
pub fn range(kind: &str) -> std::ops::RangeInclusive<f64> {
    match kind {
        "exposure" => -8.0..=8.,
        "blur" => 0.0..=100.,
        "glow" => 0.0..=5.,
        "particles" => 0.0..=500.,
        "turbulence_distort" | "wave" | "fractal_distort" => 0.0..=200.,
        "contrast" | "saturation" => 0.0..=3.,
        "hue" => -180.0..=180.,
        _ => 0.0..=1.,
    }
}
pub fn default_effect(kind: &str) -> Effect {
    Effect {
        kind: kind.into(),
        enabled: true,
        amount: match kind {
            "exposure" | "hue" => 0.,
            "blur" => 8.,
            "particles" => 80.,
            "turbulence_distort" | "wave" | "fractal_distort" => 20.,
            _ => 1.,
        },
        params: Default::default(),
    }
}
/// (id, label, default, minimum, maximum)
pub fn parameters(kind: &str) -> Vec<(&'static str, &'static str, f64, f64, f64)> {
    match kind {
        "glow" => vec![
            ("radius", "Radius", 12., 0., 100.),
            ("threshold", "Threshold", 0.6, 0., 1.),
        ],
        "gradient" => vec![
            ("angle", "Angle", 0., -360., 360.),
            ("redA", "Start R", 0.1, 0., 1.),
            ("greenA", "Start G", 0.05, 0., 1.),
            ("blueA", "Start B", 0.3, 0., 1.),
            ("redB", "End R", 0.9, 0., 1.),
            ("greenB", "End G", 0.5, 0., 1.),
            ("blueB", "End B", 1., 0., 1.),
        ],
        "particles" => vec![
            ("size", "Size", 3., 1., 30.),
            ("speed", "Speed", 40., -500., 500.),
            ("seed", "Seed", 1., 0., 65535.),
        ],
        "turbulence_noise" | "voronoi" | "turbulence_distort" | "fractal_distort" | "wave" => vec![
            ("scale", "Scale", 70., 2., 1000.),
            ("speed", "Evolution", 0.2, -10., 10.),
            ("seed", "Seed", 1., 0., 65535.),
        ],
        _ => vec![],
    }
}
fn parameter(e: &Effect, name: &str) -> f64 {
    e.params.get(name).copied().unwrap_or_else(|| {
        parameters(&e.kind)
            .iter()
            .find(|p| p.0 == name)
            .map_or(0., |p| p.2)
    })
}
pub fn valid(e: &Effect) -> bool {
    CATALOG.iter().any(|c| c.0 == e.kind)
        && e.amount.is_finite()
        && range(&e.kind).contains(&e.amount)
        && e.params.iter().all(|(k, v)| {
            v.is_finite()
                && parameters(&e.kind)
                    .iter()
                    .any(|p| p.0 == k && (p.3..=p.4).contains(v))
        })
}
fn hash(x: i64, y: i64, seed: u64) -> f64 {
    let mut n = (x as u64).wrapping_mul(0x9e3779b97f4a7c15)
        ^ (y as u64).wrapping_mul(0xbf58476d1ce4e5b9)
        ^ seed;
    n = (n ^ (n >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    n = (n ^ (n >> 27)).wrapping_mul(0x94d049bb133111eb);
    ((n ^ (n >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}
fn noise(x: f64, y: f64, seed: u64) -> f64 {
    let ix = x.floor() as i64;
    let iy = y.floor() as i64;
    let smooth = |v: f64| v * v * (3. - 2. * v);
    let a = smooth(x - x.floor());
    let b = smooth(y - y.floor());
    (hash(ix, iy, seed) * (1. - a) + hash(ix + 1, iy, seed) * a) * (1. - b)
        + (hash(ix, iy + 1, seed) * (1. - a) + hash(ix + 1, iy + 1, seed) * a) * b
}
fn fractal(x: f64, y: f64, seed: u64) -> f64 {
    (noise(x, y, seed)
        + noise(x * 2., y * 2., seed + 1) * 0.5
        + noise(x * 4., y * 4., seed + 2) * 0.25
        + noise(x * 8., y * 8., seed + 3) * 0.125)
        / 1.875
}
pub(crate) fn pixel(p: &[[f32; 4]], w: usize, h: usize, x: f64, y: f64) -> [f32; 4] {
    let ix = x.floor() as i64;
    let iy = y.floor() as i64;
    let fx = (x - x.floor()) as f32;
    let fy = (y - y.floor()) as f32;
    let mut result = [0.; 4];
    for (dx, dy, weight) in [
        (0, 0, (1. - fx) * (1. - fy)),
        (1, 0, fx * (1. - fy)),
        (0, 1, (1. - fx) * fy),
        (1, 1, fx * fy),
    ] {
        let x = ix + dx;
        let y = iy + dy;
        if x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h {
            for (c, v) in result.iter_mut().enumerate() {
                *v += p[y as usize * w + x as usize][c] * weight;
            }
        }
    }
    result
}
fn blur(p: &[[f32; 4]], w: usize, h: usize, r: usize) -> Vec<[f32; 4]> {
    if r == 0 {
        return p.to_vec();
    }
    let mut temp = vec![[0.; 4]; p.len()];
    let mut out = temp.clone();
    let divisor = (2 * r + 1) as f32;
    for y in 0..h {
        let mut sum = [0.; 4];
        for x in 0..=r.min(w - 1) {
            for (c, s) in sum.iter_mut().enumerate() {
                *s += p[y * w + x][c];
            }
        }
        for x in 0..w {
            for c in 0..4 {
                temp[y * w + x][c] = sum[c] / divisor;
                if x >= r {
                    sum[c] -= p[y * w + x - r][c];
                }
                if x + r + 1 < w {
                    sum[c] += p[y * w + x + r + 1][c];
                }
            }
        }
    }
    for x in 0..w {
        let mut sum = [0.; 4];
        for y in 0..=r.min(h - 1) {
            for (c, s) in sum.iter_mut().enumerate() {
                *s += temp[y * w + x][c];
            }
        }
        for y in 0..h {
            for c in 0..4 {
                out[y * w + x][c] = sum[c] / divisor;
                if y >= r {
                    sum[c] -= temp[(y - r) * w + x][c];
                }
                if y + r + 1 < h {
                    sum[c] += temp[(y + r + 1) * w + x][c];
                }
            }
        }
    }
    out
}
pub fn apply(image: &mut Image, effects: &[Effect]) {
    let w = image.width as usize;
    let h = image.height as usize;
    let time = image.time.seconds();
    for e in effects.iter().filter(|e| e.enabled) {
        match e.kind.as_str() {
            "blur" => {
                image.pixels = blur(&image.pixels, w, h, e.amount.round() as usize);
            }
            "glow" => {
                let threshold = parameter(e, "threshold") as f32;
                let bright: Vec<_> = image
                    .pixels
                    .iter()
                    .map(|p| {
                        if p[0] * 0.2126 + p[1] * 0.7152 + p[2] * 0.0722 > threshold * p[3] {
                            *p
                        } else {
                            [0.; 4]
                        }
                    })
                    .collect();
                let glow = blur(&bright, w, h, parameter(e, "radius").round() as usize);
                for (p, g) in image.pixels.iter_mut().zip(glow) {
                    let a = (p[3] + g[3] * e.amount as f32).min(1.);
                    for c in 0..3 {
                        p[c] = (p[c] + g[c] * e.amount as f32).min(a);
                    }
                    p[3] = a;
                }
            }
            "gradient" | "turbulence_noise" | "voronoi" => {
                let scale = parameter(e, "scale").max(1.);
                let phase = time * parameter(e, "speed");
                let seed = parameter(e, "seed") as u64;
                let angle = parameter(e, "angle").to_radians();
                let (s, c) = angle.sin_cos();
                let extent = (w as f64 * c.abs() + h as f64 * s.abs()).max(1.);
                let start = ["redA", "greenA", "blueA"].map(|k| parameter(e, k));
                let end = ["redB", "greenB", "blueB"].map(|k| parameter(e, k));
                for y in 0..h {
                    for x in 0..w {
                        let p = &mut image.pixels[y * w + x];
                        let v = if e.kind == "gradient" {
                            (((x as f64 - w as f64 / 2.) * c + (y as f64 - h as f64 / 2.) * s)
                                / extent
                                + 0.5)
                                .clamp(0., 1.)
                        } else if e.kind == "voronoi" {
                            let nx = x as f64 / scale + phase;
                            let ny = y as f64 / scale;
                            let ix = nx.floor() as i64;
                            let iy = ny.floor() as i64;
                            let mut distance = f64::INFINITY;
                            for dy in -1..=1 {
                                for dx in -1..=1 {
                                    let px = (ix + dx) as f64 + hash(ix + dx, iy + dy, seed);
                                    let py = (iy + dy) as f64 + hash(ix + dx, iy + dy, seed + 19);
                                    distance = distance.min((nx - px).hypot(ny - py));
                                }
                            }
                            distance.min(1.)
                        } else {
                            fractal(x as f64 / scale + phase, y as f64 / scale, seed)
                        };
                        let color = if e.kind == "gradient" {
                            [0, 1, 2].map(|i| start[i] * (1. - v) + end[i] * v)
                        } else {
                            [v; 3]
                        };
                        for channel in 0..3 {
                            p[channel] = p[channel] * (1. - e.amount as f32)
                                + color[channel] as f32 * p[3] * e.amount as f32;
                        }
                    }
                }
            }
            "particles" => {
                let source = image.pixels.clone();
                image.pixels.fill([0.; 4]);
                let seed = parameter(e, "seed") as u64;
                let radius = parameter(e, "size");
                for i in 0..e.amount.round() as i64 {
                    let cx = hash(i, 0, seed) * w as f64;
                    let cy = (hash(i, 1, seed) * h as f64 + time * parameter(e, "speed"))
                        .rem_euclid(h as f64);
                    for y in ((cy - radius).floor().max(0.) as usize)
                        ..((cy + radius + 1.).ceil().min(h as f64) as usize)
                    {
                        for x in ((cx - radius).floor().max(0.) as usize)
                            ..((cx + radius + 1.).ceil().min(w as f64) as usize)
                        {
                            let a = (radius + 0.5
                                - (x as f64 + 0.5 - cx).hypot(y as f64 + 0.5 - cy))
                            .clamp(0., 1.) as f32
                                * source[y * w + x][3];
                            let p = &mut image.pixels[y * w + x];
                            for v in p {
                                *v = a + *v * (1. - a);
                            }
                        }
                    }
                }
            }
            "wave" | "turbulence_distort" | "fractal_distort" => {
                let source = image.pixels.clone();
                let scale = parameter(e, "scale");
                let phase = time * parameter(e, "speed");
                let seed = parameter(e, "seed") as u64;
                for y in 0..h {
                    for x in 0..w {
                        let nx = x as f64 / scale;
                        let ny = y as f64 / scale;
                        let (dx, dy) = if e.kind == "wave" {
                            ((ny * std::f64::consts::TAU + phase).sin(), 0.)
                        } else if e.kind == "fractal_distort" {
                            (
                                fractal(nx + phase, ny, seed) * 2. - 1.,
                                fractal(nx, ny + phase, seed + 31) * 2. - 1.,
                            )
                        } else {
                            (
                                noise(nx + phase, ny, seed) * 2. - 1.,
                                noise(nx, ny + phase, seed + 31) * 2. - 1.,
                            )
                        };
                        image.pixels[y * w + x] = pixel(
                            &source,
                            w,
                            h,
                            x as f64 + dx * e.amount,
                            y as f64 + dy * e.amount,
                        );
                    }
                }
            }
            _ => {
                for p in &mut image.pixels {
                    let a = p[3] as f64;
                    let mut color = if a > 0. {
                        [p[0] as f64 / a, p[1] as f64 / a, p[2] as f64 / a, a]
                    } else {
                        [0.; 4]
                    };
                    crate::evaluate::effects(&mut color, std::slice::from_ref(e));
                    for c in 0..3 {
                        p[c] = (color[c] * a) as f32;
                    }
                }
            }
        }
    }
}
