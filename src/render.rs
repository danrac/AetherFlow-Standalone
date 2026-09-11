use crate::{
    document::{Document, Time},
    error, evaluate, Result,
};
use serde::Serialize;
#[derive(Debug, Serialize)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub time: Time,
    pub pixels: Vec<[f32; 4]>,
}
pub fn at_frame(doc: &Document, frame: i64) -> Result<Image> {
    doc.validate()?;
    at_time(doc, evaluate::frame_time(doc.composition(), frame)?)
}
pub fn at_time(doc: &Document, time: Time) -> Result<Image> {
    doc.validate()?;
    at_time_inner(doc, time, 0)
}
pub(crate) fn at_time_inner(doc: &Document, time: Time, depth: usize) -> Result<Image> {
    if depth >= 8 {
        return Err(error("LIMIT_EXCEEDED", "composition", "nesting limit"));
    }
    let t = time.validated()?;
    let c = doc.composition();
    if c.layers.iter().any(|l| {
        c.layer_order.contains(&l.id)
            && (l.blend != "normal"
                || l.matte.is_some()
                || l.effects.iter().any(crate::effects::extended))
    }) {
        return extended_composite(doc, time, depth);
    }
    if t.num < 0 || !t.compare(c.duration).is_lt() {
        return Err(error(
            "TIME_OUT_OF_RANGE",
            "time",
            "composition range is [0,duration)",
        ));
    }
    let mut pixels = vec![[0.0_f32; 4]; c.width as usize * c.height as usize];
    let mut group = Vec::new();
    for id in &c.layer_order {
        let l = c.layers.iter().find(|l| &l.id == id).unwrap();
        if l.camera.is_some() {
            continue;
        }
        if l.scene_3d {
            group.push(l);
            continue;
        }
        if !group.is_empty() {
            crate::scene3d::composite(doc, &group, t, &mut pixels, depth)?;
            group.clear();
        }
        if !evaluate::layer_active(l, t) {
            continue;
        } // No effect inputs exist in this slice.
        let source_time = evaluate::source_time(l, t)?;
        let (p, o) = evaluate::layer_values(l, t)?;
        let tr = evaluate::transform(l, t)?;
        let parented = crate::parenting::link(doc, &l.id).is_some();
        let world = crate::parenting::world(doc, l, t)?;
        let (size, color) = evaluate::material(doc, l);
        let nested = if let Some(source) = l
            .source
            .as_ref()
            .and_then(|id| doc.compositions.iter().find(|c| &c.id == id))
        {
            if !source_time.compare(source.duration).is_lt() {
                continue;
            }
            let mut child = doc.clone();
            child.active_composition = Some(source.id.clone());
            Some(at_time_inner(&child, source_time, depth + 1)?)
        } else {
            None
        };
        let source = l
            .source
            .as_ref()
            .and_then(|id| doc.assets.iter().find(|a| &a.id == id));
        if source.is_some_and(|s| {
            s.kind == "audio" || s.duration.is_some_and(|d| source_time.seconds() >= d)
        }) {
            continue;
        }
        let object = evaluate::object_transform(l, t)?;
        let raster = source
            .filter(|s| s.kind != "solid")
            .map(|s| crate::media::raster_object(s, source_time, object.as_ref()))
            .transpose()?;
        let a = (color[3] * o) as f32;
        let src = [
            (color[0] as f32) * a,
            (color[1] as f32) * a,
            (color[2] as f32) * a,
            a,
        ];
        let corners = [[0., 0.], [size[0], 0.], size, [0., size[1]]].map(|point| {
            if parented {
                crate::parenting::point(world, point)
            } else {
                evaluate::world(point, p, &tr)
            }
        });
        let xmin = corners
            .iter()
            .map(|p| p[0])
            .fold(f64::INFINITY, f64::min)
            .floor()
            .clamp(0., c.width as f64) as u32;
        let xmax = corners
            .iter()
            .map(|p| p[0])
            .fold(f64::NEG_INFINITY, f64::max)
            .ceil()
            .clamp(0., c.width as f64) as u32;
        let ymin = corners
            .iter()
            .map(|p| p[1])
            .fold(f64::INFINITY, f64::min)
            .floor()
            .clamp(0., c.height as f64) as u32;
        let ymax = corners
            .iter()
            .map(|p| p[1])
            .fold(f64::NEG_INFINITY, f64::max)
            .ceil()
            .clamp(0., c.height as f64) as u32;
        let mapping = crate::parenting::inverse(world)?;
        let original = evaluate::Mapping::new(p, tr);
        let mut coverage_world = world;
        coverage_world[4] -= xmin as f64;
        coverage_world[5] -= ymin as f64;
        let vector_mask =
            crate::vector_coverage::mask(l, size, coverage_world, xmax - xmin, ymax - ymin);
        for y in ymin..ymax {
            for x in xmin..xmax {
                let sample = [x as f64 + 0.5, y as f64 + 0.5];
                let [mut lx, mut ly] = if parented {
                    crate::parenting::point(mapping, sample)
                } else {
                    original.local(sample)
                };
                let coverage = vector_mask.as_ref().map_or(
                    if lx >= 0. && ly >= 0. && lx < size[0] && ly < size[1] {
                        1.
                    } else {
                        0.
                    },
                    |m| m.data()[((y - ymin) * (xmax - xmin) + x - xmin) as usize] as f32 / 255.,
                );
                if coverage > 0. {
                    lx = lx.clamp(0., (size[0] - 1e-9).max(0.));
                    ly = ly.clamp(0., (size[1] - 1e-9).max(0.));
                    let src = if let Some(image) = &nested {
                        let pixel = image.pixels
                            [ly.floor() as usize * image.width as usize + lx.floor() as usize];
                        let alpha = pixel[3] as f64;
                        let mut color = if alpha > 0. {
                            [
                                pixel[0] as f64 / alpha,
                                pixel[1] as f64 / alpha,
                                pixel[2] as f64 / alpha,
                                alpha,
                            ]
                        } else {
                            [0.; 4]
                        };
                        evaluate::effects(&mut color, &l.effects);
                        let a = (color[3] * o) as f32;
                        [
                            color[0] as f32 * a,
                            color[1] as f32 * a,
                            color[2] as f32 * a,
                            a,
                        ]
                    } else if let Some(image) = &raster {
                        let x = (lx / size[0] * image.width as f64)
                            .floor()
                            .clamp(0., image.width as f64 - 1.)
                            as usize;
                        let y = (ly / size[1] * image.height as f64)
                            .floor()
                            .clamp(0., image.height as f64 - 1.)
                            as usize;
                        let px = &image.rgba[(y * image.width as usize + x) * 4..][..4];
                        let mut color = [
                            srgb_linear(px[0]),
                            srgb_linear(px[1]),
                            srgb_linear(px[2]),
                            px[3] as f64 / 255.,
                        ];
                        evaluate::effects(&mut color, &l.effects);
                        let a = (color[3] * o) as f32;
                        [
                            color[0] as f32 * a,
                            color[1] as f32 * a,
                            color[2] as f32 * a,
                            a,
                        ]
                    } else {
                        src
                    };
                    let src = src.map(|channel| channel * coverage);
                    let a = src[3];
                    let dst = &mut pixels[(y * c.width + x) as usize];
                    for channel in 0..4 {
                        dst[channel] = src[channel] + dst[channel] * (1.0 - a);
                    }
                }
            }
        }
    }
    if !group.is_empty() {
        crate::scene3d::composite(doc, &group, t, &mut pixels, depth)?;
    }
    Ok(Image {
        width: c.width,
        height: c.height,
        time: t,
        pixels,
    })
}
fn blend_pixel(dst: &mut [f32; 4], src: [f32; 4], mode: &str) {
    let a = src[3];
    let b = dst[3];
    if mode == "normal" {
        for i in 0..4 {
            dst[i] = src[i] + dst[i] * (1. - a);
        }
        return;
    }
    for i in 0..3 {
        let s = if a > 0. { src[i] / a } else { 0. };
        let d = if b > 0. { dst[i] / b } else { 0. };
        let mixed = match mode {
            "multiply" => s * d,
            "screen" => s + d - s * d,
            "overlay" => {
                if d <= 0.5 {
                    2. * s * d
                } else {
                    1. - 2. * (1. - s) * (1. - d)
                }
            }
            "add" => (s + d).min(1.),
            "subtract" => (d - s).max(0.),
            "difference" => (d - s).abs(),
            "darken" => s.min(d),
            "lighten" => s.max(d),
            _ => s,
        };
        dst[i] = src[i] * (1. - b) + dst[i] * (1. - a) + a * b * mixed;
    }
    dst[3] = a + b * (1. - a);
}
fn matte_layer(
    doc: &Document,
    layer: &crate::document::Layer,
    time: Time,
    depth: usize,
    chain: usize,
    force_visible: bool,
) -> Result<Image> {
    if chain >= 8 {
        return Err(error("LIMIT_EXCEEDED", &layer.id, "matte chain limit"));
    }
    let mut isolated = doc.clone();
    let mut source = layer.clone();
    let image_effects = source.effects.iter().any(crate::effects::extended);
    if image_effects {
        source.effects.clear();
    }
    source.matte = None;
    source.blend = "normal".into();
    if force_visible {
        source.visible = true;
    }
    isolated.composition_mut().layer_order = vec![source.id.clone()];
    for l in &mut isolated.composition_mut().layers {
        l.matte = None;
        l.blend = "normal".into();
        if l.id == source.id {
            *l = source.clone();
        }
    }
    let mut image = at_time_inner(&isolated, time, depth)?;
    if image_effects {
        crate::effects::apply(&mut image, &layer.effects);
    }
    if let Some(matte) = &layer.matte {
        let source = doc
            .composition()
            .layers
            .iter()
            .find(|l| l.id == matte.layer)
            .ok_or_else(|| error("INVALID_REFERENCE", &matte.layer, "matte missing"))?;
        let mask = matte_layer(doc, source, time, depth, chain + 1, true)?;
        for (pixel, mask) in image.pixels.iter_mut().zip(mask.pixels) {
            let value = if matte.mode.starts_with("luma") {
                mask[0] * 0.2126 + mask[1] * 0.7152 + mask[2] * 0.0722
            } else {
                mask[3]
            };
            let value = if matte.mode.ends_with("inverted") {
                1. - value
            } else {
                value
            };
            for channel in pixel {
                *channel *= value.clamp(0., 1.);
            }
        }
    }
    Ok(image)
}
fn extended_composite(doc: &Document, time: Time, depth: usize) -> Result<Image> {
    let c = doc.composition();
    if time.num < 0 || !time.compare(c.duration).is_lt() {
        return Err(error(
            "TIME_OUT_OF_RANGE",
            "time",
            "composition range is [0,duration)",
        ));
    }
    let mut pixels = vec![[0.; 4]; c.width as usize * c.height as usize];
    let mut group = vec![];
    for id in &c.layer_order {
        let layer = c.layers.iter().find(|l| &l.id == id).unwrap();
        if layer.scene_3d
            && layer.matte.is_none()
            && layer.blend == "normal"
            && (!layer.effects.iter().any(crate::effects::extended)
                || !layer
                    .source
                    .as_ref()
                    .is_some_and(|id| doc.assets.iter().any(|a| &a.id == id && a.kind == "mesh")))
        {
            group.push(layer);
            continue;
        }
        if !group.is_empty() {
            crate::scene3d::composite(doc, &group, time, &mut pixels, depth)?;
            group.clear();
        }
        if !evaluate::layer_active(layer, time) {
            continue;
        }
        let image = matte_layer(doc, layer, time, depth, 0, false)?;
        for (dst, src) in pixels.iter_mut().zip(image.pixels) {
            blend_pixel(dst, src, &layer.blend);
        }
    }
    if !group.is_empty() {
        crate::scene3d::composite(doc, &group, time, &mut pixels, depth)?;
    }
    Ok(Image {
        width: c.width,
        height: c.height,
        time,
        pixels,
    })
}
fn quantize(x: f64) -> u8 {
    (x.clamp(0., 1.) * 255. + 0.5).floor() as u8
}
pub fn rgba8(image: &Image) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(image.pixels.len() * 4);
    for p in &image.pixels {
        let a = p[3] as f64;
        for premultiplied in &p[..3] {
            let x = if a > 0. {
                (*premultiplied as f64 / a).clamp(0., 1.)
            } else {
                0.
            };
            let encoded = if x <= 0.0031308 {
                12.92 * x
            } else {
                1.055 * x.powf(1. / 2.4) - 0.055
            };
            bytes.push(quantize(encoded));
        }
        bytes.push(quantize(a));
    }
    bytes
}
pub fn png_bytes(image: &Image) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, image.width, image.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_source_srgb(png::SrgbRenderingIntent::RelativeColorimetric);
        let mut writer = encoder
            .write_header()
            .map_err(|e| error("PNG_ERROR", "header", &e.to_string()))?;
        writer
            .write_image_data(&rgba8(image))
            .map_err(|e| error("PNG_ERROR", "pixels", &e.to_string()))?;
        writer
            .finish()
            .map_err(|e| error("PNG_ERROR", "finish", &e.to_string()))?;
    }
    Ok(bytes)
}

