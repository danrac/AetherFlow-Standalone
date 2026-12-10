//! Native light layers and deterministic opaque-geometry hard shadows.
use crate::{
    document::{Document, Layer, Time},
    error, evaluate, Result,
};
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Directional,
    Point,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub kind: Kind,
    pub intensity: f64,
    pub color: [f64; 3],
    pub distance: f64,
    pub shadows: bool,
    pub bias: f64,
    #[serde(default, skip_serializing_if = "zero")]
    pub softness: f64,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub shadow_samples: u32,
}
fn zero(v: &f64) -> bool {
    *v == 0.
}
fn one() -> u32 {
    1
}
fn is_one(v: &u32) -> bool {
    *v == 1
}
impl Default for Source {
    fn default() -> Self {
        Self {
            kind: Kind::Directional,
            intensity: 1.,
            color: [1.; 3],
            distance: 500.,
            shadows: false,
            bias: 0.05,
            softness: 0.,
            shadow_samples: 1,
        }
    }
}
pub const PROPERTIES: [&str; 5] = [
    "lightIntensity",
    "lightRed",
    "lightGreen",
    "lightBlue",
    "lightDistance",
];
pub fn property(name: &str) -> Option<usize> {
    PROPERTIES.iter().position(|p| *p == name)
}
pub fn base(source: &Source, index: usize) -> f64 {
    match index {
        0 => source.intensity,
        1..=3 => source.color[index - 1],
        _ => source.distance,
    }
}
pub fn set(source: &mut Source, index: usize, value: f64) {
    match index {
        0 => source.intensity = value,
        1..=3 => source.color[index - 1] = value,
        _ => source.distance = value,
    }
}
pub fn bounds(index: usize) -> std::ops::RangeInclusive<f64> {
    match index {
        0 => 0. ..=100.,
        1..=3 => 0. ..=1.,
        _ => 1. ..=100000.,
    }
}
pub fn validate(doc: &Document, l: &Layer) -> Result<()> {
    if (l.kind == "light") != l.light.is_some() {
        return Err(error(
            "INVALID_VALUE",
            &l.id,
            "Light type/settings mismatch",
        ));
    }
    if let Some(s) = &l.light {
        if !l.scene_3d
            || l.source.is_some()
            || l.camera.is_some()
            || crate::parenting::link(doc, &l.id).is_some()
            || !doc.required_features.iter().any(|f| f == "scene-lights.v1")
            || !s.softness.is_finite()
            || !(0. ..=if s.kind == Kind::Point { 10000. } else { 15. }).contains(&s.softness)
            || ![1, 4, 8, 16].contains(&s.shadow_samples)
            || (s.softness > 0. && !doc.required_features.iter().any(|f| f == "soft-shadows.v1"))
            || !s.bias.is_finite()
            || !(0.0001..=10.).contains(&s.bias)
            || (0..5).any(|i| !base(s, i).is_finite() || !bounds(i).contains(&base(s, i)))
        {
            return Err(error(
                "INVALID_VALUE",
                &l.id,
                "Light requires unparented 3D space, scene-lights.v1 and bounded parameters",
            ));
        }
    }
    Ok(())
}
pub fn create(doc: &Document, kind: Kind) -> Result<(Document, String)> {
    if doc
        .composition()
        .layers
        .iter()
        .filter(|l| l.light.is_some())
        .count()
        >= 8
    {
        return Err(error(
            "LIMIT_EXCEEDED",
            "lights",
            "At most eight light layers per composition",
        ));
    }
    let (id, crate::session::Command::ReplaceDocument { document: next }) =
        crate::editor::new_null(doc)?
    else {
        unreachable!()
    };
    let mut next = crate::scene3d::toggle(&next, std::slice::from_ref(&id), true)?;
    let c = next.composition_mut();
    let center = [c.width as f64 * 0.5, c.height as f64 * 0.5, 500.];
    let l = c.layers.iter_mut().find(|l| l.id == id).unwrap();
    let source = l.source.take();
    l.kind = "light".into();
    l.name = match kind {
        Kind::Directional => "Directional Light",
        Kind::Point => "Point Light",
    }
    .into();
    l.light = Some(Source {
        kind,
        ..Default::default()
    });
    l.object_transform.as_mut().unwrap().position = center;
    next.assets.retain(|a| Some(&a.id) != source.as_ref());
    crate::editor::feature(&mut next, "scene-lights.v1");
    next.validate()?;
    Ok((next, id))
}
#[derive(Clone, Debug)]
pub struct Resolved {
    pub vector: [f64; 3],
    pub source: Source,
}
pub fn resolved(doc: &Document, time: Time) -> Result<Vec<Resolved>> {
    let mut lights = Vec::new();
    for layer in &doc.composition().layers {
        let Some(source) = &layer.light else {
            continue;
        };
        if !evaluate::layer_enabled(layer, time) {
            continue;
        }
        let mut source = source.clone();
        for t in &layer.tracks {
            if let Some(i) = property(&t.property) {
                set(
                    &mut source,
                    i,
                    evaluate::sample(t, layer.render_time.unwrap_or(time))?
                        .as_f64()
                        .unwrap(),
                );
            }
        }
        let transform = evaluate::object_transform(layer, time)?.unwrap();
        let mut vector = if source.kind == Kind::Point {
            transform.position
        } else {
            [0., 0., 1.]
        };
        if source.kind == Kind::Directional {
            for (axis, (a, b)) in [(1, 2), (2, 0), (0, 1)].into_iter().enumerate() {
                let (s, c) = transform.rotation[axis].to_radians().sin_cos();
                let x = vector[a] * c - vector[b] * s;
                vector[b] = vector[a] * s + vector[b] * c;
                vector[a] = x;
            }
        }
        if lights.len() >= 8 {
            return Err(error(
                "LIMIT_EXCEEDED",
                "lights",
                "At most eight active lights",
            ));
        }
        lights.push(Resolved { vector, source });
    }
    Ok(lights)
}
pub type Occluder = [[f64; 3]; 3];
#[derive(Clone, Debug, PartialEq)]
pub struct TransparentOccluder {
    pub triangle: Occluder,
    /// Fraction of direct light that survives the occluder.
    pub transmission: f64,
    /// Linear-light tint applied to the transmitted direct light.
    pub color: [f64; 3],
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.into_iter().zip(b).map(|(a, b)| a * b).sum()
}
fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn unit(v: [f64; 3]) -> [f64; 3] {
    let len = dot(v, v).sqrt().max(1e-12);
    v.map(|x| x / len)
}
pub fn blocked(
    origin: [f64; 3],
    direction: [f64; 3],
    limit: f64,
    bias: f64,
    triangles: &[Occluder],
) -> bool {
    triangles.iter().any(|tri| {
        let e1 = sub(tri[1], tri[0]);
        let e2 = sub(tri[2], tri[0]);
        let h = cross(direction, e2);
        let det = dot(e1, h);
        if det.abs() < 1e-9 {
            return false;
        }
        let inv = 1. / det;
        let s = sub(origin, tri[0]);
        let u = dot(s, h) * inv;
        if !(0. ..=1.).contains(&u) {
            return false;
        }
        let q = cross(s, e1);
        let v = dot(direction, q) * inv;
        if v < 0. || u + v > 1. {
            return false;
        }
        let t = dot(e2, q) * inv;
        t > bias && t < limit - bias
    })
}

