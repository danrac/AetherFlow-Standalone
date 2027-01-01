//! Bounded geometry/colour review, never a subjective design or accessibility certification.
use super::design_plan::{rgba, Layer, OptionPlan};
use std::collections::BTreeMap;
#[derive(Clone, Debug, Default)]
pub struct Review {
    pub warnings: Vec<String>,
    pub blocking: Vec<String>,
}
fn luminance(hex: &str) -> Result<(f64, f64), String> {
    let c = rgba(hex)?;
    let linear = |v: u8| {
        let v = f64::from(v) / 255.;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    Ok((
        0.2126 * linear(c[0]) + 0.7152 * linear(c[1]) + 0.0722 * linear(c[2]),
        f64::from(c[3]) / 255.,
    ))
}
fn contrast(text: &str, background: &str) -> Result<Option<f64>, String> {
    let (t, a) = luminance(text)?;
    let (b, ba) = luminance(background)?;
    if ba < 1. {
        return Ok(None);
    }
    let effective = a * t + (1. - a) * b;
    Ok(Some((effective.max(b) + 0.05) / (effective.min(b) + 0.05)))
}
/// Evaluate settled native ink bounds against the nearest fully covering opaque
/// rectangle behind the text. Unknown/translucent/partial backgrounds stay unknown.
/// No canvas/background colour is invented for transparent compositions.
pub fn inspect(plan: &OptionPlan, sizes: &BTreeMap<String, [f64; 2]>) -> Result<Review, String> {
    let mut review = Review::default();
    let mut unknown = false;
    for (i, layer) in plan.layers.iter().enumerate() {
        let Layer::Text {
            id,
            position: p,
            color,
            ..
        } = layer
        else {
            continue;
        };
        let size = sizes
            .get(id)
            .ok_or("Quality review requires native ink measurements")?;
        let mut backing = None;
        for behind in plan.layers[..i].iter().rev() {
            let Layer::Rect {
                position: b,
                size: bs,
                color: bc,
                ..
            } = behind
            else {
                continue;
            };
            let intersects = (0..2).all(|a| p[a] < b[a] + bs[a] && p[a] + size[a] > b[a]);
            if !intersects {
                continue;
            }
            if (0..2).all(|a| b[a] <= p[a] + 0.001 && b[a] + bs[a] + 0.001 >= p[a] + size[a]) {
                backing = contrast(color, bc)?.map(|ratio| (ratio, bc.as_str()));
            }
            break;
        }
        if let Some((ratio, background)) = backing {
            if ratio < 3. {
                let (b, _) = luminance(background)?;
                let dark_max = (b + 0.05) / 3. - 0.05;
                let light_min = 3. * (b + 0.05) - 0.05;
                let direction = if light_min > 1. {
                    format!("This backing is light: use darker text with effective linear luminance <= {dark_max:.3}, or change the backing. Making the text lighter cannot meet the floor.")
                } else if dark_max < 0. {
                    format!("This backing is dark: use lighter text with effective linear luminance >= {light_min:.3}, or change the backing. Making the text darker cannot meet the floor.")
                } else {
                    format!("Effective text luminance must be <= {dark_max:.3} or >= {light_min:.3}, or change the backing.")
                };
                review.blocking.push(format!("Option {} text {id} foreground {color} on known backing {background} has measured settled contrast {ratio:.2}:1, below the 3:1 proposal readability floor. {direction} Correct this option's discretionary foreground/backing colours and return a revised design, without changing protected copy. This is a rejected draft, not task completion; report a conflict only if the original brief makes those colours mandatory.",plan.id));
            }
        } else {
            unknown = true;
        }
    }
    if unknown {
        review.warnings.push("Some text has no fully known opaque backing. Contrast against future footage/backgrounds requires visual review.".into());
    }
    if let Some(warning) = panel_spacing_warning(plan) {
        review.warnings.push(warning);
    }
    Ok(review)
}
pub fn panel_spacing_warning(plan: &OptionPlan) -> Option<String> {
    let panel = plan.flow.as_ref()?.panel.as_ref()?;
    let largest = plan
        .layers
        .iter()
        .filter_map(|l| {
            if let Layer::Text { size, .. } = l {
                Some(*size)
            } else {
                None
            }
        })
        .fold(0., f64::max);
    panel.padding.iter().any(|p| *p < largest * 0.25).then(|| "Fitted panel has tight text padding; review edge spacing unless a flush treatment is intentional.".into())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn independent_colour_ratios_and_transparency() {
        assert!((contrast("#ffffff", "#000000").unwrap().unwrap() - 21.).abs() < 1e-9);
        assert!((contrast("#808080", "#808080").unwrap().unwrap() - 1.).abs() < 1e-9);
        assert_eq!(contrast("#ffffff", "#00000080").unwrap(), None);
        assert!(contrast("#ffffff00", "#000000").unwrap().unwrap() < 1.01);
    }
    #[test]
    fn tight_panel_spacing_is_advisory_and_scales_with_type() {
        use super::super::design_layout::{Align, Anchor, Direction, Flow, Panel};
        let mut p = option();
        p.flow = Some(Flow {
            direction: Direction::Column,
            anchor: Anchor::TopLeft,
            align: Align::Start,
            margin: [24., 24.],
            gap: 8.,
            accent: None,
            panel: Some(Panel {
                color: "#ffffff".into(),
                padding: [0., 0.],
            }),
        });
        assert!(panel_spacing_warning(&p).is_some());
        p.flow.as_mut().unwrap().panel.as_mut().unwrap().padding = [12., 12.];
        assert!(panel_spacing_warning(&p).is_none());
    }
    fn option() -> OptionPlan {
        OptionPlan {
            id: "test".into(),
            label: "test".into(),
            size: [640, 360],
            seconds: 3,
            flow: None,
            layers: vec![
                Layer::Rect {
                    id: "back".into(),
                    position: [0., 0.],
                    size: [300., 100.],
                    color: "#ffffff".into(),
                    motion: None,
                },
                Layer::Text {
                    id: "copy".into(),
                    position: [10., 10.],
                    text: "Copy".into(),
                    font_id: "font".into(),
                    size: 24.,
                    color: "#eeeeee".into(),
                    weight: 400,
                    motion: None,
                },
            ],
        }
    }
    #[test]
    fn known_low_contrast_blocks_without_mutation() {
        let p = option();
        let before = p.clone();
        let sizes = BTreeMap::from([("copy".into(), [100., 24.])]);
        let review = inspect(&p, &sizes).unwrap();
        assert_eq!(review.blocking.len(), 1);
        assert!(review.blocking[0]
            .contains("Option test text copy foreground #eeeeee on known backing #ffffff"));
        assert!(review.blocking[0].contains("Making the text lighter cannot meet the floor"));
        assert_eq!(p, before);
    }
    #[test]
    fn unknown_partial_and_translucent_backgrounds_do_not_invent_contrast() {
        let sizes = BTreeMap::from([("copy".into(), [100., 24.])]);
        for color in ["#ffffff80", "#ffffff"] {
            let mut p = option();
            if let Layer::Rect { size, color: c, .. } = &mut p.layers[0] {
                *size = [20., 20.];
                *c = color.into();
            }
            let review = inspect(&p, &sizes).unwrap();
            assert!(review.blocking.is_empty());
            assert_eq!(review.warnings.len(), 1);
        }
    }
    #[test]
    fn opaque_readable_backing_passes_and_missing_measurement_is_rejected() {
        let mut p = option();
        if let Layer::Text { color, .. } = &mut p.layers[1] {
            *color = "#000000".into();
        }
        let r = inspect(&p, &BTreeMap::from([("copy".into(), [100., 24.])])).unwrap();
        assert!(r.blocking.is_empty());
        assert!(r.warnings.is_empty());
        assert!(inspect(&p, &BTreeMap::new()).is_err());
    }
}