fn srgb_linear(byte: u8) -> f64 {
    static TABLE: std::sync::OnceLock<[f64; 256]> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        std::array::from_fn(|i| {
            let v = i as f64 / 255.;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        })
    })[byte as usize]
}

pub fn inside(shape: &crate::document::Shape, p: [f64; 2]) -> bool {
    let points = &shape.points;
    if shape.kind == "bezier" {
        return inside(&crate::bezier::polygon(shape), p);
    }
    if shape.kind == "polygon" {
        let mut hit = false;
        let mut j = points.len() - 1;
        for i in 0..points.len() {
            let a = points[i];
            let b = points[j];
            if (a[1] > p[1]) != (b[1] > p[1])
                && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
            {
                hit = !hit;
            }
            j = i;
        }
        return hit;
    }
    let a = points[0];
    let b = points[1];
    let min = [a[0].min(b[0]), a[1].min(b[1])];
    let max = [a[0].max(b[0]), a[1].max(b[1])];
    if shape.kind == "ellipse" {
        let rx = (max[0] - min[0]) / 2.;
        let ry = (max[1] - min[1]) / 2.;
        if rx <= 0. || ry <= 0. {
            return false;
        }
        ((p[0] - (min[0] + rx)) / rx).powi(2) + ((p[1] - (min[1] + ry)) / ry).powi(2) <= 1.
    } else {
        p[0] >= min[0] && p[0] < max[0] && p[1] >= min[1] && p[1] < max[1]
    }
}
pub fn coverage(layer: &crate::document::Layer, p: [f64; 2]) -> bool {
    layer.shape.as_ref().is_none_or(|s| inside(s, p))
        && layer
            .masks
            .iter()
            .filter(|m| m.enabled)
            .all(|m| inside(&m.shape, p) != m.inverted)
}

