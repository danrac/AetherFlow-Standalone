//! Deterministic artist-controlled map derivation, not material reconstruction.
use crate::{
    error,
    render::{Image, ImageRole},
    Result,
};
use serde::{Deserialize, Serialize};
pub const PORTS: [&str; 5] = ["Normal", "Roughness", "Metallic", "Height", "Occlusion"];
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub normal_strength: f64,
    pub roughness: f64,
    pub variation: f64,
    pub height: f64,
    pub metallic: f64,
    pub occlusion: f64,
    pub invert: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            normal_strength: 2.,
            roughness: 0.5,
            variation: 0.3,
            height: 0.6,
            metallic: 0.,
            occlusion: 0.5,
            invert: false,
        }
    }
}
impl Settings {
    pub fn valid(&self) -> bool {
        [
            self.roughness,
            self.variation,
            self.height,
            self.metallic,
            self.occlusion,
        ]
        .iter()
        .all(|v| v.is_finite() && (0. ..=1.).contains(v))
            && self.normal_strength.is_finite()
            && (0. ..=8.).contains(&self.normal_strength)
    }
}
pub fn derive(input: &Image, s: &Settings, port: &str) -> Result<Image> {
    if input.pixels.len() > crate::document::MAX_PIXELS
        || input.pixels.iter().flatten().any(|v| !v.is_finite())
        || !s.valid()
        || !PORTS.contains(&port)
        || !input.role.is_color()
        || input.width < 2
        || input.height < 2
        || input.pixels.len() != input.width as usize * input.height as usize
    {
        return Err(error(
            "INVALID_VALUE",
            "texture maps",
            "Requires a color image at least 2×2, a valid map port and bounded settings",
        ));
    }
    let (w, h) = (input.width as usize, input.height as usize);
    let luminance: Vec<f64> = input
        .pixels
        .iter()
        .map(|p| {
            let a = p[3] as f64;
            if a <= 0. {
                return 0.;
            }
            let y = (p[0] as f64 * 0.2126 + p[1] as f64 * 0.7152 + p[2] as f64 * 0.0722) / a;
            let y = y.clamp(0., 1.);
            if s.invert {
                1. - y
            } else {
                y
            }
        })
        .collect();
    let height: Vec<f64> = luminance
        .iter()
        .map(|y| (0.5 + (y - 0.5) * (0.25 + s.height * 1.75)).clamp(0., 1.))
        .collect();
    let get = |x: usize, y: usize| height[y * w + x];
    let role = match port {
        "Normal" => ImageRole::Normal,
        "Roughness" => ImageRole::Roughness,
        "Metallic" => ImageRole::Metallic,
        "Height" => ImageRole::Height,
        _ => ImageRole::Occlusion,
    };
    let mut pixels = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let rgb = match role {
                ImageRole::Normal => {
                    let xl = x.saturating_sub(1);
                    let xr = (x + 1).min(w - 1);
                    let yt = y.saturating_sub(1);
                    let yb = (y + 1).min(h - 1);
                    let nx = -(get(xr, y) - get(xl, y)) / (xr - xl) as f64 * s.normal_strength;
                    let ny = (get(x, yb) - get(x, yt)) / (yb - yt) as f64 * s.normal_strength;
                    let len = (nx * nx + ny * ny + 1.).sqrt();
                    [0.5 + 0.5 * nx / len, 0.5 + 0.5 * ny / len, 0.5 + 0.5 / len]
                }
                ImageRole::Roughness => {
                    [(s.roughness + (0.5 - luminance[i]) * s.variation).clamp(0., 1.); 3]
                }
                ImageRole::Metallic => [s.metallic; 3],
                ImageRole::Height => [height[i]; 3],
                _ => {
                    let mut sum = 0.;
                    let mut count = 0.;
                    for yy in y.saturating_sub(1)..=(y + 1).min(h - 1) {
                        for xx in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                            sum += get(xx, yy);
                            count += 1.;
                        }
                    }
                    [(1. - (sum / count - height[i]).max(0.) * s.occlusion * 8.).clamp(0., 1.); 3]
                }
            };
            pixels.push([rgb[0] as f32, rgb[1] as f32, rgb[2] as f32, 1.]);
        }
    }
    Ok(Image {
        role,
        width: input.width,
        height: input.height,
        time: input.time,
        pixels,
    })
}
