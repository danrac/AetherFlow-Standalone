use aetherflow_headless::document::{Key, Time};
use serde_json::Value;

pub(super) struct Segment {
    pub start: f64,
    pub end: f64,
    base_rate: f64,
    easing: Easing,
}

enum Easing {
    Hold,
    Linear,
    Smooth,
    Weighted { x: [f64; 2], y: [f64; 2] },
}

impl Segment {
    pub(super) fn new(interpolation: &str, left: &Key, right: &Key) -> Option<Self> {
        let duration = elapsed(left.time, right.time);
        if duration <= 0. {
            return None;
        }
        let base_rate = change(&left.value, &right.value)? / duration;
        use aetherflow_headless::evaluate::{segment_interpolation, SegmentInterpolation};
        let easing = match segment_interpolation(interpolation, left, right)? {
            SegmentInterpolation::Hold => Easing::Hold,
            SegmentInterpolation::Linear => Easing::Linear,
            SegmentInterpolation::Smooth => Easing::Smooth,
            SegmentInterpolation::Weighted { outgoing, incoming } => Easing::Weighted {
                x: [outgoing[0], 1. - incoming[0]],
                y: [outgoing[1], 1. - incoming[1]],
            }
        };
        Some(Self {
            start: left.time.seconds(),
            end: right.time.seconds(),
            base_rate,
            easing,
        })
    }

    /// Derivative on one side of a key. An undefined or infinite tangent has no
    /// drawable ordinate. Adjacent segments can have different limiting speeds.
    pub(super) fn rate(&self, fraction: f64) -> Option<f64> {
        if self.base_rate == 0. {
            return Some(0.);
        }
        let time = fraction.clamp(0., 1.);
        let progress_rate = match self.easing {
            Easing::Hold => 0.,
            Easing::Linear => 1.,
            Easing::Smooth => 6. * time * (1. - time),
            Easing::Weighted { x, y } if time == 0. => endpoint_rate(x, y)?,
            Easing::Weighted { x, y } if time == 1. => {
                endpoint_rate([1. - x[1], 1. - x[0]], [1. - y[1], 1. - y[0]])?
            }
            Easing::Weighted { x, y } => {
                let (mut low, mut high) = (0., 1.);
                for _ in 0..48 {
                    let mid = (low + high) / 2.;
                    if cubic(mid, x) < time {
                        low = mid;
                    } else {
                        high = mid;
                    }
                }
                let param = (low + high) / 2.;
                let dx = cubic_derivative(param, x);
                if dx <= 0. {
                    return None;
                }
                cubic_derivative(param, y) / dx
            }
        };
        let rate = self.base_rate * progress_rate;
        rate.is_finite().then_some(rate)
    }
}

fn elapsed(left: Time, right: Time) -> f64 {
    let numerator = right.num as i128 * left.den as i128 - left.num as i128 * right.den as i128;
    numerator as f64 / (right.den as i128 * left.den as i128) as f64
}

fn change(left: &Value, right: &Value) -> Option<f64> {
    if let (Some(left), Some(right)) = (left.as_f64(), right.as_f64()) {
        return Some(right - left);
    }
    let left = left.as_array()?;
    let right = right.as_array()?;
    if left.is_empty() || left.len() != right.len() {
        return None;
    }
    left.iter().zip(right).try_fold(0_f64, |magnitude, (a, b)| {
        Some(magnitude.hypot(b.as_f64()? - a.as_f64()?))
    })
}

fn cubic(u: f64, [a, b]: [f64; 2]) -> f64 {
    3. * (1. - u).powi(2) * u * a + 3. * (1. - u) * u * u * b + u * u * u
}

fn cubic_derivative(u: f64, [a, b]: [f64; 2]) -> f64 {
    3. * ((1. - u).powi(2) * a + 2. * (1. - u) * u * (b - a) + u * u * (1. - b))
}

fn endpoint_rate(x: [f64; 2], y: [f64; 2]) -> Option<f64> {
    // At t=0, the first nonzero coefficient determines the limiting derivative.
    // The reversed control points give the same calculation for t=1.
    let ([xa, xb], [ya, yb]) = (x, y);
    if xa > 0. {
        Some(ya / xa)
    } else if ya > 0. {
        None
    } else if xb > 0. {
        Some(yb / xb)
    } else if yb > 0. {
        None
    } else {
        Some(1.)
    }
}

pub(super) fn display_scale(property: &str, is_effect: bool) -> f64 {
    if !is_effect && percent_property(property) {
        100.
    } else {
        1.
    }
}

