//! Non-authoring editor navigation; explicit commands can create a new render camera.
use crate::{
    document::{Document, ObjectTransform, Time},
    scene3d, Result,
};
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Navigation {
    /// The exact camera being piloted, for disposable native previews only.
    /// Not part of the serialized CameraFromView authoring contract.
    #[serde(skip)]
    pub pilot_camera: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focal: Option<f64>,
    #[serde(default)]
    pub roll: f64,
    pub target: [f64; 3],
    pub yaw: f64,
    pub pitch: f64,
    pub distance: f64,
}
impl Default for Navigation {
    fn default() -> Self {
        Self {
            pilot_camera: None,
            focal: None,
            roll: 0.,
            target: [0.; 3],
            yaw: 0.,
            pitch: 0.,
            distance: 960.,
        }
    }
}
fn rotate(mut p: [f64; 3], r: [f64; 3]) -> [f64; 3] {
    for (axis, (a, b)) in [(1, 2), (2, 0), (0, 1)].into_iter().enumerate() {
        let (s, c) = r[axis].to_radians().sin_cos();
        let x = p[a] * c - p[b] * s;
        p[b] = p[a] * s + p[b] * c;
        p[a] = x;
    }
    p
}
impl Navigation {
    pub fn valid(&self) -> bool {
        self.roll.is_finite()
            && self.roll.abs() <= 36000.
            && self
                .focal
                .is_none_or(|f| f.is_finite() && (1. ..=100000.).contains(&f))
            && self.target.iter().all(|v| v.is_finite() && v.abs() <= 1e6)
            && self.yaw.is_finite()
            && self.yaw.abs() <= 360.
            && self.pitch.is_finite()
            && self.pitch.abs() <= 89.
            && self.distance.is_finite()
            && (2.0..=100000.).contains(&self.distance)
    }
    pub fn from_camera(doc: &Document, layer: &crate::document::Layer, time: Time) -> Result<Self> {
        let pose = crate::rigging::evaluated_transform(doc,layer,time)?
            .ok_or_else(|| crate::error("INVALID_CAMERA", &layer.id, "Missing camera transform"))?;
        let framed = Self::frame(doc, time, None);
        let forward = rotate([0., 0., -1.], pose.rotation);
        // Orbit around a point at the actual scene depth on the existing
        // camera's optical axis, not a distance chosen to fit the full scene
        // into a *different* view. Preserve the exact incoming camera pose.
        let depth: f64 = (0..3).map(|i|(framed.target[i]-pose.position[i])*forward[i]).sum();
        let distance = if depth.is_finite() && (2. ..=100000.).contains(&depth) {depth}else{framed.distance};
        let offset = rotate([0., 0., distance], pose.rotation);
        let nav = Self {
            pilot_camera: Some(layer.id.clone()),
            target: std::array::from_fn(|i| pose.position[i] - offset[i]),
            yaw: (pose.rotation[1] + 180.).rem_euclid(360.) - 180.,
            pitch: (pose.rotation[0] + 180.).rem_euclid(360.) - 180.,
            roll: pose.rotation[2],
            distance,
            focal: layer.camera.as_ref().map(|c| c.zoom),
        };
        if !nav.valid() {
            return Err(crate::error(
                "INVALID_CAMERA",
                &layer.id,
                "Orbit navigation requires a camera pitch between -89 and 89 degrees",
            ));
        }
        Ok(nav)
    }
    pub fn pose(&self) -> ObjectTransform {
        let r = [self.pitch, self.yaw, self.roll];
        let offset = rotate([0., 0., self.distance], r);
        ObjectTransform {
            position: std::array::from_fn(|i| self.target[i] + offset[i]),
            rotation: r,
            scale: [1.; 3],
            ..Default::default()
        }
    }
    pub fn orbit(&mut self, dx: f64, dy: f64) {
        self.yaw = (self.yaw - dx * 0.3).rem_euclid(360.);
        self.pitch = (self.pitch + dy * 0.3).clamp(-89., 89.);
    }
    pub fn dolly(&mut self, delta: f64) {
        self.distance = (self.distance * (-delta * 0.003).exp()).clamp(2., 100000.);
    }
    pub fn pan(&mut self, dx: f64, dy: f64, focal_pixels: f64) {
        let shift = rotate(
            [
                -dx * self.distance / focal_pixels,
                -dy * self.distance / focal_pixels,
                0.,
            ],
            [self.pitch, self.yaw, self.roll],
        );
        for (p, s) in self.target.iter_mut().zip(shift) {
            *p = (*p + s).clamp(-1e6, 1e6);
        }
    }
    pub fn frame(
        doc: &Document,
        time: Time,
        ids: Option<&std::collections::BTreeSet<String>>,
    ) -> Self {
        let c = doc.composition();
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        let mut found = false;
        for l in c.layers.iter().filter(|l| {
            l.scene_3d
                && l.camera.is_none()
                && crate::evaluate::layer_active(l, time)
                && ids.is_none_or(|ids| ids.contains(&l.id))
        }) {
            if let Ok((vertices, _, _)) = scene3d::selection_geometry(doc, l, time) {
                for p in vertices {
                    found = true;
                    for i in 0..3 {
                        lo[i] = lo[i].min(p[i]);
                        hi[i] = hi[i].max(p[i]);
                    }
                }
            }
        }
        if !found {
            return Self {
                target: [c.width as f64 / 2., c.height as f64 / 2., 0.],
                distance: c.width.max(c.height) as f64 * 1.5,
                ..Default::default()
            };
        }
        let target = std::array::from_fn(|i| (lo[i] + hi[i]) * 0.5);
        let radius = (0..3)
            .map(|i| ((hi[i] - lo[i]) * 0.5).powi(2))
            .sum::<f64>()
            .sqrt()
            .max(1.);
        let focal = c.width.max(c.height) as f64 * 1.5;
        let sine = (c.width.min(c.height) as f64 / (2. * focal)).atan().sin();
        Self {
            target,
            distance: (radius / sine * 1.15).clamp(2., 100000.),
            ..Default::default()
        }
    }
}
pub fn preview_document(doc: &Document, nav: &Navigation) -> Result<Document> {
    if !nav.valid() {
        return Err(crate::error(
            "INVALID_CAMERA",
            "editor camera",
            "Invalid navigation state",
        ));
    }
    let mut next = doc.clone();
    if !next.composition().layers.iter().any(|l| l.camera.is_some()) {
        next = scene3d::add_camera(&next)?.0;
    }
    let focal = nav
        .focal
        .unwrap_or(next.composition().width.max(next.composition().height) as f64 * 1.5);
    let target = if let Some(id)=&nav.pilot_camera {
        next.composition().layers.iter().find(|l|l.camera.is_some()&&&l.id==id)
            .ok_or_else(||crate::error("MISSING_CAMERA",id,"Piloted camera is no longer in this composition"))?.id.clone()
    }else{
        next.composition().layers.iter().find(|l|l.camera.is_some()).unwrap().id.clone()
    };
    for l in next
        .composition_mut()
        .layers
        .iter_mut()
        .filter(|l| l.camera.is_some())
    {
        l.visible = false;
        if l.id == target {
            l.visible = true;
            l.timing = None;
            l.object_transform = Some(nav.pose());
            l.camera.as_mut().unwrap().zoom = focal;
            if nav.pilot_camera.is_some(){
                l.tracks.retain(|t|crate::scene_render_settings::camera_dof_bounds(&t.property).is_some());
            }else{
                l.tracks.clear();
                // A free editor orbit must not borrow an unrelated camera lens.
                l.camera.as_mut().unwrap().depth_of_field=None;
            }
            l.render_time = None;
        }
    }
    next.validate()?;
    Ok(next)
}

/// Explicit authoring boundary: a new static camera, preserving every old track.
pub fn create_from_view(doc: &Document, nav: &Navigation) -> Result<(Document, String)> {
    if !nav.valid() {
        return Err(crate::error(
            "INVALID_VALUE",
            "view",
            "Invalid editor camera pose",
        ));
    }
    let (mut next, id) = scene3d::create_camera(doc)?;
    next.composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap()
        .object_transform = Some(nav.pose());
    if let Some(focal) = nav.focal {
        next.composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == id)
            .unwrap()
            .camera
            .as_mut()
            .unwrap()
            .zoom = focal;
    }
    let next = scene3d::activate_camera(&next, Some(&id))?;
    Ok((next, id))
}
