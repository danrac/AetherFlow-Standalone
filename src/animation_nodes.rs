//! Native, non-destructive procedural transform animation.
use crate::{document::Layer, error, Result};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Sine,
    Noise,
    Linear,
    Value,
    Vector,
    Math,
}
impl Kind {
    pub fn math(self)->bool{matches!(self,Self::Value|Self::Vector|Self::Math)}
    pub fn from_node(kind: &str) -> Option<Self> {
        match kind {
            "animation_sine" => Some(Self::Sine),
            "animation_noise" => Some(Self::Noise),
            "animation_linear" => Some(Self::Linear),
            "motion_value" => Some(Self::Value),
            "motion_vector" => Some(Self::Vector),
            "motion_math" => Some(Self::Math),
            _ => None,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Target {
    Position,
    Rotation,
    Scale,
    Opacity,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Axis {
    X,
    Y,
    Z,
}
impl Axis {
    pub fn index(self) -> usize {
        match self {
            Self::X => 0,
            Self::Y => 1,
            Self::Z => 2,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    Absolute,
    Relative,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Curve {
    pub custom: bool,
    /// Fixed quarter-period anchors. End and start are the same ordinate,
    /// retaining a continuous repeating waveform.
    pub anchors: [f64; 4],
    /// Two independent cubic handles for each quarter; X normalized within
    /// the quarter, Y in waveform amplitude units (overshoot allowed).
    pub handles: [[[f64; 2]; 2]; 4],
}
impl Default for Curve {
    fn default() -> Self {
        Self {
            custom: false,
            anchors: [0., 1., 0., -1.],
            handles: [
                [[1. / 3., std::f64::consts::FRAC_PI_2 / 3.], [2. / 3., 1.]],
                [[1. / 3., 1.], [2. / 3., std::f64::consts::FRAC_PI_2 / 3.]],
                [[1. / 3., -std::f64::consts::FRAC_PI_2 / 3.], [2. / 3., -1.]],
                [[1. / 3., -1.], [2. / 3., -std::f64::consts::FRAC_PI_2 / 3.]],
            ],
        }
    }
}
fn cubic(a: f64, b: f64, c: f64, d: f64, t: f64) -> f64 {
    let u = 1. - t;
    u * u * u * a + 3. * u * u * t * b + 3. * u * t * t * c + t * t * t * d
}
impl Curve {
    pub fn evaluate(&self, phase: f64) -> f64 {
        let p = phase.rem_euclid(1.);
        if !self.custom {
            return (std::f64::consts::TAU * p).sin();
        }
        let i = (p * 4.).floor() as usize;
        let x = p * 4. - i as f64;
        let [a, b] = self.handles[i];
        let mut lo = 0.;
        let mut hi = 1.;
        for _ in 0..24 {
            let t = (lo + hi) * 0.5;
            if cubic(0., a[0], b[0], 1., t) < x {
                lo = t
            } else {
                hi = t
            }
        }
        if x == 0. {
            return self.anchors[i];
        }
        cubic(
            self.anchors[i],
            a[1],
            b[1],
            self.anchors[(i + 1) % 4],
            (lo + hi) * 0.5,
        )
    }
    pub fn valid(&self) -> bool {
        self.anchors.iter().all(|v| v.is_finite() && v.abs() <= 4.)
            && self.handles.iter().all(|[a, b]| {
                a[0].is_finite()
                    && b[0].is_finite()
                    && 0. <= a[0]
                    && a[0] <= b[0]
                    && b[0] <= 1.
                    && a[1].is_finite()
                    && b[1].is_finite()
                    && a[1].abs() <= 4.
                    && b[1].abs() <= 4.
            })
    }
}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields,rename_all="camelCase")]
pub struct Owner { pub workflow:String,pub object:String,pub port:String }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Motion {
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub owner:Option<Owner>,
    pub kind: Kind,
    pub target: Target,
    pub axis: Axis,
    pub mode: Mode,
    pub start: f64,
    pub end: f64,
    pub hold: bool,
    pub amplitude: f64,
    pub frequency: f64,
    pub phase_degrees: f64,
    pub center: f64,
    pub seed: u32,
    pub from: f64,
    pub to: f64,
    pub curve: Curve,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub math_settings:Option<crate::motion_math::Settings>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub expression:Option<Box<crate::motion_math::Expression>>,
}
impl Motion {
    pub fn new(kind: Kind) -> Self {
        Self {
            owner:None,
            kind,
            target: Target::Position,
            axis: Axis::X,
            mode: Mode::Relative,
            start: 0.,
            end: 3.,
            hold: kind == Kind::Linear,
            amplitude: 40.,
            frequency: 1.,
            phase_degrees: 0.,
            center: 0.,
            seed: 1,
            from: 0.,
            to: 100.,
            curve: Default::default(),
            math_settings:crate::motion_math::Settings::defaults(kind),
            expression:None,
        }
    }
    pub fn valid(&self) -> bool {
        (if self.kind.math(){
            self.math_settings.as_ref().is_some_and(|s|s.kind()==self.kind&&s.valid())&&self.expression.as_ref().is_none_or(|e|e.dimension()==Some(crate::motion_math::Dimension::Scalar))
        }else{self.math_settings.is_none()&&self.expression.is_none()})
            && self.start.is_finite()
            && self.end.is_finite()
            && 0. <= self.start
            && self.start <= self.end
            && self.end <= 3600.
            && self.frequency.is_finite()
            && (0. ..=240.).contains(&self.frequency)
            && [
                self.amplitude,
                self.phase_degrees,
                self.center,
                self.from,
                self.to,
            ]
            .iter()
            .all(|v| v.is_finite() && v.abs() <= 1e6)
            && self.curve.valid()
    }
    pub fn applicable(&self, is_3d: bool) -> bool {
        is_3d
            || match self.target {
                Target::Rotation => self.axis == Axis::Z,
                Target::Opacity=>true,
                _ => self.axis != Axis::Z,
            }
    }
    /// Value in authored units (pixels, degrees, or percentage points).
    /// Outside the interval bypass the operation unless Hold is enabled.
    /// Linear zero-duration spans jump directly to End.
    pub fn signal(&self, time: f64) -> Option<f64> {
        if !time.is_finite() || !self.valid() {
            return None;
        }
        if self.kind.math(){
            return match self.expression.as_ref()?.value(time)?{crate::motion_math::Value::Scalar(v)=>Some(v),_=>None};
        }
        if !self.hold && (time < self.start || time > self.end) {
            return None;
        }
        let t = time.clamp(self.start, self.end) - self.start;
        let value = match self.kind {
            Kind::Sine => {
                self.center
                    + self.amplitude
                        * self
                            .curve
                            .evaluate(t * self.frequency + self.phase_degrees / 360.)
            }
            Kind::Noise => self.center + self.amplitude * noise(self.seed, t * self.frequency),
            Kind::Value|Kind::Vector|Kind::Math=>return None,
            Kind::Linear => {
                let duration = self.end - self.start;
                let u = if duration == 0. { 1. } else { t / duration };
                self.from + (self.to - self.from) * u
            }
        };
        Some(value)
    }
    pub fn apply(&self, base: f64, time: f64, is_3d: bool) -> f64 {
        if !self.applicable(is_3d) {
            return base;
        }
        let Some(v) = self.signal(time) else {
            return base;
        };
        let result = match (self.target, self.mode) {
            (Target::Scale, Mode::Absolute) => v / 100.,
            (Target::Scale, Mode::Relative) => base * (1. + v / 100.),
            (Target::Opacity,Mode::Absolute)=>v/100.,
            (Target::Opacity,Mode::Relative)=>base+v/100.,
            (_, Mode::Absolute) => v,
            (_, Mode::Relative) => base + v,
        };
        match self.target {
            Target::Scale => result.clamp(0.000001, 1000.),
            Target::Opacity => result.clamp(0.,1.),
            _ => result.clamp(
                if is_3d { -1e6 } else { -1e9 },
                if is_3d { 1e6 } else { 1e9 },
            ),
        }
    }
}
fn lattice(seed: u32, index: i64) -> f64 {
    let mut x = (index as u64).wrapping_add((seed as u64).wrapping_mul(0x9e3779b97f4a7c15));
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^= x >> 31;
    ((x >> 11) as f64) * (2. / ((1u64 << 53) as f64)) - 1.
}
fn noise(seed: u32, time: f64) -> f64 {
    let i = time.floor() as i64;
    let t = time - time.floor();
    let u = t * t * (3. - 2. * t);
    let a = lattice(seed, i);
    a + (lattice(seed, i + 1) - a) * u
}
pub fn validate(layer: &Layer) -> Result<()> {
    if layer.animation_nodes.len() > 32 || layer.animation_nodes.iter().any(|m| !m.valid()||m.kind.math()&&m.expression.is_none()) {
        return Err(error(
            "INVALID_ANIMATION_NODE",
            &layer.id,
            "Invalid or oversized procedural channel animation",
        ));
    }
    Ok(())
}
/// Applies operations in explicit graph order; untouched channels are untouched.
pub fn channel(
    layer: &Layer,
    target: Target,
    axis: usize,
    time: f64,
    mut base: f64,
    is_3d: bool,
) -> f64 {
    for motion in &layer.animation_nodes {
        if motion.target == target && motion.axis.index() == axis {
            base = motion.apply(base, time, is_3d);
        }
    }
    base
}
