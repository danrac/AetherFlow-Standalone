//! Generic text flow from native measured ink bounds. No templates or pixel rendering.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Direction {
    Column,
    Row,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Anchor {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    Center,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Align {
    Start,
    Center,
    End,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Panel {
    pub color: String,
    pub padding: [f64; 2],
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Accent {
    pub side: Side,
    pub thickness: f64,
    pub fraction: f64,
    pub gap: f64,
    pub color: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Flow {
    pub direction: Direction,
    pub anchor: Anchor,
    pub align: Align,
    pub margin: [f64; 2],
    pub gap: f64,
    #[serde(default)]
    pub panel: Option<Panel>,
    #[serde(default)]
    pub accent: Option<Accent>,
}
#[derive(Debug, PartialEq)]
pub struct Placement {
    pub positions: Vec<[f64; 2]>,
    pub panel: Option<([f64; 2], [f64; 2])>,
    pub accent: Option<([f64; 2], [f64; 2])>,
}
impl Flow {
    pub fn validate(&self) -> Result<(), String> {
        if self
            .margin
            .iter()
            .any(|n| !n.is_finite() || *n < 0. || *n > 2048.)
            || !self.gap.is_finite()
            || !(0. ..=128.).contains(&self.gap)
        {
            return Err("Invalid measured-flow margin/gap".into());
        }
        if let Some(p) = &self.panel {
            super::design_plan::rgba(&p.color)?;
            if p.padding
                .iter()
                .any(|n| !n.is_finite() || !(0. ..=256.).contains(n))
            {
                return Err("Invalid panel padding".into());
            }
        }
        if let Some(a) = &self.accent {
            super::design_plan::rgba(&a.color)?;
            if !a.thickness.is_finite()
                || !(2. ..=24.).contains(&a.thickness)
                || !a.fraction.is_finite()
                || !(0.1..=1.).contains(&a.fraction)
                || !a.gap.is_finite()
                || !(0. ..=32.).contains(&a.gap)
            {
                return Err("Invalid measured accent thickness/fraction/gap".into());
            }
        }
        Ok(())
    }
    pub fn place(&self, canvas: [u32; 2], sizes: &[[f64; 2]]) -> Result<Placement, String> {
        self.validate()?;
        if sizes.is_empty()
            || sizes.len() > 24
            || sizes.iter().flatten().any(|n| !n.is_finite() || *n <= 0.)
        {
            return Err("Flow requires bounded non-empty native text measurements".into());
        }
        let sum = |axis: usize| {
            sizes.iter().map(|s| s[axis]).sum::<f64>() + self.gap * (sizes.len() - 1) as f64
        };
        let max = |axis: usize| sizes.iter().map(|s| s[axis]).fold(0., f64::max);
        let content = match self.direction {
            Direction::Column => [max(0), sum(1)],
            Direction::Row => [sum(0), max(1)],
        };
        let padding = self.panel.as_ref().map_or([0., 0.], |p| p.padding);
        let core = [content[0] + 2. * padding[0], content[1] + 2. * padding[1]];
        let mut extra = [0., 0.];
        if let Some(a) = &self.accent {
            extra[if matches!(a.side, Side::Left | Side::Right) {
                0
            } else {
                1
            }] = a.thickness + a.gap;
        }
        let block = [core[0] + extra[0], core[1] + extra[1]];
        let available = [
            f64::from(canvas[0]) - 2. * self.margin[0],
            f64::from(canvas[1]) - 2. * self.margin[1],
        ];
        if (0..2).any(|i| block[i] > available[i]) {
            let max_padding = [
                ((available[0] - content[0] - extra[0]) / 2.).max(0.),
                ((available[1] - content[1] - extra[1]) / 2.).max(0.),
            ];
            let max_margin = [
                ((f64::from(canvas[0]) - content[0] - extra[0]) / 2.).max(0.),
                ((f64::from(canvas[1]) - content[1] - extra[1]) / 2.).max(0.),
            ];
            return Err(format!("Measured content {:?}; requested block {:?} exceeds available {:?}. Maximum per-side panel padding at current margins is {:?}; maximum margins without padding are {:?}. Revise discretionary padding/margins/gap or report conflicting constraints. No font-size reduction or copy removal was performed.",content,block,available,max_padding,max_margin));
        }
        let mut origin = self.margin;
        match self.anchor {
            Anchor::TopLeft => (),
            Anchor::TopRight => origin[0] = f64::from(canvas[0]) - self.margin[0] - block[0],
            Anchor::BottomLeft => origin[1] = f64::from(canvas[1]) - self.margin[1] - block[1],
            Anchor::BottomRight => {
                origin[0] = f64::from(canvas[0]) - self.margin[0] - block[0];
                origin[1] = f64::from(canvas[1]) - self.margin[1] - block[1];
            }
            Anchor::Center => {
                origin = [
                    (f64::from(canvas[0]) - block[0]) / 2.,
                    (f64::from(canvas[1]) - block[1]) / 2.,
                ]
            }
        }
        let whole_origin = origin;
        if let Some(a) = &self.accent {
            if a.side == Side::Left {
                origin[0] += extra[0];
            }
            if a.side == Side::Top {
                origin[1] += extra[1];
            }
        }
        let accent = self.accent.as_ref().map(|a| {
            let vertical = matches!(a.side, Side::Left | Side::Right);
            let length = core[if vertical { 1 } else { 0 }] * a.fraction;
            let cross_space = core[if vertical { 1 } else { 0 }] - length;
            let offset = match self.align {
                Align::Start => 0.,
                Align::Center => cross_space / 2.,
                Align::End => cross_space,
            };
            match a.side {
                Side::Left => ([whole_origin[0], origin[1] + offset], [a.thickness, length]),
                Side::Right => (
                    [origin[0] + core[0] + a.gap, origin[1] + offset],
                    [a.thickness, length],
                ),
                Side::Top => ([origin[0] + offset, whole_origin[1]], [length, a.thickness]),
                Side::Bottom => (
                    [origin[0] + offset, origin[1] + core[1] + a.gap],
                    [length, a.thickness],
                ),
            }
        });
        let mut cursor = 0.;
        let mut positions = vec![];
        for size in sizes {
            let cross = match self.direction {
                Direction::Column => 0,
                Direction::Row => 1,
            };
            let difference = content[cross] - size[cross];
            let offset = match self.align {
                Align::Start => 0.,
                Align::Center => difference / 2.,
                Align::End => difference,
            };
            let local = match self.direction {
                Direction::Column => [offset, cursor],
                Direction::Row => [cursor, offset],
            };
            positions.push([
                origin[0] + padding[0] + local[0],
                origin[1] + padding[1] + local[1],
            ]);
            cursor += size[1 - cross] + self.gap;
        }
        Ok(Placement {
            positions,
            panel: self.panel.as_ref().map(|_| (origin, core)),
            accent,
        })
    }
    pub fn schema() -> Value {
        let pair = json!({"type":"array","minItems":2,"maxItems":2,"items":{"type":"number","minimum":0,"maximum":256}});
        json!({"type":"object","additionalProperties":false,"required":["direction","anchor","align","margin","gap","panel","accent"],"properties":{
            "accent":{"oneOf":[{"type":"null"},{"type":"object","additionalProperties":false,"required":["side","thickness","fraction","gap","color"],"properties":{"side":{"enum":["left","right","top","bottom"]},"thickness":{"type":"number","minimum":2,"maximum":24},"fraction":{"type":"number","minimum":0.1,"maximum":1},"gap":{"type":"number","minimum":0,"maximum":32},"color":{"type":"string","pattern":"^#[0-9A-Fa-f]{6}([0-9A-Fa-f]{2})?$"}}}]},"direction":{"enum":["column","row"]},"anchor":{"enum":["topLeft","topRight","bottomLeft","bottomRight","center"]},"align":{"enum":["start","center","end"]},"margin":pair,"gap":{"type":"number","minimum":0,"maximum":128},"panel":{"oneOf":[{"type":"null"},{"type":"object","additionalProperties":false,"required":["color","padding"],"properties":{"color":{"type":"string","pattern":"^#[0-9A-Fa-f]{6}([0-9A-Fa-f]{2})?$"},"padding":pair}}]}}})
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn flow() -> Flow {
        Flow {
            direction: Direction::Column,
            anchor: Anchor::BottomLeft,
            align: Align::Start,
            margin: [32., 24.],
            gap: 6.,
            panel: None,
            accent: None,
        }
    }
    #[test]
    fn actual_variable_height_lines_fit_without_font_or_copy_changes() {
        let p = flow()
            .place([640, 360], &[[200., 30.], [180., 20.], [80., 18.]])
            .unwrap();
        assert_eq!(p.positions, vec![[32., 256.], [32., 292.], [32., 318.]]);
        let mut f = flow();
        f.anchor = Anchor::BottomRight;
        f.align = Align::End;
        assert_eq!(
            f.place([640, 360], &[[200., 30.], [180., 20.], [80., 18.]])
                .unwrap()
                .positions,
            vec![[408., 256.], [428., 292.], [528., 318.]]
        );
    }
    #[test]
    fn panel_uses_measured_content_and_padding() {
        let mut f = flow();
        f.panel = Some(Panel {
            color: "#204080".into(),
            padding: [12., 8.],
        });
        let p = f
            .place([640, 360], &[[200., 30.], [180., 20.], [80., 18.]])
            .unwrap();
        assert_eq!(p.panel, Some(([32., 240.], [224., 96.])));
        assert_eq!(p.positions[0], [44., 248.]);
        assert_eq!(p.positions[2], [44., 310.]);
    }
    #[test]
    fn rows_and_center_use_each_actual_width() {
        let mut f = flow();
        f.direction = Direction::Row;
        f.anchor = Anchor::Center;
        f.align = Align::Center;
        let p = f.place([640, 360], &[[100., 30.], [60., 10.]]).unwrap();
        assert_eq!(p.positions, vec![[237., 165.], [343., 175.]]);
    }
    #[test]
    fn accents_attach_to_measured_block_and_reserve_space_at_every_edge() {
        for (side, expected_text, expected_accent) in [
            (Side::Left, [52., 306.], ([32., 306.], [8., 15.])),
            (Side::Right, [32., 306.], ([244., 306.], [8., 15.])),
            (Side::Top, [32., 306.], ([32., 286.], [100., 8.])),
            (Side::Bottom, [32., 286.], ([32., 328.], [100., 8.])),
        ] {
            let mut f = flow();
            f.accent = Some(Accent {
                side,
                thickness: 8.,
                fraction: 0.5,
                gap: 12.,
                color: "#cc9933".into(),
            });
            let p = f.place([640, 360], &[[200., 30.]]).unwrap();
            assert_eq!(p.positions, vec![expected_text]);
            assert_eq!(p.accent, Some(expected_accent));
        }
    }
    #[test]
    fn accent_overflow_and_nonfinite_values_fail_without_resizing_type() {
        let mut f = flow();
        f.accent = Some(Accent {
            side: Side::Right,
            thickness: 24.,
            fraction: 1.,
            gap: 32.,
            color: "#cc9933".into(),
        });
        assert!(f.place([640, 360], &[[550., 30.]]).is_err());
        f.accent.as_mut().unwrap().fraction = f64::NAN;
        assert!(f.validate().is_err());
    }
    #[test]
    fn impossible_and_nonfinite_layouts_fail_without_shrinking() {
        assert!(flow().place([640, 360], &[[600., 30.]]).is_err());
        assert!(flow().place([640, 360], &[[100., 400.]]).is_err());
        assert!(flow().place([640, 360], &[[f64::NAN, 20.]]).is_err());
        assert!(flow().place([640, 360], &[]).is_err());
    }
}
