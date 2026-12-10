//! Bounded, deterministic helpers for measuring and clipping cubic paths.
use std::fmt;

pub type Point = [f64; 2];
const MAX_CUBICS: usize = 256;
const MAX_SAMPLES: usize = 65_536;
const MAX_EMITTER_SAMPLES: usize = 65_536;
const MAX_DEPTH: u8 = 24;
const MAX_OFFSET_DEGREES: f64 = 1.0e9;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cubic {
    pub p0: Point,
    pub p1: Point,
    pub p2: Point,
    pub p3: Point,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Path {
    pub cubics: Vec<Cubic>,
    pub closed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trim {
    pub start_percent: f64,
    pub end_percent: f64,
    pub offset_degrees: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TrimmedPath {
    /// A wrapped closed interval is one continuous run: the final and first
    /// authored segments meet at the original seam, which receives no cap.
    pub cubics: Vec<Cubic>,
    pub closed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PathSample {
    pub position: Point,
    /// Unit tangent oriented along increasing path distance.
    pub tangent: Point,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GeometryError {
    InvalidInput,
    ComplexityLimit,
    DegeneratePath,
}
impl fmt::Display for GeometryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidInput => f.write_str("invalid path or trim values"),
            Self::ComplexityLimit => f.write_str("path exceeds deterministic subdivision limits"),
            Self::DegeneratePath => f.write_str("path has no measurable direction or length"),
        }
    }
}
impl std::error::Error for GeometryError {}

#[derive(Clone, Copy, Debug)]
struct Sample {
    t: f64,
    distance: f64,
}
#[derive(Clone, Debug)]
struct MeasuredCubic {
    cubic: Cubic,
    samples: Vec<Sample>,
    start: f64,
    length: f64,
}
#[derive(Clone, Debug)]
pub struct ArcLengthTable {
    cubics: Vec<MeasuredCubic>,
    total: f64,
    closed: bool,
}

fn finite_point(p: Point) -> bool {
    p.into_iter().all(f64::is_finite)
}
fn distance(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn lerp(a: Point, b: Point, t: f64) -> Point {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}
fn cubic_point(c: Cubic, t: f64) -> Point {
    let u = 1. - t;
    [
        u.powi(3) * c.p0[0]
            + 3. * u * u * t * c.p1[0]
            + 3. * u * t * t * c.p2[0]
            + t.powi(3) * c.p3[0],
        u.powi(3) * c.p0[1]
            + 3. * u * u * t * c.p1[1]
            + 3. * u * t * t * c.p2[1]
            + t.powi(3) * c.p3[1],
    ]
}
fn cubic_tangent(c: Cubic, t: f64) -> Option<Point> {
    let u = 1. - t;
    let derivative = [
        3. * (u * u * (c.p1[0] - c.p0[0])
            + 2. * u * t * (c.p2[0] - c.p1[0])
            + t * t * (c.p3[0] - c.p2[0])),
        3. * (u * u * (c.p1[1] - c.p0[1])
            + 2. * u * t * (c.p2[1] - c.p1[1])
            + t * t * (c.p3[1] - c.p2[1])),
    ];
    let length = derivative[0].hypot(derivative[1]);
    (length.is_finite() && length > 1e-12).then(|| [derivative[0] / length, derivative[1] / length])
}
fn split(c: Cubic, t: f64) -> (Cubic, Cubic) {
    let a = lerp(c.p0, c.p1, t);
    let b = lerp(c.p1, c.p2, t);
    let d = lerp(c.p2, c.p3, t);
    let e = lerp(a, b, t);
    let f = lerp(b, d, t);
    let m = lerp(e, f, t);
    (
        Cubic {
            p0: c.p0,
            p1: a,
            p2: e,
            p3: m,
        },
        Cubic {
            p0: m,
            p1: f,
            p2: d,
            p3: c.p3,
        },
    )
}
fn subsegment(c: Cubic, t0: f64, t1: f64) -> Cubic {
    if t0 <= 0. {
        return split(c, t1).0;
    }
    if t1 >= 1. {
        return split(c, t0).1;
    }
    let left = split(c, t1).0;
    split(left, t0 / t1).1
}
fn control_polygon_excess(c: Cubic) -> f64 {
    distance(c.p0, c.p1) + distance(c.p1, c.p2) + distance(c.p2, c.p3) - distance(c.p0, c.p3)
}
/// Bound how far this cubic's parameterization deviates from linear movement
/// between its endpoints. Length excess alone misses collinear cubics with
/// strongly nonuniform control points.
fn parameterization_deviation(c: Cubic) -> f64 {
    distance(c.p1, lerp(c.p0, c.p3, 1. / 3.)).max(distance(c.p2, lerp(c.p0, c.p3, 2. / 3.)))
}
fn flatten(
    c: Cubic,
    t0: f64,
    t1: f64,
    budget: f64,
    depth: u8,
    samples: &mut Vec<(f64, Point, f64)>,
    remaining: &mut usize,
) -> Result<(), GeometryError> {
    let excess = control_polygon_excess(c).max(0.);
    if excess <= budget && parameterization_deviation(c) <= budget {
        if *remaining == 0 {
            return Err(GeometryError::ComplexityLimit);
        }
        *remaining -= 1;
        samples.push((t1, c.p3, distance(c.p0, c.p3)));
        return Ok(());
    }
    if depth >= MAX_DEPTH {
        return Err(GeometryError::ComplexityLimit);
    }
    let (left, right) = split(c, 0.5);
    let tm = (t0 + t1) * 0.5;
    flatten(left, t0, tm, budget * 0.5, depth + 1, samples, remaining)?;
    flatten(right, tm, t1, budget * 0.5, depth + 1, samples, remaining)
}
impl ArcLengthTable {
    pub fn measure(path: &Path, tolerance: f64) -> Result<Self, GeometryError> {
        if path.cubics.is_empty()
            || path.cubics.len() > MAX_CUBICS
            || !tolerance.is_finite()
            || tolerance <= 0.
            || path
                .cubics
                .iter()
                .any(|c| ![c.p0, c.p1, c.p2, c.p3].into_iter().all(finite_point))
            || path.cubics.windows(2).any(|w| w[0].p3 != w[1].p0)
            || (path.closed && path.cubics.last().unwrap().p3 != path.cubics[0].p0)
        {
            return Err(GeometryError::InvalidInput);
        }
        let mut remaining = MAX_SAMPLES;
        let per_cubic_budget = tolerance / path.cubics.len() as f64;
        let mut measured = Vec::with_capacity(path.cubics.len());
        let mut total = 0.;
        for cubic in &path.cubics {
            let mut raw = vec![(0., cubic.p0, 0.)];
            flatten(
                *cubic,
                0.,
                1.,
                per_cubic_budget,
                0,
                &mut raw,
                &mut remaining,
            )?;
            let mut samples = Vec::with_capacity(raw.len());
            let mut length = 0.;
            for (i, (t, _point, chord)) in raw.into_iter().enumerate() {
                if i > 0 {
                    length += chord;
                }
                samples.push(Sample {
                    t,
                    distance: length,
                });
            }
            measured.push(MeasuredCubic {
                cubic: *cubic,
                samples,
                start: total,
                length,
            });
            total += length;
        }
        if !total.is_finite() {
            return Err(GeometryError::InvalidInput);
        }
        Ok(Self {
            cubics: measured,
            total,
            closed: path.closed,
        })
    }
    pub fn total_length(&self) -> f64 {
        self.total
    }
    /// Sample position and forward unit tangent at normalized arc distance.
    /// Fractions are in [0,1]; for a closed path, 1.0 is the original seam
    /// and therefore samples the same location/tangent as 0.0. Open paths
    /// retain both endpoints. Degenerate paths have no valid sample.
    pub fn sample_fraction(&self, fraction: f64) -> Result<PathSample, GeometryError> {
        if !fraction.is_finite() || !(0.0..=1.0).contains(&fraction) {
            return Err(GeometryError::InvalidInput);
        }
        if self.total <= 0. {
            return Err(GeometryError::DegeneratePath);
        }
        let fraction = if self.closed && fraction == 1.0 {
            0.0
        } else {
            fraction
        };
        let target = self.total * fraction;
        let cubic = if target >= self.total {
            self.cubics.iter().rev().find(|cubic| cubic.length > 0.)
        } else {
            self.cubics
                .iter()
                .find(|cubic| cubic.length > 0. && target <= cubic.start + cubic.length)
        }
        .ok_or(GeometryError::DegeneratePath)?;
        let local_distance = (target - cubic.start).clamp(0.0, cubic.length);
        let t = Self::parameter_at(cubic, local_distance);
        let position = cubic_point(cubic.cubic, t);
        if let Some(tangent) = cubic_tangent(cubic.cubic, t) {
            return Ok(PathSample { position, tangent });
        }

        // Cusps and authored handles with zero derivatives still have a
        // well-defined one-sided direction in most cases. Prefer forward
        // motion, then backward motion, increasing the probe deterministically.
        for step in [1e-8, 1e-7, 1e-6, 1e-5, 1e-4, 1e-3, 1e-2, 0.1, 0.25, 0.5] {
            let ahead = cubic_point(cubic.cubic, (t + step).min(1.));
            if let Some(tangent) = normalized_difference(ahead, position) {
                return Ok(PathSample { position, tangent });
            }
            let behind = cubic_point(cubic.cubic, (t - step).max(0.));
            if let Some(tangent) = normalized_difference(position, behind) {
                return Ok(PathSample { position, tangent });
            }
        }
        Err(GeometryError::DegeneratePath)
    }

    /// Return deterministic interior fractions for evenly spaced placements.
    /// Open-path endpoints are excluded so particles do not pile up at caps;
    /// closed paths also avoid placing two particles on the same seam.
    pub fn evenly_spaced_fractions(count: usize) -> Result<Vec<f64>, GeometryError> {
        if count > MAX_EMITTER_SAMPLES {
            return Err(GeometryError::ComplexityLimit);
        }
        if count == 0 {
            return Ok(Vec::new());
        }
        Ok((0..count)
            .map(|index| (index as f64 + 0.5) / count as f64)
            .collect())
    }
    /// Return adaptive local-space vertices and cumulative arc distances.
    /// The final duplicate seam point is retained for closed paths.
    pub fn polyline(&self) -> Vec<(Point, f64)> {
        let mut points = Vec::new();
        for cubic in &self.cubics {
            for sample in &cubic.samples {
                let point = cubic_point(cubic.cubic, sample.t);
                let distance = cubic.start + sample.distance;
                if points
                    .last()
                    .is_some_and(|(last, _): &(Point, f64)| *last == point)
                {
                    continue;
                }
                points.push((point, distance));
            }
        }
        points
    }
    fn parameter_at(c: &MeasuredCubic, distance: f64) -> f64 {
        let d = distance.clamp(0., c.length);
        let i = c
            .samples
            .partition_point(|s| s.distance < d)
            .clamp(1, c.samples.len() - 1);
        let a = c.samples[i - 1];
        let b = c.samples[i];
        let f = if b.distance > a.distance {
            (d - a.distance) / (b.distance - a.distance)
        } else {
            0.
        };
        a.t + (b.t - a.t) * f
    }
    fn clip_interval(&self, start: f64, end: f64) -> Vec<Cubic> {
        if end <= start || self.total <= 0. {
            return vec![];
        }
        let mut out = Vec::new();
        for c in &self.cubics {
            let a = start.max(c.start);
            let b = end.min(c.start + c.length);
            if b <= a || c.length <= 0. {
                continue;
            }
            let t0 = Self::parameter_at(c, a - c.start);
            let t1 = Self::parameter_at(c, b - c.start);
            if t1 > t0 {
                out.push(subsegment(c.cubic, t0, t1));
            }
        }
        out
    }
    pub fn trim(&self, path: &Path, trim: Trim) -> Result<Option<TrimmedPath>, GeometryError> {
        if self.cubics.len() != path.cubics.len()
            || trim.start_percent.is_nan()
            || trim.end_percent.is_nan()
            || !trim.start_percent.is_finite()
            || !trim.end_percent.is_finite()
            || !(0.0..=100.0).contains(&trim.start_percent)
            || !(0.0..=100.0).contains(&trim.end_percent)
            || !trim.offset_degrees.is_finite()
            || trim.offset_degrees.abs() > MAX_OFFSET_DEGREES
        {
            return Err(GeometryError::InvalidInput);
        }
        if self.total <= 0. || trim.start_percent == trim.end_percent {
            return Ok(None);
        }
        if path.closed && trim.start_percent == 0. && trim.end_percent == 100. {
            return Ok(Some(TrimmedPath {
                cubics: path.cubics.clone(),
                closed: true,
            }));
        }
        let offset_turns = trim.offset_degrees / 360.;
        let offset = offset_turns.rem_euclid(1.);
        let s = (trim.start_percent / 100. + offset).rem_euclid(1.) * self.total;
        let e = (trim.end_percent / 100. + offset).rem_euclid(1.) * self.total;
        if path.closed {
            let cubics = if s < e {
                self.clip_interval(s, e)
            } else {
                let mut tail = self.clip_interval(s, self.total);
                tail.extend(self.clip_interval(0., e));
                tail
            };
            Ok((!cubics.is_empty()).then_some(TrimmedPath {
                cubics,
                closed: false,
            }))
        } else {
            let start = (trim.start_percent / 100. + offset_turns) * self.total;
            let end = (trim.end_percent / 100. + offset_turns) * self.total;
            let a = start.clamp(0., self.total);
            let b = end.clamp(0., self.total);
            let cubics = self.clip_interval(a, b);
            Ok((!cubics.is_empty()).then_some(TrimmedPath {
                cubics,
                closed: false,
            }))
        }
    }
}

fn normalized_difference(a: Point, b: Point) -> Option<Point> {
    let delta = [a[0] - b[0], a[1] - b[1]];
    let length = delta[0].hypot(delta[1]);
    (length.is_finite() && length > 1e-12).then(|| [delta[0] / length, delta[1] / length])
}

#[cfg(test)]
mod tests {
    use super::*;
    fn line(a: Point, b: Point) -> Cubic {
        Cubic {
            p0: a,
            p1: lerp(a, b, 1. / 3.),
            p2: lerp(a, b, 2. / 3.),
            p3: b,
        }
    }
    fn path(cubics: Vec<Cubic>, closed: bool) -> Path {
        Path { cubics, closed }
    }
    fn trim(start: f64, end: f64, offset: f64) -> Trim {
        Trim {
            start_percent: start,
            end_percent: end,
            offset_degrees: offset,
        }
    }
    fn reference_length(c: Cubic) -> f64 {
        let n = 100_000usize;
        let speed = |t: f64| {
            let u = 1. - t;
            let dx = 3. * u * u * (c.p1[0] - c.p0[0])
                + 6. * u * t * (c.p2[0] - c.p1[0])
                + 3. * t * t * (c.p3[0] - c.p2[0]);
            let dy = 3. * u * u * (c.p1[1] - c.p0[1])
                + 6. * u * t * (c.p2[1] - c.p1[1])
                + 3. * t * t * (c.p3[1] - c.p2[1]);
            dx.hypot(dy)
        };
        let h = 1. / n as f64;
        let mut s = speed(0.) + speed(1.);
        for i in 1..n {
            s += if i % 2 == 0 { 2. } else { 4. } * speed(i as f64 * h);
        }
        s * h / 3.
    }
    #[test]
    fn line_length_and_partial_clip_are_exact() {
        let p = path(vec![line([0., 0.], [3., 0.])], false);
        let m = ArcLengthTable::measure(&p, 0.001).unwrap();
        assert!((m.total_length() - 3.).abs() < 1e-12);
        let r = m.trim(&p, trim(25., 75., 0.)).unwrap().unwrap();
        assert!(!r.closed);
        assert_eq!(r.cubics.len(), 1);
        assert!((r.cubics[0].p0[0] - 0.75).abs() < 1e-9);
        assert!((r.cubics[0].p3[0] - 2.25).abs() < 1e-9);
    }
    #[test]
    fn collinear_nonuniform_cubic_uses_arc_distance_for_trim_boundary() {
        let c = Cubic {
            p0: [0., 0.],
            p1: [0., 0.],
            p2: [0., 0.],
            p3: [100., 0.],
        };
        let p = path(vec![c], false);
        let m = ArcLengthTable::measure(&p, 0.1).unwrap();
        assert!((m.total_length() - 100.).abs() < 1e-9);
        let half = m.trim(&p, trim(0., 50., 0.)).unwrap().unwrap();
        assert!((half.cubics.last().unwrap().p3[0] - 50.).abs() <= 0.1);
    }
    #[test]
    fn arc_sampler_returns_point_and_forward_unit_tangent_at_open_endpoints() {
        let p = path(vec![line([2., 3.], [12., 3.])], false);
        let table = ArcLengthTable::measure(&p, 0.001).unwrap();
        assert_eq!(
            table.sample_fraction(0.).unwrap(),
            PathSample {
                position: [2., 3.],
                tangent: [1., 0.]
            }
        );
        assert_eq!(
            table.sample_fraction(0.5).unwrap(),
            PathSample {
                position: [7., 3.],
                tangent: [1., 0.]
            }
        );
        assert_eq!(
            table.sample_fraction(1.).unwrap(),
            PathSample {
                position: [12., 3.],
                tangent: [1., 0.]
            }
        );
    }
    #[test]
    fn arc_sampler_inverts_nonuniform_collinear_parameterization() {
        let cubic = Cubic {
            p0: [0., 0.],
            p1: [0., 0.],
            p2: [0., 0.],
            p3: [100., 0.],
        };
        let table = ArcLengthTable::measure(&path(vec![cubic], false), 0.1).unwrap();
        let sample = table.sample_fraction(0.5).unwrap();
        assert!((sample.position[0] - 50.).abs() <= 0.1);
        assert!((sample.position[1]).abs() <= 1e-12);
        assert_eq!(sample.tangent, [1., 0.]);
    }
    #[test]
    fn arc_sampler_maps_closed_fraction_one_to_the_original_seam() {
        let a = [0., 0.];
        let b = [3., 0.];
        let c = [3., 3.];
        let d = [0., 3.];
        let table = ArcLengthTable::measure(
            &path(vec![line(a, b), line(b, c), line(c, d), line(d, a)], true),
            0.001,
        )
        .unwrap();
        assert_eq!(
            table.sample_fraction(0.).unwrap(),
            table.sample_fraction(1.).unwrap()
        );
        assert_eq!(table.sample_fraction(0.).unwrap().position, a);
    }
    #[test]
    fn arc_sampler_rejects_degenerate_paths_and_invalid_fractions() {
        let zero = path(vec![line([1., 1.], [1., 1.])], false);
        let table = ArcLengthTable::measure(&zero, 0.001).unwrap();
        assert_eq!(
            table.sample_fraction(0.5),
            Err(GeometryError::DegeneratePath)
        );
        let nonzero =
            ArcLengthTable::measure(&path(vec![line([0., 0.], [1., 0.])], false), 0.001).unwrap();
        for fraction in [f64::NAN, f64::INFINITY, -0.01, 1.01] {
            assert_eq!(
                nonzero.sample_fraction(fraction),
                Err(GeometryError::InvalidInput)
            );
        }
    }
    #[test]
    fn even_emitter_fractions_are_interior_and_bounded() {
        assert!(ArcLengthTable::evenly_spaced_fractions(0)
            .unwrap()
            .is_empty());
        assert_eq!(
            ArcLengthTable::evenly_spaced_fractions(3).unwrap(),
            vec![1. / 6., 0.5, 5. / 6.]
        );
        assert_eq!(
            ArcLengthTable::evenly_spaced_fractions(MAX_EMITTER_SAMPLES + 1),
            Err(GeometryError::ComplexityLimit)
        );
    }
    #[test]
    fn curved_length_agrees_with_independent_simpson_reference() {
        let c = Cubic {
            p0: [0., 0.],
            p1: [0., 2.],
            p2: [2., 2.],
            p3: [2., 0.],
        };
        let p = path(vec![c], false);
        let m = ArcLengthTable::measure(&p, 0.001).unwrap();
        assert!((m.total_length() - reference_length(c)).abs() < 0.001);
    }
    #[test]
    fn full_closed_path_preserves_controls_and_wrapped_trim_connects_seam() {
        let a = [0., 0.];
        let b = [1., 0.];
        let c = [1., 1.];
        let d = [0., 1.];
        let p = path(vec![line(a, b), line(b, c), line(c, d), line(d, a)], true);
        let m = ArcLengthTable::measure(&p, 0.001).unwrap();
        let full = m.trim(&p, trim(0., 100., 27.)).unwrap().unwrap();
        assert!(full.closed);
        assert_eq!(full.cubics, p.cubics);
        let wrap = m.trim(&p, trim(75., 25., 0.)).unwrap().unwrap();
        assert!(!wrap.closed);
        assert_eq!(wrap.cubics.len(), 2);
        assert_eq!(wrap.cubics[0].p3, wrap.cubics[1].p0);
        assert_eq!(wrap.cubics[0].p3, a);
    }
    #[test]
    fn open_offset_clamps_without_wrapping_and_zero_length_is_empty() {
        let p = path(vec![line([0., 0.], [4., 0.])], false);
        let m = ArcLengthTable::measure(&p, 0.001).unwrap();
        assert!(m.trim(&p, trim(0., 100., 360.)).unwrap().is_none());
        let z = path(vec![line([1., 1.], [1., 1.])], false);
        let zm = ArcLengthTable::measure(&z, 0.001).unwrap();
        assert_eq!(zm.total_length(), 0.);
        assert!(zm.trim(&z, trim(10., 90., 0.)).unwrap().is_none());
    }
}