pub(super) fn units(property: &str, is_effect: bool) -> &'static str {
    if is_effect {
        return "units/s";
    }
    if percent_property(property) {
        return "%/s";
    }
    match property {
        "position" | "positionX" | "positionY" | "anchor" => "px/s",
        "rotation" | "objectRotationX" | "objectRotationY" | "objectRotationZ" => "°/s",
        "pathTrimStart"
        | "pathTrimEnd"
        | "pathTaperStartLength"
        | "pathTaperEndLength"
        | "pathStartTipWidth"
        | "pathEndTipWidth" => "%/s",
        _ => "units/s",
    }
}

fn percent_property(property: &str) -> bool {
    matches!(property, "opacity" | "scale" | "scaleX" | "scaleY")
        || property.starts_with("objectScale")
        || aetherflow_headless::mask_animation::address(property)
            .is_some_and(|(_, leaf)| leaf == "opacity")
}

#[cfg(test)]
mod tests {
    use super::*;
    use aetherflow_headless::document::{TemporalTangents, Track};
    use serde_json::json;

    fn key(num: i64, den: i64, value: Value) -> Key {
        Key {
            time: Time::new(num, den).unwrap(),
            value,
            tangents: None,
        }
    }

    #[test]
    fn scalar_rate_keeps_sign_and_vector_speed_combines_components() {
        let a = key(0, 1, json!(10.));
        let b = key(2, 1, json!(2.));
        let segment = Segment::new("linear", &a, &b).unwrap();
        for fraction in [0., 0.25, 1.] {
            assert_eq!(segment.rate(fraction), Some(-4.));
        }

        let a = key(0, 1, json!([10., 20.]));
        let b = key(2, 1, json!([16., 12.]));
        let segment = Segment::new("linear", &a, &b).unwrap();
        assert_eq!(segment.rate(0.5), Some(5.));
    }

    #[test]
    fn smooth_and_hold_match_known_rates() {
        let a = key(1, 1, json!(0.));
        let b = key(3, 1, json!(8.));
        let smooth = Segment::new("smooth", &a, &b).unwrap();
        assert_eq!(smooth.rate(0.), Some(0.));
        assert_eq!(smooth.rate(0.5), Some(6.));
        assert_eq!(smooth.rate(1.), Some(0.));
        assert_eq!(Segment::new("hold", &a, &b).unwrap().rate(0.99), Some(0.));
    }

    #[test]
    fn weighted_speed_agrees_with_sampled_values_and_singular_endpoints_are_omitted() {
        let mut a = key(0, 1, json!(0.));
        let mut b = key(2, 1, json!(10.));
        a.tangents = Some(TemporalTangents {
            outgoing: [0.22, 0.13],
            ..Default::default()
        });
        b.tangents = Some(TemporalTangents {
            incoming: [0.42, 0.33],
            ..Default::default()
        });
        let segment = Segment::new("weighted", &a, &b).unwrap();
        let track = Track {
            property: "positionX".into(),
            interpolation: "weighted".into(),
            keys: vec![a.clone(), b.clone()],
        };
        let value = |num| {
            aetherflow_headless::evaluate::sample(&track, Time::new(num, 10000).unwrap())
                .unwrap()
                .as_f64()
                .unwrap()
        };
        let finite_difference = (value(8001) - value(7999)) / 0.0002;
        assert!((segment.rate(0.4).unwrap() - finite_difference).abs() < 1e-6);

        a.tangents = Some(TemporalTangents {
            outgoing: [0., 0.25],
            ..Default::default()
        });
        assert_eq!(Segment::new("weighted", &a, &b).unwrap().rate(0.), None);
        assert!(Segment::new("weighted", &a, &b)
            .unwrap()
            .rate(0.25)
            .unwrap()
            .is_finite());
    }

    #[test]
    fn mask_opacity_uses_percentage_speed_units() {
        let property = aetherflow_headless::mask_animation::property("mask-id", "opacity");
        assert_eq!(display_scale(&property, false), 100.);
        assert_eq!(units(&property, false), "%/s");
        assert_eq!(display_scale(&property, true), 1.);
    }

    #[test]
    fn close_rational_keys_keep_their_nonzero_duration() {
        let a = key(1000, 1, json!(0.));
        let b = key(1_000_000_000_000_001, 1_000_000_000_000, json!(1.));
        let segment = Segment::new("linear", &a, &b).unwrap();
        assert!((segment.rate(0.5).unwrap() / 1e12 - 1.).abs() < 1e-12);
    }
}