/// Rerasterize a 2D composition into a bounded viewport without modifying its document.
pub fn viewport(
    doc: &Document,
    time: Time,
    origin: [f64; 2],
    scale: f64,
    size: [u32; 2],
) -> Result<Image> {
    doc.validate()?;
    if !scale.is_finite()
        || scale <= 0.
        || !origin.iter().all(|v| v.is_finite())
        || size.contains(&0)
        || size.iter().any(|v| *v > 4096)
    {
        return Err(error("INVALID_VALUE", "viewport", "Invalid viewport"));
    }
    let mut d = doc.clone();
    let transform = [scale, 0., 0., scale, -origin[0] * scale, -origin[1] * scale];
    let mut links = d
        .extensions
        .get(crate::parenting::EXT)
        .cloned()
        .unwrap_or_else(|| serde_json::json!({}));
    for layer in &doc.composition().layers {
        let old = crate::parenting::link(doc, &layer.id).unwrap_or(crate::parenting::Link {
            parent: None,
            offset: crate::parenting::IDENTITY,
        });
        if old.parent.is_none() && !layer.scene_3d {
            links[&layer.id] = serde_json::to_value(crate::parenting::Link {
                parent: None,
                offset: crate::parenting::multiply(transform, old.offset),
            })
            .unwrap();
        }
    }
    d.extensions.insert(crate::parenting::EXT.into(), links);
    crate::editor::feature(&mut d, "layer-parenting.v1");
    d.composition_mut().width = size[0];
    d.composition_mut().height = size[1];
    at_time_inner(&d, time, 0)
}
