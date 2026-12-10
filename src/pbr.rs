//! GGX distribution, separable Smith masking and Schlick Fresnel; local BRDF only.
use crate::lighting::Surface;
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.into_iter().zip(b).map(|(a, b)| a * b).sum()
}
fn unit(v: [f64; 3]) -> [f64; 3] {
    let len = dot(v, v).sqrt().max(1e-12);
    v.map(|v| v / len)
}
pub fn fresnel(s: &Surface, color: [f64; 3], cosine: f64) -> [f64; 3] {
    let dielectric = ((s.ior - 1.) / (s.ior + 1.)).powi(2);
    std::array::from_fn(|i| {
        let f0 = dielectric * (1. - s.metallic) + color[i] * s.metallic;
        f0 + (1. - f0) * (1. - cosine.clamp(0., 1.)).powi(5)
    })
}
pub fn direct(
    s: &Surface,
    color: [f64; 3],
    normal: [f64; 3],
    view: [f64; 3],
    light: [f64; 3],
) -> [f64; 3] {
    let n = unit(normal);
    let v = unit(view);
    let l = unit(light);
    let nv = dot(n, v).max(0.);
    let nl = dot(n, l).max(0.);
    if nv <= 0. || nl <= 0. {
        return [0.; 3];
    }
    let h = unit(std::array::from_fn(|i| v[i] + l[i]));
    let nh = dot(n, h).max(0.);
    let vh = dot(v, h).max(0.);
    let a2 = s.roughness.max(0.08).powi(4);
    let d = a2 / (std::f64::consts::PI * (nh * nh * (a2 - 1.) + 1.).powi(2));
    let g = |x: f64| 2. * x / (x + (a2 + (1. - a2) * x * x).sqrt());
    let spec = d * g(nv) * g(nl) / (4. * nv * nl).max(1e-12);
    let f = fresnel(s, color, vh);
    std::array::from_fn(|i| {
        ((1. - f[i]) * (1. - s.metallic) * color[i] / std::f64::consts::PI + f[i] * spec) * nl
    })
}
pub fn indirect(
    s: &Surface,
    color: [f64; 3],
    normal: [f64; 3],
    view: [f64; 3],
    diffuse: [f64; 3],
    reflection: [f64; 3],
) -> [f64; 3] {
    let f = fresnel(s, color, dot(unit(normal), unit(view)).abs());
    std::array::from_fn(|i| {
        (1. - f[i]) * (1. - s.metallic) * color[i] * diffuse[i] + f[i] * reflection[i]
    })
}
