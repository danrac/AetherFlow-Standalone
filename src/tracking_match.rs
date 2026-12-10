//! CPU reference oracle for bounded coarse-to-fine ZNCC point tracking.
//!
//! Production analysis uses `gpu_tracking` for grayscale, pyramids, and patch
//! correlation. This module remains useful for independent oracle tests.
#[derive(Clone)]
pub struct Gray {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<f32>,
}
impl Gray {
    pub fn sample(&self, x: f64, y: f64) -> Option<f64> {
        if x < 0. || y < 0. || x >= (self.width - 1) as f64 || y >= (self.height - 1) as f64 {
            return None;
        }
        let (ix, iy) = (x.floor() as usize, y.floor() as usize);
        let (u, v) = (x - ix as f64, y - iy as f64);
        let a = self.pixels[iy * self.width + ix] as f64;
        let b = self.pixels[iy * self.width + ix + 1] as f64;
        let c = self.pixels[(iy + 1) * self.width + ix] as f64;
        let d = self.pixels[(iy + 1) * self.width + ix + 1] as f64;
        Some((a * (1. - u) + b * u) * (1. - v) + (c * (1. - u) + d * u) * v)
    }
    fn half(&self) -> Self {
        let (w, h) = (self.width / 2, self.height / 2);
        let mut pixels = vec![0.; w * h];
        for y in 0..h {
            for x in 0..w {
                pixels[y * w + x] = (self.pixels[2 * y * self.width + 2 * x]
                    + self.pixels[2 * y * self.width + 2 * x + 1]
                    + self.pixels[(2 * y + 1) * self.width + 2 * x]
                    + self.pixels[(2 * y + 1) * self.width + 2 * x + 1])
                    * 0.25;
            }
        }
        Self {
            width: w,
            height: h,
            pixels,
        }
    }
    pub fn pyramid(self, levels: usize) -> Vec<Self> {
        let mut p = vec![self];
        for _ in 1..levels {
            let last = p.last().unwrap();
            if last.width < 16 || last.height < 16 {
                break;
            }
            p.push(last.half());
        }
        p
    }
}
#[derive(Clone, Debug)]
pub struct Match {
    pub position: [f64; 2],
    pub correlation: f64,
    pub ambiguity: f64,
    pub variance: f64,
    pub valid: bool,
    pub reason: String,
}
fn patch(im: &Gray, c: [f64; 2], r: usize) -> Option<(Vec<f64>, f64)> {
    let mut v = Vec::with_capacity((r * 2 + 1).pow(2));
    for y in -(r as i32)..=r as i32 {
        for x in -(r as i32)..=r as i32 {
            v.push(im.sample(c[0] - 0.5 + x as f64, c[1] - 0.5 + y as f64)?);
        }
    }
    let mean = v.iter().sum::<f64>() / v.len() as f64;
    for x in &mut v {
        *x -= mean;
    }
    let norm = v.iter().map(|x| x * x).sum::<f64>();
    Some((v, norm))
}
fn score(im: &Gray, c: [f64; 2], r: usize, t: &[f64], norm: f64) -> f64 {
    if norm < 1e-9 {
        return -2.;
    }
    let mut sum = 0.;
    let mut square = 0.;
    let mut dot = 0.;
    let mut i = 0;
    for y in -(r as i32)..=r as i32 {
        for x in -(r as i32)..=r as i32 {
            let Some(v) = im.sample(c[0] - 0.5 + x as f64, c[1] - 0.5 + y as f64) else {
                return -2.;
            };
            sum += v;
            square += v * v;
            dot += v * t[i];
            i += 1;
        }
    }
    let variance = square - sum * sum / i as f64;
    if variance < 1e-9 {
        return -2.;
    }
    dot / (variance * norm).sqrt()
}
#[allow(clippy::too_many_arguments)] // Explicit patch/search and acceptance bounds at the engine boundary.
pub fn track_reference(
    reference: &[Gray],
    next: &[Gray],
    seed: [f64; 2],
    guess: [f64; 2],
    radius: usize,
    search: usize,
    min_score: f64,
    min_margin: f64,
) -> Match {
    let mut result = Match {
        position: guess,
        correlation: -1.,
        ambiguity: 0.,
        variance: 0.,
        valid: false,
        reason: "Invalid border or textureless feature".into(),
    };
    if !(3..=32).contains(&radius)
        || search < radius
        || search > 96
        || reference.is_empty()
        || next.is_empty()
    {
        return result;
    }
    let Some((_, variance)) = patch(&reference[0], seed, radius) else {
        return result;
    };
    result.variance = variance / (2 * radius + 1).pow(2) as f64;
    if result.variance < 0.0001 {
        return result;
    }
    let levels = reference.len().min(next.len()).min(3).min(if radius >= 12 {
        3
    } else if radius >= 6 {
        2
    } else {
        1
    });
    let mut best = guess;
    let mut ambiguity = 1.;
    for level in (0..levels).rev() {
        let f = (1usize << level) as f64;
        let r = (radius / (1 << level)).max(2);
        let src = [seed[0] / f, seed[1] / f];
        let Some((template, norm)) = patch(&reference[level], src, r) else {
            return result;
        };
        let center = if level == 0 {
            guess
        } else {
            [best[0] / f, best[1] / f]
        };
        let bound = if level == levels - 1 || level == 0 {
            (search as f64 / f).ceil() as i32
        } else {
            3
        };
        let mut candidates = Vec::new();
        for y in -bound..=bound {
            for x in -bound..=bound {
                let c = [center[0] + x as f64, center[1] + y as f64];
                if (c[0] * f - guess[0]).abs() > search as f64
                    || (c[1] * f - guess[1]).abs() > search as f64
                {
                    continue;
                }
                candidates.push((score(&next[level], c, r, &template, norm), c));
            }
        }
        candidates.sort_by(|a, b| b.0.total_cmp(&a.0));
        let Some(&(s, c)) = candidates.first() else {
            return result;
        };
        if level == 0 {
            let second = candidates
                .iter()
                .find(|(_, p)| (p[0] - c[0]).abs() > 2. || (p[1] - c[1]).abs() > 2.)
                .map_or(-1., |v| v.0);
            ambiguity = s - second;
        }
        best = [c[0] * f, c[1] * f];
        result.correlation = s;
        if level == 0 {
            for axis in 0..2 {
                let mut lo = c;
                let mut hi = c;
                lo[axis] -= 1.;
                hi[axis] += 1.;
                let a = score(&next[0], lo, r, &template, norm);
                let b = score(&next[0], hi, r, &template, norm);
                let den = a - 2. * s + b;
                if a > -1. && b > -1. && den < -1e-8 {
                    best[axis] += ((a - b) / (2. * den)).clamp(-0.75, 0.75);
                }
            }
        }
    }
    result.position = best;
    result.ambiguity = ambiguity;
    result.valid = result.correlation >= min_score
        && ambiguity >= min_margin
        && (best[0] - guess[0]).abs() < search as f64 - 0.75
        && (best[1] - guess[1]).abs() < search as f64 - 0.75;
    result.reason = if result.valid {
        "Measured"
    } else {
        "Low correlation, ambiguous match or search boundary"
    }
    .into();
    result
}
