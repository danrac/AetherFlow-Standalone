//! Opt-in reference to a single density generator. The nested composition is
//! still editable. Its RGBA output is never sampled by this renderer.
use crate::{
    document::{Document, Effect, Layer, Time},
    effects, evaluate,
    gpu_frame::GpuFrame,
    Result,
};
pub const KIND: &str = "density_instance";
pub const CONTROLS: &[crate::particles3d::Control] = &[
    ("offset_x", "Placement X (px)", 0., -10000., 10000.),
    ("offset_y", "Placement Y (px)", 0., -10000., 10000.),
    ("offset_z", "Placement Z (px)", 0., -10000., 10000.),
    ("scale", "World scale", 1., 0.05, 10.),
    ("density_gain", "Density multiplier", 1., 0., 5.),
    ("red_gain", "Red multiplier", 1., 0., 3.),
    ("green_gain", "Green multiplier", 1., 0., 3.),
    ("blue_gain", "Blue multiplier", 1., 0., 3.),
    ("depth_clip", "Opaque scene depth", 1., 0., 1.),
];
pub struct Placement {
    pub source: Effect,
    pub local_time: Time,
    pub offset: [f64; 3],
    pub scale: f64,
    pub gain: [f64; 4],
    pub clip: bool,
}
fn invalid(s: &str) -> crate::Error {
    crate::error("INVALID_EFFECT", "density_instance", s)
}
pub fn resolve(doc: &Document, layer: &Layer, time: Time) -> Result<Option<Placement>> {
    let link = layer
        .effects
        .iter()
        .find(|e| e.enabled && e.kind == KIND)
        .ok_or_else(|| invalid("Missing volume instance"))?;
    let child = doc
        .compositions
        .iter()
        .find(|c| Some(&c.id) == layer.source.as_ref())
        .ok_or_else(|| invalid("Place Volume Instance on a density precomposition"))?;
    let [generator] = child.layers.as_slice() else {
        return Err(invalid("Use one generator solid per volume source"));
    };
    let [field] = generator.effects.as_slice() else {
        return Err(invalid("The source needs one Density 3D effect"));
    };
    let c = doc.composition();
    if child.width != c.width
        || child.height != c.height
        || generator.kind != "solid"
        || generator.source.is_some()
        || field.kind != "density3d"
        || generator.scene_3d
        || !generator.masks.is_empty()
        || !generator.modifiers.is_empty()
        || generator.matte.is_some()
        || generator.shape.is_some()
        || generator.size != [c.width as f64, c.height as f64]
    {
        return Err(invalid(
            "Use a full-size single Density 3D solid with matching composition dimensions",
        ));
    }
    let t = layer.render_time.unwrap_or(time);
    let local_time = evaluate::source_time(layer, t)?;
    if local_time.num < 0
        || !local_time.compare(child.duration).is_lt()
        || !evaluate::layer_active(generator, local_time)
        || !field.enabled
    {
        return Ok(None);
    }
    let transform = evaluate::transform(layer, t)?;
    let (pos, opacity) = evaluate::layer_values(layer, t)?;
    let (base, src_opacity) = evaluate::layer_values(generator, local_time)?;
    if layer.scene_3d
        || !layer.masks.is_empty()
        || layer.matte.is_some()
        || !layer.modifiers.is_empty()
        || layer.effects.iter().filter(|e| e.enabled).count() != 1
        || transform.scale != [1., 1.]
        || transform.rotation != 0.
        || base != [0., 0.]
        || !evaluate::transform(generator, local_time)?.is_default()
    {
        return Err(invalid("Use an unmasked precomp carrier with only Volume Instance. Use world scale and placement for transforms"));
    }
    let origin = evaluate::world([0., 0.], pos, &transform);
    let controls = effects::animated(link, t);
    let get = |k| effects::parameter(&controls, k);
    let mut source = effects::animated(field, local_time);
    source.amount *= controls.amount * opacity * src_opacity;
    if get("freeze_state") > 0. {
        source.params.insert("freeze_state".into(), 1.);
    }
    Ok(Some(Placement {
        source,
        local_time,
        offset: [
            origin[0] + get("offset_x"),
            origin[1] + get("offset_y"),
            get("offset_z"),
        ],
        scale: get("scale"),
        gain: [
            get("density_gain"),
            get("red_gain"),
            get("green_gain"),
            get("blue_gain"),
        ],
        clip: get("depth_clip") > 0.,
    }))
}
pub(crate) fn render(
    doc: &Document,
    layer: &Layer,
    time: Time,
    extent: [u32; 2],
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuFrame> {
    let blank = crate::gpu_compositor::GpuCanvas::new(
        extent[0],
        extent[1],
        time,
        crate::precision::depth(doc) as u8,
        crate::precision::hdr(doc),
    )?
    .finish()?;
    let Some(p) = resolve(doc, layer, time)? else {
        return Ok(blank);
    };
    crate::volume::render_placed(doc, &p.source, &blank, cancelled, Some(&p))
}