fn hit_distance(
    origin: [f64; 3],
    direction: [f64; 3],
    limit: f64,
    bias: f64,
    triangle: &Occluder,
) -> Option<f64> {
    let e1 = sub(triangle[1], triangle[0]);
    let e2 = sub(triangle[2], triangle[0]);
    let h = cross(direction, e2);
    let det = dot(e1, h);
    if det.abs() < 1e-9 {
        return None;
    }
    let inv = 1. / det;
    let delta = sub(origin, triangle[0]);
    let u = dot(delta, h) * inv;
    if !(0. ..=1.).contains(&u) {
        return None;
    }
    let q = cross(delta, e1);
    let v = dot(direction, q) * inv;
    if v < 0. || u + v > 1. {
        return None;
    }
    let t = dot(e2, q) * inv;
    (t > bias && t < limit - bias).then_some(t)
}

fn transparent_factor(
    origin: [f64; 3],
    direction: [f64; 3],
    limit: f64,
    bias: f64,
    occluders: &[TransparentOccluder],
) -> f64 {
    occluders
        .iter()
        .filter_map(|occluder| {
            hit_distance(origin, direction, limit, bias, &occluder.triangle)
                .map(|_| occluder.transmission.clamp(0., 1.))
        })
        .product()
}
fn transparent_color_factor(
    origin: [f64; 3],
    direction: [f64; 3],
    limit: f64,
    bias: f64,
    occluders: &[TransparentOccluder],
) -> [f64; 3] {
    let mut factor = [1.; 3];
    for occluder in occluders {
        if hit_distance(origin, direction, limit, bias, &occluder.triangle).is_some() {
            for (channel, value) in factor.iter_mut().enumerate() {
                *value *= occluder.color[channel].clamp(0., 1.);
            }
        }
    }
    factor
}
pub fn contribution(
    material: &crate::lighting::Surface,
    point: [f64; 3],
    normal: [f64; 3],
    view: [f64; 3],
    color: [f64; 3],
    lights: &[Resolved],
    occluders: &[Occluder],
) -> [f64; 3] {
    contribution_with_transparent(material, point, normal, view, color, lights, occluders, &[])
}

