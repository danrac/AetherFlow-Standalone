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
    Spot,
    Area,
    Ambient,
}
pub const AREA_SHAPES_FEATURE:&str="area-light-shapes.v1";
/// Physical planar emitter. Rectangle is the legacy elided default.
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub enum AreaShape {
    #[default]
    Rectangle,
    Square,
    Disk,
}
impl AreaShape {
    pub fn is_rectangle(&self)->bool{*self==Self::Rectangle}
}
pub const BARN_DOORS_FEATURE:&str="spot-barn-doors.v1";
/// Angular shutters, in percent from unchanged cone edge to the beam axis.
/// Disabled preserves every authored blade even when tracks continue evaluating.
#[derive(Clone,Debug,Default,PartialEq,Serialize,Deserialize)]
#[serde(default,rename_all="camelCase",deny_unknown_fields)]
pub struct BarnDoors{
    pub enabled:bool,
    pub left:f64,pub right:f64,pub top:f64,pub bottom:f64,
    pub feather:f64,
}
impl BarnDoors{
    pub fn is_default(&self)->bool{self==&Self::default()}
    pub fn cuts(&self)->[f64;4]{[self.left,self.right,self.top,self.bottom]}
    fn frame(&self,half:f64,u:[f64;3],v:[f64;3])->Option<BarnDoorFrame>{
        if !self.enabled{return None}
        let cuts=self.cuts();
        let mask=cuts.iter().enumerate().fold(0u32,|m,(i,c)|m|if *c>0.{1<<i}else{0});
        if mask==0{return None}
        let edge=cuts.map(|c|half*(1.-c/100.));
        let outer=edge.map(f64::tan);
        let inner=edge.map(|e|(e-self.feather.to_radians()).tan());
        Some(BarnDoorFrame{u,v,outer,inner,mask})
    }
}
/// Comp-space light-local +X/+Y basis, and four precomputed angular planes.
/// Masks use bits left/right/top/bottom. Open sides are omitted entirely.
#[derive(Clone,Copy,Debug)]
pub struct BarnDoorFrame{
    pub u:[f64;3],pub v:[f64;3],pub outer:[f64;4],pub inner:[f64;4],pub mask:u32,
}
impl BarnDoorFrame{
    pub(crate) fn packet(self)->[f32;16]{
        let mut a=[0.;16];
        a[..3].copy_from_slice(&self.u.map(|v|v as f32));a[3]=self.mask as f32;
        a[4..7].copy_from_slice(&self.v.map(|v|v as f32));
        a[8..12].copy_from_slice(&self.outer.map(|v|v as f32));
        a[12..16].copy_from_slice(&self.inner.map(|v|v as f32));a
    }
    pub fn transmission(&self,direction:[f64;3],forward:f64)->f64{
        if forward<=0.{return 0.}
        let x=dot(direction,self.u)/forward;let y=dot(direction,self.v)/forward;
        let mut weight=1.;
        for (i,coordinate) in [-x,x,-y,y].into_iter().enumerate(){
            if self.mask&(1<<i)==0{continue}
            let (inner,outer)=(self.inner[i],self.outer[i]);
            if coordinate>outer{return 0.}
            if coordinate<=inner||inner>=outer{continue}
            let t=(outer-coordinate)/(outer-inner);weight*=t*t*(3.-2.*t);
        }
        weight
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub kind: Kind,
    #[serde(default = "default_angle", skip_serializing_if = "is_default_angle")]
    pub cone_angle: f64,
    #[serde(default, skip_serializing_if = "zero")]
    pub cone_feather: f64,
    #[serde(default,skip_serializing_if="BarnDoors::is_default")]
    pub barn_doors:BarnDoors,
    #[serde(default="default_extent",skip_serializing_if="is_default_extent")]
    pub area_width:f64,
    #[serde(default="default_extent",skip_serializing_if="is_default_extent")]
    pub area_height:f64,
    #[serde(default,skip_serializing_if="AreaShape::is_rectangle")]
    pub area_shape:AreaShape,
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
fn default_extent()->f64 {200.}
fn is_default_extent(v:&f64)->bool {*v==default_extent()}
fn default_angle() -> f64 {
    60.
}
fn is_default_angle(v: &f64) -> bool {
    *v == default_angle()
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
            cone_angle: default_angle(),
            cone_feather: 0.,
            barn_doors:BarnDoors::default(),
            area_width:default_extent(),area_height:default_extent(),area_shape:AreaShape::Rectangle,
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
/// Scoped authoring patch for an existing native light. Omitted inputs preserve
/// the current authored base values, and never change type or keyframe tracks.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all="camelCase", deny_unknown_fields)]
pub struct SettingsEdit {
    #[serde(skip_serializing_if="Option::is_none")]
    pub intensity:Option<f64>,
    #[serde(skip_serializing_if="Option::is_none")]
    pub color:Option<[f64;3]>,
    #[serde(skip_serializing_if="Option::is_none")]
    pub distance:Option<f64>,
    #[serde(skip_serializing_if="Option::is_none")]
    pub shadows:Option<bool>,
    #[serde(skip_serializing_if="Option::is_none")]
    pub bias:Option<f64>,
    #[serde(skip_serializing_if="Option::is_none")]
    pub softness:Option<f64>,
    #[serde(skip_serializing_if="Option::is_none")]
    pub shadow_samples:Option<u32>,
    #[serde(skip_serializing_if="Option::is_none")]
    pub cone_angle:Option<f64>,
    #[serde(skip_serializing_if="Option::is_none")]
    pub cone_feather:Option<f64>,
    #[serde(skip_serializing_if="Option::is_none")]
    pub barn_door_enabled:Option<bool>,
    #[serde(skip_serializing_if="Option::is_none")]
    pub barn_door_left:Option<f64>,
    #[serde(skip_serializing_if="Option::is_none")]
    pub barn_door_right:Option<f64>,
    #[serde(skip_serializing_if="Option::is_none")]
    pub barn_door_top:Option<f64>,
    #[serde(skip_serializing_if="Option::is_none")]
    pub barn_door_bottom:Option<f64>,
    #[serde(skip_serializing_if="Option::is_none")]
    pub barn_door_feather:Option<f64>,

    #[serde(skip_serializing_if="Option::is_none")]
    pub area_width:Option<f64>,
    #[serde(skip_serializing_if="Option::is_none")]
    pub area_height:Option<f64>,
    #[serde(skip_serializing_if="Option::is_none")]
    pub area_shape:Option<AreaShape>,
}
impl SettingsEdit {
    pub fn apply(self, source:&Source)->Result<Source>{
        let mut next=source.clone();
        let mut changed=false;
        macro_rules! field {($f:ident,$admit:expr,$name:literal)=>{
            if let Some(value)=self.$f {
                if !$admit {return Err(error("UNSUPPORTED_PROPERTY",$name,"This field does not apply to this native light type"))}
                next.$f=value;
                changed=true;
            }
        };}
        let kind=source.kind;
        let distance=matches!(kind,Kind::Point|Kind::Spot);
        let casts=kind!=Kind::Ambient;
        let spread=matches!(kind,Kind::Directional|Kind::Point|Kind::Spot);
        field!(intensity,true,"intensity");field!(color,true,"color");
        field!(distance,distance,"distance");field!(shadows,casts,"shadows");field!(bias,casts,"bias");
        field!(softness,spread,"softness");field!(shadow_samples,spread,"shadowSamples");
        field!(cone_angle,kind==Kind::Spot,"coneAngle");field!(cone_feather,kind==Kind::Spot,"coneFeather");
        macro_rules! door{($field:ident,$name:ident)=>{if let Some(value)=self.$field{
            if kind!=Kind::Spot{return Err(error("UNSUPPORTED_PROPERTY",stringify!($field),"Barn doors require Spotlight"))}
            next.barn_doors.$name=value;changed=true;
        }}}
        door!(barn_door_enabled,enabled);door!(barn_door_left,left);door!(barn_door_right,right);
        door!(barn_door_top,top);door!(barn_door_bottom,bottom);door!(barn_door_feather,feather);
        field!(area_shape,kind==Kind::Area,"areaShape");
        field!(area_width,kind==Kind::Area,"areaWidth");
        field!(area_height,kind==Kind::Area&&next.area_shape.is_rectangle(),"areaHeight");
        if !changed {return Err(error("INVALID_ARGUMENTS","settings","Supply at least one applicable light setting"))}
        Ok(next)
    }
}
/// Complete current authored values, including serde-elided defaults, plus
/// applicable patch fields. Samples are governed by the original native pass.
pub fn settings_inspection(source:&Source)->serde_json::Value{
    let kind=source.kind;
    let mut fields=vec!["intensity","color"];
    if matches!(kind,Kind::Point|Kind::Spot){fields.push("distance");}
    if kind!=Kind::Ambient{fields.extend(["shadows","bias"]);}
    if matches!(kind,Kind::Directional|Kind::Point|Kind::Spot){fields.extend(["softness","shadowSamples"]);}
    if kind==Kind::Spot{fields.extend(["coneAngle","coneFeather","barnDoorEnabled","barnDoorLeft","barnDoorRight","barnDoorTop","barnDoorBottom","barnDoorFeather"]);}
    if kind==Kind::Area{fields.extend(["areaShape","areaWidth"]);if source.area_shape.is_rectangle(){fields.push("areaHeight");}}
    serde_json::json!({"kind":kind,"intensity":source.intensity,"color":source.color,
        "distance":source.distance,"shadows":source.shadows,"bias":source.bias,
        "softness":source.softness,"shadowSamples":source.shadow_samples,
        "coneAngle":source.cone_angle,"coneFeather":source.cone_feather,
        "barnDoorEnabled":source.barn_doors.enabled,"barnDoorLeft":source.barn_doors.left,"barnDoorRight":source.barn_doors.right,
        "barnDoorTop":source.barn_doors.top,"barnDoorBottom":source.barn_doors.bottom,"barnDoorFeather":source.barn_doors.feather,
        "areaShape":source.area_shape,"areaWidth":source.area_width,"areaHeight":source.effective_area_height(),"editableFields":fields})
}
pub const PROPERTIES: [&str; 14] = [
    "lightIntensity",
    "lightRed",
    "lightGreen",
    "lightBlue",
    "lightDistance",
    "lightConeAngle",
    "lightConeFeather",
    "lightAreaWidth","lightAreaHeight",
    "lightBarnDoorLeft","lightBarnDoorRight","lightBarnDoorTop","lightBarnDoorBottom","lightBarnDoorFeather",
];
pub fn property(name: &str) -> Option<usize> {
    PROPERTIES.iter().position(|p| *p == name)
}
pub fn base(source: &Source, index: usize) -> f64 {
    match index {
        0 => source.intensity,
        1..=3 => source.color[index - 1],
        5 => source.cone_angle,
        6 => source.cone_feather,
        7=>source.area_width,8=>source.area_height,
        9=>source.barn_doors.left,10=>source.barn_doors.right,11=>source.barn_doors.top,12=>source.barn_doors.bottom,13=>source.barn_doors.feather,
        _ => source.distance,
    }
}
pub fn set(source: &mut Source, index: usize, value: f64) {
    match index {
        0 => source.intensity = value,
        1..=3 => source.color[index - 1] = value,
        5 => source.cone_angle = value,
        6 => source.cone_feather = value,
        7=>source.area_width=value,8=>source.area_height=value,
        9=>source.barn_doors.left=value,10=>source.barn_doors.right=value,11=>source.barn_doors.top=value,12=>source.barn_doors.bottom=value,13=>source.barn_doors.feather=value,
        _ => source.distance = value,
    }
}
pub fn bounds(index: usize) -> std::ops::RangeInclusive<f64> {
    match index {
        0 => 0. ..=100.,
        1..=3 => 0. ..=1.,
        5 => 1. ..=179.,
        6 => 0. ..=100.,
        7|8 => 1. ..=10000.,
        9..=12=>0. ..=100.,13=>0. ..=15.,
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
        if s.kind==Kind::Ambient && (!doc.required_features.iter().any(|f|f=="ambient-light.v1") || s.shadows || s.softness!=0. || s.shadow_samples!=1 || l.tracks.iter().any(|t|t.property=="lightDistance")){
            return Err(error("INVALID_VALUE",&l.id,"Ambient requires ambient-light.v1, no shadows and no distance keys"));
        }
        if s.kind == Kind::Area {
            if !s.area_shape.is_rectangle() && (!doc.required_features.iter().any(|f|f==AREA_SHAPES_FEATURE)
                || l.tracks.iter().any(|t|t.property=="lightAreaHeight")){
                return Err(error("INVALID_VALUE",&l.id,"Square/Disk use Width alone; remove independent Height keys before changing shape"));
            }
            if !doc.required_features.iter().any(|f| f=="area-light.v1") || s.softness!=0. || s.shadow_samples!=1
                || l.tracks.iter().any(|t| t.property=="lightDistance") {
                return Err(error("INVALID_VALUE",&l.id,"Area lights require area-light.v1, physical falloff and no shadow spread or distance keys"));
            }
        } else if !s.area_shape.is_rectangle() || !is_default_extent(&s.area_width) || !is_default_extent(&s.area_height)
            || l.tracks.iter().any(|t|property(&t.property).is_some_and(|i|(7..=8).contains(&i))) {
            return Err(error("INVALID_VALUE",&l.id,"Remove size keys before changing Area light type"));
        }
        let authored_doors=!s.barn_doors.is_default()||l.tracks.iter().any(|t|property(&t.property).is_some_and(|i|i>=9));
        if authored_doors && (s.kind!=Kind::Spot || !doc.required_features.iter().any(|f|f==BARN_DOORS_FEATURE)){
            return Err(error("INVALID_VALUE",&l.id,"Barn doors require Spotlight and spot-barn-doors.v1; remove blade keys before changing type"));
        }
        if s.kind == Kind::Spot {
            if !doc.required_features.iter().any(|f| f == "spotlight.v1") {
                return Err(error("INVALID_VALUE", &l.id, "Spot requires spotlight.v1"));
            }
        } else if !is_default_angle(&s.cone_angle)
            || s.cone_feather != 0.
            || l.tracks
                .iter()
                .any(|t| property(&t.property).is_some_and(|i| (5..=6).contains(&i)))
        {
            return Err(error(
                "INVALID_VALUE",
                &l.id,
                "Remove cone keys before changing Spotlight type",
            ));
        }
        if !l.scene_3d
            || l.source.is_some()
            || l.camera.is_some()
            || crate::parenting::link(doc, &l.id).is_some()
            || !doc.required_features.iter().any(|f| f == "scene-lights.v1")
            || !s.softness.is_finite()
            || !(0. ..=if s.kind != Kind::Directional {
                10000.
            } else {
                15.
            })
                .contains(&s.softness)
            || ![1, 4, 8, 16].contains(&s.shadow_samples)
            || (s.softness > 0. && !doc.required_features.iter().any(|f| f == "soft-shadows.v1"))
            || !s.bias.is_finite()
            || !(0.0001..=10.).contains(&s.bias)
            || (0..PROPERTIES.len())
                .any(|i| !base(s, i).is_finite() || !bounds(i).contains(&base(s, i)))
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
        Kind::Spot => "Spotlight",
        Kind::Area => "Area Light",
        Kind::Ambient => "Ambient Light",
    }
    .into();
    l.light = Some(Source {
        kind,
        ..Default::default()
    });
    l.object_transform.as_mut().unwrap().position = center;
    next.assets.retain(|a| Some(&a.id) != source.as_ref());
    crate::editor::feature(&mut next, "scene-lights.v1");
    if kind == Kind::Spot {
        crate::editor::feature(&mut next, "spotlight.v1");
    }
    if kind==Kind::Ambient {crate::editor::feature(&mut next,"ambient-light.v1");}
    if kind==Kind::Area {crate::editor::feature(&mut next,"area-light.v1");}
    next.validate()?;
    Ok((next, id))
}
#[derive(Clone, Debug)]
pub struct Resolved {
    pub area: Option<Rectangle>,
    pub barn_doors:Option<BarnDoorFrame>,
    pub emission: [f64; 3],
    pub vector: [f64; 3],
    pub source: Source,
}
pub fn resolved(doc: &Document,time:Time)->Result<Vec<Resolved>>{
    Ok(resolved_with_ids(doc,time)?.into_iter().map(|(_,l)|l).collect())
}
pub(crate) fn resolved_with_ids(doc:&Document,time:Time)->Result<Vec<(String,Resolved)>>{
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
        if matches!(source.kind,Kind::Spot|Kind::Area|Kind::Ambient)
            && (0..PROPERTIES.len()).any(|i| !bounds(i).contains(&base(&source, i)))
        {
            return Err(error(
                "INVALID_VALUE",
                &layer.id,
                "Light track outside supported range",
            ));
        }
        let Some(transform) = crate::light_graph::world_pose(doc, layer, time)? else {continue};
        let mut vector = [0., 0., 1.];
        if source.kind != Kind::Point {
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
        let emission = vector.map(|x| -x);
        if source.kind != Kind::Directional {
            vector = transform.position;
        }
        let basis_u=||{
            let mut u=[1.,0.,0.];
            for (axis,(a,b)) in [(1,2),(2,0),(0,1)].into_iter().enumerate(){
                let (s,c)=transform.rotation[axis].to_radians().sin_cos();
                (u[a],u[b])=(u[a]*c-u[b]*s,u[a]*s+u[b]*c);
            }
            u
        };
        let area=(source.kind==Kind::Area).then(||{let u=basis_u();
            Rectangle{u:u.map(|x|x*source.area_width),v:cross(u,emission).map(|x|x*source.effective_area_height()),
                shape:source.area_shape,
                samples:crate::scene_render_settings::effective(doc).transport_samples}
        });
        let barn_doors=if source.kind==Kind::Spot&&source.barn_doors.enabled{let u=basis_u();source.barn_doors.frame(source.cone_angle.to_radians()*0.5,u,cross(u,emission))}else{None};
        lights.push((layer.id.clone(),Resolved {
            area,barn_doors,
            vector,
            source,
            emission,
        }));
    }
    Ok(lights)
}
#[derive(Clone,Copy,Debug)]
pub struct Rectangle {
    pub u:[f64;3],pub v:[f64;3],pub samples:u32,pub shape:AreaShape,
}
impl Rectangle {
    pub fn sample(self, center:[f64;3],i:u32)->[f64;3] {
        let side=self.samples.isqrt();
        let offset=|cell:u32|(cell as f64+0.5)/side as f64-0.5;
        let (mut x,mut y)=(offset(i%side),offset(i/side));
        if self.shape==AreaShape::Disk {(x,y)=concentric_disk(x,y);}
        std::array::from_fn(|axis|center[axis]+self.u[axis]*x+self.v[axis]*y)
    }
}
/// Equal-area concentric map of [-.5,.5]² onto radius .5 disk.
/// Stratified grid midpoints remain deterministic, including one sample.
pub fn concentric_disk(x:f64,y:f64)->(f64,f64){
    if x==0.&&y==0.{return (0.,0.);}
    let (radius,angle)=if x.abs()>y.abs(){(x,std::f64::consts::FRAC_PI_4*y/x)}
        else{(y,std::f64::consts::FRAC_PI_2-std::f64::consts::FRAC_PI_4*x/y)};
    let (sin,cos)=angle.sin_cos();(radius*cos,radius*sin)
}
impl Source {
    pub fn effective_area_height(&self)->f64 {
        if self.area_shape.is_rectangle(){self.area_height}else{self.area_width}
    }
    pub fn emitter_area(&self)->f64{
        let area=self.area_width*self.effective_area_height();
        if self.area_shape==AreaShape::Disk{area*std::f64::consts::FRAC_PI_4}else{area}
    }
    pub fn cone_cosines(&self) -> [f64; 2] {
        let half = self.cone_angle.to_radians() * 0.5;
        [half.cos(), (half * (1. - self.cone_feather / 100.)).cos()]
    }
}
impl Resolved {
    pub fn beam(&self, point: [f64; 3]) -> f64 {
        if self.source.kind != Kind::Spot {
            return 1.;
        }
        let [outer, inner] = self.source.cone_cosines();
        let direction=unit(sub(point,self.vector));
        let c=dot(self.emission,direction);
        if c<outer{return 0.}
        let circular=if c>=inner{1.}else{let t=(c-outer)/(inner-outer);t*t*(3.-2.*t)};
        if let Some(doors)=self.barn_doors{circular*doors.transmission(direction,c)}else{circular}
    }
}
/// Legacy raster/local-indexed planning keeps its independent bound.
pub(crate) const LEGACY_OPAQUE_SHADOW_TRIANGLES:usize=u16::MAX as usize;
/// World opaque and secondary geometry have u32 leaf/escape/record indices.
/// Four legacy-count bands are bounded by the packet and device byte ledgers;
/// this is not an admission guarantee or a raster/per-mesh tessellation cap.
pub(crate) const MAX_OPAQUE_SHADOW_TRIANGLES:usize=262_144;
pub(crate) const MAX_SECONDARY_RAY_TRIANGLES:usize=262_144;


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

/// Finite world-space ambient visibility for opaque geometry; deterministic
/// cosine-weighted hemisphere matching the GPU shader.
pub(crate) fn ambient_visibility(point:[f64;3],normal:[f64;3],radius:f64,count:u32,triangles:&[Occluder])->f64 {
    if radius<=0. || count==0 || triangles.is_empty() {return 1.;}
    let n=unit(normal);
    let axis=if n[2].abs()>0.9 {[0.,1.,0.]} else {[0.,0.,1.]};
    let t=unit(cross(axis,n));
    let b=cross(n,t);
    let bias=(radius*0.0002).max(0.005);
    let origin=std::array::from_fn(|i|point[i]+n[i]*bias);
    let cell=point.map(|v|v.floor() as i32 as u32);
    let mut h=cell[0].wrapping_mul(73856093)^cell[1].wrapping_mul(19349663)^cell[2].wrapping_mul(83492791);
    h^=h>>16; h=h.wrapping_mul(0x7feb352d); h^=h>>15;
    let phase=(h&0x00ffffff) as f64*(std::f64::consts::TAU/16777216.);
    let visible=(0..count).map(|i|{
        let q=(i as f64+0.5)/count as f64;
        let angle=phase+i as f64*2.39996323;
        let r=q.sqrt();
        let d=unit(std::array::from_fn(|k|t[k]*angle.cos()*r+b[k]*angle.sin()*r+n[k]*(1.-q).sqrt()));
        let nearest=triangles.iter().fold(radius,|best,tri|hit_distance(origin,d,best,bias,tri).unwrap_or(best));
        let proximity=(1.-nearest/radius).clamp(0.,1.);
        1.-proximity*proximity
    }).sum::<f64>();
    visible/count as f64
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
    contribution_with_transparent_mask(material,point,normal,view,color,lights,occluders,transparent,None)
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn contribution_with_transparent_mask(
    material:&crate::lighting::Surface,point:[f64;3],normal:[f64;3],view:[f64;3],color:[f64;3],
    lights:&[Resolved],occluders:&[Occluder],transparent:&[TransparentOccluder],mask:Option<u8>,
)->[f64;3]{
    let view = unit(view);
    let mut n = unit(normal);
    if dot(n, view) < 0. {
        n = n.map(|v| -v);
    }
    let mut result = [0.; 3];
    let exponent = 2. / material.roughness.max(0.04).powi(2) - 2.;
    for (slot,light) in lights.iter().enumerate() {
        if !crate::light_linking::includes(mask,slot){continue}
        let s = &light.source;
        // Ambient is integrated as constant diffuse irradiance in the scene packet.
        if light.source.kind==Kind::Ambient {continue;}
        let lights_area_count=light.area.map_or(1,|a|a.samples);
        for i in 0..lights_area_count {
        let mut sampled;
        let light=if let Some(area)=light.area {
            sampled=light.clone();
            sampled.area=None;
            sampled.vector=area.sample(light.vector,i);
            &sampled
        }else{light};
        let vector = if s.kind != Kind::Directional {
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
        let ray = if s.kind != Kind::Directional {
            sub(light.vector, point)
        } else {
            light.vector
        };
        let limit = if s.kind != Kind::Directional {
            dot(ray, ray).sqrt()
        } else {
            1e12
        };
        let tint = transparent_color_factor(point, unit(ray), limit, s.bias, transparent);
        let attenuation = if s.kind==Kind::Area {
            let cosine=-dot(light.emission,direction);
            if cosine<=0. {continue;}
            s.emitter_area()*cosine / (distance*distance).max(1e-8) / lights_area_count as f64
        } else if s.kind != Kind::Directional {
            s.distance.powi(2) / distance.powi(2).max(s.distance.powi(2) * 0.0001)
        } else {
            1.
        };
        let attenuation = attenuation * light.beam(point);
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
    if let Some(area)=light.area {
        if dot(light.emission,sub(point,light.vector))<=0. {return 1.;}
        let mut sample=light.clone();sample.area=None;
        let mut sum=0.;let mut weight=0.;
        for i in 0..area.samples {
            sample.vector=area.sample(light.vector,i);
            let ray=sub(sample.vector,point);
            let w=(-dot(light.emission,unit(ray))).max(0.)/dot(ray,ray).max(1e-8);
            weight+=w;
            sum+=w*visibility_with_transparent(&sample,point,occluders,transparent);
        }
        return if weight>0. {sum/weight}else{1.};
    }
    if s.softness == 0. {
        let ray = if s.kind != Kind::Directional {
            sub(light.vector, point)
        } else {
            light.vector
        };
        let limit = if s.kind != Kind::Directional {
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
        light.vector[i] as f32 - if s.kind != Kind::Directional { point[i] } else { 0. }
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
    let radius = if s.kind != Kind::Directional {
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
            let x = (if s.kind != Kind::Directional {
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
        let limit = if s.kind != Kind::Directional {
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
