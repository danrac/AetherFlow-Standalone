//! Scene-linear sRGB luminance range key. Refinement and alpha use the common keyer.
use crate::{document::Effect, effects::parameter};
pub fn parameters() -> Vec<(&'static str, &'static str, f64, f64, f64)> {
    vec![
        ("lower", "Minimum luminance", 0.1, 0., 64.),
        ("upper", "Maximum luminance", 16., 0., 64.),
        ("softness", "Transition width", 0.1, 0., 16.),
        ("invert", "Invert matte", 0., 0., 1.),
        ("black", "Clip black", 0., 0., 1.),
        ("white", "Clip white", 1., 0., 1.),
        ("gamma", "Matte gamma", 1., 0.1, 10.),
        ("grow", "Grow / shrink px", 0., -16., 16.),
        ("feather", "Feather radius px", 0., 0., 16.),
    ]
}
pub fn raw(pixel: [f32; 4], effect: &Effect) -> f32 {
    if pixel[3] <= 1e-8 {
        return 0.;
    }
    let rgb = crate::chroma::straight(pixel);
    let y = rgb[0] * 0.2126 + rgb[1] * 0.7152 + rgb[2] * 0.0722;
    let a = parameter(effect, "lower") as f32;
    let b = parameter(effect, "upper") as f32;
    let lo = a.min(b);
    let hi = a.max(b);
    let width = parameter(effect, "softness") as f32;
    let smooth = |t: f32| {
        let t = t.clamp(0., 1.);
        t * t * (3. - 2. * t)
    };
    let m = if width <= 0. {
        if y >= lo && y <= hi {
            1.
        } else {
            0.
        }
    } else {
        smooth((y - lo + width) / width) * (1. - smooth((y - hi) / width))
    };
    if parameter(effect, "invert") >= 0.5 {
        1. - m
    } else {
        m
    }
}