#[allow(clippy::too_many_arguments)]
pub fn contribution_with_transparent(
    material: &crate::lighting::Surface,
    point: [f64; 3],
    normal: [f64; 3],
    view: [f64; 3],
    color: [f64; 3],
    lights: &[Resolved],
    occluders: &[Occluder],
    transparent: &[TransparentOccluder],
) -> [f64; 3] {
    let view = unit(view);
    let mut n = unit(normal);
    if dot(n, view) < 0. {
        n = n.map(|v| -v);
    }
    let mut result = [0.; 3];
    let exponent = 2. / material.roughness.max(0.04).powi(2) - 2.;
    for light in lights {
        let s = &light.source;
        let vector = if s.kind == Kind::Point {
            sub(light.vector, point)
        } else {
            light.vector
        };
        let distance = dot(vector, vector).sqrt();
        let direction = unit(vector);
        let diffuse = dot(n, direction).max(0.);
        if diffuse <= 0. {
            continue;
        }
        let scalar_visibility = visibility_with_transparent(light, point, occluders, transparent);
        if scalar_visibility == 0. {
            continue;
        }
        let ray = if s.kind == Kind::Point {
            sub(light.vector, point)
        } else {
            light.vector
        };
        let limit = if s.kind == Kind::Point {
            dot(ray, ray).sqrt()
        } else {
            1e12
        };
        let tint = transparent_color_factor(point, unit(ray), limit, s.bias, transparent);
        let attenuation = if s.kind == Kind::Point {
            s.distance.powi(2) / distance.powi(2).max(s.distance.powi(2) * 0.0001)
        } else {
            1.
        };
        let spec = material.specular
            * dot(n, unit(std::array::from_fn(|i| view[i] + direction[i])))
                .max(0.)
                .powf(exponent);
        let pbr = if material.model == crate::lighting::Model::MetallicRoughness {
            crate::pbr::direct(material, color, n, view, direction)
        } else {
            [0.; 3]
        };
        for i in 0..3 {
            result[i] += s.color[i]
                * s.intensity
                * attenuation
                * scalar_visibility
                * tint[i]
                * (if material.model == crate::lighting::Model::MetallicRoughness {
                    pbr[i]
                } else {
                    color[i] * diffuse + spec
                });
        }
    }
    result
}

/// Deterministic projected-disc shadow spread, not a finite area-light BRDF.
pub fn visibility(light: &Resolved, point: [f64; 3], occluders: &[Occluder]) -> f64 {
    visibility_with_transparent(light, point, occluders, &[])
}

