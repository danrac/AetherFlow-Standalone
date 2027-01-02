use crate::{
    document::{Document, Time},
    render::{self, Image},
    Result,
};
pub fn active(doc: &Document) -> bool {
    let c = doc.composition();
    !crate::scene_render_settings::hardware_active(doc)
        && c.motion_blur.enabled
        && c.motion_blur.shutter_angle > 0.
        && c.layers.iter().any(|l| l.motion_blur && l.visible)
}
pub(crate) fn render_cancelable(
    doc: &Document,
    time: Time,
    depth: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<Image> {
    render::check_cancelled(cancelled)?;
    let c = doc.composition();
    let count = c.motion_blur.samples;
    let exposure = c.motion_blur.shutter_angle / 360. / c.fps.seconds();
    let mut sample = doc.clone();
    sample.composition_mut().motion_blur.enabled = false;
    for layer in &mut sample.composition_mut().layers {
        if !layer.motion_blur && layer.camera.is_none() {
            layer.render_time = Some(time);
        }
    }
    let mut result = Image {
        role: Default::default(),
        width: c.width,
        height: c.height,
        time,
        pixels: vec![[0.; 4]; c.width as usize * c.height as usize],
    };
    for i in 0..count {
        render::check_cancelled(cancelled)?;
        let seconds = (time.seconds() + ((i as f64 + 0.5) / count as f64 - 0.5) * exposure)
            .clamp(0., (c.duration.seconds() - 1e-6).max(0.));
        let t = Time::new((seconds * 1e6).round() as i64, 1000000)?;
        let frame = render::at_time_inner_cancelable(&sample, t, depth, cancelled)?;
        for (index, (dst, src)) in result.pixels.iter_mut().zip(frame.pixels).enumerate() {
            if index.is_multiple_of(16_384) {
                render::check_cancelled(cancelled)?;
            }
            for channel in 0..4 {
                dst[channel] += src[channel] / count as f32;
            }
        }
    }
    Ok(result)
}
