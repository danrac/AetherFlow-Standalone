//! Nine-coefficient diffuse irradiance from a linear latitude/longitude source.
use crate::{
    document::{Document, Time},
    error, media, Result,
};
use serde::{Deserialize, Serialize};
#[cfg(test)]
thread_local! {
    static CPU_ENVIRONMENT_SAMPLE_WORK: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn reset_cpu_environment_sample_work() {
    CPU_ENVIRONMENT_SAMPLE_WORK.with(|count| count.set(0));
}

#[cfg(test)]
pub(crate) fn cpu_environment_sample_work() -> u64 {
    CPU_ENVIRONMENT_SAMPLE_WORK.with(std::cell::Cell::get)
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Environment {
    pub source: String,
    pub intensity: f64,
    pub rotation: f64,
    /// Environment reflection strength; zero preserves older projects.
    #[serde(default, skip_serializing_if = "zero")]
    pub reflections: f64,
}
fn zero(value: &f64) -> bool {
    *value == 0.
}
pub type Coefficients = [[f64; 3]; 9];
pub fn basis([x, y, z]: [f64; 3]) -> [f64; 9] {
    [
        0.28209479177387814,
        0.4886025119029199 * y,
        0.4886025119029199 * z,
        0.4886025119029199 * x,
        1.0925484305920792 * x * y,
        1.0925484305920792 * y * z,
        0.31539156525252005 * (3. * z * z - 1.),
        1.0925484305920792 * x * z,
        0.5462742152960396 * (x * x - y * y),
    ]
}
/// Fixed bounded solid-angle quadrature; source colors are straight linear RGB.
pub fn project(sample: impl Fn(f64, f64) -> [f64; 3], rotation: f64) -> Coefficients {
    let mut result = [[0.; 3]; 9];
    let (s, c) = rotation.to_radians().sin_cos();
    for y in 0..32 {
        let v = (y as f64 + 0.5) / 32.;
        let theta = v * std::f64::consts::PI;
        let weight = ((y as f64 / 32. * std::f64::consts::PI).cos()
            - ((y + 1) as f64 / 32. * std::f64::consts::PI).cos())
            * std::f64::consts::TAU
            / 64.;
        for x in 0..64 {
            let u = (x as f64 + 0.5) / 64.;
            let phi = (u - 0.5) * std::f64::consts::TAU;
            let direction = [
                theta.sin() * phi.sin(),
                -theta.cos(),
                theta.sin() * phi.cos(),
            ];
            let direction = [
                direction[0] * c + direction[2] * s,
                direction[1],
                direction[2] * c - direction[0] * s,
            ];
            let b = basis(direction);
            let rgb = sample(u, v);
            for i in 0..9 {
                let convolution = if i == 0 {
                    1.
                } else if i < 4 {
                    2. / 3.
                } else {
                    0.25
                };
                for (j, value) in rgb.iter().enumerate() {
                    result[i][j] += value.max(0.) * b[i] * weight * convolution;
                }
            }
        }
    }
    result
}
pub fn evaluate(coefficients: &Coefficients, normal: [f64; 3], view: [f64; 3]) -> [f64; 3] {
    let length = normal.iter().map(|v| v * v).sum::<f64>().sqrt().max(1e-12);
    let mut n = normal.map(|v| v / length);
    if n.iter().zip(view).map(|(a, b)| a * b).sum::<f64>() < 0. {
        n = n.map(|v| -v);
    }
    let b = basis(n);
    std::array::from_fn(|c| {
        (0..9)
            .map(|i| coefficients[i][c] * b[i])
            .sum::<f64>()
            .max(0.)
    })
}
pub fn validate(doc: &Document, environment: &Environment) -> Result<()> {
    if !doc
        .required_features
        .iter()
        .any(|f| f == "environment-lighting.v1")
        || !environment.intensity.is_finite()
        || !(0. ..=100.).contains(&environment.intensity)
        || !environment.reflections.is_finite()
        || !(0. ..=100.).contains(&environment.reflections)
        || (environment.reflections > 0.
            && !doc
                .required_features
                .iter()
                .any(|f| f == "environment-reflections.v1"))
        || !environment.rotation.is_finite()
        || environment.rotation.abs() > 36000.
        || !doc
            .assets
            .iter()
            .any(|a| a.id == environment.source && a.kind == "image")
    {
        return Err(error(
            "INVALID_VALUE",
            "environment",
            "Environment requires a still image item, environment-lighting.v1, intensity 0–100 and finite yaw within ±36000 degrees",
        ));
    }
    Ok(())
}
pub fn load(doc: &Document) -> Result<Coefficients> {
    Ok(load_scene(doc)?.0)
}
pub fn load_scene(doc: &Document) -> Result<(Coefficients, Option<ReflectionMap>)> {
    let passes = crate::scene_render_settings::effective(doc);
    if !passes.environment_diffuse && !passes.environment_reflections { return Ok(([[0.;3];9], None)); }
    let Some(environment) = crate::lighting::light(doc).environment else {
        return Ok(([[0.; 3]; 9], None));
    };
    validate(doc, &environment)?;
    let item = doc
        .assets
        .iter()
        .find(|a| a.id == environment.source)
        .unwrap();
    let image = media::raster(item, Time::new(0, 1)?)?;
    let (w, h) = (image.width as usize, image.height as usize);
    if w == 0 || h == 0 || w * h > 16_777_216 {
        return Err(error(
            "LIMIT_EXCEEDED",
            "environment",
            "Environment decode is bounded to 16M pixels",
        ));
    }
    // `project` evaluates a fixed 64x32 lat-long quadrature against this CPU
    // decoded image. Count the samples here so renderer tests can distinguish
    // GPU environment loading from a hidden CPU reflection/SH preparation.
    #[cfg(test)]
    if passes.environment_diffuse { CPU_ENVIRONMENT_SAMPLE_WORK.with(|count| {
        count.set(count.get().saturating_add(64 * 32));
    }); }
    let pixel = |x: usize, y: usize| -> [f64; 3] {
        let i = y * w + x;
        if let Some(linear) = &image.linear {
            std::array::from_fn(|c| linear[i][c] as f64 * linear[i][3] as f64)
        } else {
            std::array::from_fn(|c| {
                let v = image.rgba[i * 4 + c] as f64 / 255.;
                let v = if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                };
                v * image.rgba[i * 4 + 3] as f64 / 255.
            })
        }
    };
    let sample = |u: f64, v: f64| {
        let x = u * w as f64 - 0.5;
        let y = v * h as f64 - 0.5;
        let ix = x.floor() as i64;
        let iy = y.floor() as i64;
        let fx = x - x.floor();
        let fy = y - y.floor();
        let mut rgb = [0.; 3];
        for (dx, dy, weight) in [
            (0, 0, (1. - fx) * (1. - fy)),
            (1, 0, fx * (1. - fy)),
            (0, 1, (1. - fx) * fy),
            (1, 1, fx * fy),
        ] {
            let p = pixel(
                (ix + dx).rem_euclid(w as i64) as usize,
                (iy + dy).clamp(0, h as i64 - 1) as usize,
            );
            for c in 0..3 {
                rgb[c] += p[c] * weight;
            }
        }
        rgb
    };
    let mut coefficients = if passes.environment_diffuse { project(sample, environment.rotation) } else { [[0.;3];9] };
    for value in coefficients.iter_mut().flatten() {
        *value *= environment.intensity;
        if !value.is_finite() || value.abs() > 1e20 {
            return Err(error(
                "INVALID_VALUE",
                "environment",
                "Nonfinite or unsupported environment radiance",
            ));
        }
    }
    let reflection = if passes.environment_reflections && environment.reflections > 0. {
        Some(ReflectionMap::new(
            sample,
            environment.rotation,
            environment.intensity * environment.reflections,
        )?)
    } else {
        None
    };
    Ok((coefficients, reflection))
}

/// Bounded linear-radiance latitude/longitude mip chain. Roughness selects a
/// spatial box-filter level, an explicit preview approximation (not GGX IBL).
pub struct ReflectionMap {
    pub pixels: Vec<[f32; 4]>,
    pub rotation: f64,
}
impl ReflectionMap {
    pub const WIDTH: usize = 256;
    pub const HEIGHT: usize = 128;
    pub const LAST_LEVEL: usize = 8;
    pub fn new(
        sample: impl Fn(f64, f64) -> [f64; 3],
        rotation: f64,
        strength: f64,
    ) -> Result<Self> {
        if !rotation.is_finite() || !strength.is_finite() || strength < 0. {
            return Err(error(
                "INVALID_VALUE",
                "environment",
                "Invalid reflection settings",
            ));
        }
        #[cfg(test)]
        CPU_ENVIRONMENT_SAMPLE_WORK.with(|count| {
            count.set(
                count
                    .get()
                    .saturating_add((Self::WIDTH * Self::HEIGHT) as u64),
            );
        });
        let mut pixels = Vec::with_capacity(43691);
        for y in 0..Self::HEIGHT {
            for x in 0..Self::WIDTH {
                let rgb = sample(
                    (x as f64 + 0.5) / Self::WIDTH as f64,
                    (y as f64 + 0.5) / Self::HEIGHT as f64,
                );
                if rgb.iter().any(|v| !v.is_finite()) {
                    return Err(error(
                        "INVALID_VALUE",
                        "environment",
                        "Nonfinite reflection input",
                    ));
                }
                let rgb = rgb.map(|v| v.max(0.) * strength);
                if rgb.iter().any(|v| !v.is_finite() || *v > 1e20) {
                    return Err(error(
                        "INVALID_VALUE",
                        "environment",
                        "Unsupported reflection radiance",
                    ));
                }
                pixels.push([rgb[0] as f32, rgb[1] as f32, rgb[2] as f32, 1.]);
            }
        }
        let (mut w, mut h, mut offset) = (Self::WIDTH, Self::HEIGHT, 0);
        while w > 1 || h > 1 {
            let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
            #[cfg(test)]
            CPU_ENVIRONMENT_SAMPLE_WORK.with(|count| {
                count.set(count.get().saturating_add((nw * nh) as u64));
            });
            for y in 0..nh {
                for x in 0..nw {
                    let value = std::array::from_fn(|c| {
                        (0..2)
                            .flat_map(|dy| (0..2).map(move |dx| (dx, dy)))
                            .map(|(dx, dy)| {
                                pixels[offset
                                    + ((y * 2 + dy).min(h - 1)) * w
                                    + (x * 2 + dx).min(w - 1)][c]
                                    * 0.25
                            })
                            .sum()
                    });
                    pixels.push(value);
                }
            }
            offset += w * h;
            w = nw;
            h = nh;
        }
        Ok(Self { pixels, rotation })
    }
    fn level(&self, uv: [f64; 2], level: usize) -> [f64; 3] {
        let (mut w, mut h, mut offset) = (Self::WIDTH, Self::HEIGHT, 0);
        for _ in 0..level {
            offset += w * h;
            w = (w / 2).max(1);
            h = (h / 2).max(1);
        }
        let xy = [uv[0] * w as f64 - 0.5, uv[1] * h as f64 - 0.5];
        let lo = xy.map(|v| v.floor() as i64);
        let f = xy.map(|v| v - v.floor());
        std::array::from_fn(|c| {
            [
                (0, 0, (1. - f[0]) * (1. - f[1])),
                (1, 0, f[0] * (1. - f[1])),
                (0, 1, (1. - f[0]) * f[1]),
                (1, 1, f[0] * f[1]),
            ]
            .into_iter()
            .map(|(dx, dy, weight)| {
                self.pixels[offset
                    + (lo[1] + dy).clamp(0, h as i64 - 1) as usize * w
                    + (lo[0] + dx).rem_euclid(w as i64) as usize][c] as f64
                    * weight
            })
            .sum()
        })
    }
    pub fn evaluate(&self, normal: [f64; 3], view: [f64; 3], roughness: f64) -> [f64; 3] {
        let unit = |a: [f64; 3]| {
            let len = a.iter().map(|v| v * v).sum::<f64>().sqrt().max(1e-12);
            a.map(|v| v / len)
        };
        let n = unit(normal);
        let v = unit(view);
        let dot = n.iter().zip(v).map(|(a, b)| a * b).sum::<f64>();
        let r: [f64; 3] = std::array::from_fn(|i| 2. * dot * n[i] - v[i]);
        let (s, c) = self.rotation.to_radians().sin_cos();
        let x = r[0] * c - r[2] * s;
        let z = r[2] * c + r[0] * s;
        let uv = [
            (x.atan2(z) / std::f64::consts::TAU + 0.5).rem_euclid(1.),
            (-r[1]).clamp(-1., 1.).acos() / std::f64::consts::PI,
        ];
        let lod = roughness.clamp(0., 1.) * Self::LAST_LEVEL as f64;
        let a = self.level(uv, lod.floor() as usize);
        let b = self.level(uv, lod.ceil() as usize);
        std::array::from_fn(|i| a[i] * (1. - lod.fract()) + b[i] * lod.fract())
    }
}