/// Deterministic shadow visibility with scalar transmission through bounded
/// transparent occluders. The same ray pattern as `visibility` is retained so
/// hard and soft shadows stay reproducible.
pub fn visibility_with_transparent(
    light: &Resolved,
    point: [f64; 3],
    occluders: &[Occluder],
    transparent: &[TransparentOccluder],
) -> f64 {
    let s = &light.source;
    if !s.shadows {
        return 1.;
    }
    if s.softness == 0. {
        let ray = if s.kind == Kind::Point {
            sub(light.vector, point)
        } else {
            light.vector
        };
        let limit = if s.kind == Kind::Point {
            dot(ray, ray).sqrt()
        } else {
            1e12
        };
        let direction = unit(ray);
        if blocked(point, direction, limit, s.bias, occluders) {
            return 0.;
        } else {
            return transparent_factor(point, direction, limit, s.bias, transparent);
        }
    }
    let dot32 = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let unit32 = |v: [f32; 3]| {
        let len = dot32(v, v).sqrt().max(1e-12);
        v.map(|x| x / len)
    };
    let cross32 = |a: [f32; 3], b: [f32; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let quantize = |x: f32| (x * 4096.).round() / 4096.;
    let point = point.map(|x| {
        if s.softness > 0. {
            ((x as f32 * 64.).round()) / 64.
        } else {
            x as f32
        }
    });
    let delta: [f32; 3] = std::array::from_fn(|i| {
        light.vector[i] as f32 - if s.kind == Kind::Point { point[i] } else { 0. }
    });
    let dir = unit32(delta);
    let samples = if s.softness > 0. { s.shadow_samples } else { 1 };
    let axis = if dir[1].abs() < 0.9 {
        [0., 1., 0.]
    } else {
        [1., 0., 0.]
    };
    let u = unit32(cross32(dir, axis));
    let v = cross32(dir, u);
    let radius = if s.kind == Kind::Point {
        s.softness as f32
    } else {
        s.softness.to_radians().tan() as f32
    };
    // Exact f32 coefficients are shared with the WGSL sample table.
    #[allow(clippy::excessive_precision)]
    let disc: [[f32; 2]; 16] = [
        [1.0, 0.0],
        [-0.7373688817024231, 0.6754903197288513],
        [0.08742572367191315, -0.9961710572242737],
        [0.6084388494491577, 0.7936007380485535],
        [-0.9847134947776794, -0.1741819530725479],
        [0.843755304813385, -0.536728024482727],
        [-0.2596043050289154, 0.9657150506973267],
        [-0.4609070122241974, -0.8874484300613403],
        [0.9393212795257568, 0.3430386185646057],
        [-0.9243455529212952, 0.3815564215183258],
        [0.4238460063934326, -0.9057343006134033],
        [0.29928386211395264, 0.9541641473770142],
        [-0.8652111887931824, -0.5014075636863708],
        [0.9766757488250732, -0.21471942961215973],
        [-0.5751294493675232, 0.818062424659729],
        [-0.12851068377494812, -0.9917080998420715],
    ];
    let mut visible = 0.;
    for i in 0..samples {
        let r = if samples == 1 {
            0.
        } else {
            ((i as f32 + 0.5) / samples as f32).sqrt() * radius
        };
        let [cs, sn] = disc[i as usize];
        let ray: [f32; 3] = std::array::from_fn(|j| {
            let x = (if s.kind == Kind::Point {
                delta[j]
            } else {
                dir[j]
            }) + r * (u[j] * cs + v[j] * sn);
            if s.softness > 0. {
                quantize(x)
            } else {
                x
            }
        });
        let limit = if s.kind == Kind::Point {
            dot32(ray, ray).sqrt()
        } else {
            1e12
        };
        let direction = unit32(ray);
        let hit = occluders.iter().any(|triangle| {
            let origin = triangle[0].map(|x| x as f32);
            let e1 = std::array::from_fn(|j| triangle[1][j] as f32 - origin[j]);
            let e2 = std::array::from_fn(|j| triangle[2][j] as f32 - origin[j]);
            let plane = cross32(e1, e2);
            let origin_delta = std::array::from_fn(|j| point[j] - origin[j]);
            if dot32(origin_delta, unit32(plane)).abs() < s.bias as f32 {
                return false;
            }
            let h = cross32(direction, e2);
            let det = dot32(e1, h);
            if det.abs() < 1e-9 {
                return false;
            }
            let delta = std::array::from_fn(|j| point[j] - origin[j]);
            let u = dot32(delta, h) / det;
            if !(-0.00001..=1.00001).contains(&u) {
                return false;
            }
            let q = cross32(delta, e1);
            let v = dot32(direction, q) / det;
            if v < -0.00001 || u + v > 1.00001 {
                return false;
            }
            let t = dot32(e2, q) / det;
            t > s.bias as f32 && t < limit - s.bias as f32
        });
        if !hit {
            visible += transparent_factor(
                point.map(|v| v as f64),
                direction.map(|v| v as f64),
                limit as f64,
                s.bias,
                transparent,
            );
        }
    }
    visible / samples as f64
}
